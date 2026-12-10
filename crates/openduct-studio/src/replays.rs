// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A kept run put to work again ([`openduct_flow::cases::replay`]).
//!
//! - `POST /api/workflows/<id>/replay` `{run, definition?}`: the run put through the definition sent (the editor's,
//!   unsaved) or the newest kept, its outside steps answered from what the run recorded - nothing sent, no model
//!   asked - and what this version would have done differently, step by step. Nothing is stored.
//! - `POST /api/workflows/<id>/cases` `{run, name}`: the run kept as a case of the workflow - its input and its
//!   outside steps' results, masked as a request to a model is - saved as a new version. A person's act: a token
//!   cannot do it.
//! - `POST /api/workflows/<id>/draft` `{run, step?}`: the calls an agent made in the run, made into a new workflow
//!   of fixed steps that asks no model ([`openduct_flow::agent::draft`]) - switched off, for a person to check.
//!
//! All three need a run kept whole. An installation that keeps no record values refuses them, and so does a
//! workflow that hides its runs' values or keeps only their steps: there is nothing to replay, and nothing may be
//! kept.

use hyper::StatusCode;
use openduct_flow::cases::{self, replay as replays};
use serde_json::{Value, json};

use crate::State;
use crate::api::{Access, access};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, WorkflowRecord, now};
use crate::workflows::{checked, definition_of, workflow_in};

/// The kept run a request names, whole - or why there is none to work with.
async fn kept_run(state: &State, call: &Call, record: &WorkflowRecord, what: &str) -> Result<Value, Answer> {
    if let Err(e) = openduct_flow::keep_values::needed_for(what) {
        return Err(problem(StatusCode::CONFLICT, &e));
    }
    let Some(run) = call
        .body
        .get("run")
        .and_then(Value::as_str)
        .filter(|r| !r.is_empty())
    else {
        return Err(problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "run: the run, by its id",
        ));
    };
    // A workflow that hides its runs' values shows none of them here either.
    if crate::run_views::hides(&definition_of(state, record).await) {
        return Err(problem(
            StatusCode::CONFLICT,
            "this workflow hides its runs' values: its runs are not replayed or kept as cases",
        ));
    }
    match crate::history::kept_run(state, &record.id, run).await {
        Ok(Some(kept)) => Ok(kept),
        Ok(None) => Err(problem(
            StatusCode::NOT_FOUND,
            &format!("no run {run} of this workflow (or it is no longer kept)"),
        )),
        Err(e) => Err(problem(StatusCode::SERVICE_UNAVAILABLE, &e)),
    }
}

async fn asked(state: &State, call: &Call, id: &str) -> Result<(Access, WorkflowRecord), Answer> {
    let access = access(state, call, Role::Editor).await?;
    let record = workflow_in(state, &access, id).await?;
    Ok((access, record))
}

/// `POST /api/workflows/<id>/replay`.
pub(crate) async fn replay(state: &State, call: &Call, id: &str) -> Answer {
    let (access, record) = match asked(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let kept = match kept_run(state, call, &record, "A replay").await {
        Ok(k) => k,
        Err(answer) => return answer,
    };
    let definition = match call.body.get("definition") {
        Some(d) => d.clone(),
        None => definition_of(state, &record).await,
    };
    let workflow = match checked(&record.workspace, Some(&definition), id) {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let effects = crate::cases::test_effects(state, &access.workspace.id);
    match replays::replay(&workflow, &kept, &effects).await {
        Ok(replayed) => {
            let mut shown = replayed.to_json();
            if let Some(fields) = shown.as_object_mut() {
                fields.insert("version".to_owned(), json!(record.version));
            }
            json(StatusCode::OK, &shown)
        }
        Err(e) => problem(StatusCode::CONFLICT, &e),
    }
}

/// `POST /api/workflows/<id>/cases`: keep this run as a case.
pub(crate) async fn keep_as_case(state: &State, call: &Call, id: &str) -> Answer {
    let (access, mut record) = match asked(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    // A person's act: what a run held is put into the workflow, for everyone who reads it from then on.
    if crate::api_tokens::by_token(&access) {
        return problem(
            StatusCode::FORBIDDEN,
            "a token cannot do this: a person signed in to the studio keeps a run as a case",
        );
    }
    if let Err(answer) = crate::cicd::studio_edit(state, &access).await {
        return answer; // developer CI/CD: a workspace that takes changes only by push
    }
    let kept = match kept_run(state, call, &record, "Keeping a run as a case").await {
        Ok(k) => k,
        Err(answer) => return answer,
    };
    let name = call
        .body
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    let mut definition = definition_of(state, &record).await;
    let workflow = match checked(&record.workspace, Some(&definition), id) {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    if workflow.runs.cases.iter().any(|c| c.name == name) {
        return problem(
            StatusCode::CONFLICT,
            &format!("the workflow has a case called {name} already: give this one another name"),
        );
    }
    let case = match replays::case_of(&workflow, &kept, name) {
        Ok(c) => c,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let Some(fields) = definition.as_object_mut() else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "the workflow has no definition");
    };
    match fields.entry("cases").or_insert_with(|| json!([])) {
        Value::Array(all) => all.push(case.clone()),
        other => *other = json!([case.clone()]),
    }
    // With the case in it the workflow still reads - at most so many cases, of so many bytes.
    let with_case = match checked(&record.workspace, Some(&definition), id) {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::workflows::keep_version(state, &access, &mut record, &definition).await {
        return answer;
    }
    record.updated = now();
    let saved = crate::workflows::save(state, &record).await;
    if !saved.status().is_success() {
        return saved;
    }
    // How the case comes out on the version it was added to: it should pass, and says what differed when not.
    let ran = match with_case.runs.cases.iter().find(|c| c.name == name) {
        Some(read) => {
            let effects = crate::cases::test_effects(state, &access.workspace.id);
            cases::run_case(&with_case, read, &effects, definition.get("sample"))
                .await
                .to_json()
        }
        None => Value::Null,
    };
    tracing::info!(workflow = id, case = name, by = %access.user.email, "a run was kept as a case");
    json(
        StatusCode::CREATED,
        &json!({ "case": case, "version": record.version, "result": ran, "stores": replays::CASE_STORES }),
    )
}

/// `POST /api/workflows/<id>/draft`: a new workflow made from the calls an agent made in this run, switched off.
pub(crate) async fn draft(state: &State, call: &Call, id: &str) -> Answer {
    let (access, record) = match asked(state, call, id).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::cicd::studio_edit(state, &access).await {
        return answer; // developer CI/CD: a workspace that takes changes only by push
    }
    let kept = match kept_run(state, call, &record, "Making a workflow from a run").await {
        Ok(k) => k,
        Err(answer) => return answer,
    };
    let definition = definition_of(state, &record).await;
    let workflow = match checked(&record.workspace, Some(&definition), id) {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let step = call.body.get("step").and_then(Value::as_str);
    let made = match openduct_flow::agent::draft::draft(&workflow, &definition, &kept, step) {
        Ok(d) => d,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    // A new workflow, never switched on: a person checks it first.
    let added = match crate::workflows::add(state, &access, &made.definition).await {
        Ok(r) => r,
        Err(answer) => return answer,
    };
    tracing::info!(workflow = id, made = added.id, by = %access.user.email, "a workflow was made from a run");
    let mut shown = made.to_json();
    if let Some(fields) = shown.as_object_mut() {
        fields.insert(
            "workflow".to_owned(),
            crate::workflows::shown(state, &added).await,
        );
    }
    json(StatusCode::CREATED, &shown)
}
