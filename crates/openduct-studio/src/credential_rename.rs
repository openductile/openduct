// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A credential renamed, and what of its workspace names it renamed with it, so nothing is left naming one that is
//! gone.
//!
//! - `POST /api/credentials/<name>/rename` with `{ "to": "<its new name>" }`
//!
//! What follows it: each workflow whose newest version names it (a step's or a trigger's `credential`, a retrieval
//! step's `embed_with` and `answer_with`) gets a new version naming the new name, nothing else changed in it; its
//! folder and tags; the workspace's alert channels. A pipeline names it in its text
//! (`secret:NAME`), which is not rewritten: the rename is refused while one does, saying which. A name a formula
//! works out in the run is not known here and is left as it is.
//!
//! A trigger that polls through it goes on where it was: the same account under another name, its next poll not a
//! first one that would pass by what came in since the last.
//!
//! Everything is checked before anything changes - the new name free, each workflow one the person may change, the
//! workspace not one that takes changes only by push - and then the new credential is kept first, what names it
//! next, the old one removed last: a failure on the way leaves the old name working.

use hyper::StatusCode;
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{CredentialRecord, PRODUCTION, Role, WorkflowRecord, credential_key, now};

pub(crate) async fn rename(state: &State, call: &Call, from: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let workspace = access.workspace.id.clone();
    let to = crate::api::text(&call.body, "to").trim().to_owned();
    if !crate::oauth::valid_name(&to) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "to: letters, digits, '_' and '-', at most 64",
        );
    }
    if to == from {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "to: that is its name already");
    }
    let _ = state.model.credentials.refresh().await;
    let live = |r: &CredentialRecord| r.deleted.is_none();
    let old_key = credential_key(&workspace, PRODUCTION, from);
    let Some(old) = state.model.credentials.get(&old_key).await.filter(live) else {
        return problem(StatusCode::NOT_FOUND, "no such credential");
    };
    // credential sharing: a personal one is renamed by its owner alone; one other workspaces find under this name
    // keeps it, since their workflows name it and are not this workspace's to rewrite.
    if let Err(answer) = crate::credential_sharing::may_change(&access, &old) {
        return answer;
    }
    if !old.workspaces.is_empty() {
        return problem(
            StatusCode::CONFLICT,
            "it is shared with other workspaces, whose workflows name it: end those shares first",
        );
    }
    let new_key = credential_key(&workspace, PRODUCTION, &to);
    if state
        .model
        .credentials
        .get(&new_key)
        .await
        .is_some_and(|r| live(&r))
        // credential sharing: nor over a name another workspace's credential is found under here.
        || state.vault.found(&workspace, PRODUCTION, &to)
    {
        return problem(StatusCode::CONFLICT, "to: a credential has this name already");
    }
    let pipelines = pipelines_naming(state, &workspace, from).await;
    if !pipelines.is_empty() {
        return problem(
            StatusCode::CONFLICT,
            &format!(
                "{} name it in their text (secret:{from}), which a rename does not change: change them to another \
                 credential first, or rename it where they are",
                pipelines.join(", ")
            ),
        );
    }
    // The workflows that name it, each with its definition renamed - all of them the person's to change.
    let mut changing: Vec<(WorkflowRecord, Value, Value)> = Vec::new();
    let _ = state.model.workflows.refresh().await;
    let _ = state.model.definitions.refresh().await;
    for (_, w) in state.model.workflows.all().await {
        if w.workspace != workspace || w.deleted.is_some() {
            continue;
        }
        let before = crate::workflows::definition_of(state, &w).await;
        let mut definition = before.clone();
        if crate::workflow_files::rename_credential(&mut definition, from, &to) == 0 {
            continue;
        }
        match crate::workflows::workflow_in(state, &access, &w.id).await {
            Ok(record) => changing.push((record, before, definition)),
            Err(answer) => return answer,
        }
    }
    if !changing.is_empty()
        && let Err(answer) = crate::cicd::studio_edit(state, &access).await
    {
        return answer;
    }
    let Some(fields) = state.vault.open(&old_key, &old.sealed) else {
        return problem(
            StatusCode::CONFLICT,
            "this credential was sealed with another key: delete it and add it again",
        );
    };

    // The new one: the same kind and values, sealed under its new name; made and last changed when the old one was.
    let mut renamed = CredentialRecord {
        name: to.clone(),
        updated: now(),
        by: access.user.id.clone(),
        ..old.clone()
    };
    renamed.sealed = match state.vault.seal(&new_key, &fields) {
        Ok(s) => s,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    if let Err(e) = state.model.credentials.put(&new_key, &renamed).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.vault.refresh(&state.model).await;

    // What names it.
    let mut workflows = Vec::new();
    for (mut record, before, definition) in changing {
        // Its polls held from before it is saved until what they saw is kept under the new name.
        let held = if record.active {
            Some(openduct_flow::runner::hold_polls(&record.id).await)
        } else {
            None
        };
        if let Err(answer) = crate::workflows::keep_version(state, &access, &mut record, &definition).await {
            return answer;
        }
        record.updated = now();
        let saved = crate::workflows::save(state, &record).await;
        if saved.status() != StatusCode::OK {
            return saved;
        }
        if held.is_some() {
            carry(state, &record, &before, &definition).await;
        }
        drop(held);
        workflows.push(json!({ "id": record.id, "name": record.name, "version": record.version }));
    }
    if let Err(e) = crate::organise::api::credential_renamed(state, &access, from, &to).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let mut alerts = 0;
    let _ = state.model.workspaces.refresh().await;
    if let Some(mut w) = state.model.workspaces.get(&workspace).await {
        for channel in w.alerts.iter_mut().filter(|c| c.credential == from) {
            channel.credential.clone_from(&to);
            alerts += 1;
        }
        if alerts > 0 {
            w.updated = now();
            if let Err(e) = state.model.workspaces.put(&w.id, &w).await {
                return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
            }
        }
    }

    // The old name last: removed as Remove removes a credential, its sealed values with it.
    let gone = CredentialRecord {
        deleted: Some(now()),
        sealed: String::new(),
        updated: now(),
        ..old
    };
    if let Err(e) = state.model.credentials.put(&old_key, &gone).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.vault.refresh(&state.model).await;
    json(
        StatusCode::OK,
        &json!({
            "renamed": from, "to": to, "workflows": workflows,
            "alert_channels": alerts,
        }),
    )
}

