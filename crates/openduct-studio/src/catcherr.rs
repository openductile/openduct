// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's CatchErr in the studio: the records it holds, each with where it stands (`held`, to be tried again
//! at its next try; `review`, for a person, with why) and how long it has waited; and what a person does with them -
//! run them all again, run one again, or mark one resolved with a note. Each record taken leaves CatchErr with a mark
//! (openduct_flow::catcherr), so the runner's tries later never take it too.

use std::collections::HashMap;

use hyper::StatusCode;
use kafka_protocol::records::Record;
use openduct_broker::client::Outgoing;
use openduct_flow::catcherr::{self, Held};
use openduct_flow::delivery::{FAILED, KIND_HEADER, TWICE_HEADER};
use openduct_flow::journal::{AGAIN, STEPS};
use openduct_flow::runner::Topics;
use serde_json::{Value, json};

use crate::State;
use crate::api::{Access, access};
use crate::history::{again_headers, last, runs_of};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, WorkflowRecord, now};
use crate::workflows::{now_ms, workflow_in};

/// The most of CatchErr's records read at once: the records set aside and their marks.
const SHOWN_FAILED: i64 = 500;
/// The runs looked through for the steps a record's run had ended.
const SEARCHED: i64 = 5_000;
/// The longest note a record is resolved with.
const MOST_NOTE: usize = 1_000;

/// Whether the workflow tries its failed records again later, as its definition says now.
async fn trying(state: &State, record: &WorkflowRecord) -> bool {
    let definition = crate::workflows::definition_of(state, record).await;
    !matches!(
        definition.pointer("/catcherr/run_again"),
        None | Some(Value::Null | Value::Bool(false))
    )
}

/// CatchErr's records from where *Run all again* last took them, and what they still hold.
async fn read(state: &State, record: &WorkflowRecord) -> Result<(Vec<Record>, Vec<Held>), String> {
    let found = last(
        state,
        &record.id,
        Topics::of(&record.id).failed,
        SHOWN_FAILED,
        record.failed_from,
    )
    .await?;
    let held = catcherr::holding(&found, trying(state, record).await);
    Ok((found, held))
}

/// What CatchErr holds, as many and as old: for the workflow's page and the dashboard.
pub(crate) fn summary(held: &[Held]) -> Value {
    let count = |state: &str| held.iter().filter(|h| h.state == state).count();
    json!({
        "held": count(catcherr::HELD),
        "review": count(catcherr::REVIEW),
        "oldest_since": held.iter().map(|h| h.since).min(),
    })
}

/// What CatchErr holds of the workflow, as many and as old, for the dashboard; none when it cannot be read.
pub(crate) async fn held_of(state: &State, record: &WorkflowRecord) -> Option<Vec<Held>> {
    read(state, record).await.ok().map(|(_, held)| held)
}

