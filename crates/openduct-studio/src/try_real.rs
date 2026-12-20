// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Preview and Run, as the editor offers them: the workflow, as it is being edited, run on what its trigger really
//! gives - never on a made-up record. Preview reads for real (a model's answer, a lookup, a GET) and shows each change
//! without making it; Run makes them.
//!
//! - `POST /api/workflows/<id>/preview`
//! - `POST /api/workflows/<id>/run` with `"here": true` (without it, a run of a live workflow is queued, as before)
//!
//! What it runs on, when the request names nothing ([`input_of`]):
//! - a trigger that checks an app for new items: the newest one the app has now, asked as a first check would ask
//!   and kept nowhere;
//! - by hand, or on a schedule: nothing, as such a run starts;
//! - any other (a webhook, a form, a topic ...): the last real record it was given, where the installation keeps
//!   them; with none, it says so.
//!
//! A request may name what it runs on: `"input"`, a record of the caller's own, or `"from": "newest" | "last"`. Of a
//! workflow's several triggers, it may name which (`"trigger"`, its name; the first when it names none): the run is
//! that trigger's, and runs on what that one gives.

use hyper::StatusCode;
use openduct_expr::Value as Data;
use openduct_flow::runner;
use openduct_flow::{Event, Trigger, Workflow};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, WorkflowRecord};
use crate::workflows::{checked, definition_of, now_ms, workflow_in};

pub(crate) async fn preview(state: &State, call: &Call, id: &str) -> Answer {
    try_out(state, call, id, false).await
}

pub(crate) async fn run(state: &State, call: &Call, id: &str) -> Answer {
    try_out(state, call, id, true).await
}

async fn try_out(state: &State, call: &Call, id: &str, changes: bool) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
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
    // A run made here cannot wait for a person or a time: said before it starts, so nothing is half done.
    if changes && let Some(first) = openduct_flow::waits::steps_that_wait(&workflow).first() {
        return problem(
            StatusCode::CONFLICT,
            &format!(
                "the step {first} waits for an answer, and a run made here cannot wait: Preview shows it end to end, \
                 and once the workflow is live, the runs its trigger starts wait there"
            ),
        );
    }
    let (value, mut details) = match input_of(state, call, &record, &workflow, &definition).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    if changes && let Value::Object(d) = &mut details {
        d.insert("by".to_owned(), json!(access.user.email));
    }
    // credential sharing: a preview or a run made here acts as who makes it.
    let live = match state.effects_as(&access.workspace.id, Some(&access.user.id)) {
        Ok(e) => e,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    let event = Event {
        value: Data::from_json(&value),
        details: Data::from_json(&details),
    };
    let ran = crate::apart::apart(async move {
        if changes {
            openduct_flow::run(&workflow, &event, live.as_ref()).await
        } else {
            openduct_flow::run(&workflow, &event, &openduct_flow::Preview::new(live)).await
        }
    })
    .await;
    let ran = match ran {
        Ok(ran) => ran,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    // What the trigger gave with it too (when, which session...): the step window shows it beside the record.
    json(
        StatusCode::OK,
        &json!({ "run": ran.to_json(), "input": value, "trigger": details }),
    )
}

/// What a preview or a run made here runs on: what the request names, else what the trigger really gives.
async fn input_of(
    state: &State,
    call: &Call,
    record: &WorkflowRecord,
    workflow: &Workflow,
    sent: &Value,
) -> Result<(Value, Value), Answer> {
    let at = runner::iso(now_ms());
    let asked = call.body.get("trigger").and_then(Value::as_str);
    let named = chosen(workflow, asked)?;
    let name = named.name.as_deref();
    if let Some(input) = call.body.get("input") {
        return Ok((
            input.clone(),
            runner::named_json(json!({ "trigger": "given", "at": at }), name),
        ));
    }
    match call.body.get("from").and_then(Value::as_str) {
        Some("newest") => return newest_event(state, record, workflow, sent, asked).await,
        Some("last") => return last_record(state, record, name).await,
        _ => {}
    }
    match &named.trigger {
        Trigger::Manual => Ok((
            json!({}),
            runner::named_json(json!({ "trigger": "manual", "at": at }), name),
        )),
        Trigger::Every(_) | Trigger::Calendar(_) => Ok((
            json!({}),
            runner::named_json(json!({ "trigger": "schedule", "at": at }), name),
        )),
        Trigger::App(_) => match newest_of(state, record, workflow, sent, name).await? {
            Some(found) => Ok(found),
            // An app's trigger the app calls (a webhook of its own): what it last gave.
            None => last_record(state, record, name).await,
        },
        _ => last_record(state, record, name).await,
    }
}

/// The trigger a preview or a test is for: the one asked for by name, or the first.
fn chosen<'w>(workflow: &'w Workflow, asked: Option<&str>) -> Result<&'w openduct_flow::Named, Answer> {
    let found = match asked {
        Some(asked) => workflow.trigger_named(Some(asked)),
        None => workflow.triggers.first(),
    };
    found.ok_or_else(|| {
        let why = openduct_flow::test_details(&workflow.triggers, asked).err();
        problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &why.unwrap_or_else(|| "the workflow has no trigger".to_owned()),
        )
    })
}

