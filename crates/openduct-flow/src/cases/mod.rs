// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Kept cases: inputs a workflow is tried on before it is trusted, each with what is expected of it. A case is a
//! test run - nothing is sent and no model is asked - so a set of cases proves the workflow's fixed steps (its
//! formulas, branches, loops, code and the goal's measure), not a model's judgement.
//!
//! ```yaml
//! input: { scheduled_at: "2026-12-01T07:00:00Z" }   # what starts the run; the workflow's own sample when left out
//! answers:                                          # what a step gives in this case, in place of its stand-in
//!   invoices: { status: 200, body: { invoices: [] } }
//! fails:                                            # a step that fails in this case, in these words
//!   payments: the bank feed timed out
//!   post: { error: no answer in time, kind: may_have_arrived }   # and its request may have arrived
//! expect:                                           # left out, or `finishes`: the run ends well
//!   ends: done                                      # done, skipped or failed
//!   goal: met                                       # met, missed or not_measured
//!   steps:
//!     tally: { paid: 2, invoices: 6 }               # fields a named step's result must have
//! checks:                                           # comparisons on what a step gave (see [`checks`])
//!   told: { field: text, contains: "2 of 6" }
//! recorded:                                         # what a kept run's step gave each time it ran, in order
//!   charge: [{ status: 200, body: { paid: true } }]
//! turns:                                            # an agent step's recorded turns: its loop runs on them
//!   helper:
//!     - calls: [{ tool: order_status, args: { id: "1182" } }]
//!     - says: Order 1182 was sent on Monday.
//! ```
//!
//! A case may play a conversation instead of one input: `conversation` is the messages, each a run in turn, an
//! `intake` step's record held from one to the next (and its model's recorded answers, in `turns`, used one for each
//! message it reads). `expect` and `checks` are of the last message's run; an earlier one that fails is said.
//!
//! A case lives in a file of a folder beside the workflow's file (`<workflow>.cases/<name>.yaml`) or in the workflow
//! itself (`cases:`, a list, each with a `name`), where it is versioned with the workflow.

use std::collections::BTreeMap;

use openduct_expr::Value;
use serde_json::{Map, Value as Json};

use crate::model::{Step, Workflow};
use crate::run::{DryRun, Event};
use crate::runs::goal::Status;

pub mod answers; // what a case's steps give in place of running
pub mod checks; // checks in code on what a step gave
pub mod compare; // two versions on the same cases
pub mod models; // the same cases, another model
pub mod replay; // a kept run put through a version again, and kept as a case

pub use answers::{Answers, Stand};

/// The most cases a workflow carries in itself, and their size in all, in bytes as JSON.
pub const MAX_CASES: usize = 50;
pub const MAX_SIZE: usize = 256 * 1024;
/// The settings a case takes.
const SETTINGS: &[&str] = &[
    "name",
    "input",
    "answers",
    "fails",
    "expect",
    "checks",
    "models",
    "turns",
    "recorded",
    "conversation",
];
/// The most messages a case's conversation plays.
pub const MAX_CONVERSATION: usize = 50;

/// How a case's run is expected to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ends {
    #[default]
    Done,
    Skipped,
    Failed,
}

impl Ends {
    fn word(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Skipped => "skipped",
            Self::Failed => "failed",
        }
    }
}

/// What is expected of a case's run.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Expect {
    pub ends: Ends,
    pub goal: Option<Status>,
    /// Fields named steps' results must have: each step's name, and the fields.
    pub steps: Vec<(String, Json)>,
}

/// One kept case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    pub name: String,
    /// What starts the run; the workflow's own sample when none.
    pub input: Option<Json>,
    /// What a named step gives, in place of its test-run stand-in.
    pub answers: BTreeMap<String, Json>,
    /// A named step that fails, and why.
    pub fails: BTreeMap<String, String>,
    /// What a step that fails sent came to, where the case says: not sent, answered, or may have arrived.
    pub fails_as: BTreeMap<String, crate::delivery::Delivery>,
    pub expect: Expect,
    /// Checks in code on what a step gave - an AI step's answer above all - by the step's name.
    pub checks: Vec<(String, checks::Check)>,
    /// Answers recorded for one model: by the model's name, what the AI steps gave when that model was asked. A
    /// model-swap check on recorded answers reads them ([`models`]).
    pub models: BTreeMap<String, BTreeMap<String, Json>>,
    /// The model's recorded turns for an agent step, by the step's name: the agent's loop, tools and limits run for
    /// real on them, and no model is asked ([`crate::agent::recorded`]).
    pub turns: BTreeMap<String, Vec<crate::agent::recorded::Turn>>,
    /// What a kept run recorded for a step each time it ran, in order: a case made from a run ([`replay`]).
    pub recorded: BTreeMap<String, Vec<Json>>,
    /// A conversation played in place of one input: each message's input, in order ([`crate::intake`]).
    pub conversation: Vec<Json>,
}

