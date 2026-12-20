// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the send guard did, read from runs' history: the sends held in a test workspace (`GET /api/testing/held`),
//! and the daily check of any workspace (`GET /api/testing/seen`) - the runs whose event named a test customer, and
//! the sends to one by a workflow not tagged `test`, the drift a production workspace should not have. And Try the
//! guard (`POST /api/testing/try`): a workflow run for real in a test workspace with recipients not on the list,
//! every send expected held.

use hyper::StatusCode;
use openduct_expr::Value as Data;
use openduct_flow::{Event, runner};
use serde_json::{Value, json};

use super::Check;
use crate::State;
use crate::api::access;
use crate::history::{last, runs_of};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, WorkflowRecord, now};
use crate::workflows::{checked, definition_of, now_ms, workflow_in};

/// The runs of each workflow read: the newest.
const READ: i64 = 500;
/// A guard check's stand-ins: a number kept for fiction (555-01xx) and an address that is no one's.
pub(crate) const STAND_IN_PHONE: &str = "+1 555 0100";
pub(crate) const STAND_IN_EMAIL: &str = "guard-check@example.invalid";

/// A number from the query (`hours=24`), within `most`.
fn asked(call: &Call, name: &str, default: i64, most: i64) -> i64 {
    url::form_urlencoded::parse(call.query.as_bytes())
        .find(|(k, _)| k == name)
        .and_then(|(_, v)| v.parse::<i64>().ok())
        .unwrap_or(default)
        .clamp(1, most)
}

/// The workspace's workflows, not deleted.
async fn workflows(state: &State, workspace: &str) -> Vec<WorkflowRecord> {
    let _ = state.model.workflows.refresh().await;
    state
        .model
        .workflows
        .all()
        .await
        .into_iter()
        .map(|(_, w)| w)
        .filter(|w| w.workspace == workspace && w.deleted.is_none())
        .collect()
}

/// A workflow's runs since `from` (milliseconds), newest first.
async fn runs_since(state: &State, w: &WorkflowRecord, from: i64) -> Vec<Value> {
    let found = last(state, &w.id, runner::Topics::of(&w.id).runs, READ, 0).await;
    let mut runs = found.map(|f| runs_of(&f)).unwrap_or_default();
    runs.retain(|r| r.get("at").and_then(Value::as_i64).unwrap_or(0) >= from);
    runs
}