/// Each trigger of `record` that polls through the credential renamed goes on where it was (see
/// [`openduct_flow::runner::carry_seen`]) - of several, each by its name. Said in the log when it cannot: its next
/// poll is then a first one.
async fn carry(state: &State, record: &WorkflowRecord, before: &Value, after: &Value) {
    let triggers =
        |d: &Value| crate::custom_apps::workflow(&record.workspace, d, Some(&record.id)).map(|w| w.triggers);
    let (Ok(was), Ok(now)) = (triggers(before), triggers(after)) else {
        return;
    };
    let pairs: Vec<_> = now
        .into_iter()
        .filter_map(|after| {
            let before = was.iter().find(|b| b.name == after.name)?.trigger.clone();
            Some((after.name, before, after.trigger))
        })
        .collect();
    let id = record.id.clone();
    let kept = state
        .with_client(move |client| {
            Box::pin(async move {
                for (name, was, now) in &pairs {
                    openduct_flow::runner::carry_seen(client, &id, name.as_deref(), was, now).await?;
                }
                Ok(())
            })
        })
        .await;
    if let Err(e) = kept {
        tracing::warn!(
            workflow = record.id,
            error = e,
            "a credential renamed: what its trigger's polls saw is not kept, its next poll starts from then"
        );
    }
}

/// The names of the workspace's pipelines whose text names credential `name` (`secret:NAME` or `secret:NAME.field`).
async fn pipelines_naming(state: &State, workspace: &str, name: &str) -> Vec<String> {
    let _ = state.model.pipelines.refresh().await;
    let mut out = Vec::new();
    for (_, p) in state.model.pipelines.all().await {
        if p.workspace != workspace || p.deleted.is_some() {
            continue;
        }
        let Ok(parsed) = openduct_pipeline::Pipeline::parse(&p.source) else {
            continue;
        };
        if openduct_pipeline::secrets::named(&parsed)
            .iter()
            .any(|n| n.split_once('.').map_or(n.as_str(), |(c, _)| c) == name)
        {
            out.push(p.name);
        }
    }
    out.sort();
    out
}
