// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `repeat` step: its steps tried until its condition holds. Each try's steps see `attempt` (1, 2, ...) and
//! `previous` (what the try before gave, by step; null on the first), and after each, `until` reads what that try gave
//! as `steps.<name>`. Its result says whether the condition was met, how many tries ran, what each gave and the last.
//! Tries run one after another, each in its place in the run (`again:2`), so a run cut short takes the tries that had
//! ended from its journal and goes on from the step that was going.
//!
//! Rounds of changes ([`crate::model::Repeat::rounds`]) go the same way, their approval's wait in each round: their
//! steps see `round` and `rounds` (`last`, the answer the round before got; `answers`, every earlier one), and unless
//! they say `until`, they end once the answer asks for no change - approved, or with no comment.

use std::time::Instant;

use openduct_expr::{Env, Record, Value};
use serde_json::json;

use super::replay::place_in;
use super::{Flow, Run, millis};
use crate::model::{Repeat, Step};

impl Run<'_> {
    pub(super) async fn repeat(
        &mut self,
        step: &Step,
        repeat: &Repeat,
        scope: &[(String, Value)],
    ) -> Result<Flow, (String, String)> {
        let fail = |why: String| (step.name.clone(), why);
        let started = Instant::now();
        let first = self.records.len(); // traces
        let outer = self.place.clone();
        let mut tries = Vec::new();
        let mut previous = Value::Null;
        let mut met = false;
        // Rounds of changes: each round's answer.
        let mut answers: Vec<Value> = Vec::new();
        for attempt in 1..=repeat.max {
            // A try taken from the journal ran before: its wait was had, and it started in time.
            if attempt > 1 && !self.kept_ahead(&step.name, attempt) {
                // No try starts once `within` has passed - nor after a wait that would take it past.
                if repeat
                    .within
                    .is_some_and(|w| started.elapsed().saturating_add(repeat.wait) >= w)
                {
                    break;
                }
                if !repeat.wait.is_zero() {
                    self.effects.sleep(repeat.wait).await; // at most an hour; a test run does not wait
                }
            }
            self.forget_inside(&repeat.steps);
            let mut inner = scope.to_vec();
            if repeat.rounds.is_some() {
                let mut rounds = Record::new();
                rounds.insert("last".to_owned(), answers.last().cloned().unwrap_or(Value::Null));
                rounds.insert("answers".to_owned(), Value::list(answers.clone()));
                inner.push(("round".to_owned(), Value::from_json(&json!(attempt))));
                inner.push(("rounds".to_owned(), Value::record(rounds)));
            } else {
                inner.push(("attempt".to_owned(), Value::from_json(&json!(attempt))));
                inner.push(("previous".to_owned(), previous.clone()));
            }
            self.place = place_in(&outer, &step.name, &attempt.to_string());
            let went = self.steps_of(&repeat.steps, &inner).await;
            self.place.clone_from(&outer);
            let ended = match went? {
                Flow::End => true,
                Flow::Next | Flow::Skip(_) => false,
                // forms-and-resume
                Flow::Pause(waiting) => return Ok(Flow::Pause(waiting)),
            };
            let gave = self.of_item(&repeat.steps);
            let names = self.names(&inner);
            let env = Env {
                value: &self.event.value,
                message: &self.event.details,
                names: &names,
            };
            let answer = match (&repeat.rounds, &gave) {
                (Some(ask), Value::Record(r)) => r.get(ask.as_str()).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            };
            met = match &repeat.until {
                Some(until) => matches!(
                    until.evaluate(&env).map_err(|e| fail(format!("until: {e}")))?,
                    Value::Bool(true)
                ),
                None => !asks_for_change(&answer),
            };
            if repeat.rounds.is_some() {
                answers.push(answer);
            }
            tries.push(gave.clone());
            previous = gave;
            if met || ended {
                break;
            }
        }
        let mut result = Record::new();
        result.insert("met".to_owned(), Value::Bool(met));
        if repeat.rounds.is_some() {
            result.insert("rounds".to_owned(), Value::from_json(&json!(tries.len())));
            result.insert("answer".to_owned(), answers.pop().unwrap_or(Value::Null));
        } else {
            result.insert("tries".to_owned(), Value::from_json(&json!(tries.len())));
        }
        result.insert("last".to_owned(), previous);
        result.insert("results".to_owned(), Value::list(tries));
        self.record(step, 1, millis(started.elapsed()), Value::record(result), None);
        // traces: what ran inside it is under it.
        let own = self.records.len().saturating_sub(1);
        for inner in self.records.iter_mut().take(own).skip(first) {
            inner.parent.get_or_insert(own);
        }
        Ok(Flow::Next)
    }

    /// Whether the journal holds what try `attempt` of the step called `name` did: it ran before.
    fn kept_ahead(&self, name: &str, attempt: u32) -> bool {
        let place = place_in(&self.place, name, &attempt.to_string());
        self.segment.journal.holds(&place)
    }
}