pub(crate) async fn failed(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    // Keep nothing: no failed record is set aside; its run's outline says it failed, where and of what kind.
    if !openduct_flow::keep_values::keeps() {
        return json(
            StatusCode::OK,
            &json!({ "failed": [], "kept": false, "why": "this installation keeps no record values: a failed record is not set aside, and its run shows how it failed" }),
        );
    }
    // A workflow that hides its runs' values shows its set-aside records' runs, not what they hold.
    let hidden = crate::run_views::hides(&crate::workflows::definition_of(state, &record).await);
    match read(state, &record).await {
        Ok((found, held)) => {
            let by_place: HashMap<i64, &Record> = found.iter().map(|r| (r.offset, r)).collect();
            let events: Vec<Value> = held
                .iter()
                .filter_map(|h| Some(shown(by_place.get(&h.offset)?, h, hidden)))
                .collect();
            json(
                StatusCode::OK,
                &json!({ "failed": events, "summary": summary(&held) }),
            )
        }
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// A record CatchErr holds, as the studio shows it.
fn shown(r: &Record, h: &Held, hidden: bool) -> Value {
    let header = |name: &str| catcherr::header(r, name);
    // What its failed step's request came to, in fixed words; and whether running it again may send that request twice.
    let kind = header(KIND_HEADER).unwrap_or_else(|| FAILED.to_owned());
    let twice = header(TWICE_HEADER).is_some();
    let mut out = json!({
        "id": h.offset, "run": header("openduct-run"), "error_kind": kind, "may_send_twice": twice,
        "state": h.state, "tries": h.tries, "next_try": h.next, "why": h.why, "since": h.since, "at": h.at,
    });
    let Some(fields) = out.as_object_mut() else {
        return out;
    };
    if hidden {
        fields.insert(
            "error".to_owned(),
            json!("hidden: this workflow does not show its runs' values"),
        );
        fields.insert("event".to_owned(), Value::Null);
        fields.insert("hidden".to_owned(), json!(true));
        return out;
    }
    let envelope: Value = r
        .value
        .as_ref()
        .and_then(|v| serde_json::from_slice(v).ok())
        .unwrap_or(Value::Null);
    fields.insert("error".to_owned(), json!(header("openduct-error")));
    fields.insert(
        "event".to_owned(),
        envelope.get("value").cloned().unwrap_or(Value::Null),
    );
    // What started its run - of several triggers, which one.
    fields.insert(
        "trigger".to_owned(),
        envelope.get("details").cloned().unwrap_or(Value::Null),
    );
    out
}

/// How a record is run again: `{"from": "failed_step"}` (the default: steps that had ended are not run again) or
/// `{"from": "start"}`.
fn from_start(call: &Call) -> Result<bool, Answer> {
    match call.body.get("from") {
        None | Some(Value::Null) => Ok(false),
        Some(from) if from == "failed_step" => Ok(false),
        Some(from) if from == "start" => Ok(true),
        Some(_) => Err(problem(
            StatusCode::BAD_REQUEST,
            "from: \"failed_step\" (the default: steps that had ended are not run again) or \"start\"",
        )),
    }
}

/// Who took a record: their name, as their workspace sees it.
fn by(access: &Access) -> String {
    if access.user.name.trim().is_empty() {
        access.user.id.clone()
    } else {
        access.user.name.clone()
    }
}

/// What a person may do to CatchErr's records: an editor's, where records are kept.
async fn editing(
    state: &State,
    call: &Call,
    id: &str,
    runs: bool,
) -> Result<(Access, WorkflowRecord), Answer> {
    let access = access(state, call, Role::Editor).await?;
    if let Err(e) = openduct_flow::keep_values::needed_for("Run again") {
        return Err(problem(StatusCode::CONFLICT, &e));
    }
    // A restore's test copy runs nothing again: the events stay set aside, as the backup kept them.
    if runs && let Some(why) = state.installation.refuses_runs() {
        return Err(problem(StatusCode::CONFLICT, &why));
    }
    let record = workflow_in(state, &access, id).await?;
    Ok((access, record))
}

/// Runs every record CatchErr holds again, once its cause is fixed: each from the step it failed at - the steps that
/// had ended before it taken as the run's history kept them - or, with `{"from": "start"}`, from its first step. A
/// record whose failed step's request changes something and may have arrived would send that request again, perhaps
/// twice: it is run again only with `{"confirm_may_send_twice": true}`, else the answer is 409 and nothing moves.
pub(crate) async fn run_failed(state: &State, call: &Call, id: &str) -> Answer {
    let (access, mut record) = match editing(state, call, id, true).await {
        Ok(taken) => taken,
        Err(answer) => return answer,
    };
    let from_start = match from_start(call) {
        Ok(f) => f,
        Err(answer) => return answer,
    };
    let (found, held) = match read(state, &record).await {
        Ok(read) => read,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    let through = found.last().map_or(record.failed_from, |r| r.offset + 1);
    let by_place: HashMap<i64, &Record> = found.iter().map(|r| (r.offset, r)).collect();
    let taken: Vec<&Record> = held
        .iter()
        .filter_map(|h| by_place.get(&h.offset).copied())
        .collect();
    if let Err(answer) = run_again(state, call, &access, id, &taken, from_start).await {
        return answer;
    }
    record.failed_from = through;
    record.updated = now();
    if let Err(e) = state.model.workflows.put(id, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(
        StatusCode::ACCEPTED,
        &json!({ "queued": taken.len(), "from": if from_start { "start" } else { "failed_step" } }),
    )
}

/// Runs one record CatchErr holds again: `POST /api/workflows/<id>/failed/<record>/run`, as *Run all again* does.
pub(crate) async fn run_one(state: &State, call: &Call, id: &str, place: &str) -> Answer {
    let (access, record) = match editing(state, call, id, true).await {
        Ok(taken) => taken,
        Err(answer) => return answer,
    };
    let from_start = match from_start(call) {
        Ok(f) => f,
        Err(answer) => return answer,
    };
    let (found, held) = match read(state, &record).await {
        Ok(read) => read,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    let Some(taken) = one_of(&found, &held, place) else {
        return problem(
            StatusCode::NOT_FOUND,
            "CatchErr holds no such record: it was run again or resolved already",
        );
    };
    if let Err(answer) = run_again(state, call, &access, id, &[taken], from_start).await {
        return answer;
    }
    json(
        StatusCode::ACCEPTED,
        &json!({ "queued": 1, "from": if from_start { "start" } else { "failed_step" } }),
    )
}

/// Marks one record CatchErr holds resolved, with a note: `POST /api/workflows/<id>/failed/<record>/resolve`,
/// `{"note": "refunded by hand"}`. It leaves CatchErr and is not run again.
pub(crate) async fn resolve(state: &State, call: &Call, id: &str, place: &str) -> Answer {
    let (access, record) = match editing(state, call, id, false).await {
        Ok(taken) => taken,
        Err(answer) => return answer,
    };
    let note = match call.body.get("note") {
        None | Some(Value::Null) => None,
        Some(Value::String(n)) if n.chars().count() <= MOST_NOTE => {
            Some(n.trim().to_owned()).filter(|n| !n.is_empty())
        }
        Some(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "note: what was done, in at most 1,000 characters",
            );
        }
    };
    let (found, held) = match read(state, &record).await {
        Ok(read) => read,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    let Some(taken) = one_of(&found, &held, place) else {
        return problem(
            StatusCode::NOT_FOUND,
            "CatchErr holds no such record: it was run again or resolved already",
        );
    };
    let mark = catcherr::mark(taken.offset, "resolved", note.as_deref(), Some(&by(&access)));
    if let Err(e) = marked(state, id, vec![mark]).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(StatusCode::OK, &json!({ "resolved": taken.offset, "note": note }))
}

/// The record CatchErr still holds at `place`.
fn one_of<'a>(found: &'a [Record], held: &[Held], place: &str) -> Option<&'a Record> {
    let offset: i64 = place.parse().ok()?;
    held.iter().find(|h| h.offset == offset)?;
    found.iter().find(|r| r.offset == offset)
}

/// Queues `taken` again on the workflow's own topic - from the step each failed at, or from the start - and marks
/// each gone from CatchErr. Refused (409) when one may send its request twice and the person did not say so.
async fn run_again(
    state: &State,
    call: &Call,
    access: &Access,
    id: &str,
    taken: &[&Record],
    from_start: bool,
) -> Result<(), Answer> {
    let twice = taken
        .iter()
        .filter(|r| catcherr::header(r, TWICE_HEADER).is_some())
        .count();
    if twice > 0 && call.body.get("confirm_may_send_twice") != Some(&Value::Bool(true)) {
        return Err(json(
            StatusCode::CONFLICT,
            &json!({
                "error": format!(
                    "{twice} of these records failed at a step whose request may have arrived: running them again may \
                     send it twice. Check the service first, then run them again with \"confirm_may_send_twice\": true"
                ),
                "may_send_twice": twice,
            }),
        ));
    }
    // The runs as the history kept them: the steps each had ended before it failed - unless its record carries them.
    let needs_history = !from_start && taken.iter().any(|r| catcherr::header(r, STEPS).is_none());
    let kept: HashMap<String, Value> = if needs_history {
        match last(state, id, Topics::of(id).runs, SEARCHED, 0).await {
            Ok(runs) => runs_of(&runs)
                .into_iter()
                .filter_map(|r| Some((r.get("run")?.as_str()?.to_owned(), r)))
                .collect(),
            Err(e) => return Err(problem(StatusCode::SERVICE_UNAVAILABLE, &e)),
        }
    } else {
        HashMap::new()
    };
    let messages: Vec<Outgoing> = taken.iter().map(|r| again_of(r, &kept, from_start)).collect();
    let marks: Vec<Outgoing> = taken
        .iter()
        .map(|r| catcherr::mark(r.offset, "run_again", None, Some(&by(access))))
        .collect();
    let input = Topics::of(id).input;
    let moved = state
        .with_client(|client| {
            Box::pin(async move {
                let partitions = client.partition_count(&input).await.map_err(|e| e.to_string())?;
                for (i, message) in messages.into_iter().enumerate() {
                    let p = i32::try_from(i).unwrap_or(0).rem_euclid(partitions.max(1));
                    client
                        .produce(&input, p, &[message], now_ms())
                        .await
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            })
        })
        .await;
    if let Err(e) = moved {
        return Err(problem(StatusCode::SERVICE_UNAVAILABLE, &e));
    }
    marked(state, id, marks)
        .await
        .map_err(|e| problem(StatusCode::SERVICE_UNAVAILABLE, &e))
}

/// A record CatchErr holds, as it is queued again: from the step it failed at, with the first run's keys and the steps
/// that had ended (its own, when it carries them; else as the history kept them) - or from the start.
fn again_of(r: &Record, kept: &HashMap<String, Value>, from_start: bool) -> Outgoing {
    let raw = |name: &str| {
        r.headers
            .iter()
            .find(|(k, _)| k.as_str() == name)
            .and_then(|(_, v)| v.clone())
    };
    let headers = if from_start {
        Vec::new()
    } else {
        let run = raw(AGAIN).or_else(|| raw("openduct-run"));
        match raw(STEPS) {
            Some(steps) => {
                let mut headers = catcherr::again::again_headers(run, None);
                if !headers.is_empty() {
                    headers.push((STEPS.to_owned(), steps));
                }
                headers
            }
            None => again_headers(run, kept),
        }
    };
    Outgoing {
        key: None,
        value: r.value.clone(),
        headers,
    }
}

/// Writes marks to the workflow's CatchErr.
async fn marked(state: &State, id: &str, marks: Vec<Outgoing>) -> Result<(), String> {
    if marks.is_empty() {
        return Ok(());
    }
    let failed = Topics::of(id).failed;
    state
        .with_client(|client| {
            Box::pin(async move {
                client
                    .produce(&failed, 0, &marks, now_ms())
                    .await
                    .map(drop)
                    .map_err(|e| e.to_string())
            })
        })
        .await
}

/// CatchErr's alerts for a workflow that says how it looks after its records (`catcherr:`), by their state and age
/// rather than their count: records a person must look at (critical); records still to be tried that have waited
/// past `alert.oldest_over` since they first failed (critical) - said again only once the oldest has waited four
/// times as long; and records being tried again, younger than that (shown, not sent).
pub(crate) fn alerts(w: &WorkflowRecord, definition: &Value, held: &[Held], now: i64) -> Vec<Value> {
    let path = format!("/workflows/{}", w.id);
    let records = |n: usize| format!("{n} record{}", if n == 1 { "" } else { "s" });
    let mut out = Vec::new();
    let review = held.iter().filter(|h| h.state == catcherr::REVIEW).count();
    if review > 0 {
        out.push(crate::dashboard::alert(
            format!("review/{}", w.id),
            "critical",
            format!("{} in CatchErr wait{} for a person", records(review), if review == 1 { "s" } else { "" }),
            format!(
                "{}: tried again as often as it says, or failed in a way no try mends. Run them again once the cause \
                 is fixed, or mark them resolved.",
                w.name
            ),
            "Review",
            path.clone(),
        ));
    }
    let tried: Vec<&Held> = held.iter().filter(|h| h.state == catcherr::HELD).collect();
    let over = definition
        .pointer("/catcherr/alert/oldest_over")
        .and_then(Value::as_str)
        .and_then(openduct_flow::duration)
        .and_then(|d| i64::try_from(d.as_millis()).ok());
    let old: Vec<&&Held> = tried
        .iter()
        .filter(|h| over.is_some_and(|o| now - h.since >= o))
        .collect();
    if let (Some(over), Some(oldest)) = (over, old.iter().map(|h| h.since).min()) {
        // Said once as it passes the age, and again only once the oldest has waited four times as long.
        let past = if now - oldest >= over.saturating_mul(4) {
            over.saturating_mul(4)
        } else {
            over
        };
        let past = catcherr::written(std::time::Duration::from_millis(u64::try_from(past).unwrap_or(0)));
        out.push(crate::dashboard::alert(
            format!("oldest/{}", w.id),
            "critical",
            format!("{} waited over {past} in CatchErr", records(old.len())),
            format!(
                "{}: its tries have not gone through yet. One record stuck long matters more than many that clear \
                 at once: look at what it calls.",
                w.name
            ),
            "Review",
            path.clone(),
        ));
    }
    let young = tried.len() - old.len();
    if young > 0 {
        out.push(crate::dashboard::alert(
            format!("trying/{}", w.id),
            "info",
            format!("{} to be tried again", records(young)),
            format!("{}: CatchErr tries them again on its own.", w.name),
            "See them",
            path,
        ));
    }
    out
}

/// How a mark's bytes read, for a test.
#[cfg(test)]
fn mark_of(message: &Outgoing) -> (String, Value) {
    let key = String::from_utf8_lossy(message.key.as_deref().unwrap_or_default()).into_owned();
    let value = serde_json::from_slice(message.value.as_deref().unwrap_or_default()).unwrap_or(Value::Null);
    (key, value)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_mark_names_its_record_why_and_who() {
        let (key, value) = mark_of(&catcherr::mark(
            12,
            "resolved",
            Some("refunded by hand"),
            Some("Ann"),
        ));
        assert_eq!(key, "done/12");
        assert_eq!(
            (&value["why"], &value["note"], &value["by"]),
            (&json!("resolved"), &json!("refunded by hand"), &json!("Ann"))
        );
        let shown = summary(&[
            Held {
                offset: 1,
                at: 10,
                state: "held",
                tries: 1,
                next: Some(99),
                why: None,
                since: 5,
            },
            Held {
                offset: 2,
                at: 20,
                state: "review",
                tries: 3,
                next: None,
                why: None,
                since: 3,
            },
        ]);
        assert_eq!(shown, json!({ "held": 1, "review": 1, "oldest_since": 3 }));
    }

    #[test]
    fn a_workflow_that_tries_again_is_alerted_by_its_records_age_and_once_more_when_much_older() {
        let w: WorkflowRecord = serde_json::from_value(json!({
            "schema": 1, "id": "orders", "workspace": "ws", "environment": "production", "name": "Orders",
            "version": 1, "hash": "h", "active": true, "hook": "x", "created": 0, "updated": 0, "by": "u"
        }))
        .unwrap_or_else(|e| panic!("{e}"));
        let definition = json!({ "catcherr": { "run_again": true, "alert": { "oldest_over": "30m" } } });
        let min = 60_000;
        let now = 1_000 * min;
        let held = |since: i64, state: &'static str| Held {
            offset: since,
            at: since,
            state,
            tries: 1,
            next: None,
            why: None,
            since,
        };
        let titles = |held: &[Held]| -> Vec<(String, String)> {
            alerts(&w, &definition, held, now)
                .iter()
                .map(|a| {
                    (
                        a["level"].as_str().unwrap().to_owned(),
                        a["title"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        };
        // Being tried, all younger than 30 minutes: shown, not sent.
        assert_eq!(
            titles(&[held(now - 5 * min, "held")]),
            [("info".to_owned(), "1 record to be tried again".to_owned())]
        );
        // One has waited 40 minutes: an alert; another younger one still only shown.
        assert_eq!(
            titles(&[held(now - 40 * min, "held"), held(now - min, "held")]),
            [
                (
                    "critical".to_owned(),
                    "1 record waited over 30m in CatchErr".to_owned()
                ),
                ("info".to_owned(), "1 record to be tried again".to_owned())
            ]
        );
        // Four times as old: said again, its title new; the same age a minute on says nothing new.
        assert_eq!(
            titles(&[held(now - 125 * min, "held")])[0].1,
            "1 record waited over 2h in CatchErr"
        );
        assert_eq!(
            titles(&[held(now - 126 * min, "held")])[0].1,
            "1 record waited over 2h in CatchErr"
        );
        // Tried as often as it says: a person must look.
        assert_eq!(
            titles(&[held(now - min, "review")])[0],
            (
                "critical".to_owned(),
                "1 record in CatchErr waits for a person".to_owned()
            )
        );
        // Without an age to alert at, a record being tried is only shown.
        let quiet = json!({ "catcherr": { "run_again": true } });
        assert_eq!(
            alerts(&w, &quiet, &[held(now - 600 * min, "held")], now)[0]["level"],
            "info"
        );
    }
}
