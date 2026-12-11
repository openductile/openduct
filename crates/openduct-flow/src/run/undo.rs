// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Undoing a run's steps when it fails: each step that had ended and has an `undo` is undone in turn, the last first,
//! its undo's steps run one after another and each recorded with the step it undid (`undo_of`). Best effort: an undo
//! step that fails is recorded with its error and the next is run; the run's failure stays the step that failed.
//!
//! The run's journal is told first, so a run cut short while undoing goes on undoing - the undo steps that had ended
//! are taken from it, not run again - and never goes on with its own steps.

use std::time::{Duration, Instant};

use serde_json::json;

use super::Run;
use crate::model::Step;

/// The longest a failed run goes on undoing its steps: an undo step not started by then is not.
pub(super) const UNDO_WITHIN: Duration = Duration::from_secs(10 * 60);

impl Run<'_> {
    /// After the run failed at `at` with `error`: the steps of `steps` (and of their branches) that had ended, and
    /// have an undo, undone - the last first.
    pub(super) async fn undo(&mut self, steps: &[Step], at: &str, error: &str) {
        let mut by_name = std::collections::HashMap::new();
        with_undo(steps, &mut by_name);
        let ended: Vec<(String, &Step)> = self
            .records
            .iter()
            .rev()
            .filter(|r| r.error.is_none() && r.undo_of.is_none() && r.place == self.place)
            .filter_map(|r| Some((r.name.clone(), *by_name.get(r.name.as_str())?)))
            .collect();
        if ended.is_empty() {
            return;
        }
        // The journal says so before anything is undone: cut short now, the run goes on undoing.
        let marked = self
            .segment
            .journal
            .undoing
            .iter()
            .any(|(place, ..)| *place == self.place);
        if !marked && let Some(progress) = self.segment.progress.clone() {
            self.hand_over();
            progress.add(json!({ "undoing": { "at": at, "error": error, "place": self.place } }));
            progress.save().await;
        }
        self.undoing = true;
        // Its own time: a run that failed for taking too long still undoes what it did.
        self.deadline = Instant::now() + UNDO_WITHIN;
        for (name, step) in ended {
            for undo in &step.undo {
                self.undo_of = Some(name.clone());
                // An undo step that fails has its error in its record; the next is run all the same.
                let _ = self.step(undo, &[]).await;
                self.undo_of = None;
            }
        }
        self.hand_over();
        if let Some(progress) = &self.segment.progress {
            progress.save().await;
        }
    }
}

/// Every step of `steps`, and of their branches, that has an undo: by name.
fn with_undo<'s>(steps: &'s [Step], out: &mut std::collections::HashMap<&'s str, &'s Step>) {
    for step in steps {
        if !step.undo.is_empty() {
            out.insert(step.name.as_str(), step);
        }
        for held in step.kind.held() {
            with_undo(held, out);
        }
    }
}