/// The newest item the workflow's trigger (of several, the one `asked` names, or the first) finds in its app now:
/// refused for a trigger that checks no app.
pub(crate) async fn newest_event(
    state: &State,
    record: &WorkflowRecord,
    workflow: &Workflow,
    sent: &Value,
    asked: Option<&str>,
) -> Result<(Value, Value), Answer> {
    let name = chosen(workflow, asked)?.name.as_deref();
    newest_of(state, record, workflow, sent, name)
        .await?
        .ok_or_else(|| {
            problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                "its trigger does not check an app for new items",
            )
        })
}

/// The newest item, as [`newest_event`], of the trigger called `name` (none: its one); none for a trigger that checks
/// no app.
async fn newest_of(
    state: &State,
    record: &WorkflowRecord,
    workflow: &Workflow,
    sent: &Value,
    name: Option<&str>,
) -> Result<Option<(Value, Value)>, Answer> {
    // A workflow that hides its runs' values shows no one what a real record holds. The kept definition is asked, so
    // a draft sent without the setting cannot lift it, and the one sent, so a workflow being set to hide them is not
    // shown one either.
    if crate::run_views::hides(&definition_of(state, record).await) || crate::run_views::hides(sent) {
        return Err(problem(
            StatusCode::CONFLICT,
            "this workflow hides its runs' values: it can only be tried live",
        ));
    }
    // Unlike the last record, an installation that keeps no record values does not refuse it: that one would come from
    // the history, which keeps none, while this is asked for now and only given back.
    let live = state
        .effects_for(&record.workspace)
        .map_err(|e| problem(StatusCode::SERVICE_UNAVAILABLE, &e))?;
    match openduct_flow::newest(workflow, name, live.as_ref()).await {
        Ok(openduct_flow::Newest::Found { value, details }) => Ok(Some((value, details))),
        Ok(openduct_flow::Newest::NotPolled) => Ok(None),
        Ok(openduct_flow::Newest::Nothing) => Err(problem(
            StatusCode::NOT_FOUND,
            "its trigger finds nothing there right now: once there is something, it runs on the newest",
        )),
        // The app's own words, or what is wrong with the credential: what there is to put right.
        Err(e) => Err(problem(StatusCode::BAD_GATEWAY, &e)),
    }
}

/// The last real record the workflow's trigger (of several, the one called `name`) gave it, where the installation
/// keeps them.
async fn last_record(
    state: &State,
    record: &WorkflowRecord,
    name: Option<&str>,
) -> Result<(Value, Value), Answer> {
    let none = "there is no real record to run it on yet: its trigger gives it one once it is live";
    if !openduct_flow::keep_values::keeps() {
        return Err(problem(
            StatusCode::CONFLICT,
            &format!("{none} (this installation keeps no record values, so not a past one)"),
        ));
    }
    if crate::run_views::hides(&definition_of(state, record).await) {
        return Err(problem(
            StatusCode::CONFLICT,
            "this workflow hides its runs' values: it can only be tried live",
        ));
    }
    crate::history::last_event(state, &record.id, name)
        .await
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, none))
}
