// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run that starts with steps it kept takes them as they were, in order, each checked to be the step the run has
//! reached - and runs on from the first one it did not keep. It kept them because it waited (a form, an approval:
//! [`super::pause`]), because it was cut short and runs again (its journal, [`crate::journal`]), or because it failed
//! and is run again from its failed step.
//!
//! A run that waited is strict: the answer it waited for is for the step it reached, so a workflow changed under it
//! fails the run, saying so. A run taken up again after a crash, or run again, is not: at the first step that is not
//! what it kept - a step added, taken away, or its settings changed (its fingerprint, [`crate::model::StepMore`]) -
//! it sets the rest of what it kept aside, and that step and every one after it run again.
//!
//! Each record says where in the run it was made (`place`): the loops' items and the branches it was in, and the
//! workflow another one ran. Steps that ran side by side (a `parallel` step's branches, the items of a `for_each`
//! with `at_once`) each take what was kept of their own branch, whatever order their records were kept in.

use std::collections::{BTreeMap, VecDeque};

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::kind_name::kind_name;
use super::{Flow, Run, StepRecord};
use crate::journal::Origin;
use crate::model::{Kind, Step};

/// A step's record from before, as it was kept.
#[derive(Debug, Clone)]
pub(crate) struct Kept {
    pub(super) name: String,
    kind: String,
    attempts: u32,
    ms: u64,
    pub(super) result: Value,
    error: Option<String>,
    logs: Vec<String>,
    /// What its model calls had masked, by kind: counts only.
    masked: BTreeMap<&'static str, u64>,
    /// Where in the run it was made; `None` for one kept before records said so.
    place: Option<String>,
    /// Its settings' fingerprint when it ran; `None` for one kept before records had one.
    print: Option<String>,
    /// The step it undid, for a step of an `undo`.
    pub(super) undo_of: Option<String>,
    /// For a step that failed: what its requests came to.
    failure: Option<crate::delivery::Failure>,
    /// From a run that waited: a step that differs fails the run, rather than running again.
    strict: bool,
    origin: Option<Origin>,
}

impl Kept {
    pub(crate) fn from_json(json: &Json) -> Option<Self> {
        let text = |name: &str| json.get(name).and_then(Json::as_str).map(str::to_owned);
        Some(Self {
            name: json.get("name")?.as_str()?.to_owned(),
            kind: json.get("kind")?.as_str()?.to_owned(),
            attempts: json
                .get("attempts")
                .and_then(Json::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(1),
            ms: json.get("ms").and_then(Json::as_u64).unwrap_or(0),
            result: Value::from_json(json.get("result").unwrap_or(&Json::Null)),
            error: text("error"),
            logs: json
                .get("logs")
                .and_then(Json::as_array)
                .map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect())
                .unwrap_or_default(),
            masked: json
                .get("masked")
                .and_then(Json::as_object)
                .into_iter()
                .flatten()
                .filter_map(|(kind, n)| {
                    Some((crate::guard::find::Sensitive::named(kind)?.name(), n.as_u64()?))
                })
                .collect(),
            place: text("place"),
            print: text("print").filter(|p| !p.is_empty()),
            undo_of: text("undo_of"),
            failure: crate::delivery::Failure::from_json(json),
            strict: false,
            origin: None,
        })
    }
}

/// A step's record as a run keeps it: when it waits, and in its journal.
pub(crate) fn kept_json(s: &StepRecord) -> Json {
    let mut step = json!({
        "name": s.name, "kind": s.kind, "attempts": s.attempts, "ms": s.ms,
        "result": serde_json::from_str::<Json>(&s.result.to_json()).unwrap_or(Json::Null),
        "error": s.error, "place": s.place,
    });
    if let Some(fields) = step.as_object_mut() {
        if !s.logs.is_empty() {
            fields.insert("logs".to_owned(), json!(s.logs));
        }
        if !s.masked.is_empty() {
            fields.insert("masked".to_owned(), json!(s.masked));
        }
        if !s.print.is_empty() {
            fields.insert("print".to_owned(), json!(s.print));
        }
        if let Some(of) = &s.undo_of {
            fields.insert("undo_of".to_owned(), json!(of));
        }
        if s.error.is_some() {
            fields.extend(crate::delivery::Failure::fields(s.failure));
        }
    }
    step
}

