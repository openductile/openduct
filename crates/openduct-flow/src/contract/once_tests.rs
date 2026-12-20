// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A `run_workflow` step's key, against effects that keep memory as a studio does: a retry with the same key and input
// gets the first answer without the shared workflow running again; the same key with another input is refused; a
// step with no key keeps nothing. And the contract's input, checked before the shared workflow runs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::keep_values::{KeepValues, on_this_thread};
use crate::run::{Event, Outcome};

/// The shared workflow: it asks a service for a slot (each call counted) and answers with it.
const RULES: &str = r#"
name: Booking rules
trigger: manual
contract:
  input:
    lead_id: { type: string, required: true }
    service: { type: string, choices: [consult, repair] }
  answer:
    slot: { type: integer, required: true }
steps:
  - name: decide
    http: { url: "http://127.0.0.1:9/slot" }
  - name: answer
    set: { slot: steps.decide.body.n }
"#;

/// Effects whose memory is kept, as a studio keeps agents' memories, and whose service counts its calls.
#[derive(Default)]
struct Kept {
    memory: Mutex<HashMap<String, (Value, Duration)>>,
    calls: AtomicUsize,
}

type Pending<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

impl crate::run::Effects for Kept {
    fn http<'a>(&'a self, _: crate::run::HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let n = self.calls.fetch_add(1, Ordering::SeqCst) + 1;
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "n": n } }),
            ))
        })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<crate::Credential, String> {
        Err(format!("no credential {name} here"))
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }
    fn workflow<'a>(&'a self, id: &'a str) -> Pending<'a> {
        Box::pin(async move {
            match id {
                "booking-rules" => Ok(Value::from_json(&crate::yaml_to_json(RULES)?)),
                _ => Err(format!("there is no workflow {id} this run can reach")),
            }
        })
    }
    fn workflow_version<'a>(&'a self, _: &'a str) -> Pending<'a> {
        Box::pin(async { Ok(Value::from_json(&json!(3))) })
    }
    fn recall<'a>(&'a self, key: &'a str) -> Pending<'a> {
        Box::pin(async move {
            let memory = self.memory.lock().unwrap();
            Ok(memory.get(key).map_or(Value::Null, |(v, _)| v.clone()))
        })
    }
    fn remember<'a>(&'a self, key: &'a str, kept: Option<Value>, keep: Duration) -> Pending<'a> {
        Box::pin(async move {
            let mut memory = self.memory.lock().unwrap();
            match kept {
                Some(v) => memory.insert(key.to_owned(), (v, keep)),
                None => memory.remove(key),
            };
            Ok(Value::Null)
        })
    }
}

/// The calling workflow: its one step runs the shared one on the event, with `more` beside `workflow`.
fn caller(more: &str) -> crate::Workflow {
    crate::Workflow::parse(&format!(
        "name: Intake\ntrigger: manual\nsteps:\n  - name: book\n    run_workflow: {{ workflow: booking-rules{more} }}\n"
    ))
    .unwrap()
}