/// Whether a round's answer asks for another round: not approved, and with a comment - the change asked for.
fn asks_for_change(answer: &Value) -> bool {
    let Value::Record(r) = answer else {
        return false;
    };
    let approved = matches!(r.get("approved"), Some(Value::Bool(true)));
    let comment = r.get("comment").map(crate::template::as_text).unwrap_or_default();
    !approved && !comment.trim().is_empty()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use std::sync::atomic::{AtomicUsize, Ordering};

    use openduct_expr::Value;
    use serde_json::{Value as Json, json};

    use super::super::replay::Journal;

    /// Effects whose service answers how many times it was called.
    #[derive(Default)]
    struct Counter {
        calls: AtomicUsize,
    }

    type Pending<'a> =
        std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

    impl crate::run::Effects for Counter {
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
    }

    async fn run(repeat: &str, given: &[Json], effects: &Counter) -> Json {
        run_timed(repeat, given, effects).await.0
    }

    /// What the step gave, and how long its run took. The clock starts after the workflow is read: the first read in a
    /// process sets up what every read shares, which takes seconds on a busy machine and is not the run's time.
    async fn run_timed(repeat: &str, given: &[Json], effects: &Counter) -> (Json, std::time::Duration) {
        let yaml = format!(
            "name: w\ntrigger: manual\nsteps:\n  - name: again\n    repeat:\n      steps:\n        - name: check\n          \
             http: {{ url: 'http://x/job' }}\n        - name: seen\n          set: {{ attempt: attempt, before: previous }}\n\
             {repeat}"
        );
        let workflow = crate::model::Workflow::parse(&yaml).unwrap();
        let journal = Journal::of(given, false, None).unwrap();
        let segment = super::super::pause::Segment::plain(&workflow, effects).with_journal(journal);
        let event = crate::run::Event {
            value: Value::Null,
            details: Value::Null,
        };
        let started = std::time::Instant::now();
        let record = crate::run::run_with(&workflow, &event, effects, segment, Default::default()).await;
        let took = started.elapsed();
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        let again = record.steps.iter().find(|s| s.name == "again").unwrap();
        (serde_json::from_str(&again.result.to_json()).unwrap(), took)
    }

    #[tokio::test]
    async fn its_steps_are_tried_until_the_condition_holds_and_its_result_says_so() {
        let effects = Counter::default();
        let got = run(
            "      until: steps.check.body.n >= 3\n      max: 5\n",
            &[],
            &effects,
        )
        .await;
        assert_eq!(
            (got["met"].clone(), got["tries"].clone()),
            (json!(true), json!(3))
        );
        assert_eq!(got["last"]["check"]["body"]["n"], 3);
        assert_eq!(got["results"][0]["check"]["body"]["n"], 1);
        // Each try sees which it is, and what the one before gave.
        assert_eq!(got["last"]["seen"]["attempt"], 3);
        assert_eq!(got["last"]["seen"]["before"]["check"]["body"]["n"], 2);
        assert_eq!(got["results"][0]["seen"]["before"], Json::Null);
    }

    #[tokio::test]
    async fn the_tries_run_out_or_their_time_does() {
        let effects = Counter::default();
        let got = run(
            "      until: steps.check.body.n > 10\n      max: 4\n",
            &[],
            &effects,
        )
        .await;
        assert_eq!(
            (got["met"].clone(), got["tries"].clone()),
            (json!(false), json!(4))
        );
        assert_eq!(effects.calls.load(Ordering::SeqCst), 4);
        // A wait that would take it past its time: no other try starts.
        let effects = Counter::default();
        let got = run(
            "      until: steps.check.body.n > 10\n      max: 4\n      wait: 1s\n      within: 1s\n",
            &[],
            &effects,
        )
        .await;
        assert_eq!(
            (got["met"].clone(), got["tries"].clone()),
            (json!(false), json!(1))
        );
    }

    /// A run of rounds of changes going on from its journal (`given`) with the answer of round `ok`'s approval.
    async fn rounds(max: u32, given: &[Json], answer: Json) -> crate::run::RunRecord {
        let yaml = format!(
            "name: w\ntrigger: manual\nsteps:\n  - name: draft\n    rounds:\n      max: {max}\n      steps:\n        \
             - name: make\n          set: {{ round: round, change: rounds.last.comment, before: rounds.answers }}\n        \
             - name: ok\n          approval: {{ title: Good?, comment: true }}\n"
        );
        let workflow = crate::model::Workflow::parse(&yaml).unwrap();
        let journal = Journal::of(given, true, None).unwrap();
        let tokens = [("ok".to_owned(), "t".repeat(22))].into();
        let answer = super::super::pause::Answer {
            step: "ok".to_owned(),
            within: Vec::new(),
            result: Value::from_json(&answer),
            waited_ms: 5,
            failed: None,
            agent: None,
            held: None,
        };
        let segment = super::super::pause::Segment::live(
            tokens,
            |t| format!("http://x/waits/{t}"),
            journal,
            Some(answer),
        );
        let event = crate::run::Event {
            value: Value::Null,
            details: Value::Null,
        };
        crate::run::run_with(
            &workflow,
            &event,
            &Counter::default(),
            segment,
            Default::default(),
        )
        .await
    }

    fn kept_at(name: &str, kind: &str, place: &str, result: Json) -> Json {
        json!({ "name": name, "kind": kind, "attempts": 1, "ms": 2, "result": result, "error": null, "place": place })
    }

    const CHANGE: fn() -> Json =
        || json!({ "approved": false, "decision": "rejected", "comment": "shorter" });

    #[tokio::test]
    async fn rounds_go_round_while_a_change_is_asked_each_round_waiting_for_its_own_answer() {
        // Round 1 was asked for a change: round 2 is made with it, and waits for its own answer.
        let round_1 = kept_at(
            "make",
            "set",
            "draft:1",
            json!({ "round": 1, "change": null, "before": [] }),
        );
        let record = rounds(5, std::slice::from_ref(&round_1), CHANGE()).await;
        let crate::run::Outcome::Waiting { at, .. } = &record.outcome else {
            panic!("round 2 waits: {:?}", record.outcome)
        };
        assert_eq!(at, "ok");
        let made: Vec<Json> = record
            .steps
            .iter()
            .filter(|s| s.name == "make")
            .map(|s| serde_json::from_str(&s.result.to_json()).unwrap())
            .collect();
        assert_eq!(made[1]["round"], 2);
        assert_eq!(made[1]["change"], "shorter");
        assert_eq!(made[1]["before"][0]["comment"], "shorter");

        // Round 2 approved: the rounds end, saying so.
        let given = [
            round_1.clone(),
            kept_at("ok", "approval", "draft:1", CHANGE()),
            kept_at(
                "make",
                "set",
                "draft:2",
                json!({ "round": 2, "change": "shorter" }),
            ),
        ];
        let record = rounds(
            5,
            &given,
            json!({ "approved": true, "decision": "approved", "comment": "" }),
        )
        .await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        let draft = record.steps.iter().find(|s| s.name == "draft").unwrap();
        assert_eq!(draft.kind, "rounds");
        let got: Json = serde_json::from_str(&draft.result.to_json()).unwrap();
        assert_eq!(
            (got["met"].clone(), got["rounds"].clone()),
            (json!(true), json!(2))
        );
        assert_eq!(got["answer"]["approved"], true);
        assert_eq!(got["results"][0]["ok"]["comment"], "shorter");

        // Rejected with nothing to change: they end too.
        let record = rounds(
            5,
            &given[..1],
            json!({ "approved": false, "decision": "rejected", "comment": " " }),
        )
        .await;
        let draft = record.steps.iter().find(|s| s.name == "draft").unwrap();
        let got: Json = serde_json::from_str(&draft.result.to_json()).unwrap();
        assert_eq!(
            (got["met"].clone(), got["rounds"].clone()),
            (json!(true), json!(1))
        );
    }

    #[tokio::test]
    async fn rounds_end_at_their_most_with_the_last_answer() {
        let given = [
            kept_at("make", "set", "draft:1", json!({ "round": 1 })),
            kept_at("ok", "approval", "draft:1", CHANGE()),
            kept_at("make", "set", "draft:2", json!({ "round": 2 })),
        ];
        let record = rounds(2, &given, CHANGE()).await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        let draft = record.steps.iter().find(|s| s.name == "draft").unwrap();
        let got: Json = serde_json::from_str(&draft.result.to_json()).unwrap();
        assert_eq!(
            (got["met"].clone(), got["rounds"].clone()),
            (json!(false), json!(2))
        );
        assert_eq!(got["answer"]["comment"], "shorter");
    }

    #[tokio::test]
    async fn a_run_cut_short_takes_the_tries_that_had_ended_from_its_journal() {
        let kept = |name: &str, place: &str, result: Json| {
            json!({ "name": name, "kind": if name == "check" { "http" } else { "set" }, "attempts": 1, "ms": 2,
                    "result": result, "error": null, "place": place })
        };
        let given = [
            kept("check", "again:1", json!({ "status": 200, "body": { "n": 1 } })),
            kept("seen", "again:1", json!({ "attempt": 1, "before": null })),
            kept("check", "again:2", json!({ "status": 200, "body": { "n": 2 } })),
        ];
        let effects = Counter::default();
        // A wait between tries is not waited again for the tries taken.
        let (got, took) = run_timed(
            "      until: steps.check.body.n >= 2\n      wait: 1h\n",
            &given,
            &effects,
        )
        .await;
        assert!(took < std::time::Duration::from_secs(5), "{took:?}");
        assert_eq!(
            (got["met"].clone(), got["tries"].clone()),
            (json!(true), json!(2))
        );
        assert_eq!(effects.calls.load(Ordering::SeqCst), 0, "nothing sent again");
        assert_eq!(
            got["last"]["seen"]["attempt"], 2,
            "the step that had not ended ran"
        );
    }
}
