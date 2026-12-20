// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A finished run kept in its workflow's history - whole, or only its steps, as the workflow's `keep_runs` says, and
//! with what it used (its AI calls and tokens, its bytes in and out: counts only) - and, when it failed, its record
//! set aside to CatchErr and sent to the workflow its `on_failure` names. All of it before the run's place is
//! committed: a crash repeats a run rather than lose it. In an installation that keeps no record values
//! (`keep_values`), the history keeps the run's outline (one waiting for its answer is given it from memory), and a
//! failed record is only sent on, never set aside.

use bytes::Bytes;
use openduct_broker::client::{Outgoing, Shared};
use serde_json::{Value as Json, json};

use super::{Topics, now_ms};
use crate::model::Workflow;
use crate::run::{Event, Outcome, RunRecord};
use crate::runs::{Kept, outline};

/// The largest event kept in a run's history, in bytes as JSON; a larger one is shown cut short.
const SHOWN_EVENT: usize = 64 * 1024;

/// The header a CatchErr record counts its hops in: how many "when a workflow fails" runs, each failing, led to it.
const HOPS: &str = "openduct-hops";

/// The most hops a failure takes: past it, a chain of workflows started by each other's failures stops.
pub(super) const MAX_HOPS: u32 = 3;

pub(super) fn hops_of(record: &kafka_protocol::records::Record) -> u32 {
    record
        .headers
        .iter()
        .find(|(k, _)| k.as_str() == HOPS)
        .and_then(|(_, v)| v.as_ref())
        .and_then(|v| std::str::from_utf8(v).ok()?.parse().ok())
        .unwrap_or(0)
}

/// What a failed run's record is set aside with: the record as it came, how many workflows it went through, and the
/// first run's id for a run run again from its failed step (its requests' keys are made from it).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Aside<'a> {
    pub(crate) original: Option<&'a Bytes>,
    pub(crate) hops: u32,
    pub(crate) again: Option<&'a str>,
}