/// What the step `book` gave, or why the run failed.
async fn book(workflow: &crate::Workflow, given: Json, effects: &Kept) -> Result<Json, String> {
    let event = Event {
        value: Value::from_json(&given),
        details: Value::Null,
    };
    let record = crate::run(workflow, &event, effects).await;
    match record.outcome {
        Outcome::Done => {
            let step = record.steps.iter().find(|s| s.name == "book").unwrap();
            Ok(serde_json::from_str(&step.result.to_json()).unwrap())
        }
        Outcome::Failed { at, error } => Err(format!("{at}: {error}")),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_same_key_and_input_get_the_first_answer_without_running_again() {
    on_this_thread(KeepValues::All);
    let effects = Kept::default();
    let keyed = caller(", key: '{{ value.lead_id }}', for: 2h");
    let lead = json!({ "lead_id": "L-7", "service": "repair" });
    let first = book(&keyed, lead.clone(), &effects).await.unwrap();
    assert_eq!(first["result"], json!({ "slot": 1 }));
    assert_eq!(first["answer"], json!({ "slot": 1 }));
    assert_eq!(
        first["workflow"],
        json!({ "id": "booking-rules", "name": "Booking rules" })
    );
    assert_eq!(first["version"], 3);
    assert!(first.get("again").is_none());
    // A retry: the first answer, the shared workflow not run again.
    let again = book(&keyed, lead, &effects).await.unwrap();
    assert_eq!(
        effects.calls.load(Ordering::SeqCst),
        1,
        "the shared workflow ran once"
    );
    assert_eq!(again["again"], true);
    for field in ["status", "result", "answer", "workflow", "version"] {
        assert_eq!(again[field], first[field], "{field}");
    }
    assert_eq!(again["steps"], json!({}), "its steps are not kept");
    // Kept for as long as the step says, under a digest: never the key or the input themselves.
    {
        let memory = effects.memory.lock().unwrap();
        assert_eq!(memory.len(), 1);
        let (at, (kept, keep)) = memory.iter().next().unwrap();
        assert!(at.starts_with("contract/booking-rules/"), "{at}");
        assert_eq!(*keep, Duration::from_secs(2 * 3600));
        let shown = format!("{at} {}", kept.to_json());
        assert!(!shown.contains("L-7") && !shown.contains("repair"), "{shown}");
    }
    // Another key runs again.
    let other = book(&keyed, json!({ "lead_id": "L-8" }), &effects).await.unwrap();
    assert_eq!(other["result"], json!({ "slot": 2 }));
}

#[tokio::test]
async fn the_same_key_with_another_input_is_refused() {
    on_this_thread(KeepValues::All);
    let effects = Kept::default();
    let keyed = caller(", key: '{{ value.lead_id }}'");
    book(&keyed, json!({ "lead_id": "L-7", "service": "repair" }), &effects)
        .await
        .unwrap();
    let refused = book(
        &keyed,
        json!({ "lead_id": "L-7", "service": "consult" }),
        &effects,
    )
    .await
    .unwrap_err();
    assert!(
        refused.starts_with("book: key: this key was given before with another input"),
        "{refused}"
    );
    assert_eq!(
        effects.calls.load(Ordering::SeqCst),
        1,
        "nothing ran for the refused call"
    );
    // Kept for a day unless the step says.
    let memory = effects.memory.lock().unwrap();
    assert_eq!(memory.values().next().unwrap().1, super::KEEP);
}

#[tokio::test]
async fn with_no_key_nothing_is_kept_and_each_call_runs() {
    on_this_thread(KeepValues::All);
    let effects = Kept::default();
    let plain = caller("");
    let lead = json!({ "lead_id": "L-7" });
    let first = book(&plain, lead.clone(), &effects).await.unwrap();
    let second = book(&plain, lead, &effects).await.unwrap();
    assert_eq!(effects.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        (first["result"]["slot"].clone(), second["result"]["slot"].clone()),
        (json!(1), json!(2))
    );
    assert!(second.get("again").is_none());
    assert!(effects.memory.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_key_needs_kept_values_and_a_blank_key_is_refused() {
    on_this_thread(KeepValues::None);
    let effects = Kept::default();
    let keyed = caller(", key: '{{ value.lead_id }}'");
    let refused = book(&keyed, json!({ "lead_id": "L-7" }), &effects)
        .await
        .unwrap_err();
    assert!(refused.contains(crate::keep_values::NEEDS), "{refused}");
    on_this_thread(KeepValues::All);
    let blank = book(
        &caller(", key: '{{ value.ticket }}'"),
        json!({ "lead_id": "L-7" }),
        &effects,
    )
    .await
    .unwrap_err();
    assert!(blank.starts_with("book: key: it came to nothing"), "{blank}");
    assert_eq!(effects.calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_input_is_checked_before_the_shared_workflow_runs_naming_the_caller() {
    on_this_thread(KeepValues::All);
    let effects = Kept::default();
    let refused = book(&caller(""), json!({ "service": "paint", "tz": "UTC" }), &effects)
        .await
        .unwrap_err();
    assert_eq!(
        refused,
        "book: Booking rules does not take this input - tz: not a field this workflow takes (lead_id, service); \
         lead_id: it is needed; service: one of \"consult\", \"repair\" (called by Intake at book)"
    );
    assert_eq!(effects.calls.load(Ordering::SeqCst), 0);
    // The key read but never used: a refused input keeps nothing.
    assert!(effects.memory.lock().unwrap().is_empty());
}