/// A case's name: letters, digits, `-` and `_`, at most 64.
pub fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Case {
    /// Reads a case from its file's text (YAML or JSON), named by its file.
    pub fn parse(name: &str, text: &str) -> Result<Self, String> {
        let json = crate::yaml::to_json(text).map_err(|e| format!("case {name}: {e}"))?;
        Self::read(Some(name), &json)
    }

    /// Reads a case; `name` is its file's when it is one, else its own `name`.
    pub fn read(name: Option<&str>, source: &Json) -> Result<Self, String> {
        let s = source
            .as_object()
            .ok_or("a case: input, and what is expected of its run (expect)")?;
        let name = name
            .or_else(|| s.get("name").and_then(Json::as_str))
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();
        if !name_ok(&name) {
            return Err(format!(
                "a case's name is letters, digits, '-' and '_', at most 64: {name:?}"
            ));
        }
        let at = format!("case {name}");
        if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}: {k} is not a setting of a case ({})",
                SETTINGS.join(", ")
            ));
        }
        let by_step = |setting: &str| -> Result<Map<String, Json>, String> {
            match s.get(setting) {
                None | Some(Json::Null) => Ok(Map::new()),
                Some(Json::Object(m)) => Ok(m.clone()),
                Some(_) => Err(format!("{at}: {setting}: steps by name, each with its value")),
            }
        };
        let answers = by_step("answers")?.into_iter().collect();
        let (mut fails, mut fails_as) = (BTreeMap::new(), BTreeMap::new());
        for (step, given) in by_step("fails")? {
            let (why, kind) = failing(&given, &format!("{at}: fails.{step}"))?;
            if let Some(kind) = kind {
                fails_as.insert(step.clone(), kind);
            }
            fails.insert(step, why);
        }
        let mut checks = Vec::new();
        for (step, check) in by_step("checks")? {
            for one in checks::Check::read_all(&check, &format!("{at}: checks.{step}"))? {
                checks.push((step.clone(), one));
            }
        }
        let mut models = BTreeMap::new();
        for (model, recorded) in by_step("models")? {
            let wrong =
                || format!("{at}: models.{model}: answers: what the AI steps gave for this model, by step");
            let recorded = recorded.as_object().ok_or_else(wrong)?;
            if recorded.keys().any(|k| k != "answers") {
                return Err(wrong());
            }
            let answers = match recorded.get("answers") {
                Some(Json::Object(answers)) => answers.clone().into_iter().collect(),
                _ => return Err(wrong()),
            };
            models.insert(model, answers);
        }
        let mut turns = BTreeMap::new();
        for (step, recorded) in by_step("turns")? {
            turns.insert(
                step.clone(),
                crate::agent::recorded::read(&recorded, &format!("{at}: turns.{step}"))?,
            );
        }
        let mut recorded = BTreeMap::new();
        for (step, results) in by_step("recorded")? {
            let results = results.as_array().filter(|r| !r.is_empty()).ok_or_else(|| {
                format!("{at}: recorded.{step}: what the step gave each time it ran, a list")
            })?;
            recorded.insert(step, results.clone());
        }
        let conversation = match s.get("conversation") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(list)) if !list.is_empty() && list.len() <= MAX_CONVERSATION => list.clone(),
            Some(_) => {
                return Err(format!(
                    "{at}: conversation: the messages it plays, in order - 1 to {MAX_CONVERSATION}, each what starts a run"
                ));
            }
        };
        if !conversation.is_empty() && s.get("input").is_some_and(|i| !i.is_null()) {
            return Err(format!(
                "{at}: input or conversation: a conversation's messages are each a run's input"
            ));
        }
        Ok(Self {
            name,
            models,
            turns,
            recorded,
            conversation,
            input: s.get("input").filter(|v| !v.is_null()).cloned(),
            answers,
            fails,
            fails_as,
            expect: expect(s.get("expect"), &at)?,
            checks,
        })
    }

    /// The steps it names, each with the setting that names it.
    fn named(&self) -> impl Iterator<Item = (&'static str, &str)> {
        (self.answers.keys().map(|s| ("answers", s.as_str())))
            .chain(self.fails.keys().map(|s| ("fails", s.as_str())))
            .chain(
                self.expect
                    .steps
                    .iter()
                    .map(|(s, _)| ("expect.steps", s.as_str())),
            )
            .chain(self.checks.iter().map(|(s, _)| ("checks", s.as_str())))
            .chain(
                self.models
                    .values()
                    .flat_map(|answers| answers.keys().map(|s| ("models", s.as_str()))),
            )
            .chain(self.turns.keys().map(|s| ("turns", s.as_str())))
            .chain(self.recorded.keys().map(|s| ("recorded", s.as_str())))
    }
}

