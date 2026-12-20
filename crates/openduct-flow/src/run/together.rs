// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps that go at the same time: a `parallel` step's branches, and the items of a `for_each` with `at_once`. Each
//! goes on a run of its own that starts with what the run has so far - its steps' results, its files, its trace - and
//! counts its steps against the run's limit; their records join the run's when all have ended, in the order the
//! branches (or items) are written, each saying where it ran (`place`).
//!
//! **When one fails**, the others go on with the step they are on, start no other, and the step fails with the first
//! failure's error: what had ended is in the run's history. A step that ends its branch (`stop`, a `where` that is
//! not met) ends only that branch, as it ends a loop's item.
//!
//! **A run cut short** takes, for each branch, the steps that branch had ended from its journal, whatever order they
//! were written in, and goes on in each from where it was.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::time::Instant;

use openduct_expr::{Record, Value};
use serde_json::json;

use super::replay::{Journal, place_in};
use super::{Flow, Run, millis};
use crate::model::{Branch, Step};

/// What a step's branches share: whether they are to stop, and the first failure.
#[derive(Debug, Default)]
pub(super) struct Halt {
    stop: AtomicBool,
    first: std::sync::Mutex<Option<(String, String)>>,
}

/// What a branch stopped by another's failure says - never the step's error: the first failure is.
const STOPPED: &str = "stopped: a step going at the same time failed";

impl Halt {
    pub(super) fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    fn fail(&self, at: &str, error: &str) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut first) = self.first.lock()
            && first.is_none()
            && error != STOPPED
        {
            *first = Some((at.to_owned(), error.to_owned()));
        }
    }

    fn first(&self) -> Option<(String, String)> {
        self.first.lock().ok().and_then(|f| f.clone())
    }

    /// The failure that stops a step, at `step`, that would begin once another failed.
    pub(super) fn check(&self, step: &str) -> Result<(), (String, String)> {
        if self.stopped() {
            return Err((step.to_owned(), STOPPED.to_owned()));
        }
        Ok(())
    }
}

type Going<'f, T> = Pin<Box<dyn Future<Output = T> + Send + 'f>>;

