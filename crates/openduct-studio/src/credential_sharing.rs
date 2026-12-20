// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Credential sharing: a credential used beyond the workspace that keeps it, and a person's own in a team
//! workspace. A credential is still used only where it is allowed:
//!
//! - **Where**: by the workflows of the workspace that keeps it, and of the workspaces it is shared with (found
//!   there under its name; a workspace's own credential of a name always wins).
//! - **By whom**: a workspace's credential by any of those workflows; a **personal** one only by workflows whose
//!   running version its owner, or someone it is shared with, saved - and by their previews.
//!
//! Runs check it each time they read a credential (credentials.rs, `Vault::usable`); a save that names a credential
//! the person may not use is refused before it is kept, so the refusal comes with the reason. Only a personal
//! credential's owner changes it or shares it; its owner, or someone who manages the workspace's members, removes it.
//! Sharing with a workspace takes the right to change credentials there too.

use std::collections::BTreeSet;

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use crate::State;
use crate::api::{Access, access};
use crate::http::{Answer, Call, json, problem};
use crate::model::{CredentialRecord, PRODUCTION, Role, WorkflowRecord, credential_key, now, version_key};
use crate::roles::Permission;

/// The most people a personal credential is shared with.
const MOST_PEOPLE: usize = 50;
/// The most workspaces a credential is shared with.
const MOST_WORKSPACES: usize = 20;
/// The most credential names read from one definition, and how deep it is read.
const MOST_NAMES: usize = 500;
const DEEPEST: usize = 64;

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::PUT, ["api", "credentials", name, "sharing"]) => share(state, call, name).await,
        _ => return None,
    })
}

/// Refuses a change to a personal credential to anyone but its owner.
pub(crate) fn may_change(access: &Access, record: &CredentialRecord) -> Result<(), Answer> {
    match &record.owner {
        Some(owner) if *owner != access.user.id => Err(problem(
            StatusCode::FORBIDDEN,
            "this is someone's personal credential: only they change it",
        )),
        _ => Ok(()),
    }
}

/// Refuses removing a personal credential to anyone but its owner and those who manage the workspace's members (for
/// when its owner has left).
pub(crate) fn may_remove(access: &Access, record: &CredentialRecord) -> Result<(), Answer> {
    if access.may(Permission::ManageMembers) {
        return Ok(());
    }
    may_change(access, record)
}

/// The workflow's acting person: who saved the version that runs.
pub(crate) async fn acting(state: &State, record: &WorkflowRecord) -> Option<String> {
    state
        .model
        .versions
        .get(&version_key(&record.id, record.version))
        .await
        .map(|v| v.by)
}

