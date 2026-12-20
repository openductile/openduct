// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What is kept of each answer's shape: for each step, for each path watched, how many runs had it there (counted
//! until it has settled), whether any run found it missing, the kind it has and for how many runs, and since when.
//! Names written in the workflow and their kinds - never a value, never a name taken from the data.
//!
//! It is kept where a workflow's state is, in a record of its own beside the workflow's ([`kept_under`]): the
//! values a workflow keeps for itself - what its `state` steps and its scripts read and write - stay its own.
//!
//! A run compares each answer with what is kept as its step ends, and at its own end keeps what it saw, in one turn
//! of the state: two runs at once are each counted once. A path that has settled and is as it was needs no write,
//! so a workflow whose answers do not change stops writing after its first runs. A path found changed is not
//! learned from that run: the change is said again on each run until it is accepted or mended.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use openduct_expr::{Record, Value};
use rust_decimal::Decimal;
use serde_json::{Value as Json, json};

use super::seen::{Seen, beside, seen};
use super::watch::OfStep;
use super::{Change, Changed};
use crate::run::Effects;
use crate::tables::{Access, StatePlan, check_state, now_ms};

/// How many runs a path is learned over before a change in it is one.
pub const SETTLE: u32 = 5;
/// A path whose kind changed this often while it was being learned has no one kind: its kind is not watched.
const FLIPS: u32 = 3;
/// The most field names beside a path that went missing that a record names, and the longest.
const BESIDE: usize = 10;
const BESIDE_CHARS: usize = 64;

/// The name what is kept of `workflow`'s answers is under, in the store of workflows' states: beside the workflow's
/// own state, never in it. No workflow's id has a `.`, so no workflow's own state is ever under it.
pub fn kept_under(workflow: &str) -> String {
    format!("{workflow}.shape")
}

/// Whether `name`, in the store of workflows' states, is what is kept of some workflow's answers.
pub fn is_kept_shape(name: &str) -> bool {
    name.ends_with(".shape")
}

/// What is kept of one path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Entry {
    /// The runs that had it there, counted up to [`SETTLE`].
    runs: u32,
    /// Some run found it absent or null: it was never always there.
    missing: bool,
    kind: String,
    /// The runs in a row it had this kind, counted up to [`SETTLE`].
    kind_runs: u32,
    flips: u32,
    /// The day it was first there.
    since: String,
}

impl Entry {
    fn read(value: &Value) -> Option<Self> {
        let Value::Record(fields) = value else {
            return None;
        };
        let count = |name: &str| match fields.get(name) {
            Some(Value::Number(n)) => u32::try_from(n.trunc().mantissa()).unwrap_or(0),
            _ => 0,
        };
        let text = |name: &str| match fields.get(name) {
            Some(Value::Text(t)) => t.to_string(),
            _ => String::new(),
        };
        Some(Self {
            runs: count("runs"),
            missing: matches!(fields.get("missing"), Some(Value::Bool(true))),
            kind: text("kind"),
            kind_runs: count("kind_runs"),
            flips: count("flips"),
            since: text("since"),
        })
    }

    fn value(&self) -> Value {
        let number = |n: u32| Value::number(Decimal::from(n));
        Value::record(Record::from_iter([
            ("runs".to_owned(), number(self.runs)),
            ("missing".to_owned(), Value::Bool(self.missing)),
            ("kind".to_owned(), Value::text(self.kind.as_str())),
            ("kind_runs".to_owned(), number(self.kind_runs)),
            ("flips".to_owned(), number(self.flips)),
            ("since".to_owned(), Value::text(self.since.as_str())),
        ]))
    }

    /// What `now` is against what is kept, when it is a change: the kind it had.
    fn changed(&self, now: Seen) -> Option<String> {
        match now {
            Seen::NoItems => None,
            Seen::Null | Seen::Absent => (!self.missing && self.runs >= SETTLE).then(|| self.kind.clone()),
            Seen::Kind(kind) => (self.flips < FLIPS && self.kind != kind && self.kind_runs >= SETTLE)
                .then(|| self.kind.clone()),
        }
    }

    /// Takes one run's sighting in; whether that changed anything kept.
    fn learn(&mut self, now: Seen, today: &str) -> bool {
        match now {
            Seen::NoItems => false,
            Seen::Null | Seen::Absent => !std::mem::replace(&mut self.missing, true),
            Seen::Kind(kind) => {
                let mut changed = false;
                if self.runs < SETTLE {
                    self.runs += 1;
                    changed = true;
                }
                if self.since.is_empty() {
                    today.clone_into(&mut self.since);
                    changed = true;
                }
                if self.kind == kind {
                    if self.kind_runs < SETTLE {
                        self.kind_runs += 1;
                        changed = true;
                    }
                } else if self.flips < FLIPS {
                    if !self.kind.is_empty() {
                        self.flips += 1;
                    }
                    kind.clone_into(&mut self.kind);
                    self.kind_runs = 1;
                    changed = true;
                }
                changed
            }
        }
    }
}