/// The steps a part of a run starts with, in the order they were kept.
#[derive(Debug, Default)]
pub(crate) struct Journal {
    queue: VecDeque<Kept>,
    /// The run - or a workflow it ran - had begun undoing its steps when it was cut short: where (its place), at
    /// which step it failed, and why. It is not taken on: it fails there again, and goes on undoing.
    pub(super) undoing: Vec<(String, String, String)>,
}

impl Journal {
    /// What a part of a run starts with: the steps `given` with it (`strict` for a run that waited), then those of
    /// its own journal (`chain`), less those set aside before.
    pub(crate) fn of(
        given: &[Json],
        strict: bool,
        chain: Option<&crate::journal::Chain>,
    ) -> Result<Self, String> {
        let mut journal = Self::default();
        let dropped = chain.map(|c| &c.given_dropped);
        for (i, entry) in given.iter().enumerate() {
            if dropped.is_some_and(|d| d.contains(&i)) {
                continue;
            }
            if let Some(failed) = crate::journal::undoing_of(entry) {
                journal.undoing.push(failed);
                continue;
            }
            let mut kept = Kept::from_json(entry)
                .ok_or_else(|| "a run that waited kept a step that does not read".to_owned())?;
            kept.strict = strict;
            kept.origin = Some(Origin::Given(i));
            journal.queue.push_back(kept);
        }
        for (i, entry) in chain.map(crate::journal::Chain::kept).unwrap_or_default() {
            if let Some(failed) = crate::journal::undoing_of(&entry) {
                journal.undoing.push(failed);
                continue;
            }
            // A record that does not read: what was kept after it is not trusted either.
            let Some(mut kept) = Kept::from_json(&entry) else {
                break;
            };
            kept.origin = Some(Origin::Chain(i));
            journal.queue.push_back(kept);
        }
        Ok(journal)
    }

    pub(super) fn front(&self) -> Option<&Kept> {
        self.queue.front()
    }

    /// The steps kept, in order: what they gave is what they cost ([`crate::budget`]).
    pub(super) fn iter(&self) -> impl Iterator<Item = &Kept> {
        self.queue.iter()
    }

    pub(super) fn pop(&mut self) -> Option<Kept> {
        self.queue.pop_front()
    }

    /// What was kept of what ran at `place` and inside it, taken out for the branch that runs there.
    pub(super) fn take_under(&mut self, place: &str) -> Self {
        let deeper = format!("{place}/");
        let (mine, rest): (VecDeque<Kept>, VecDeque<Kept>) =
            std::mem::take(&mut self.queue).into_iter().partition(|k| {
                k.place
                    .as_deref()
                    .is_some_and(|p| p == place || p.starts_with(&deeper))
            });
        self.queue = rest;
        Self {
            queue: mine,
            undoing: self.undoing.clone(),
        }
    }

    /// Whether it holds what ran at `place`, or inside it: a try of a repeat that ran before.
    pub(super) fn holds(&self, place: &str) -> bool {
        self.queue.iter().any(|k| {
            k.place.as_deref().is_some_and(|p| {
                p.strip_prefix(place)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
            })
        })
    }

    /// What was kept of the branches of the step at `prefix` (its place and name, `each:`), taken out by branch: the
    /// item's number, or the branch's name.
    pub(super) fn split_under(&mut self, prefix: &str) -> std::collections::HashMap<String, Self> {
        let mut out: std::collections::HashMap<String, Self> = std::collections::HashMap::new();
        let mut rest = VecDeque::new();
        for kept in std::mem::take(&mut self.queue) {
            let branch = kept
                .place
                .as_deref()
                .and_then(|p| p.strip_prefix(prefix))
                .map(|b| b.split('/').next().unwrap_or_default().to_owned());
            match branch {
                Some(branch) => out
                    .entry(branch)
                    .or_insert_with(|| Self {
                        queue: VecDeque::new(),
                        undoing: self.undoing.clone(),
                    })
                    .queue
                    .push_back(kept),
                None => rest.push_back(kept),
            }
        }
        self.queue = rest;
        out
    }