/// The credentials a definition names (`credential: <name>`, anywhere in it), but not one written as a formula -
/// which only a run can tell, and which the run checks.
pub(crate) fn names_in(definition: &Value) -> BTreeSet<String> {
    fn walk(v: &Value, depth: usize, out: &mut BTreeSet<String>) {
        if depth > DEEPEST || out.len() >= MOST_NAMES {
            return;
        }
        match v {
            Value::Object(map) => {
                for (k, v) in map {
                    if k == "credential"
                        && let Some(name) = v.as_str()
                        && !name.contains("{{")
                        && !name.trim().is_empty()
                    {
                        out.insert(name.trim().to_owned());
                    }
                    walk(v, depth + 1, out);
                }
            }
            Value::Array(items) => items.iter().for_each(|v| walk(v, depth + 1, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(definition, 0, &mut out);
    out
}

/// Refuses a definition that names a credential of `workspace` that `by` may not use.
pub(crate) fn may_use(state: &State, workspace: &str, by: &str, definition: &Value) -> Result<(), Answer> {
    for name in names_in(definition) {
        // policies: a credential of a kind a policy refuses is named in no workflow saved or turned on.
        if let Some(found) = state.vault.usable(workspace, PRODUCTION, &name, Some(by))
            && let Some(why) = crate::policies::credential_refused(workspace, &found.kind)
        {
            return Err(problem(
                StatusCode::FORBIDDEN,
                &format!("credential {name:?}: {why}"),
            ));
        }
        if state.vault.found(workspace, PRODUCTION, &name)
            && state
                .vault
                .usable_key(workspace, PRODUCTION, &name, Some(by))
                .is_none()
        {
            return Err(problem(
                StatusCode::FORBIDDEN,
                &format!(
                    "credential {name:?} is someone's personal credential: only they, and the people they share it \
                     with, use it in a workflow"
                ),
            ));
        }
    }
    Ok(())
}

/// The workspace's credentials as its page shows them: its own and those shared with it, with who may use each.
pub(crate) async fn listed(state: &State, access: &Access) -> Vec<Value> {
    let _ = state.model.credentials.refresh().await;
    let users = state.model.users.all().await;
    let workspaces = state.model.workspaces.all().await;
    let email_of = |id: &str| {
        users
            .iter()
            .find(|(_, u)| u.id == id)
            .map_or_else(|| id.to_owned(), |(_, u)| u.email.clone())
    };
    let workspace_of = |id: &str| {
        let name = workspaces
            .iter()
            .find(|(_, w)| w.id == id)
            .map_or("", |(_, w)| w.name.as_str());
        json!({ "id": id, "name": name })
    };
    let here = &access.workspace.id;
    let me = access.user.id.as_str();
    state
        .model
        .credentials
        .all()
        .await
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| {
            c.environment == PRODUCTION
                && c.deleted.is_none()
                && (c.workspace == *here
                    // One shared in under a name the workspace has its own of is not found here: its own is.
                    || (c.workspaces.contains(here) && !state.vault.own(here, PRODUCTION, &c.name)))
        })
        .map(|c| {
            let usable = crate::credentials::allowed(c.owner.as_deref(), &c.people, Some(me));
            // As the Credentials page shows any: its times, when a token nothing renews runs out, its marks.
            let mut shown = crate::credentials::shown(&c);
            let held = state.vault.get(&c.workspace, &c.environment, &c.name);
            if let Some(fields) = shown.as_object_mut() {
                fields.insert(
                    "expires".to_owned(),
                    json!(held.as_ref().and_then(|h| crate::credentials::expires(&h.fields))),
                );
                crate::testing::api::marks(&c, held.as_ref(), fields); // the send guard: a production account
                fields.insert("mine".to_owned(), json!(c.owner.as_deref() == Some(me)));
                fields.insert("owner".to_owned(), json!(c.owner.as_deref().map(email_of)));
                fields.insert(
                    "people".to_owned(),
                    json!(c.people.iter().map(|p| email_of(p)).collect::<Vec<_>>()),
                );
                fields.insert(
                    "workspaces".to_owned(),
                    json!(c.workspaces.iter().map(|w| workspace_of(w)).collect::<Vec<_>>()),
                );
                fields.insert("usable".to_owned(), json!(usable));
            }
            if c.workspace != *here
                && let Some(fields) = shown.as_object_mut()
            {
                // Shared with this workspace: seen and used here, changed where it is kept.
                fields.insert("shared_from".to_owned(), workspace_of(&c.workspace));
                fields.insert("workspaces".to_owned(), json!([]));
            }
            shown
        })
        .collect()
}

/// Whether `user` may change credentials in workspace `id` (to share one with it).
async fn changes_credentials_in(state: &State, user: &crate::model::User, id: &str) -> bool {
    let Some((_, role)) = state
        .model
        .workspaces_of(user)
        .await
        .into_iter()
        .find(|(w, _)| w.id == id)
    else {
        return false;
    };
    match crate::roles::custom_permissions(state, user, id).await {
        Some(p) => p.contains(&Permission::EditCredentials),
        None => role >= Role::Editor,
    }
}

fn texts(body: &Value, field: &str, most: usize) -> Result<Vec<String>, Answer> {
    let refused = || {
        problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("{field}: a list of at most {most}"),
        )
    };
    let Some(items) = body.get(field) else {
        return Ok(Vec::new());
    };
    let items = items.as_array().ok_or_else(refused)?;
    if items.len() > most {
        return Err(refused());
    }
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let text = item.as_str().ok_or_else(refused)?.trim();
        if text.is_empty() || text.len() > 254 {
            return Err(refused());
        }
        if !out.iter().any(|o| o == text) {
            out.push(text.to_owned());
        }
    }
    Ok(out)
}

/// `PUT /api/credentials/<name>/sharing` (`{"people": [emails], "workspaces": [ids], "personal": false}`): whom
/// and where a credential is shared with, all at once; `personal: false` gives a personal credential to the
/// workspace.
async fn share(state: &State, call: &Call, name: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let key = credential_key(&access.workspace.id, PRODUCTION, name);
    let _ = state.model.credentials.refresh().await;
    let Some(mut record) = state
        .model
        .credentials
        .get(&key)
        .await
        .filter(|c| c.deleted.is_none())
    else {
        return problem(StatusCode::NOT_FOUND, "no such credential in this workspace");
    };
    if let Err(answer) = may_change(&access, &record) {
        return answer;
    }
    let (emails, wanted) = match (
        texts(&call.body, "people", MOST_PEOPLE),
        texts(&call.body, "workspaces", MOST_WORKSPACES),
    ) {
        (Ok(p), Ok(w)) => (p, w),
        (Err(answer), _) | (_, Err(answer)) => return answer,
    };
    if call.body.get("personal").and_then(Value::as_bool) == Some(false) {
        record.owner = None;
    }
    if let Err(answer) = workspaces_ok(state, &access, &record, &wanted).await {
        return answer;
    }
    let people = match people_ok(state, &access, &record, &emails, &wanted).await {
        Ok(p) => p,
        Err(answer) => return answer,
    };
    record.people = people;
    record.workspaces = wanted;
    record.updated = now();
    record.by.clone_from(&access.user.id);
    if let Err(e) = state.model.credentials.put(&key, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.vault.refresh(&state.model).await;
    let shown = listed(state, &access)
        .await
        .into_iter()
        .find(|c| c["name"] == name && c.get("shared_from").is_none());
    json(StatusCode::OK, &shown.unwrap_or(Value::Null))
}

/// Each workspace newly shared with: there, not this one, changed by the person sharing, and with no credential of
/// the name already.
async fn workspaces_ok(
    state: &State,
    access: &Access,
    record: &CredentialRecord,
    wanted: &[String],
) -> Result<(), Answer> {
    for id in wanted.iter().filter(|w| !record.workspaces.contains(w)) {
        if *id == record.workspace {
            return Err(problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                "workspaces: it is kept in this one already",
            ));
        }
        if !changes_credentials_in(state, &access.user, id).await {
            return Err(problem(
                StatusCode::FORBIDDEN,
                "workspaces: you share only with a workspace where you may change credentials",
            ));
        }
        if state.vault.found(id, PRODUCTION, &record.name) {
            return Err(problem(
                StatusCode::CONFLICT,
                &format!("a workspace has a credential called {:?} already", record.name),
            ));
        }
    }
    Ok(())
}

/// The people a personal credential is shared with, by user id: each someone of its workspace or of one it is
/// shared with. A workspace's credential is everyone's in the workspace, so it is shared with no one by name.
async fn people_ok(
    state: &State,
    access: &Access,
    record: &CredentialRecord,
    emails: &[String],
    wanted: &[String],
) -> Result<Vec<String>, Answer> {
    if emails.is_empty() {
        return Ok(Vec::new());
    }
    if record.owner.is_none() {
        return Err(problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "people: a workspace's credential is everyone's in the workspace - share it with workspaces",
        ));
    }
    let members = state.model.members.all().await;
    let mut out = Vec::new();
    for email in emails {
        let user = state
            .model
            .users
            .get(&email.to_ascii_lowercase())
            .await
            .filter(|u| u.deleted.is_none());
        let in_a_place = user.as_ref().is_some_and(|u| {
            members.iter().any(|(_, m)| {
                m.user == u.id
                    && m.deleted.is_none()
                    && (m.workspace == record.workspace || wanted.contains(&m.workspace))
            })
        });
        match user {
            Some(u) if in_a_place => {
                if u.id != access.user.id && !out.contains(&u.id) {
                    out.push(u.id);
                }
            }
            _ => {
                return Err(problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("people: {email} is not in a workspace this credential is used in"),
                ));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::allowed;

    #[test]
    fn a_personal_credential_is_its_owners_and_theirs_it_is_shared_with_and_no_one_elses() {
        let people = vec!["bob".to_owned()];
        assert!(allowed(None, &[], None), "the workspace's: any run of it");
        assert!(allowed(Some("grace"), &people, Some("grace")));
        assert!(allowed(Some("grace"), &people, Some("bob")));
        assert!(!allowed(Some("grace"), &people, Some("mallory")));
        assert!(
            !allowed(Some("grace"), &people, None),
            "a run acting as no one uses no one's"
        );
        assert!(!allowed(Some("grace"), &people, Some("")));
    }

    #[test]
    fn the_credentials_a_definition_names_are_read_but_not_formulas() {
        let definition = json!({
            "trigger": { "app": { "app": "shop", "credential": "shop-key" } },
            "steps": [
                { "name": "a", "http": { "url": "https://api.example.com", "credential": "grace-key" } },
                { "name": "b", "when": [{ "steps": [{ "name": "c", "mail": { "credential": "  mailer " } }] }] },
                { "name": "d", "http": { "url": "https://api.example.com", "credential": "{{ value.account }}" } },
                { "name": "e", "set": { "credential": 7 } }
            ]
        });
        let names: Vec<String> = names_in(&definition).into_iter().collect();
        assert_eq!(names, ["grace-key", "mailer", "shop-key"]);
    }

    #[test]
    fn a_deep_or_wide_definition_is_read_within_bounds() {
        let mut deep = json!({ "credential": "bottom" });
        for _ in 0..200 {
            deep = json!({ "a": deep });
        }
        assert!(names_in(&deep).is_empty(), "past the depth read");
        let wide: Vec<Value> = (0..2_000)
            .map(|i| json!({ "credential": format!("c{i}") }))
            .collect();
        assert_eq!(names_in(&Value::Array(wide)).len(), MOST_NAMES);
    }

    #[test]
    fn lists_are_bounded_and_of_text() {
        let body =
            json!({ "people": ["a@example.com", "a@example.com", " b@example.com "], "workspaces": [1] });
        assert_eq!(
            texts(&body, "people", 5).unwrap(),
            ["a@example.com", "b@example.com"]
        );
        assert!(texts(&body, "workspaces", 5).is_err());
        assert!(texts(&json!({ "people": vec!["x"; 51] }), "people", MOST_PEOPLE).is_err());
        assert!(texts(&json!({ "people": [""] }), "people", 5).is_err());
        assert!(texts(&json!({}), "people", 5).unwrap().is_empty());
    }
}