/// What is kept of the path `path` of `step` in `state`.
fn entry(state: &Record, step: &str, path: &str) -> Option<Entry> {
    match state.get(step) {
        Some(Value::Record(paths)) => paths.get(path).and_then(Entry::read),
        _ => None,
    }
}

/// What one run saw, to compare as it goes and keep at its end.
#[derive(Debug, Default)]
pub(crate) struct InRun {
    /// The state as it was when the run first asked: none until then, and none where a run reaches no state.
    state: Option<Option<Arc<Record>>>,
    /// Each path's sighting in this run, by its step and its path.
    sightings: BTreeMap<(String, String), Seen>,
    /// The paths found changed: not learned from this run.
    changed: BTreeSet<(String, String)>,
}

impl InRun {
    /// The workflow's state, read once in a run.
    async fn state(&mut self, effects: &dyn Effects, workflow: &str) -> Option<Arc<Record>> {
        if self.state.is_none() {
            let read = match effects.tables() {
                Access::Write(tables) | Access::Read(tables) => {
                    tables.state(&kept_under(workflow)).await.ok()
                }
                Access::None => None,
            };
            self.state = Some(read);
        }
        self.state.clone().flatten()
    }

    /// Compares the `answer` of `step` with what is kept of it: what changed, when anything did.
    pub(crate) async fn check(
        &mut self,
        effects: &dyn Effects,
        workflow: &str,
        step: &str,
        of: &OfStep,
        answer: &Value,
    ) -> Option<Changed> {
        let state = self.state(effects, workflow).await?;
        let mut changes = Vec::new();
        for watched in &of.paths {
            let now = seen(answer, &watched.parts);
            let key = (step.to_owned(), watched.path.clone());
            let before = self.sightings.get(&key).copied();
            self.sightings
                .insert(key.clone(), before.map_or(now, |b| b.with(now)));
            let Some(was) =
                entry(&state, step, &watched.path).and_then(|kept| kept.changed(now).map(|w| (w, kept)))
            else {
                continue;
            };
            let (was, kept) = was;
            // Said once in a run, for a step that runs many times in it.
            if !self.changed.insert(key) {
                continue;
            }
            let read: BTreeSet<&str> = of
                .paths
                .iter()
                .filter_map(|w| w.path.rsplit('.').next())
                .collect();
            let named: Vec<String> = if matches!(now, Seen::Kind(_)) {
                Vec::new()
            } else {
                beside(answer, &watched.parts)
                    .into_iter()
                    .filter(|name| !read.contains(name.as_str()) && name.chars().count() <= BESIDE_CHARS)
                    .take(BESIDE)
                    .collect()
            };
            changes.push(Change {
                path: watched.path.clone(),
                was,
                now: now.word(),
                since: kept.since,
                read_by: watched.read_by.clone(),
                beside: named,
            });
        }
        (!changes.is_empty()).then(|| Changed {
            step: step.to_owned(),
            changes,
            mode: of.mode,
            before: of.before.clone(),
        })
    }

    /// Keeps what the run saw, in one turn of the workflow's state. Only a run that may write keeps anything: a test
    /// run and a preview keep nothing. Nothing is written when nothing kept would change.
    pub(crate) async fn keep(self, effects: &dyn Effects, workflow: &str) {
        let Access::Write(tables) = effects.tables() else {
            return;
        };
        let Self {
            state,
            sightings,
            changed,
        } = self;
        let sightings: Vec<((String, String), Seen)> = sightings
            .into_iter()
            .filter(|(key, _)| !changed.contains(key))
            .collect();
        let today = crate::runner::iso(now_ms()).chars().take(10).collect::<String>();
        // Against the state as the run read it: most runs change nothing, and take no turn.
        let read = state.flatten().unwrap_or_default();
        if learned(&read, &sightings, &today).is_none() {
            return;
        }
        let plan: StatePlan<'_> = Box::new(move |current: &Record| {
            let Some(next) = learned(current, &sightings, &today) else {
                return Ok((None, Value::Null));
            };
            check_state(&next)?;
            Ok((Some(next), Value::Null))
        });
        // What is kept here is a help, never a reason for a run to fail: a state that cannot be written is left.
        let _ = tables.change_state(&kept_under(workflow), plan).await;
    }
}

/// `state` with `sightings` taken in; none when they change nothing kept.
fn learned(state: &Record, sightings: &[((String, String), Seen)], today: &str) -> Option<Record> {
    let mut next = state.clone();
    let mut any = false;
    for ((step, path), now) in sightings {
        let name = step.clone();
        let mut paths = match next.get(&name) {
            Some(Value::Record(paths)) => (**paths).clone(),
            _ => Record::new(),
        };
        let mut kept = paths.get(path).and_then(Entry::read).unwrap_or_default();
        if kept.learn(*now, today) {
            any = true;
            paths.insert(path.clone(), kept.value());
            next.insert(name, Value::record(paths));
        }
    }
    any.then_some(next)
}