/// A step a case makes fail: in words (`no answer in time`), or with what its request came to too
/// (`{error: no answer in time, kind: may_have_arrived}`; `kind: answered` with its `status`).
fn failing(given: &Json, at: &str) -> Result<(String, Option<crate::delivery::Delivery>), String> {
    let words = |w: Option<&Json>| {
        w.and_then(Json::as_str)
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .map(str::to_owned)
    };
    if let Some(why) = words(Some(given)) {
        return Ok((why, None));
    }
    let wrong = || {
        format!(
            "{at}: why the step fails, in words - or {{error, kind, status}}, kind not_sent, answered (with its \
             status) or may_have_arrived"
        )
    };
    let fields = given.as_object().ok_or_else(wrong)?;
    if fields
        .keys()
        .any(|k| !matches!(k.as_str(), "error" | "kind" | "status"))
    {
        return Err(wrong());
    }
    let why = words(fields.get("error")).ok_or_else(wrong)?;
    let status = match fields.get("status") {
        None => None,
        Some(s) => Some(
            s.as_u64()
                .and_then(|s| u16::try_from(s).ok())
                .filter(|s| (100..=599).contains(s))
                .ok_or_else(wrong)?,
        ),
    };
    let kind = match fields.get("kind").and_then(Json::as_str) {
        None | Some("failed") => None,
        Some(k) => Some(crate::delivery::Delivery::of_word(k, status).ok_or_else(wrong)?),
    };
    Ok((why, kind))
}

fn expect(source: Option<&Json>, at: &str) -> Result<Expect, String> {
    let s = match source {
        None | Some(Json::Null) => return Ok(Expect::default()),
        Some(Json::String(word)) if word.trim() == "finishes" => return Ok(Expect::default()),
        Some(Json::Object(s)) => s,
        Some(_) => {
            return Err(format!(
                "{at}: expect: finishes, or what is expected - ends, goal, steps"
            ));
        }
    };
    if let Some(k) = s
        .keys()
        .find(|k| !["ends", "goal", "steps"].contains(&k.as_str()))
    {
        return Err(format!(
            "{at}: expect.{k}: not expected of a run (ends, goal, steps)"
        ));
    }
    let ends = match s.get("ends").and_then(Json::as_str).map(str::trim) {
        None if s.get("ends").is_none_or(Json::is_null) => Ends::Done,
        Some("done") => Ends::Done,
        Some("skipped") => Ends::Skipped,
        Some("failed") => Ends::Failed,
        _ => return Err(format!("{at}: expect.ends: done, skipped or failed")),
    };
    let goal = match s.get("goal").and_then(Json::as_str).map(str::trim) {
        None if s.get("goal").is_none_or(Json::is_null) => None,
        Some("met") => Some(Status::Met),
        Some("missed") => Some(Status::Missed),
        Some("not_measured") => Some(Status::NotMeasured),
        _ => return Err(format!("{at}: expect.goal: met, missed or not_measured")),
    };
    let steps = match s.get("steps") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Object(m)) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Some(_) => {
            return Err(format!(
                "{at}: expect.steps: steps by name, each with the fields expected"
            ));
        }
    };
    Ok(Expect { ends, goal, steps })
}