/// The run in the history; the event set aside when the run failed.
// forms-and-resume: also kept by `waits`.
pub(crate) async fn keep(
    shared: &Shared,
    workflow: &Workflow,
    id: &str,
    event: &Event,
    outcome: &RunRecord,
    aside: Aside<'_>,
) -> Result<(), String> {
    let Aside {
        original,
        hops,
        again,
    } = aside;
    let topics = &Topics::of(&workflow.id);
    let mut shown: Json = serde_json::from_str(&event.value.to_json()).unwrap_or(Json::Null);
    if shown.to_string().len() > SHOWN_EVENT {
        shown = json!({ "cut short": format!("an event of more than {SHOWN_EVENT} bytes") });
    }
    let details: Json = serde_json::from_str(&event.details.to_json()).unwrap_or(Json::Null);
    // catcherr: a failed record's place - tried again later, or a person must look - from the try it was, if one.
    let placed = match &outcome.outcome {
        Outcome::Failed { error, .. } => Some(crate::catcherr::place(
            workflow.runs.catcherr.as_ref(),
            &details,
            (outcome.failure(), error),
            now_ms(),
        )),
        _ => None,
    };
    // The steps its run had ended, to try it again from the step it failed at - taken before the history is cut.
    let ended = placed
        .as_ref()
        .filter(|p| p.state == crate::catcherr::HELD)
        .and_then(|_| crate::catcherr::again::steps_header(&outcome.to_json()));
    // traces: the run as an OpenTelemetry trace, when they are kept.
    let trigger = workflow
        .several()
        .then(|| super::name_of(&event.details))
        .flatten();
    crate::traces::hand_over(topics.id(), id, &details, trigger.as_deref(), outcome);
    crate::lineage::hand_over(topics.id(), id, outcome); // lineage
    crate::run_events::hand_over(topics.id(), id, &details, outcome); // log streaming
    let mut history = outcome.to_json();
    if let (Some(trace), Some(fields)) = (&outcome.trace, history.as_object_mut()) {
        fields.insert("trace".to_owned(), json!(trace.id));
    }
    let by_hand = details.get("trigger").and_then(Json::as_str) == Some("manual");
    if let Some(fields) = history.as_object_mut() {
        // What it used, when it ran as a real run does: counted on its own task (usage.rs).
        if let Some(used) = crate::usage::so_far() {
            fields.insert("usage".to_owned(), used);
        }
        // A later part of a run that waited: what the parts before used, which `usage` holds too.
        if let Some(before) = crate::usage::before() {
            fields.insert("usage_before".to_owned(), before);
        }
        fields.insert("run".to_owned(), json!(id));
        fields.insert("at".to_owned(), json!(now_ms()));
        // The send guard: a run whose event named a test customer says so, kept in every outline (it names no one).
        if crate::send_guard::identities::in_event(&event.value) {
            fields.insert(crate::send_guard::identities::FIELD.to_owned(), json!(true));
        }
        fields.insert("event".to_owned(), shown);
        fields.insert("trigger".to_owned(), details);
    }
    // What the history keeps of it: a chat's and a tool's runs whole, whatever the installation says - their
    // answers are read from them.
    let keeping = workflow.runs.keep.keeping();
    let status = history
        .get("status")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    // The time a run that ended well saved a person, as its workflow said when it ran.
    if let (Some(saved), "done", Some(fields)) =
        (workflow.runs.time_saved, status.as_str(), history.as_object_mut())
    {
        fields.insert(
            "saved_ms".to_owned(),
            json!(u64::try_from(saved.as_millis()).unwrap_or(u64::MAX)),
        );
    }
    let answers = crate::model::answers_from_history(&workflow.triggers, workflow.tool.as_ref());
    let keeps_values = crate::keep_values::keeps();
    // A file shared by link: its token never in the history. One who waits for the run's answer is given it whole,
    // token and all, from this node's memory - as in Keep nothing.
    let mut whole = None;
    if crate::files::share::holds_token(&history) {
        whole = Some(history.clone());
        crate::files::share::hide(&mut history);
        if let Some(fields) = history.as_object_mut() {
            fields.insert(crate::keep_values::held::LINKS_HIDDEN.to_owned(), json!(true));
        }
        if let (true, true, Some(w)) = (keeps_values, answers || answers_its_caller(workflow), &whole) {
            crate::keep_values::held::hold(&topics.runs, id, w.clone());
        }
    }
    if !keeps_values {
        // Keep nothing: its outline only. One who waits for its answer is given the whole run from memory.
        if answers || answers_its_caller(workflow) {
            let whole = whole.unwrap_or_else(|| history.clone());
            crate::keep_values::held::hold(&topics.runs, id, whole);
        }
        history = outline::outline(&history, outline::Why::NothingKept, false);
    } else if keeping.of(&status, by_hand) == Kept::Steps && !answers {
        history = outline::outline(&history, outline::Why::NotKept, true);
    }
    let message = Outgoing {
        key: Some(Bytes::from(id.as_bytes().to_vec())),
        value: Some(Bytes::from(history.to_string().into_bytes())),
        headers: gathered_header(&event.details),
    };
    // Written with whatever else the node writes at that moment: one request for many runs.
    let at = shared
        .produce(&topics.runs, 0, vec![message])
        .await
        .map_err(|e| format!("cannot keep the run: {e}"))?;
    crate::usage::written(topics.id());
    crate::runs::keep::trim(shared, &topics.runs, &keeping, at).await;
    // What the workflow is for: counted, and a run that missed sent on to the workflow `goal.on_missed` names.
    if let Some(goal) = &outcome.goal {
        crate::meters::goal(goal.status);
        crate::runs::goal::send_missed(shared, workflow, id, event, goal).await;
    }
    if let Outcome::Failed { at, error } = &outcome.outcome {
        // What its failed step's requests came to: CatchErr marks a record whose step may send twice if run again.
        let failure = outcome.failure();
        let failed = crate::runs::failures::Failed {
            step: at,
            error,
            failure,
            placed: placed.as_ref().filter(|_| keeps_values),
        };
        // One workflow for the failures of many: sent on to the workflow `on_failure` names - in Keep nothing too,
        // the one moment its record is passed on.
        if !keeps_values {
            crate::runs::failures::send(shared, workflow, id, event, failed).await;
            return Ok(());
        }
        let kind = failure.map_or(crate::delivery::FAILED, |f| f.delivery.word());
        let aside = Outgoing {
            key: Some(Bytes::from(id.as_bytes().to_vec())),
            value: original.cloned(),
            headers: vec![
                (
                    "openduct-error".to_owned(),
                    Bytes::from(format!("{at}: {error}").into_bytes()),
                ),
                ("openduct-run".to_owned(), Bytes::from(id.as_bytes().to_vec())),
                (HOPS.to_owned(), Bytes::from(hops.to_string().into_bytes())),
                (
                    crate::delivery::KIND_HEADER.to_owned(),
                    Bytes::from_static(kind.as_bytes()),
                ),
            ]
            .into_iter()
            .chain(failure.filter(|f| f.may_send_twice).map(|_| {
                (
                    crate::delivery::TWICE_HEADER.to_owned(),
                    Bytes::from_static(b"true"),
                )
            }))
            // Run again from its failed step once more: its keys are still the first run's.
            .chain(again.filter(|a| *a != id).map(|a| {
                (
                    crate::journal::AGAIN.to_owned(),
                    Bytes::from(a.as_bytes().to_vec()),
                )
            }))
            // Its place in CatchErr, and the steps a try later takes as they ended.
            .chain(placed.iter().flat_map(crate::catcherr::Placed::headers))
            .chain(ended)
            .collect(),
        };
        shared
            .produce(&topics.failed, 0, vec![aside])
            .await
            .map_err(|e| format!("cannot send the record to CatchErr: {e}"))?;
        // One workflow for the failures of many: sent on to the workflow `on_failure` names.
        crate::runs::failures::send(shared, workflow, id, event, failed).await;
    }
    Ok(())
}

/// Whether a respond step - in a branch, a loop, a case or a category too - answers the run's caller.
fn answers_its_caller(workflow: &Workflow) -> bool {
    let mut found = false;
    crate::tables::wanted::walk(&workflow.steps, 0, &mut |step| {
        found |= matches!(step.kind, crate::model::Kind::Respond(_));
    });
    found
}

/// The header of a gathered run's history record: the other records it took (runner/gather.rs), by their places -
/// so none of them runs again once a node reads the partition again (runner/resume.rs).
pub(super) const GATHERED: &str = "openduct-gathered";

fn gathered_header(details: &openduct_expr::Value) -> Vec<(String, Bytes)> {
    let openduct_expr::Value::Record(fields) = details else {
        return Vec::new();
    };
    let Some(openduct_expr::Value::List(records)) = fields.get("gathered") else {
        return Vec::new();
    };
    let places: Vec<String> = records.iter().map(crate::template::as_text).collect();
    vec![(GATHERED.to_owned(), Bytes::from(places.join(",").into_bytes()))]
}
