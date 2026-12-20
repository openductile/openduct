// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Replay of a kept run: the run's own input put through a version of the workflow again, with every step that
//! reaches outside answered from what the kept run recorded for it - nothing is sent, no model is asked - and what
//! came out compared with the kept run, step by step. It answers "would this version have done the same with that
//! record?" before the version meets a new one.
//!
//! What is answered from the recording, and what runs: a step that only works something out (set, a filter, a
//! branch, a loop, a switch, a built-in code step, list and date steps, a stop) runs again, on this version's
//! formulas; every other step - a request, an app's action, an AI step, an agent, a table, a file, a wait for a
//! person - gives the result the kept run recorded for it, in the order it recorded them. A step this version has
//! and the kept run did not is answered with its test-run stand-in, and said.
//!
//! A replay needs a run kept whole. Where an installation keeps no record values, or a workflow keeps only its
//! runs' steps or hides their values, there is nothing to replay, and it says so. Replaying stores nothing.
//!
//! **Keep this run as a case** ([`case_of`]) turns a kept run into a kept case: its input and its outside steps'
//! recorded results, masked as a request to a model is - e-mail addresses, phone numbers, keys and the like replaced
//! by placeholders - with how the run ended and whether it met its goal as what is expected.

use std::collections::BTreeMap;
use std::sync::Arc;

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::{Answers, Stand};
use crate::delivery::Failure;
use crate::model::{Kind, Step, Workflow};
use crate::run::{DryRun, Event};

/// Whether a step only works something out from what the run already holds: it runs again in a replay.
fn computes(kind: &Kind) -> bool {
    match kind {
        Kind::Set(_)
        | Kind::Where(_)
        | Kind::If { .. }
        | Kind::ForEach { .. }
        | Kind::Parallel(_)
        | Kind::Repeat(_)
        | Kind::Switch { .. }
        | Kind::Merge(_)
        | Kind::List(_)
        | Kind::Group(_)
        | Kind::DateTime(_)
        | Kind::Stop { .. }
        | Kind::Wait(_)
        | Kind::Data(_)
        | Kind::RunData(_)
        | Kind::Respond(_)
        | Kind::Lookup { .. } => true,
        // A code step on the built-in engine only computes; one on the machine's own Python or Node.js may not.
        Kind::Script { runtime, .. } => runtime.is_none(),
        _ => false,
    }
}

/// Each step of the workflow by name, with whether it only computes.
fn kinds(workflow: &Workflow) -> BTreeMap<String, bool> {
    let mut found = BTreeMap::new();
    crate::tables::wanted::walk(&workflow.steps, 0, &mut |step: &Step| {
        found.insert(step.name.clone(), computes(&step.kind));
    });
    found
}

/// Why `run` cannot be replayed, when it was kept without its values.
pub(crate) fn kept_whole(run: &Json) -> Result<(), String> {
    let why = match run.get("kept").and_then(Json::as_str) {
        Some("nothing") => "this installation keeps no record values",
        Some(_) => "its workflow keeps only its runs' steps",
        None if run.get("hidden") == Some(&Json::Bool(true)) => "its workflow hides its runs' values",
        None if !run.get("steps").is_some_and(Json::is_array) => "it is not a run as its history keeps it",
        None => return Ok(()),
    };
    Err(format!(
        "this run was kept without its values ({why}): there is nothing to replay. A replay needs a run kept whole"
    ))
}

/// The steps of a kept run in order: each one's name, result and error.
fn recorded(run: &Json) -> impl Iterator<Item = (&str, &Json, Option<&str>)> {
    run.get("steps")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|step| {
            Some((
                step.get("name")?.as_str()?,
                step.get("result").unwrap_or(&Json::Null),
                step.get("error").and_then(Json::as_str),
            ))
        })
}

/// The outside steps' results of `run`, by step, in the order the run recorded them.
fn outside_results(workflow: &Workflow, run: &Json) -> BTreeMap<String, Vec<(Json, Option<String>)>> {
    let kinds = kinds(workflow);
    let mut by_step: BTreeMap<String, Vec<(Json, Option<String>)>> = BTreeMap::new();
    for (name, result, error) in recorded(run) {
        if kinds.get(name) == Some(&false) {
            by_step
                .entry(name.to_owned())
                .or_default()
                .push((result.clone(), error.map(str::to_owned)));
        }
    }
    by_step
}