    /// Takes away, from the front, what was kept from inside the step that runs at `inside` (a workflow it ran),
    /// when the step itself is taken as it was.
    fn pass_inside(&mut self, inside: &str) {
        while self
            .queue
            .front()
            .is_some_and(|k| k.place.as_deref().is_some_and(|p| p.starts_with(inside)))
        {
            self.queue.pop_front();
        }
    }

    /// Everything still kept, set aside: where each came from.
    fn set_aside(&mut self) -> Vec<Origin> {
        std::mem::take(&mut self.queue)
            .into_iter()
            .filter_map(|k| k.origin)
            .collect()
    }
}

/// Where a step's branch runs: `place` with the step's name and the branch's (an item's number, a branch's name).
pub(super) fn place_in(place: &str, step: &str, branch: &str) -> String {
    if place.is_empty() {
        format!("{step}:{branch}")
    } else {
        format!("{place}/{step}:{branch}")
    }
}

/// Whether a step runs again whatever was kept - a loop - its own record made again once its steps have.
pub(super) fn runs_again(kind: &Kind) -> bool {
    matches!(kind, Kind::ForEach { .. } | Kind::Parallel(_) | Kind::Repeat(_))
}

impl Run<'_> {
    /// The fingerprint of the step called `name`'s settings.
    pub(super) fn print_of(&self, name: &str) -> String {
        self.more.get(name).map(|m| m.print.clone()).unwrap_or_default()
    }

    /// A step the run kept from before: taken as it was (`None`: it is run).
    pub(super) async fn replayed(
        &mut self,
        step: &Step,
        scope: &[(String, Value)],
    ) -> Result<Option<Flow>, (String, String)> {
        if runs_again(&step.kind) {
            return Ok(None);
        }
        let kind = kind_name(&step.kind);
        let print = self.print_of(&step.name);
        // What a workflow it ran had done is not the step's own record: taken whole when the step is - or, when the
        // step had not ended, taken by the workflow it runs again.
        let inside = place_in(&self.place, &step.name, "");
        let under = |k: &Kept| k.place.as_deref().is_some_and(|p| p.starts_with(&inside));
        if self.segment.journal.front().is_some_and(under) {
            let ended = self
                .segment
                .journal
                .queue
                .iter()
                .find(|k| !under(k))
                .is_some_and(|k| k.name == step.name);
            if !ended {
                return self.not_kept();
            }
            self.segment.journal.pass_inside(&inside);
        }
        let Some(front) = self.segment.journal.front() else {
            return self.not_kept();
        };
        // Past the steps a run that had begun undoing kept: it fails again where it failed, what it had undone kept
        // for its undo.
        if front.undo_of.is_some() && !self.undoing {
            return self.not_kept();
        }
        let same_place = front.place.as_deref().is_none_or(|p| p == self.place);
        let same_print = front.strict || front.print.as_deref().is_none_or(|p| p == print);
        if front.name != step.name || front.kind != kind || !same_place || !same_print {
            if front.strict {
                return Err((
                    step.name.clone(),
                    format!(
                        "the workflow changed while this run waited: the run had reached {} ({}), not {} ({kind}) - \
                         run it again",
                        front.name, front.kind, step.name
                    ),
                ));
            }
            self.set_aside_kept();
            return self.not_kept();
        }
        // A step that failed there and did not go on - inside a workflow a step ran, which that step tried again - is
        // no step that ended: it runs again, and every step after it.
        if front.error.is_some() && !front.strict && !step.continue_on_error && !self.undoing {
            self.set_aside_kept();
            return self.not_kept();
        }
        let Some(kept) = self.segment.journal.pop() else {
            return self.not_kept();
        };
        self.steps.insert(kept.name.clone(), kept.result.clone());
        let branch = |v: &Value, field: &str| match v {
            Value::Record(r) => r.get(field).map(crate::template::as_text).unwrap_or_default(),
            _ => String::new(),
        };
        let flow = match &step.kind {
            Kind::Where(_) if matches!(kept.result, Value::Bool(false)) => Flow::Skip(step.name.clone()),
            Kind::Stop { .. } => Flow::End,
            _ => Flow::Next,
        };
        let taken: Vec<&[Step]> = match &step.kind {
            Kind::If { then, otherwise, .. } => vec![if branch(&kept.result, "branch") == "then" {
                then
            } else {
                otherwise
            }],
            Kind::Switch { cases, otherwise } => {
                let label = branch(&kept.result, "case");
                vec![
                    cases
                        .iter()
                        .find(|c| c.label == label)
                        .map_or(otherwise.as_slice(), |c| &c.steps),
                ]
            }
            // An AI step that sorts: the steps of the routes its answer chose, as after a real answer.
            Kind::Ai(ai) => {
                let given = serde_json::from_str(&kept.result.to_json()).unwrap_or_default();
                ai.routes_given(&given)
                    .into_iter()
                    .map(|route| ai.steps_of(route))
                    .collect()
            }
            _ => Vec::new(),
        };
        self.records.push(StepRecord {
            name: kept.name,
            kind,
            attempts: kept.attempts,
            ms: kept.ms,
            result: kept.result,
            error: kept.error,
            logs: kept.logs,
            test: None, // test runs: a run that keeps steps is no test run
            ended: 0,   // traces: its time was in the part of the run before
            parent: None,
            masked: kept.masked, // counted in the part of the run before
            place: self.place.clone(),
            print,
            undo_of: kept.undo_of,
            failure: kept.failure,
            shape_change: None, // said when it ran
            journaled: true,
        });
        if matches!(flow, Flow::Next) {
            for steps in taken {
                match self.steps_of(steps, scope).await? {
                    Flow::Next => {}
                    other => return Ok(Some(other)),
                }
            }
        }
        Ok(Some(flow))
    }

    /// A step not kept: run - but a run that had begun undoing is not taken on, and fails where it failed.
    fn not_kept(&mut self) -> Result<Option<Flow>, (String, String)> {
        let undoing = self
            .segment
            .journal
            .undoing
            .iter()
            .find(|(place, ..)| *place == self.place);
        if let (Some((_, at, error)), false) = (undoing, self.undoing) {
            return Err((at.clone(), error.clone()));
        }
        Ok(None)
    }

    /// Everything still kept, set aside: from here on every step runs.
    pub(super) fn set_aside_kept(&mut self) {
        let origins = self.segment.journal.set_aside();
        if let Some(progress) = &self.segment.progress {
            for origin in origins {
                progress.set_aside(origin);
            }
        }
    }

    /// A loop's own record from before: the loop makes it again, so it is not kept twice. Whether it was.
    pub(super) fn passed(&mut self, step: &Step) -> bool {
        let own =
            runs_again(&step.kind)
                && self.segment.journal.front().is_some_and(|k| {
                    k.name == step.name && k.place.as_deref().is_none_or(|p| p == self.place)
                });
        if own {
            self.segment.journal.pop();
        }
        own
    }

    /// The records made since the last time, handed to the run's journal - those it kept from before are there.
    pub(super) fn hand_over(&mut self) {
        let Some(progress) = &self.segment.progress else {
            self.handed = self.records.len();
            return;
        };
        for record in self.records.iter_mut().skip(self.handed) {
            if !record.journaled {
                progress.add(kept_json(record));
                record.journaled = true;
            }
        }
        self.handed = self.records.len();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_kept_step_reads_back_as_it_was_kept() {
        let record = StepRecord {
            name: "a".to_owned(),
            kind: "set",
            attempts: 2,
            ms: 7,
            result: Value::from_json(&json!({ "x": 1 })),
            error: None,
            logs: vec!["hi".to_owned()],
            test: None, // test runs
            ended: 0,
            parent: None,
            masked: [("email", 2), ("national_id", 1)].into(),
            place: "each:3".to_owned(),
            print: "0123456789abcdef".to_owned(),
            undo_of: None,
            failure: None,
            shape_change: None,
            journaled: false,
        };
        let kept = Kept::from_json(&kept_json(&record)).unwrap();
        assert_eq!(kept.masked, record.masked);
        // A kind this version does not know is not made up, and a step that masked nothing keeps no counts.
        let odd = json!({ "name": "a", "kind": "set", "masked": { "email": 1, "shoe size": 4 } });
        assert_eq!(Kept::from_json(&odd).unwrap().masked, [("email", 1)].into());
        assert_eq!(
            (kept.name.as_str(), kept.kind.as_str(), kept.attempts, kept.ms),
            ("a", "set", 2, 7)
        );
        assert_eq!(kept.result.to_json(), record.result.to_json());
        assert_eq!(kept.logs, ["hi"]);
        assert_eq!(
            (kept.place.as_deref(), kept.print.as_deref()),
            (Some("each:3"), Some("0123456789abcdef"))
        );
        assert!(Kept::from_json(&json!({ "kind": "set" })).is_none());
        // Kept before records said where they were: no place, no fingerprint - taken as they come.
        let old = Kept::from_json(&json!({ "name": "a", "kind": "set" })).unwrap();
        assert_eq!((old.place, old.print), (None, None));
    }

    #[test]
    fn a_branch_takes_what_was_kept_of_it_whatever_the_order() {
        let entry = |name: &str, place: &str| json!({ "name": name, "kind": "set", "place": place });
        let given = [
            entry("a1", "both:a"),
            entry("b1", "both:b"),
            entry("a2", "both:a/each:0"),
            entry("both", ""),
        ];
        let mut journal = Journal::of(&given, false, None).unwrap();
        let a = journal.take_under("both:a");
        let names = |j: &Journal| j.queue.iter().map(|k| k.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&a), ["a1", "a2"]);
        assert_eq!(names(&journal), ["b1", "both"]);
        assert!(journal.take_under("both:c").queue.is_empty());
    }

    #[test]
    fn steps_set_aside_before_are_not_taken_and_a_mark_says_the_run_was_undoing() {
        let mut chain = crate::journal::Chain::default();
        chain.apply(&json!({
            "attempt": "a", "from": 0, "drop_given": [1],
            "steps": [{ "name": "c", "kind": "set" }, { "undoing": { "at": "c", "error": "no" } }],
        }));
        let given = [
            json!({ "name": "a", "kind": "set" }),
            json!({ "name": "b", "kind": "set" }),
        ];
        let journal = Journal::of(&given, false, Some(&chain)).unwrap();
        let names: Vec<&str> = journal.queue.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["a", "c"]);
        assert_eq!(
            journal.undoing,
            [(String::new(), "c".to_owned(), "no".to_owned())]
        );
        assert_eq!(
            journal.queue.iter().map(|k| k.origin).collect::<Vec<_>>(),
            [Some(Origin::Given(0)), Some(Origin::Chain(0))]
        );
    }

    /// Effects that answer every request well, keeping each one's address and key.
    #[derive(Default)]
    struct Calls(std::sync::Mutex<Vec<(String, Option<String>)>>);

    type Pending<'a> =
        std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

    impl crate::run::Effects for Calls {
        fn http<'a>(&'a self, request: crate::run::HttpRequest) -> Pending<'a> {
            let key = request
                .headers
                .iter()
                .find(|(n, _)| n == super::super::http::IDEMPOTENCY_KEY)
                .map(|(_, v)| v.clone());
            let last = request.url.rsplit('/').next().unwrap_or_default().to_owned();
            self.0.lock().unwrap().push((last, key));
            Box::pin(async {
                Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": { "ok": true } }),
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

    const ORDER: &str = "name: w\ntrigger: manual\nsteps:\n  - name: a\n    http: { method: POST, url: 'http://x/a' }\n  - name: b\n    set: { n: \"1\" }\n  - name: c\n    http: { method: POST, url: 'http://x/c' }\n";

    async fn run_kept(
        yaml: &str,
        given: &[Json],
        key_base: &str,
    ) -> (crate::run::RunRecord, Vec<(String, Option<String>)>) {
        let workflow = crate::model::Workflow::parse(yaml).unwrap();
        let effects = Calls::default();
        let journal = Journal::of(given, false, None).unwrap();
        let segment = super::super::pause::Segment::plain(&workflow, &effects)
            .with_journal(journal)
            .writing(None, key_base.to_owned());
        let event = crate::run::Event {
            value: Value::from_json(&json!({ "items": [1, 2, 3] })),
            details: Value::Null,
        };
        let record = crate::run::run_with(&workflow, &event, &effects, segment, Default::default()).await;
        let calls = effects.0.lock().unwrap().clone();
        (record, calls)
    }

    fn entry(workflow: &crate::model::Workflow, name: &str, kind: &str, place: &str) -> Json {
        let print = workflow
            .more
            .get(name)
            .map(|m| m.print.clone())
            .unwrap_or_default();
        json!({ "name": name, "kind": kind, "attempts": 1, "ms": 5, "result": { "was": name }, "error": null,
                "place": place, "print": print })
    }

    #[tokio::test]
    async fn a_run_goes_on_from_its_first_step_not_kept() {
        let workflow = crate::model::Workflow::parse(ORDER).unwrap();
        let given = [entry(&workflow, "a", "http", "")];
        let (record, calls) = run_kept(ORDER, &given, "0-7").await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        assert_eq!(
            calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
            ["c"],
            "a is not sent again"
        );
        assert_eq!(record.steps[0].result.to_json(), r#"{"was":"a"}"#);
        assert_eq!(
            (record.steps[0].ms, record.steps[0].ended),
            (5, 0),
            "kept as it was; no time of its own"
        );
        assert_eq!(record.steps.len(), 3);
    }

    #[tokio::test]
    async fn a_step_whose_settings_changed_runs_again_and_every_step_after_it() {
        let workflow = crate::model::Workflow::parse(ORDER).unwrap();
        let mut a = entry(&workflow, "a", "http", "");
        a["print"] = json!("0000000000000000");
        let given = [a, entry(&workflow, "b", "set", "")];
        let (record, calls) = run_kept(ORDER, &given, "0-7").await;
        assert_eq!(calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(
            record.steps[1].result.to_json(),
            r#"{"n":1}"#,
            "b worked out again, not taken"
        );
        // A step taken away: the rest is set aside too.
        let given = [
            entry(&workflow, "gone", "set", ""),
            entry(&workflow, "a", "http", ""),
        ];
        let (_, calls) = run_kept(ORDER, &given, "0-7").await;
        assert_eq!(calls.len(), 2);
    }

    #[tokio::test]
    async fn a_step_kept_as_failed_runs_again_and_one_that_went_on_is_taken() {
        let workflow = crate::model::Workflow::parse(ORDER).unwrap();
        let mut c = entry(&workflow, "c", "http", "");
        c["error"] = json!("the service answered 500");
        let given = [
            entry(&workflow, "a", "http", ""),
            entry(&workflow, "b", "set", ""),
            c,
        ];
        let (record, calls) = run_kept(ORDER, &given, "0-7").await;
        assert_eq!(
            calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
            ["c"],
            "c failed: it is sent again, a is not"
        );
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        let goes_on = ORDER.replace(
            "    http: { method: POST, url: 'http://x/c' }",
            "    on_error: continue\n    http: { method: POST, url: 'http://x/c' }",
        );
        let workflow = crate::model::Workflow::parse(&goes_on).unwrap();
        let mut c = entry(&workflow, "c", "http", "");
        c["error"] = json!("the service answered 500");
        let given = [
            entry(&workflow, "a", "http", ""),
            entry(&workflow, "b", "set", ""),
            c,
        ];
        let (_, calls) = run_kept(&goes_on, &given, "0-7").await;
        assert!(
            calls.is_empty(),
            "a step that goes on when it fails ended: {calls:?}"
        );
    }

    #[tokio::test]
    async fn a_request_that_changes_something_carries_the_same_key_each_time() {
        let (_, one) = run_kept(ORDER, &[], "0-7").await;
        let (_, two) = run_kept(ORDER, &[], "0-7").await;
        let (_, other) = run_kept(ORDER, &[], "0-8").await;
        let key = one[0].1.clone().unwrap();
        assert!(key.starts_with("od-") && key.len() == 35, "{key}");
        assert_eq!(one, two, "the same run: the same keys");
        assert_ne!(one[0].1, one[1].1, "each step its own");
        assert_ne!(one[0].1, other[0].1, "each run its own");
        // A test run sends none; nor a GET, a step that says not to, or one that names its own.
        let workflow = crate::model::Workflow::parse(ORDER).unwrap();
        let effects = Calls::default();
        let segment = super::super::pause::Segment::plain(&workflow, &effects);
        let event = crate::run::Event {
            value: Value::Null,
            details: Value::Null,
        };
        crate::run::run_with(&workflow, &event, &effects, segment, Default::default()).await;
        assert!(effects.0.lock().unwrap().iter().all(|c| c.1.is_none()));
        let others = "name: w\ntrigger: manual\nsteps:\n  - name: get\n    http: { url: 'http://x/get' }\n  - name: off\n    idempotency_key: false\n    http: { method: POST, url: 'http://x/off' }\n  - name: own\n    http: { method: PATCH, url: 'http://x/own', headers: { idempotency-key: mine } }\n";
        let (_, calls) = run_kept(others, &[], "0-7").await;
        assert_eq!(
            calls,
            [
                ("get".to_owned(), None),
                ("off".to_owned(), None),
                ("own".to_owned(), None)
            ]
        );
    }

    #[tokio::test]
    async fn a_loop_goes_on_from_its_first_item_not_kept() {
        let yaml = "name: w\ntrigger: manual\nsteps:\n  - name: each\n    for_each:\n      items: value.items\n      steps:\n        - name: send\n          http: { method: POST, url: 'http://x/send' }\n";
        let workflow = crate::model::Workflow::parse(yaml).unwrap();
        let given = [
            entry(&workflow, "send", "http", "each:0"),
            entry(&workflow, "send", "http", "each:1"),
        ];
        let (record, calls) = run_kept(yaml, &given, "0-7").await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        assert_eq!(calls.len(), 1, "the third item only");
        let (_, whole) = run_kept(yaml, &[], "0-7").await;
        assert_eq!(
            calls[0], whole[2],
            "its key is the third item's, as in the run before"
        );
        assert_ne!(whole[0].1, whole[1].1, "each item's key its own");
        let each = record.steps.iter().find(|s| s.name == "each").unwrap();
        assert_eq!(
            each.result.to_json(),
            r#"[{"send":{"was":"send"}},{"send":{"was":"send"}},{"send":{"status":200,"headers":{},"body":{"ok":true}}}]"#
        );
    }

    #[tokio::test]
    async fn an_ai_step_taken_as_it_was_runs_the_steps_of_the_route_it_chose() {
        let yaml = "name: w\ntrigger: manual\nsteps:\n  - name: sort\n    classify:\n      credential: model\n      text: hi\n      categories:\n        - name: billing\n          steps: [{ name: bill, http: { method: POST, url: 'http://x/bill' } }]\n        - name: shipping\n          steps: [{ name: ship, http: { method: POST, url: 'http://x/ship' } }]\n";
        let workflow = crate::model::Workflow::parse(yaml).unwrap();
        let mut sort = entry(&workflow, "sort", "classify", "");
        sort["result"] = json!({ "category": "shipping" });
        let (record, calls) = run_kept(yaml, &[sort], "0-7").await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        assert_eq!(
            calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
            ["ship"],
            "no model asked; its route run"
        );
    }
}