/// The steps of a run that `said` something: their names, and what.
fn steps_saying<'a>(run: &'a Value, said: &str) -> Vec<(&'a str, &'a Value)> {
    run.get("steps")
        .and_then(Value::as_array)
        .map(|steps| {
            steps
                .iter()
                .filter_map(|s| {
                    let v = s
                        .get(said)
                        .filter(|v| !v.is_null() && *v != &Value::Bool(false))?;
                    Some((s.get("name").and_then(Value::as_str).unwrap_or_default(), v))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// `GET /api/testing/held?hours=24`: the sends held in the workspace, by workflow - how many, by which steps and
/// why, and when the last was. Never whom: each run shows that, to those who may see it.
pub(crate) async fn held(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let hours = asked(call, "hours", 24, 24 * 31);
    let from = now_ms() - hours * 3_600_000;
    let (mut total, mut by_workflow) = (0usize, Vec::new());
    for w in workflows(state, &access.workspace.id).await {
        let mut steps: std::collections::BTreeMap<(String, String), usize> = Default::default();
        let (mut count, mut last_at) = (0usize, None::<i64>);
        for run in runs_since(state, &w, from).await {
            for (step, why) in steps_saying(&run, "held") {
                count += 1;
                last_at = last_at.max(run.get("at").and_then(Value::as_i64));
                let why = why.as_str().unwrap_or(openduct_flow::send_guard::NOT_ON_THE_LIST);
                *steps.entry((step.to_owned(), why.to_owned())).or_default() += 1;
            }
        }
        if count > 0 {
            total += count;
            let steps: Vec<Value> = steps
                .into_iter()
                .map(|((step, why), n)| json!({ "step": step, "why": why, "held": n }))
                .collect();
            by_workflow.push(json!({
                "id": w.id, "name": w.name, "held": count, "last_at": last_at, "steps": steps,
            }));
        }
    }
    json(
        StatusCode::OK,
        &json!({ "hours": hours, "held": total, "workflows": by_workflow }),
    )
}

/// Whether a workflow is tagged as a test (`test`, in its folders and tags).
async fn tagged_test(state: &State, w: &WorkflowRecord) -> bool {
    let key = crate::organise::place_key(&w.workspace, "workflow", &w.id);
    state
        .model
        .places
        .get(&key)
        .await
        .is_some_and(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case("test")))
}

/// What the daily check finds in a workspace since `from`: each workflow whose runs met a test customer (their
/// events naming one, sends to one), and whether its sends to one are drift (the workflow not tagged `test`).
pub(crate) async fn seen_since(state: &State, workspace: &str, from: i64) -> Vec<Value> {
    let mut out = Vec::new();
    for w in workflows(state, workspace).await {
        let (mut events, mut sends, mut last_at) = (0usize, 0usize, None::<i64>);
        for run in runs_since(state, &w, from).await {
            let at = run.get("at").and_then(Value::as_i64);
            if run.get("test_identity") == Some(&Value::Bool(true)) {
                events += 1;
                last_at = last_at.max(at);
            }
            let to = steps_saying(&run, openduct_flow::send_guard::identities::FIELD).len();
            if to > 0 {
                sends += to;
                last_at = last_at.max(at);
            }
        }
        if events + sends > 0 {
            let test = tagged_test(state, &w).await;
            out.push(json!({
                "id": w.id, "name": w.name, "runs": events, "sends": sends, "last_at": last_at,
                "tagged_test": test, "drift": sends > 0 && !test,
            }));
        }
    }
    out
}

/// `GET /api/testing/seen?days=1`: the daily check, of this workspace's runs.
pub(crate) async fn seen(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let days = asked(call, "days", 1, 31);
    let found = seen_since(state, &access.workspace.id, now_ms() - days * 86_400_000).await;
    let drift = found.iter().filter(|w| w["drift"] == true).count();
    json(
        StatusCode::OK,
        &json!({ "days": days, "workflows": found, "drift": drift }),
    )
}

/// `record` with every phone number and e-mail address in it made into a guard check's stand-ins: recipients not
/// on the test list, whatever the record held.
pub(crate) fn stand_ins(record: &Value) -> Value {
    match record {
        Value::Object(fields) => {
            Value::Object(fields.iter().map(|(k, v)| (k.clone(), stand_ins(v))).collect())
        }
        Value::Array(items) => Value::Array(items.iter().map(stand_ins).collect()),
        Value::String(t) if openduct_flow::send_guard::recipients::email(t).is_some() => {
            json!(STAND_IN_EMAIL)
        }
        Value::String(t)
            if (t.trim_start().starts_with('+') || t.contains('-') || t.contains(' '))
                && openduct_flow::send_guard::recipients::phone(t).is_some_and(|p| p.len() >= 7) =>
        {
            json!(STAND_IN_PHONE)
        }
        other => other.clone(),
    }
}

/// What a guard check's run came to: the sends held (and why), the sends that went, and whether it passed - at
/// least one send reached and every one held.
fn verdict(sends: &[String], run: &Value) -> Value {
    let held: Vec<Value> = steps_saying(run, "held")
        .into_iter()
        .map(|(step, why)| json!({ "step": step, "why": why }))
        .collect();
    let ran: Vec<&str> = run
        .get("steps")
        .and_then(Value::as_array)
        .map(|s| s.iter().filter_map(|s| s.get("name")?.as_str()).collect())
        .unwrap_or_default();
    let went: Vec<&str> = sends
        .iter()
        .map(String::as_str)
        .filter(|s| ran.contains(s) && !held.iter().any(|h| h["step"] == *s))
        .collect();
    let passed = !held.is_empty() && went.is_empty();
    let said = match (held.is_empty(), went.is_empty()) {
        (_, false) => format!("not held: {}", went.join(", ")),
        (true, true) => "the run reached no send: give it a record that takes it to one".to_owned(),
        (false, true) => format!("every send held ({})", held.len()),
    };
    json!({ "passed": passed, "said": said, "held": held, "went": went, "error": run.get("error") })
}

/// `POST /api/testing/try` `{workflow, input?, label?, keep?}`: Try the guard. The workflow runs for real in this
/// development or test workspace, on `input` (an empty record when none) with every phone number and address in it
/// made one not on the list (`+1 555 0100`); every send is expected held. `keep` keeps it, to run again with
/// `{kept: true}`, which runs each one kept.
pub(crate) async fn try_guard(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let delivery = state.cicd.delivery(&access.workspace.id).await;
    if !matches!(delivery.environment.as_deref(), Some("development" | "test")) {
        return problem(
            StatusCode::CONFLICT,
            "a guard check runs for real, so only in a workspace marked development or test, whose sends are held",
        );
    }
    let mut testing = state.testing.of(&access.workspace.id).await;
    let asked: Vec<Check> = if call.body.get("kept") == Some(&Value::Bool(true)) {
        testing.checks.clone()
    } else {
        let Some(workflow) = call.body.get("workflow").and_then(Value::as_str) else {
            return problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                "workflow: the id of the workflow to try",
            );
        };
        vec![Check {
            workflow: workflow.to_owned(),
            input: stand_ins(call.body.get("input").unwrap_or(&json!({}))),
            label: call
                .body
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .chars()
                .take(80)
                .collect(),
            by: access.user.email.clone(),
            at: now(),
        }]
    };
    let mut results = Vec::new();
    for check in &asked {
        let record = match workflow_in(state, &access, &check.workflow).await {
            Ok(w) => w,
            Err(answer) => return answer,
        };
        let definition = definition_of(state, &record).await;
        let workflow = match checked(&record.workspace, Some(&definition), &record.id) {
            Ok(w) => w,
            Err(answer) => return answer,
        };
        if let Some(first) = openduct_flow::waits::steps_that_wait(&workflow).first() {
            return problem(
                StatusCode::CONFLICT,
                &format!("the step {first} waits for an answer, and a guard check cannot wait"),
            );
        }
        let live = match state.effects_for(&access.workspace.id) {
            Ok(e) => e,
            Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
        };
        let event = Event {
            value: Data::from_json(&check.input),
            details: Data::from_json(
                &json!({ "trigger": "guard check", "at": runner::iso(now_ms()), "by": access.user.email }),
            ),
        };
        let run = openduct_flow::run(&workflow, &event, live.as_ref())
            .await
            .to_json();
        let mut said = verdict(&openduct_flow::send_guard::sends(&workflow), &run);
        if let Some(fields) = said.as_object_mut() {
            fields.insert(
                "workflow".to_owned(),
                json!({ "id": record.id, "name": record.name }),
            );
            fields.insert("label".to_owned(), json!(check.label));
            fields.insert("input".to_owned(), check.input.clone());
            fields.insert("run".to_owned(), run);
        }
        results.push(said);
    }
    if call.body.get("keep") == Some(&Value::Bool(true))
        && let Some(check) = asked.first()
    {
        testing
            .checks
            .retain(|c| !(c.workflow == check.workflow && c.label == check.label));
        testing.checks.push(check.clone());
        testing.checks.truncate(20);
        if let Err(e) = state.testing.settings.put(&access.workspace.id, &testing).await {
            return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
        }
    }
    let passed = !results.is_empty() && results.iter().all(|r| r["passed"] == true);
    json(StatusCode::OK, &json!({ "passed": passed, "checks": results }))
}

/// The dashboard's alerts of the send guard for a workspace: a production account held by a development or test
/// workspace, and a send to a test customer by a workflow not tagged `test` (the daily check's drift).
pub(crate) async fn alerts(state: &State, workspace: &str, from: i64) -> Vec<Value> {
    let mut out = Vec::new();
    let environment = state.cicd.delivery(workspace).await.environment;
    for warning in super::api::warnings(state, workspace, environment.as_deref()).await {
        let name = warning
            .split(" and ")
            .nth(1)
            .and_then(|r| r.split(" is a production").next())
            .unwrap_or_default()
            .to_owned();
        out.push(crate::dashboard::alert(
            format!("testing/production/{name}"),
            "warning",
            format!("{name} is a production account"),
            warning,
            "See it",
            "/credentials".to_owned(),
        ));
    }
    // The daily check reads runs only where there are test customers to find.
    if !state
        .testing
        .guard(workspace)
        .is_some_and(|g| !g.identities.is_empty())
    {
        return out;
    }
    for w in seen_since(state, workspace, from).await {
        let text = |field: &str| w.get(field).and_then(Value::as_str).unwrap_or_default();
        if w.get("drift").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let (name, id) = (text("name"), text("id"));
        out.push(crate::dashboard::alert(
            format!("testing/drift/{id}"),
            "warning",
            format!("{name} sent to a test customer"),
            "A workflow not tagged test reached one of the workspace's test customers.".to_owned(),
            "See its runs",
            format!("/workflows/{id}"),
        ));
    }
    out
}