/// How one step came out in a replay, against the kept run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    /// It ran again and gave what it gave then.
    Same,
    /// It ran again and gave something else.
    Differs,
    /// It reaches outside: it gave what the kept run recorded for it.
    FromRecording,
    /// It reaches outside and the kept run has nothing for it: it gave its test-run stand-in.
    NotRecorded,
    /// It ran now and did not run then.
    New,
    /// It ran then and did not run now.
    Gone,
}

impl What {
    pub fn words(self) -> &'static str {
        match self {
            Self::Same => "same",
            Self::Differs => "differs",
            Self::FromRecording => "from the kept run",
            Self::NotRecorded => "not in the kept run",
            Self::New => "ran now, not then",
            Self::Gone => "ran then, not now",
        }
    }

    /// Whether this is a difference between the kept run and the replay.
    pub fn differs(self) -> bool {
        !matches!(self, Self::Same | Self::FromRecording)
    }
}

/// One step, compared.
#[derive(Debug, Clone)]
pub struct StepCompared {
    pub name: String,
    pub what: What,
    /// What differed, each in one line.
    pub detail: Vec<String>,
}

/// A replay, compared with the kept run.
#[derive(Debug, Clone)]
pub struct Replayed {
    pub steps: Vec<StepCompared>,
    /// How the run ended then, and now: `done`, `failed at tally: ...`.
    pub ended: (String, String),
    /// The goal's sentence then, and now.
    pub goal: (Option<String>, Option<String>),
    /// The replay's run, as a test run shows it.
    pub run: Json,
}

/// What of `was` is not the same in `now`, each difference one line beginning with where it is.
fn changes(at: &str, was: &Json, now: &Json, into: &mut Vec<String>) {
    use super::checks::{same, shown};
    if into.len() >= 20 {
        return;
    }
    match (was, now) {
        (Json::Object(a), Json::Object(b)) => {
            for (name, value) in a {
                match b.get(name) {
                    Some(have) => changes(&format!("{at}.{name}"), value, have, into),
                    None => into.push(format!("{at}.{name}: was {}, now not there", shown(value))),
                }
            }
            for (name, value) in b.iter().filter(|(name, _)| !a.contains_key(*name)) {
                into.push(format!("{at}.{name}: was not there, now {}", shown(value)));
            }
        }
        (Json::Array(a), Json::Array(b)) if a.len() == b.len() => {
            for (i, (value, have)) in a.iter().zip(b.iter()).enumerate() {
                changes(&format!("{at}[{i}]"), value, have, into);
            }
        }
        _ if same(was, now) => {}
        _ => into.push(format!("{at}: was {}, now {}", shown(was), shown(now))),
    }
}

fn ended(run: &Json) -> String {
    let text = |name: &str| run.get(name).and_then(Json::as_str);
    match (text("status").unwrap_or("unknown"), text("at"), text("error")) {
        (status, Some(at), Some(error)) => format!("{status} at {at}: {error}"),
        (status, Some(at), None) => format!("{status} at {at}"),
        (status, ..) => status.to_owned(),
    }
}

fn goal_says(run: &Json) -> Option<String> {
    run.pointer("/goal/says")
        .and_then(Json::as_str)
        .map(str::to_owned)
}