/// Whether any step of `steps`, or of their branches, has an undo.
pub(super) fn any(steps: &[Step]) -> bool {
    steps
        .iter()
        .any(|s| !s.undo.is_empty() || s.kind.held().into_iter().any(any))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use openduct_expr::Value;
    use serde_json::{Value as Json, json};

    use super::super::replay::Journal;
    use crate::run::Outcome;

    /// Effects that keep each request's address, failing one whose address ends in `fail`.
    #[derive(Default)]
    struct Calls(std::sync::Mutex<Vec<String>>);

    type Pending<'a> =
        std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

    impl crate::run::Effects for Calls {
        fn http<'a>(&'a self, request: crate::run::HttpRequest) -> Pending<'a> {
            Box::pin(async move {
                let last = request.url.rsplit('/').next().unwrap_or_default().to_owned();
                self.0.lock().unwrap().push(last.clone());
                if last.ends_with("fail") {
                    return Err(format!("{last} answered 500"));
                }
                Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": { "id": last } }),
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
    }

    const ORDER: &str = "name: w\ntrigger: manual\nsteps:\n  - name: hold\n    http: { method: POST, url: 'http://x/hold' }\n    undo: { name: release, http: { method: POST, url: \"http://x/release_{{ steps.hold.body.id }}\" } }\n  - name: note\n    set: { a: '1' }\n  - name: pay\n    http: { method: POST, url: 'http://x/pay' }\n    undo:\n      - { name: refund, http: { method: POST, url: 'http://x/REFUND' } }\n      - { name: tell, http: { method: POST, url: 'http://x/tell' } }\n  - name: ship\n    http: { method: POST, url: 'http://x/ship_fail' }\n";

    async fn run(yaml: &str, given: &[Json], effects: &Calls) -> crate::run::RunRecord {
        let workflow = crate::model::Workflow::parse(yaml).unwrap();
        let journal = Journal::of(given, false, None).unwrap();
        let segment = super::super::pause::Segment::plain(&workflow, effects).with_journal(journal);
        let event = crate::run::Event {
            value: Value::Null,
            details: Value::Null,
        };
        crate::run::run_with(&workflow, &event, effects, segment, Default::default()).await
    }

    #[tokio::test]
    async fn a_run_that_fails_undoes_the_steps_that_had_ended_the_last_first() {
        let effects = Calls::default();
        let record = run(ORDER, &[], &effects).await;
        let Outcome::Failed { at, error } = &record.outcome else {
            panic!("it fails: {:?}", record.outcome)
        };
        assert_eq!((at.as_str(), error.as_str()), ("ship", "ship_fail answered 500"));
        assert_eq!(
            effects.0.lock().unwrap().clone(),
            ["hold", "pay", "ship_fail", "REFUND", "tell", "release_hold"]
        );
        let undone: Vec<(&str, Option<&str>)> = record
            .steps
            .iter()
            .filter(|s| s.undo_of.is_some())
            .map(|s| (s.name.as_str(), s.undo_of.as_deref()))
            .collect();
        assert_eq!(
            undone,
            [
                ("refund", Some("pay")),
                ("tell", Some("pay")),
                ("release", Some("hold"))
            ]
        );
        // A run that does not fail undoes nothing.
        let effects = Calls::default();
        let record = run(&ORDER.replace("ship_fail", "ship"), &[], &effects).await;
        assert!(matches!(record.outcome, Outcome::Done));
        assert_eq!(effects.0.lock().unwrap().clone(), ["hold", "pay", "ship"]);
    }

    #[tokio::test]
    async fn an_undo_step_that_fails_is_recorded_and_the_rest_are_still_run() {
        let effects = Calls::default();
        let record = run(&ORDER.replace("REFUND", "refund_fail"), &[], &effects).await;
        assert!(matches!(&record.outcome, Outcome::Failed { at, .. } if at == "ship"));
        assert_eq!(
            effects.0.lock().unwrap().clone(),
            ["hold", "pay", "ship_fail", "refund_fail", "tell", "release_hold"]
        );
        let refund = record.steps.iter().find(|s| s.name == "refund").unwrap();
        assert_eq!(refund.error.as_deref(), Some("refund_fail answered 500"));
    }

    #[tokio::test]
    async fn a_run_cut_short_while_undoing_goes_on_undoing() {
        let kept = |name: &str, kind: &str, result: Json, undo_of: Option<&str>| {
            let mut entry = json!({ "name": name, "kind": kind, "attempts": 1, "ms": 2, "result": result,
                                    "error": null });
            if let Some(of) = undo_of {
                entry["undo_of"] = json!(of);
            }
            entry
        };
        let ok = |id: &str| json!({ "status": 200, "body": { "id": id } });
        let given = [
            kept("hold", "http", ok("hold"), None),
            kept("note", "set", json!({ "a": "1" }), None),
            kept("pay", "http", ok("pay"), None),
            json!({ "undoing": { "at": "ship", "error": "ship_fail answered 500" } }),
            kept("refund", "http", ok("REFUND"), Some("pay")),
        ];
        let effects = Calls::default();
        let record = run(ORDER, &given, &effects).await;
        let Outcome::Failed { at, error } = &record.outcome else {
            panic!("it fails: {:?}", record.outcome)
        };
        assert_eq!((at.as_str(), error.as_str()), ("ship", "ship_fail answered 500"));
        // ship is not sent again; refund is not; what had not been undone is.
        assert_eq!(effects.0.lock().unwrap().clone(), ["tell", "release_hold"]);
    }

    #[tokio::test]
    async fn a_mark_of_a_workflow_another_step_ran_is_that_ones_own() {
        // Another workflow, run by a step at `call:run`, was undoing: this run's own steps go on.
        let given = [
            json!({ "name": "hold", "kind": "http", "attempts": 1, "ms": 2,
                    "result": { "status": 200, "body": { "id": "hold" } }, "error": null }),
            json!({ "undoing": { "at": "x", "error": "no", "place": "call:run" } }),
        ];
        let effects = Calls::default();
        let record = run(&ORDER.replace("ship_fail", "ship"), &given, &effects).await;
        assert!(matches!(record.outcome, Outcome::Done), "{:?}", record.outcome);
        assert_eq!(effects.0.lock().unwrap().clone(), ["pay", "ship"]);
    }
}