/// `state` (what is kept of a workflow's answers) without what is kept of `step`'s answer - of every answer, with
/// no step - so its shape is learned again from the next run: what accepting a change does. None when nothing was
/// kept of it.
pub fn accept(state: &Record, step: Option<&str>) -> Option<Record> {
    let mut next = state.clone();
    let before = next.len();
    next.retain(|name, _| step.is_some_and(|step| name != step));
    (next.len() != before).then_some(next)
}

/// What `state` keeps of each answer's shape, as the API and the command line show it: for each step, each path
/// with whether it has settled, its kind, since when, and whether some run found it missing.
pub fn shown(state: &Record) -> Json {
    let mut steps = serde_json::Map::new();
    for (step, paths) in state {
        let Value::Record(paths) = paths else {
            continue;
        };
        let each: Vec<Json> = paths
            .iter()
            .filter_map(|(path, kept)| Some((path, Entry::read(kept)?)))
            .map(|(path, kept)| {
                json!({
                    "path": path, "kind": kept.kind, "since": kept.since,
                    "settled": !kept.missing && kept.runs >= SETTLE,
                    "sometimes_missing": kept.missing,
                })
            })
            .collect();
        steps.insert(step.clone(), Json::Array(each));
    }
    Json::Object(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_settles_and_then_its_absence_is_a_change() {
        let mut kept = Entry::default();
        for run in 1..=SETTLE {
            assert_eq!(kept.changed(Seen::Absent), None, "run {run}: still learning");
            assert!(kept.learn(Seen::Kind("number"), "2026-03-03"));
        }
        // Settled: the same again changes nothing kept.
        assert!(!kept.learn(Seen::Kind("number"), "2026-12-01"));
        assert_eq!(kept.since, "2026-03-03");
        assert_eq!(kept.changed(Seen::Absent).as_deref(), Some("number"));
        assert_eq!(kept.changed(Seen::Null).as_deref(), Some("number"));
        assert_eq!(kept.changed(Seen::Kind("text")).as_deref(), Some("number"));
        assert_eq!(kept.changed(Seen::Kind("number")), None);
        assert_eq!(kept.changed(Seen::NoItems), None);
    }

    #[test]
    fn a_path_missing_in_some_run_from_the_start_is_never_gone() {
        let mut kept = Entry::default();
        kept.learn(Seen::Kind("text"), "2026-03-03");
        kept.learn(Seen::Null, "2026-03-04");
        for _ in 0..SETTLE * 2 {
            kept.learn(Seen::Kind("text"), "2026-03-05");
        }
        assert_eq!(kept.changed(Seen::Absent), None);
        // Its kind had settled all the same.
        assert_eq!(kept.changed(Seen::Kind("number")).as_deref(), Some("text"));
    }

    #[test]
    fn a_kind_that_keeps_changing_while_learned_is_not_watched() {
        let mut kept = Entry::default();
        for kind in ["text", "number", "text", "number"] {
            kept.learn(Seen::Kind(kind), "2026-03-03");
        }
        for _ in 0..SETTLE * 2 {
            kept.learn(Seen::Kind("number"), "2026-03-03");
        }
        assert_eq!(kept.changed(Seen::Kind("text")), None);
    }

    #[test]
    fn what_is_kept_reads_back_and_accepting_takes_it_away() {
        let sightings = vec![
            (
                ("bank".to_owned(), "body.amount".to_owned()),
                Seen::Kind("number"),
            ),
            (("crm".to_owned(), "id".to_owned()), Seen::Kind("text")),
        ];
        let state = learned(&Record::new(), &sightings, "2026-03-03").unwrap_or_default();
        assert_eq!(
            entry(&state, "bank", "body.amount").map(|e| (e.runs, e.kind)),
            Some((1, "number".to_owned()))
        );
        assert_eq!(shown(&state)["bank"][0]["path"], "body.amount");
        let accepted = accept(&state, Some("bank")).unwrap_or_default();
        assert!(entry(&accepted, "bank", "body.amount").is_none());
        assert!(entry(&accepted, "crm", "id").is_some());
        assert!(accept(&accepted, Some("bank")).is_none());
        assert_eq!(accept(&state, None).map(|s| s.len()), Some(0));
        // It is kept beside the workflow's own state, under a name no workflow has.
        assert_eq!(kept_under("bank-feed"), "bank-feed.shape");
        assert!(is_kept_shape("bank-feed.shape") && !is_kept_shape("bank-feed"));
    }
}