/// Replays `kept` (a run as its history keeps it, whole) through `workflow`: `base` are a test run's effects.
pub async fn replay(workflow: &Workflow, kept: &Json, base: &DryRun) -> Result<Replayed, String> {
    kept_whole(kept)?;
    let kinds = kinds(workflow);
    let mut answers = Answers::default();
    for (step, results) in outside_results(workflow, kept) {
        let stands = results
            .into_iter()
            .map(|(result, error)| match error {
                Some(error) => Stand::Fails(error, Failure::from_json(&result).map(|f| f.delivery)),
                None => Stand::Gives(Value::from_json(&result)),
            })
            .collect();
        answers.stands_in_order(&step, stands);
    }
    let details = match kept.get("trigger") {
        Some(Json::Object(details)) => Json::Object(details.clone()),
        _ => json!({ "trigger": "test" }),
    };
    let event = Event {
        value: Value::from_json(kept.get("event").unwrap_or(&Json::Null)),
        details: Value::from_json(&details),
    };
    let effects = DryRun {
        answers: Some(Arc::new(answers)),
        ..base.clone()
    };
    let run = crate::run::run(workflow, &event, &effects).await.to_json();

    // Step by step: the n-th time a step ran now against the n-th time it ran then.
    let mut then: BTreeMap<&str, Vec<&Json>> = BTreeMap::new();
    for (name, result, _) in recorded(kept) {
        then.entry(name).or_default().push(result);
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut steps = Vec::new();
    for (name, result, error) in recorded(&run) {
        let nth = seen.entry(name.to_owned()).or_insert(0);
        let was = then.get(name).and_then(|all| all.get(*nth)).copied();
        *nth += 1;
        let computes = kinds.get(name).copied().unwrap_or(true);
        let mut detail = Vec::new();
        let what = match (was, computes) {
            (Some(was), true) => {
                changes(name, was, result, &mut detail);
                if detail.is_empty() {
                    What::Same
                } else {
                    What::Differs
                }
            }
            // The recording ran out for it: it ran more often now than then.
            (Some(_) | None, false)
                if error.is_some_and(|e| e.starts_with("the recording has no more answers")) =>
            {
                detail.push(format!("{name}: it ran more often than in the kept run"));
                What::New
            }
            (Some(_), false) => What::FromRecording,
            (None, true) => What::New,
            (None, false) => {
                detail.push(format!("{name}: answered with its test stand-in"));
                What::NotRecorded
            }
        };
        steps.push(StepCompared {
            name: name.to_owned(),
            what,
            detail,
        });
    }
    for (name, all) in &then {
        let ran = seen.get(*name).copied().unwrap_or(0);
        for _ in ran..all.len() {
            steps.push(StepCompared {
                name: (*name).to_owned(),
                what: What::Gone,
                detail: Vec::new(),
            });
        }
    }
    Ok(Replayed {
        steps,
        ended: (ended(kept), ended(&run)),
        goal: (goal_says(kept), goal_says(&run)),
        run,
    })
}

impl Replayed {
    /// Whether this version did with the record what the kept run did: every step that ran again gave the same,
    /// the same steps ran, and the run ended the same way with the same goal.
    pub fn same(&self) -> bool {
        self.steps.iter().all(|s| !s.what.differs())
            && self.ended.0 == self.ended.1
            && self.goal.0 == self.goal.1
    }

    fn count(&self, what: What) -> usize {
        self.steps.iter().filter(|s| s.what == what).count()
    }

    /// The one line that says it.
    pub fn says(&self) -> String {
        let differing = self.steps.iter().filter(|s| s.what.differs()).count();
        let counts = format!(
            "{} step(s) the same, {} answered from the kept run, {differing} different",
            self.count(What::Same),
            self.count(What::FromRecording),
        );
        if self.same() {
            format!("This version does the same with this record: {counts}.")
        } else {
            format!("This version does not do the same with this record: {counts}.")
        }
    }

    /// A plain table: each step, how it came out, what differed; then how the run ended and its goal, then and now.
    pub fn table(&self) -> String {
        let width = self.steps.iter().map(|s| s.name.len()).max().unwrap_or(4).max(4);
        let mut out = format!("{:width$}  {:19}  what differed\n", "step", "replay");
        for step in &self.steps {
            let mut detail = step.detail.iter();
            let line = format!(
                "{:width$}  {:19}  {}",
                step.name,
                step.what.words(),
                detail.next().map_or("", String::as_str)
            );
            out.push_str(line.trim_end());
            out.push('\n');
            for more in detail {
                out.push_str(&format!("{:width$}  {:19}  {more}\n", "", ""));
            }
        }
        if self.ended.0 == self.ended.1 {
            out.push_str(&format!("The run ended {} then and now.\n", self.ended.0));
        } else {
            out.push_str(&format!(
                "The run ended {} then; now {}.\n",
                self.ended.0, self.ended.1
            ));
        }
        match (&self.goal.0, &self.goal.1) {
            (None, None) => {}
            (was, now) if was == now => out.push_str(&format!(
                "Goal then and now: {}.\n",
                now.as_deref().unwrap_or("-")
            )),
            (was, now) => out.push_str(&format!(
                "Goal then: {}. Now: {}.\n",
                was.as_deref().unwrap_or("not measured"),
                now.as_deref().unwrap_or("not measured")
            )),
        }
        out.push_str(&self.says());
        out.push('\n');
        out
    }

    pub fn to_json(&self) -> Json {
        json!({
            "same": self.same(),
            "says": self.says(),
            "steps": self.steps.iter().map(|s| json!({ "step": s.name, "replay": s.what.words(), "differs": s.what.differs(), "detail": s.detail })).collect::<Vec<_>>(),
            "ended": { "then": self.ended.0, "now": self.ended.1 },
            "goal": { "then": self.goal.0, "now": self.goal.1 },
            "stored": STORED,
        })
    }
}

/// What a replay keeps: said with every one.
pub const STORED: &str = "Nothing was sent and nothing is stored: outside steps were answered from the kept run, and the replay is not kept.";

/// What keeping a run as a case stores: said when it is done.
pub const CASE_STORES: &str = "The case holds the run's input and its outside steps' results, masked as a request to a model is, in the workflow from this version on - until the case is taken out.";

/// The kept run `kept` as a case called `name`: its input, its outside steps' results in order (`recorded`), and how
/// it ended and whether it met its goal as what is expected - every value masked as a request to a model is.
pub fn case_of(workflow: &Workflow, kept: &Json, name: &str) -> Result<Json, String> {
    kept_whole(kept)?;
    if !super::name_ok(name) {
        return Err(format!(
            "a case's name is letters, digits, '-' and '_', at most 64: {name:?}"
        ));
    }
    let mut case = Map::new();
    case.insert("name".to_owned(), json!(name));
    case.insert(
        "input".to_owned(),
        kept.get("event").cloned().unwrap_or(Json::Null),
    );
    let mut recorded = Map::new();
    let mut fails = Map::new();
    for (step, results) in outside_results(workflow, kept) {
        // A step that failed for good in the kept run fails in the case, in the same words - and, when its request
        // was not sent, was answered, or may have arrived, as that.
        if let Some((result, Some(error))) = results.last() {
            let failed = match Failure::from_json(result) {
                Some(f) => match f.delivery.status() {
                    Some(status) => json!({ "error": error, "kind": f.delivery.word(), "status": status }),
                    None => json!({ "error": error, "kind": f.delivery.word() }),
                },
                None => json!(error),
            };
            fails.insert(step.clone(), failed);
            continue;
        }
        recorded.insert(
            step,
            Json::Array(results.into_iter().map(|(result, _)| result).collect()),
        );
    }
    if !recorded.is_empty() {
        case.insert("recorded".to_owned(), Json::Object(recorded));
    }
    if !fails.is_empty() {
        case.insert("fails".to_owned(), Json::Object(fails));
    }
    let mut expect = Map::new();
    let status = kept.get("status").and_then(Json::as_str).unwrap_or("done");
    if !matches!(status, "done" | "skipped" | "failed") {
        return Err(format!(
            "this run is {status}: a run is kept as a case once it has ended"
        ));
    }
    expect.insert("ends".to_owned(), json!(status));
    if let Some(goal) = kept.pointer("/goal/status").filter(|s| s.is_string()) {
        expect.insert("goal".to_owned(), goal.clone());
    }
    case.insert("expect".to_owned(), Json::Object(expect));
    let mut case = Json::Object(case);
    // Masked as a request to a model is: what has the shape of personal data or a secret becomes a placeholder.
    let mut masker = crate::masking::Masker::new();
    for part in ["input", "recorded", "fails"] {
        if let Some(values) = case.get_mut(part) {
            masker.mask_json(values);
        }
    }
    if case.to_string().len() > super::MAX_SIZE {
        return Err(format!(
            "this run holds more than a case may ({} KiB): keep a smaller run, or write the case by hand",
            super::MAX_SIZE / 1024
        ));
    }
    // It reads as a case, and names only steps the workflow has.
    let read = super::Case::read(None, &case)?;
    super::check(&workflow.steps, std::slice::from_ref(&read))?;
    Ok(case)
}