/// Runs the futures `make` gives for `0..count`, at most `at_once` at a time, each started once one before it ends
/// - none started once `stop` says so. Each one's output, by its number; none for one not started.
async fn together<'f, T: Send>(
    count: usize,
    at_once: usize,
    stop: &(dyn Fn() -> bool + Send + Sync),
    mut make: impl FnMut(usize) -> Going<'f, T> + Send,
) -> Vec<Option<T>> {
    let mut out: Vec<Option<T>> = std::iter::repeat_with(|| None).take(count).collect();
    let mut going: Vec<(usize, Going<'f, T>)> = Vec::new();
    let mut next = 0;
    std::future::poll_fn(|cx| {
        loop {
            while going.len() < at_once.max(1) && next < count && !stop() {
                going.push((next, make(next)));
                next += 1;
            }
            let mut ended = false;
            let mut i = 0;
            while let Some((n, future)) = going.get_mut(i) {
                match future.as_mut().poll(cx) {
                    Poll::Ready(v) => {
                        if let Some(slot) = out.get_mut(*n) {
                            *slot = Some(v);
                        }
                        // Ended: its output is in its slot.
                        drop(going.swap_remove(i));
                        ended = true;
                    }
                    Poll::Pending => i += 1,
                }
            }
            if going.is_empty() && (next >= count || stop()) {
                return Poll::Ready(());
            }
            if !ended {
                return Poll::Pending;
            }
        }
    })
    .await;
    out
}

/// Every step's name among `steps`, in their branches, loops and cases too.
fn names_inside(steps: &[Step], out: &mut Vec<String>) {
    for step in steps {
        out.push(step.name.clone());
        for held in step.kind.held() {
            names_inside(held, out);
        }
    }
}

impl<'a> Run<'a> {
    /// A run for a branch that goes at `place`, starting with `journal` and what this run has so far.
    fn branch(&self, place: String, journal: Journal, halt: &Arc<Halt>) -> Run<'a> {
        Run {
            event: self.event,
            effects: self.effects,
            workflow: self.workflow,
            name: self.name,
            steps: self.steps.clone(),
            records: Vec::new(),
            taken: Arc::clone(&self.taken),
            deadline: self.deadline,
            timeout: self.timeout,
            at: String::new(),
            vars: self.vars.clone(),
            segment: self.segment.branch(journal, place.clone()),
            files: Arc::clone(&self.files),
            vectors: Arc::clone(&self.vectors),
            trace: self.trace.clone(),
            sent: Arc::clone(&self.sent),
            more: self.more,
            place,
            handed: 0,
            undoing: self.undoing,
            undo_of: None,
            child_kept: std::sync::Mutex::default(),
            child_paused: std::sync::Mutex::default(),
            halt: Some(Arc::clone(halt)),
            watch: self.watch,
            shape: Arc::clone(&self.shape),
        }
    }

    /// A branch's records joined to this run's, after them (what their traces hang from moved with them); and its
    /// steps' results, those of `steps` and inside them.
    fn join(&mut self, branch: Run<'a>, steps: &[Step]) {
        let offset = self.records.len();
        for mut record in branch.records {
            record.parent = record.parent.map(|p| p + offset);
            self.records.push(record);
        }
        let mut names = Vec::new();
        names_inside(steps, &mut names);
        for name in names {
            if let Some(result) = branch.steps.get(&name) {
                self.steps.insert(name, result.clone());
            }
        }
    }

    /// A `parallel` step: its branches at the same time; `steps.<name>` holds each branch's steps' results by its
    /// name.
    pub(super) async fn parallel(
        &mut self,
        step: &Step,
        branches: &[Branch],
        scope: &[(String, Value)],
    ) -> Result<Flow, (String, String)> {
        let started = Instant::now();
        let first = self.records.len();
        let halt = Arc::new(Halt::default());
        let runs: Vec<Run<'a>> = branches
            .iter()
            .map(|b| {
                let place = place_in(&self.place, &step.name, &b.name);
                let journal = self.segment.journal.take_under(&place);
                self.branch(place, journal, &halt)
            })
            .collect();
        let mut runs: Vec<Option<Run<'a>>> = runs.into_iter().map(Some).collect();
        let stop = || false;
        let ended = together(branches.len(), branches.len(), &stop, |i| {
            let run = runs.get_mut(i).and_then(Option::take);
            let steps = branches.get(i).map_or(&[][..], |b| b.steps.as_slice());
            let halt = Arc::clone(&halt);
            Box::pin(async move {
                let mut run = run?;
                let flow = run.steps_of(steps, scope).await;
                if let Err((at, error)) = &flow {
                    halt.fail(at, error);
                }
                Some((run, flow))
            })
        })
        .await;
        let mut results = Record::new();
        for (branch, ended) in branches.iter().zip(ended) {
            let Some(Some((run, flow))) = ended else {
                continue;
            };
            if let Ok(Flow::Pause(_)) = flow {
                halt.fail(&step.name, "a step that waits cannot be in a branch");
            }
            results.insert(branch.name.clone(), run.of_item(&branch.steps));
            self.join(run, &branch.steps);
        }
        if let Some(failed) = halt.first() {
            return Err(failed);
        }
        self.record(step, 1, millis(started.elapsed()), Value::record(results), None);
        self.under_own(first);
        Ok(Flow::Next)
    }

    /// A `for_each` whose items go `at_once`: each item on a run of its own, at most that many at a time. Its result
    /// is each item's, in the items' order, up to an item that ended the loop.
    pub(super) async fn items_at_once(
        &mut self,
        step: &Step,
        list: &[Value],
        steps: &[Step],
        at_once: usize,
        scope: &[(String, Value)],
    ) -> Result<Flow, (String, String)> {
        let started = Instant::now();
        let first = self.records.len();
        let halt = Arc::new(Halt::default());
        // An item that ends the loop: no item starts after it.
        let ended_loop = Arc::new(AtomicBool::new(false));
        let mut kept = self
            .segment
            .journal
            .split_under(&place_in(&self.place, &step.name, ""));
        let mut forgotten = self.branch(String::new(), Journal::default(), &halt);
        forgotten.forget_inside(steps);
        let start = forgotten;
        let stop = {
            let (halt, ended_loop) = (Arc::clone(&halt), Arc::clone(&ended_loop));
            move || halt.stopped() || ended_loop.load(Ordering::SeqCst)
        };
        let ended = together(list.len(), at_once, &stop, |index| {
            let place = place_in(&self.place, &step.name, &index.to_string());
            let journal = kept.remove(&index.to_string()).unwrap_or_default();
            let mut run = start.branch(place, journal, &halt);
            let mut inner = scope.to_vec();
            inner.push(("item".to_owned(), list.get(index).cloned().unwrap_or(Value::Null)));
            inner.push(("index".to_owned(), Value::from_json(&json!(index))));
            let (halt, ended_loop) = (Arc::clone(&halt), Arc::clone(&ended_loop));
            Box::pin(async move {
                let flow = run.steps_of(steps, &inner).await;
                match &flow {
                    Err((at, error)) => halt.fail(at, error),
                    Ok(Flow::End) => ended_loop.store(true, Ordering::SeqCst),
                    Ok(Flow::Pause(_)) => halt.fail(
                        &step.name,
                        "a step that waits cannot be in an item that goes at once",
                    ),
                    Ok(_) => {}
                }
                (run, flow)
            })
        })
        .await;
        let mut results = Vec::with_capacity(list.len());
        let mut counted = true;
        for (run, flow) in ended.into_iter().flatten() {
            counted &= !matches!(flow, Ok(Flow::End));
            if counted {
                results.push(run.of_item(steps));
            }
            self.join(run, steps);
        }
        if let Some(failed) = halt.first() {
            return Err(failed);
        }
        self.record(step, 1, millis(started.elapsed()), Value::list(results), None);
        self.under_own(first);
        Ok(Flow::Next)
    }

    /// Traces: what ran inside the step whose record is the last one is under it, from record `first` on.
    fn under_own(&mut self, first: usize) {
        let own = self.records.len().saturating_sub(1);
        for inner in self.records.iter_mut().take(own).skip(first) {
            inner.parent.get_or_insert(own);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use std::sync::atomic::AtomicUsize;

    use super::*;

    #[tokio::test]
    async fn no_more_than_at_once_go_and_each_output_is_in_its_place() {
        let going = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let never = || false;
        let out = together(7, 3, &never, |i| {
            let (going, most) = (Arc::clone(&going), Arc::clone(&most));
            Box::pin(async move {
                let now = going.fetch_add(1, Ordering::SeqCst) + 1;
                most.fetch_max(now, Ordering::SeqCst);
                tokio::time::sleep(std::time::Duration::from_millis(5 * (7 - i as u64))).await;
                going.fetch_sub(1, Ordering::SeqCst);
                i * 10
            })
        })
        .await;
        assert_eq!(out, (0..7).map(|i| Some(i * 10)).collect::<Vec<_>>());
        assert_eq!(most.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn none_starts_once_told_to_stop() {
        let stop = AtomicBool::new(false);
        let told = || stop.load(Ordering::SeqCst);
        let out = together(5, 1, &told, |i| {
            if i == 1 {
                stop.store(true, Ordering::SeqCst);
            }
            Box::pin(async move { i })
        })
        .await;
        assert_eq!(out, [Some(0), Some(1), None, None, None]);
    }

    /// Effects that answer each request after a while its address says (`/slow`: 60ms, else 5ms), failing one whose
    /// address ends in `fail`; how many were going at once at the most.
    #[derive(Default)]
    struct Calls {
        sent: std::sync::Mutex<Vec<String>>,
        going: AtomicUsize,
        most: AtomicUsize,
    }

    type Pending<'a> =
        std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

    impl crate::run::Effects for Calls {
        fn http<'a>(&'a self, request: crate::run::HttpRequest) -> Pending<'a> {
            Box::pin(async move {
                let last = request.url.rsplit('/').next().unwrap_or_default().to_owned();
                let now = self.going.fetch_add(1, Ordering::SeqCst) + 1;
                self.most.fetch_max(now, Ordering::SeqCst);
                let ms = if last.starts_with("slow") { 60 } else { 5 };
                tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
                self.going.fetch_sub(1, Ordering::SeqCst);
                self.sent.lock().unwrap().push(last.clone());
                if last.ends_with("fail") {
                    return Err(format!("{last} answered 500"));
                }
                Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": { "from": last } }),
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

    async fn run(yaml: &str, given: &[serde_json::Value], effects: &Calls) -> crate::run::RunRecord {
        let workflow = crate::model::Workflow::parse(yaml).unwrap();
        let journal = Journal::of(given, false, None).unwrap();
        let segment = super::super::pause::Segment::plain(&workflow, effects).with_journal(journal);
        let event = crate::run::Event {
            value: Value::from_json(&json!({ "items": [1, 2, 3, 4, 5, 6] })),
            details: Value::Null,
        };
        crate::run::run_with(&workflow, &event, effects, segment, Default::default()).await
    }

    const BOTH: &str = "name: w\ntrigger: manual\nsteps:\n  - name: both\n    parallel:\n      branches:\n        a:\n          - { name: a1, http: { url: 'http://x/slow_a' } }\n          - { name: a2, http: { url: 'http://x/A2' } }\n        b:\n          - { name: b1, http: { url: 'http://x/b1' } }\n          - { name: b2, http: { url: 'http://x/B2' } }\n  - name: after\n    set: { got: steps.both.b.b2.body.from, a: steps.a1.body.from }\n";

    #[tokio::test]
    async fn branches_go_at_the_same_time_and_their_results_are_read_by_branch_and_by_name() {
        let effects = Calls::default();
        let record = run(BOTH, &[], &effects).await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        assert_eq!(effects.most.load(Ordering::SeqCst), 2, "a1 and b1 together");
        let after = record.steps.iter().find(|s| s.name == "after").unwrap();
        assert_eq!(after.result.to_json(), r#"{"got":"B2","a":"slow_a"}"#);
        let places: Vec<(&str, &str)> = record
            .steps
            .iter()
            .map(|s| (s.name.as_str(), s.place.as_str()))
            .collect();
        assert_eq!(
            places,
            [
                ("a1", "both:a"),
                ("a2", "both:a"),
                ("b1", "both:b"),
                ("b2", "both:b"),
                ("both", ""),
                ("after", "")
            ]
        );
        assert_eq!(record.steps[0].parent, Some(4), "traces: under the parallel step");
    }

    #[tokio::test]
    async fn a_branch_that_fails_stops_the_others_before_their_next_step() {
        let yaml = BOTH.replace("x/b1", "x/b1fail");
        let effects = Calls::default();
        let record = run(&yaml, &[], &effects).await;
        let crate::run::Outcome::Failed { at, error } = &record.outcome else {
            panic!("it fails: {:?}", record.outcome)
        };
        assert_eq!((at.as_str(), error.as_str()), ("b1", "b1fail answered 500"));
        let sent = effects.sent.lock().unwrap().clone();
        assert!(sent.contains(&"slow_a".to_owned()), "a1 was going: it ends");
        assert!(
            !sent.contains(&"A2".to_owned()),
            "a2 is not started: another branch failed"
        );
        assert!(record.steps.iter().any(|s| s.name == "a1" && s.error.is_none()));
    }

    #[tokio::test]
    async fn a_branch_goes_on_from_what_its_journal_kept() {
        let effects = Calls::default();
        let kept = |name: &str, place: &str| {
            json!({ "name": name, "kind": "http", "attempts": 1, "ms": 3, "result": { "body": { "from": "kept" } },
                    "error": null, "place": place })
        };
        // b1 written before a1 ended: each branch takes its own, whatever the order.
        let record = run(BOTH, &[kept("b1", "both:b"), kept("a1", "both:a")], &effects).await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        let mut sent = effects.sent.lock().unwrap().clone();
        sent.sort();
        assert_eq!(sent, ["A2", "B2"]);
    }

    #[tokio::test]
    async fn items_at_once_go_no_more_than_so_many_and_give_their_results_in_order() {
        let yaml = "name: w\ntrigger: manual\nsteps:\n  - name: each\n    for_each:\n      items: value.items\n      at_once: 3\n      steps:\n        - { name: send, http: { url: \"http://x/{{ item }}\" } }\n";
        let effects = Calls::default();
        let record = run(yaml, &[], &effects).await;
        assert!(
            matches!(record.outcome, crate::run::Outcome::Done),
            "{:?}",
            record.outcome
        );
        assert_eq!(effects.most.load(Ordering::SeqCst), 3);
        let each = record.steps.iter().find(|s| s.name == "each").unwrap();
        let froms: Vec<String> = serde_json::from_str::<serde_json::Value>(&each.result.to_json())
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["send"]["body"]["from"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(froms, ["1", "2", "3", "4", "5", "6"]);
        // One fails: none starts after it.
        let failing = yaml
            .replace("value.items", "\"['slow1', 'fail', 3, 4, 5, 6]\"")
            .replace("at_once: 3", "at_once: 2");
        let effects = Calls::default();
        let record = run(&failing, &[], &effects).await;
        assert!(matches!(&record.outcome, crate::run::Outcome::Failed { at, .. } if at == "send"));
        let sent = effects.sent.lock().unwrap().clone();
        assert_eq!(
            sent,
            ["fail", "slow1"],
            "the one going ends; the third does not start"
        );
    }
}