/// Reads the cases a workflow carries in itself (`cases:`).
pub(crate) fn read_all(setting: Option<&Json>) -> Result<Vec<Case>, String> {
    let list = match setting {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Array(list)) => list,
        Some(_) => return Err("cases: a list of cases, each with a name".to_owned()),
    };
    if list.len() > MAX_CASES {
        return Err(format!(
            "cases: at most {MAX_CASES} in a workflow; keep more as files beside it"
        ));
    }
    if setting.is_some_and(|s| s.to_string().len() > MAX_SIZE) {
        return Err(format!(
            "cases: at most {} KiB in a workflow; keep larger ones as files beside it",
            MAX_SIZE / 1024
        ));
    }
    let mut cases: Vec<Case> = Vec::new();
    for one in list {
        let case = Case::read(None, one).map_err(|e| format!("cases: {e}"))?;
        if cases.iter().any(|c| c.name == case.name) {
            return Err(format!("cases: two cases are called {}", case.name));
        }
        cases.push(case);
    }
    Ok(cases)
}

/// Every step's name, in branches and loops too.
fn step_names(steps: &[Step]) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    crate::tables::wanted::walk(steps, 0, &mut |step| {
        names.insert(step.name.clone());
    });
    names
}

/// Whether every step `cases` name is a step of the workflow: a case that names another is a mistake said early.
pub fn check(steps: &[Step], cases: &[Case]) -> Result<(), String> {
    if cases.is_empty() {
        return Ok(());
    }
    let names = step_names(steps);
    for case in cases {
        if let Some((setting, step)) = case.named().find(|(_, step)| !names.contains(*step)) {
            return Err(format!(
                "case {}: {setting} names the step {step}, and the workflow has no step called that",
                case.name
            ));
        }
    }
    Ok(())
}

/// How one case's run came out.
#[derive(Debug, Clone)]
pub struct CaseRun {
    pub name: String,
    pub passed: bool,
    /// What differed from what was expected, each in one line.
    pub differed: Vec<String>,
    /// The run, as a test run shows it.
    pub run: Json,
    pub goal: Option<crate::runs::goal::Measured>,
}

impl CaseRun {
    /// As the API gives it: the case, whether it passed, what differed, and the goal's sentence.
    pub fn to_json(&self) -> Json {
        serde_json::json!({
            "case": self.name,
            "passed": self.passed,
            "differed": self.differed,
            "goal": self.goal.as_ref().map(crate::runs::goal::Measured::to_json),
        })
    }
}

/// What is said wherever cases' results are shown: what they prove, and what they do not.
pub const PROVES: &str = "Cases run on stand-ins: nothing is sent and no model is asked. They prove the workflow's fixed steps, not a model's judgement.";

/// Runs `case` on `workflow` as a test run: `base` with the case's answers in place of its steps' stand-ins.
/// `sample` is the workflow's own, for a case with no input.
pub async fn run_case(workflow: &Workflow, case: &Case, base: &DryRun, sample: Option<&Json>) -> CaseRun {
    let effects = DryRun {
        answers: Some(std::sync::Arc::new(Answers::of_case(case))),
        ..base.clone()
    };
    run_with(workflow, case, &effects, sample).await
}

