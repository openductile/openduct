// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One workflow for the failures of many: a workflow that names another in `on_failure` sends each of its failed runs
//! there, as a run of that workflow - whose trigger is `failed` with no workflow named ("the failed runs sent to it").
//! Its run gets the failed run's record as `value`, and in `trigger` the workflow it failed in (`workflow`, `name`),
//! the run (`run`), the step (`step`) and why (`error`).
//!
//! A failure is sent as its run is kept, before the run's place is committed: a crash repeats it rather than lose it.
//! A chain of workflows each sending its failures on stops after [`MAX_HOPS`].

use openduct_broker::client::Shared;
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::model::Workflow;
use crate::run::Event;

/// The most hops a failure takes: a workflow handling failures that fails, sending its own on, and so on.
pub const MAX_HOPS: u64 = 3;

/// How many failures led to this event: none for a run of any other kind.
fn hops_of(event: &Event) -> u64 {
    let Value::Record(details) = &event.details else {
        return 0;
    };
    if details.get("trigger").map(crate::template::as_text).as_deref() != Some("failed") {
        return 0;
    }
    details
        .get("hops")
        .and_then(|h| crate::template::as_text(h).parse().ok())
        .unwrap_or(1)
}

/// Whether the run that started this event was a hidden workflow's failure: its own failure is hidden too.
fn details_hidden(event: &Event) -> bool {
    matches!(&event.details, Value::Record(d) if d.get("hidden").is_some_and(|h| matches!(h, Value::Bool(true))))
}

/// The event a failed run of `workflow` is sent as: its record as it came, and what failed, where and why.
pub(crate) fn event_of(
    workflow: &Workflow,
    run: &str,
    event: &Event,
    step: &str,
    error: &str,
) -> Option<(Json, Json)> {
    let hops = hops_of(event) + 1;
    if hops > MAX_HOPS {
        return None;
    }
    let as_json = |v: &Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
    let details = json!({
        "trigger": "failed",
        "workflow": workflow.id,
        "name": workflow.name,
        "run": run,
        "step": step,
        "error": error,
        "at": crate::runner::iso(crate::runner::now_ms()),
        "original": as_json(&event.details),
        "hops": hops,
        // A workflow that hides its runs' values has the run that handles its failure shown so too.
        "hidden": workflow.runs.hide_values || details_hidden(event),
    });
    Some((as_json(&event.value), details))
}

/// Sends a failed run of `workflow` to the workflow its `on_failure` names. One that cannot be reached is said in the
/// log: the run's record is in CatchErr all the same.
pub(crate) async fn send(
    shared: &Shared,
    workflow: &Workflow,
    run: &str,
    event: &Event,
    step: &str,
    error: &str,
) {
    let Some(to) = &workflow.runs.on_failure else {
        return;
    };
    let Some((value, details)) = event_of(workflow, run, event, step, error) else {
        tracing::warn!(
            workflow = workflow.id,
            run,
            "a failure handled by failing workflows {MAX_HOPS} times over is not sent on"
        );
        return;
    };
    let sent = async {
        let mut client = shared.lend().await.map_err(|e| e.to_string())?;
        crate::runner::prepare(&mut client, to).await?;
        crate::runner::queue(&mut client, to, &value, &details).await
    };
    if let Err(e) = sent.await {
        tracing::warn!(
            workflow = workflow.id,
            to,
            run,
            error = e,
            "a failed run could not be sent on"
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn workflow() -> Workflow {
        Workflow::parse("name: Orders\nid: orders\non_failure: tell-the-team\nsteps:\n  - set: { a: 1 }\n")
            .unwrap()
    }

    #[test]
    fn a_failed_run_is_sent_with_its_record_its_step_and_why() {
        let event = Event {
            value: Value::from_json(&json!({ "order": "A-1" })),
            details: Value::from_json(&json!({ "trigger": "webhook" })),
        };
        let (value, details) = event_of(&workflow(), "2-41", &event, "charge", "answered 402").unwrap();
        assert_eq!(value, json!({ "order": "A-1" }));
        assert_eq!(details["trigger"], "failed");
        assert_eq!(details["workflow"], "orders");
        assert_eq!(details["name"], "Orders");
        assert_eq!(details["run"], "2-41");
        assert_eq!(details["step"], "charge");
        assert_eq!(details["error"], "answered 402");
        assert_eq!(details["original"]["trigger"], "webhook");
        assert_eq!(details["hops"], 1);
        assert_eq!(details["hidden"], false);
        let hiding =
            Workflow::parse("name: Quiet\nid: quiet\nhide_values: true\nsteps:\n  - set: { a: 1 }\n")
                .unwrap();
        assert_eq!(
            event_of(&hiding, "0-1", &event, "a", "e").unwrap().1["hidden"],
            true
        );
    }

    #[test]
    fn a_chain_of_failing_failure_workflows_stops() {
        let at = |hops: u64| Event {
            value: Value::Null,
            details: Value::from_json(&json!({ "trigger": "failed", "hops": hops })),
        };
        assert_eq!(
            event_of(&workflow(), "0-1", &at(2), "s", "e").unwrap().1["hops"],
            3
        );
        assert!(event_of(&workflow(), "0-1", &at(3), "s", "e").is_none());
    }
}
