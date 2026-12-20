// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One workflow for the failures of many: a workflow that names another in `on_failure` sends each of its failed runs
//! there, as a run of that workflow - whose trigger is `failed` with no workflow named ("the failed runs sent to it").
//! Its run gets the failed run's record as `value`, and in `trigger` the workflow it failed in (`workflow`, `name`),
//! the run (`run`), the step (`step`), why (`error`) and what its request came to (`error_kind`: `not_sent`,
//! `answered`, `may_have_arrived` or `failed`, with `error_status` and `may_send_twice` when they hold).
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

/// Where a run failed, why, and what the failed step's requests came to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Failed<'a> {
    pub(crate) step: &'a str,
    pub(crate) error: &'a str,
    pub(crate) failure: Option<crate::delivery::Failure>,
    /// Where its record stands in CatchErr: tried again later, or a person must look (none in Keep nothing).
    pub(crate) placed: Option<&'a crate::catcherr::Placed>,
}

/// The event a failed run of `workflow` is sent as: its record as it came, and what failed, where and why.
pub(crate) fn event_of(
    workflow: &Workflow,
    run: &str,
    event: &Event,
    failed: Failed<'_>,
) -> Option<(Json, Json)> {
    let Failed {
        step,
        error,
        failure,
        placed,
    } = failed;
    let hops = hops_of(event) + 1;
    if hops > MAX_HOPS {
        return None;
    }
    let as_json = |v: &Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
    let mut details = json!({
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
    if let Some(fields) = details.as_object_mut() {
        fields.extend(crate::delivery::Failure::fields(failure));
        fields.extend(placed.map(crate::catcherr::Placed::fields).unwrap_or_default());
    }
    Some((as_json(&event.value), details))
}

/// Sends a failed run of `workflow` to the workflow its `on_failure` names. One that cannot be reached is said in the
/// log: the run's record is in CatchErr all the same.
pub(crate) async fn send(shared: &Shared, workflow: &Workflow, run: &str, event: &Event, failed: Failed<'_>) {
    let Some(to) = &workflow.runs.on_failure else {
        return;
    };
    let Some((value, details)) = event_of(workflow, run, event, failed) else {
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

/// A record another workflow sent to CatchErr, as the run it starts sees it: its value as it came, and in its details
/// which workflow it failed in, at which run, why, and what its failed step's request came to.
pub(crate) fn failed_event(record: &kafka_protocol::records::Record, workflow: &str, event: Event) -> Event {
    let header = |name: &str| {
        record
            .headers
            .iter()
            .find(|(k, _)| k.as_str() == name)
            .and_then(|(_, v)| v.as_ref())
            .map(|v| String::from_utf8_lossy(v).into_owned())
    };
    let original: Json = serde_json::from_str(&event.details.to_json()).unwrap_or(Json::Null);
    Event {
        value: event.value,
        details: Value::from_json(&json!({
            "trigger": "failed",
            "workflow": workflow,
            "run": header("openduct-run"),
            "error": header("openduct-error"),
            "error_kind": header(crate::delivery::KIND_HEADER).unwrap_or_else(|| crate::delivery::FAILED.to_owned()),
            "may_send_twice": header(crate::delivery::TWICE_HEADER).is_some(),
            "original": original,
            // Where it stands in CatchErr: tried again later, or a person must look.
            "state": header(crate::catcherr::STATE).unwrap_or_else(|| crate::catcherr::REVIEW.to_owned()),
            "tries": header(crate::catcherr::TRIES).and_then(|t| t.parse::<u32>().ok()).unwrap_or(0),
            "next_try": header(crate::catcherr::NEXT).and_then(|t| t.parse::<i64>().ok()).map(crate::runner::iso),
            "why": header(crate::catcherr::WHY),
        })),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::delivery::{Delivery, Failure};

    fn plain(step: &str) -> Failed<'_> {
        Failed {
            step,
            error: "e",
            failure: None,
            placed: None,
        }
    }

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
        let failed = Failed {
            step: "charge",
            error: "answered 402",
            failure: None,
            placed: None,
        };
        let (value, details) = event_of(&workflow(), "2-41", &event, failed).unwrap();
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
        assert_eq!(details["error_kind"], "failed");
        assert!(details.get("may_send_twice").is_none());
        // A step whose write may have arrived: the workflow for failures is told so.
        let failure = Some(Failure {
            delivery: Delivery::MayHaveArrived(Some(504)),
            may_send_twice: true,
        });
        let failed = Failed {
            step: "charge",
            error: "answered 504",
            failure,
            placed: None,
        };
        let (_, details) = event_of(&workflow(), "2-41", &event, failed).unwrap();
        assert_eq!(
            (
                &details["error_kind"],
                &details["error_status"],
                &details["may_send_twice"]
            ),
            (&json!("may_have_arrived"), &json!(504), &json!(true))
        );
        let hiding =
            Workflow::parse("name: Quiet\nid: quiet\nhide_values: true\nsteps:\n  - set: { a: 1 }\n")
                .unwrap();
        assert_eq!(
            event_of(&hiding, "0-1", &event, plain("a")).unwrap().1["hidden"],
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
            event_of(&workflow(), "0-1", &at(2), plain("s")).unwrap().1["hops"],
            3
        );
        assert!(event_of(&workflow(), "0-1", &at(3), plain("s")).is_none());
    }

    #[test]
    fn a_record_set_aside_starts_a_failed_trigger_with_what_its_request_came_to() {
        use bytes::Bytes;
        use kafka_protocol::protocol::StrBytes;
        let headers = [
            ("openduct-run", "2-41"),
            ("openduct-error", "answered 504"),
            (crate::delivery::KIND_HEADER, "may_have_arrived"),
            (crate::delivery::TWICE_HEADER, "true"),
        ];
        let record = kafka_protocol::records::Record {
            transactional: false,
            control: false,
            delete_horizon: false,
            partition_leader_epoch: 0,
            producer_id: -1,
            producer_epoch: -1,
            timestamp_type: kafka_protocol::records::TimestampType::Creation,
            offset: 0,
            sequence: -1,
            timestamp: 0,
            key: None,
            value: None,
            headers: headers
                .iter()
                .map(|&(k, v)| {
                    (
                        StrBytes::from_static_str(k),
                        Some(Bytes::from_static(v.as_bytes())),
                    )
                })
                .collect(),
        };
        let event = Event {
            value: Value::from_json(&json!({ "order": "A-1" })),
            details: Value::from_json(&json!({ "trigger": "webhook" })),
        };
        let details: Json =
            serde_json::from_str(&failed_event(&record, "orders", event).details.to_json()).unwrap();
        assert_eq!(
            (
                &details["error_kind"],
                &details["may_send_twice"],
                &details["run"]
            ),
            (&json!("may_have_arrived"), &json!(true), &json!("2-41"))
        );
        // A record set aside before: no kind said.
        let mut older = record;
        older
            .headers
            .retain(|k, _| !k.starts_with("openduct-error-kind") && !k.starts_with("openduct-may"));
        let event = Event {
            value: Value::Null,
            details: Value::Null,
        };
        let details: Json =
            serde_json::from_str(&failed_event(&older, "orders", event).details.to_json()).unwrap();
        assert_eq!(
            (&details["error_kind"], &details["may_send_twice"]),
            (&json!("failed"), &json!(false))
        );
    }
}