/// Runs `case` on `workflow` with `effects` as they are - the case's answers already in them, or not - and holds the
/// run to what the case expects. A conversation's messages but the last run first, in order, on the same effects: one
/// that fails is said.
pub async fn run_with(
    workflow: &Workflow,
    case: &Case,
    effects: &dyn crate::run::Effects,
    sample: Option<&Json>,
) -> CaseRun {
    let inputs: Vec<&Json> = if case.conversation.is_empty() {
        case.input.as_ref().or(sample).into_iter().collect()
    } else {
        case.conversation.iter().collect()
    };
    let event = |input: &Json| Event {
        value: Value::from_json(input),
        details: Value::from_json(&serde_json::json!({ "trigger": "test", "case": case.name })),
    };
    let mut differed = Vec::new();
    for (n, input) in inputs.iter().enumerate().take(inputs.len().saturating_sub(1)) {
        // Boxed: a run's future is large, and a second one held in this one would double it on the caller's stack.
        let run = Box::pin(crate::run::run(workflow, &event(input), effects))
            .await
            .to_json();
        let text = |name: &str| run.get(name).and_then(Json::as_str);
        // A message whose run ends at a filter is a conversation going on: only a failed one is said.
        if let Some(ended) = text("status").filter(|s| *s == "failed") {
            let why = text("error")
                .map(|e| format!(" at {}: {e}", text("at").unwrap_or("a step")))
                .unwrap_or_default();
            differed.push(format!(
                "message {} of {}: the run ended {ended}{why}",
                n + 1,
                inputs.len()
            ));
        }
    }
    let Some(input) = inputs.last().copied() else {
        return CaseRun {
            name: case.name.clone(),
            passed: false,
            differed: vec!["it has no input, and the workflow has no sample to run it on".to_owned()],
            run: Json::Null,
            goal: None,
        };
    };
    let record = crate::run::run(workflow, &event(input), effects).await;
    let run = record.to_json();
    let text = |name: &str| run.get(name).and_then(Json::as_str);
    let ended = text("status").unwrap_or_default();
    if ended != case.expect.ends.word() {
        let why = text("error")
            .map(|e| format!(" at {}: {e}", text("at").unwrap_or("a step")))
            .unwrap_or_default();
        differed.push(format!(
            "expected the run to end {}, it ended {ended}{why}",
            case.expect.ends.word()
        ));
    }
    if let Some(expected) = case.expect.goal {
        match &record.goal {
            Some(goal) if goal.status == expected => {}
            Some(goal) => differed.push(format!(
                "expected the goal {}, it was {}",
                expected.word(),
                goal.says
            )),
            None if workflow.runs.goal.is_none() => {
                differed.push(format!(
                    "expected the goal {}, and the workflow has no goal",
                    expected.word()
                ));
            }
            None => differed.push(format!(
                "expected the goal {}, and the run did not end well, so it was not measured",
                expected.word()
            )),
        }
    }
    for (step, fields) in &case.expect.steps {
        match result_of(&run, step) {
            Some(got) => compare::differences(step, fields, got, &mut differed),
            None => differed.push(format!("{step}: the step did not run")),
        }
    }
    for (step, check) in &case.checks {
        match result_of(&run, step) {
            Some(got) => differed.extend(check.holds(step, got).err()),
            None => differed.push(format!("{step}: the step did not run")),
        }
    }
    CaseRun {
        name: case.name.clone(),
        passed: differed.is_empty(),
        differed,
        run,
        goal: record.goal,
    }
}

/// What the step called `step` gave in `run` (the last time it ran, in a loop).
pub(crate) fn result_of<'r>(run: &'r Json, step: &str) -> Option<&'r Json> {
    run.get("steps")
        .and_then(Json::as_array)
        .and_then(|steps| {
            steps
                .iter()
                .rev()
                .find(|s| s.get("name").and_then(Json::as_str) == Some(step))
        })
        .and_then(|s| s.get("result"))
}

/// Runs every case, in the order given.
pub async fn run_all(
    workflow: &Workflow,
    cases: &[Case],
    base: &DryRun,
    sample: Option<&Json>,
) -> Vec<CaseRun> {
    let mut runs = Vec::new();
    for case in cases {
        runs.push(run_case(workflow, case, base, sample).await);
    }
    runs
}

/// The cases' results as a plain table: case, passed or failed, what differed.
pub fn table(runs: &[CaseRun]) -> String {
    let width = runs.iter().map(|r| r.name.len()).max().unwrap_or(4).max(4);
    let mut out = format!("{:width$}  result  what differed\n", "case");
    for run in runs {
        let result = if run.passed { "passed" } else { "failed" };
        let mut differed = run.differed.iter();
        let line = format!(
            "{:width$}  {result}  {}",
            run.name,
            differed.next().map_or("", String::as_str)
        );
        out.push_str(line.trim_end());
        out.push('\n');
        for more in differed {
            out.push_str(&format!("{:width$}          {more}\n", ""));
        }
    }
    let passed = runs.iter().filter(|r| r.passed).count();
    out.push_str(&format!(
        "{passed} of {} case{} passed.\n",
        runs.len(),
        if runs.len() == 1 { "" } else { "s" }
    ));
    out
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod agent_tests;

#[cfg(test)]
mod replay_tests;
