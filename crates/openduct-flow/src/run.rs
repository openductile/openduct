// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One run of a workflow, for one event: its steps in order, each step's result kept as `steps.<name>` for the
//! steps after it, retried as its settings say, and every step's result and time recorded for the run's history.
//!
//! Steps that reach outside - an HTTP call, a message to a topic - go through [`Effects`]; a test run (the studio's
//! Test button, `openduct workflow test`) uses effects that only say what they would have sent.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use openduct_expr::{Env, Record, Value};
use serde_json::{Value as Json, json};

use crate::model::{Kind, Step, Tree, Workflow};

/// The most items a `for_each` goes through.
pub const MAX_ITEMS: usize = 10_000;
/// The most steps one run takes, loops counted.
pub(crate) const MAX_RUN_STEPS: usize = 100_000;
/// The largest result a step keeps, in bytes as JSON; a larger one is an error.
pub const MAX_RESULT: usize = 4 * 1024 * 1024;
/// How deep workflows run one inside another.
const MAX_DEPTH: u64 = 4;

/// How deep inside other workflows this run is.
fn depth_of(details: &Value) -> u64 {
    match details {
        Value::Record(r) => r
            .get("depth")
            .and_then(|d| crate::template::as_text(d).parse().ok())
            .unwrap_or(0),
        _ => 0,
    }
}

/// How long a run may take.
pub(crate) const MAX_RUN: Duration = Duration::from_secs(3 * 3600);

/// What started a run: the event's value, and its details (`trigger`: what kind, when, from where).
#[derive(Debug, Clone)]
pub struct Event {
    pub value: Value,
    pub details: Value,
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// A `where` was false: the run had nothing to do.
    Skipped {
        at: String,
    },
    /// A step failed at its last try: the event is set aside, to run again once the cause is fixed.
    Failed {
        at: String,
        error: String,
    },
    /// The run stopped at a step that waits - a form, an approval, a call, a time - to go on when it comes.
    Waiting {
        at: String,
        waiting: Box<crate::waits::Waiting>,
    },
}

/// What one step did.
#[derive(Debug, Clone)]
pub struct StepRecord {
    pub name: String,
    pub kind: &'static str,
    pub attempts: u32,
    pub ms: u64,
    pub result: Value,
    pub error: Option<String>,
    /// What a script step logged (`console.log`, `print`).
    pub logs: Vec<String>,
    /// What a test run says beside the result: a sample answer and the request not sent (`sample`, `request`), or a
    /// table not made yet (`note`).
    pub test: Option<Value>,
    /// When it ended, in nanoseconds since 1970; 0 for a step taken as it was from before a wait.
    pub ended: u128,
    /// The loop it ran inside, by its place among the run's records.
    pub parent: Option<usize>,
    /// How many values of each kind its model calls had masked (`email`, `secret`, ...), summed over its calls:
    /// counts only, never a value ([`crate::masking`]).
    pub masked: std::collections::BTreeMap<&'static str, u64>,
    /// Where in the run it ran: the items of the loops and the branches it was in (`each:3`, `both:prices/each:0`);
    /// empty for a step of the run's own.
    pub place: String,
    /// A fingerprint of its settings when it ran ([`crate::model::StepMore`]).
    pub print: String,
    /// The step it undid, for a step of an `undo`.
    pub undo_of: Option<String>,
    /// Whether the run's journal has it: written, or taken from it.
    pub(crate) journaled: bool,
}

/// A run, as its history keeps it.
#[derive(Debug, Clone)]
pub struct RunRecord {
    pub outcome: Outcome,
    pub steps: Vec<StepRecord>,
    pub ms: u64,
    /// The trace the run is in.
    pub trace: Option<crate::traces::Trace>,
    /// The data sets it read and wrote.
    pub lineage: crate::lineage::Lineage,
    /// The workflow's goal, measured: only for a run that ended well, of a workflow that has one.
    pub goal: Option<crate::runs::goal::Measured>,
}

impl RunRecord {
    pub fn to_json(&self) -> Json {
        let (status, at, error) = match &self.outcome {
            Outcome::Done => ("done", None, None),
            Outcome::Skipped { at } => ("skipped", Some(at.clone()), None),
            Outcome::Failed { at, error } => ("failed", Some(at.clone()), Some(error.clone())),
            // forms-and-resume
            Outcome::Waiting { at, .. } => ("waiting", Some(at.clone()), None),
        };
        let steps: Vec<Json> = self
            .steps
            .iter()
            .map(|s| {
                let mut step = json!({
                    "name": s.name, "kind": s.kind, "attempts": s.attempts, "ms": s.ms,
                    "result": serde_json::from_str::<Json>(&s.result.to_json()).unwrap_or(Json::Null),
                    "error": s.error,
                });
                if let (false, Some(fields)) = (s.logs.is_empty(), step.as_object_mut()) {
                    fields.insert("logs".to_owned(), json!(s.logs));
                }
                if let (false, Some(fields)) = (s.masked.is_empty(), step.as_object_mut()) {
                    fields.insert("masked".to_owned(), json!(s.masked));
                }
                // run again from the failed step: where each step ran, and its settings' fingerprint.
                if let Some(fields) = step.as_object_mut() {
                    if !s.place.is_empty() {
                        fields.insert("place".to_owned(), json!(s.place));
                    }
                    if !s.print.is_empty() {
                        fields.insert("print".to_owned(), json!(s.print));
                    }
                    if let Some(of) = &s.undo_of {
                        fields.insert("undo_of".to_owned(), json!(of));
                    }
                }
                // test runs: what is said beside the result.
                let said = s
                    .test
                    .as_ref()
                    .and_then(|t| serde_json::from_str::<Json>(&t.to_json()).ok());
                if let (Some(Json::Object(said)), Some(fields)) = (said, step.as_object_mut()) {
                    fields.extend(said);
                }
                step
            })
            .collect();
        let mut out = json!({ "status": status, "at": at, "error": error, "ms": self.ms, "steps": steps });
        // a run's own data, saved by its run_data steps
        if let (Some(data), Some(fields)) = (
            crate::runs::data::of(self.steps.iter().map(|s| (s.kind, &s.result))),
            out.as_object_mut(),
        ) {
            fields.insert("data".to_owned(), data);
        }
        if let (Some(goal), Some(fields)) = (&self.goal, out.as_object_mut()) {
            fields.insert("goal".to_owned(), goal.to_json());
        }
        // forms-and-resume: what a run that waits waits for.
        if let (Outcome::Waiting { waiting, .. }, Some(fields)) = (&self.outcome, out.as_object_mut()) {
            let mut shown = json!({ "step": waiting.step, "kind": waiting.kind, "until": waiting.until, "since": waiting.since });
            if let (Some(q), Some(s)) = (waiting.question(), shown.as_object_mut()) {
                s.insert("question".to_owned(), json!(q)); // chat during a run
            }
            fields.insert("waiting".to_owned(), shown);
        }
        out
    }
}

/// Where a run went: on to the next step, out at a `where`, or to its end.
type Going<'a> = Pin<Box<dyn Future<Output = Result<Flow, (String, String)>> + Send + 'a>>;

mod agent; // AI agents
mod ai_app; // the ai and embed steps
mod ai_steps; // more AI steps
mod child; // another workflow run by a step
mod compare; // data steps
mod data; // data steps
pub(crate) mod defined;
mod extra; // steps in modules of their own
mod http; // the http step
mod respond; // the respond step
pub(crate) use http::form_encode;
mod kind_name;
mod loops;
mod masked_record; // what a step's model calls masked, in its record
mod merge;
mod more;
mod not_again; // errors a next try cannot mend
mod only_new; // data steps
mod outside;
// forms-and-resume
pub(crate) mod pause;
mod repeat; // steps tried until good
pub(crate) mod replay; // a run's steps kept from before: a wait, a crash, a run run again
mod samples; // test runs
mod stand_in; // kept cases
mod tables; // data tables
mod together; // steps that go at the same time
mod undo; // undoing a failed run's steps

pub(crate) use samples::http_sample; // test runs

pub use outside::{DryRun, Effects, EmailRequest, HttpRequest, ScriptRequest, SqlRequest};
pub(crate) use outside::{WRITES, sql_shown};

struct Run<'a> {
    event: &'a Event,
    effects: &'a dyn Effects,
    /// The workflow's id: whose state a run keeps, and what an agent's memory is kept under.
    workflow: &'a str,
    steps: Record,
    records: Vec<StepRecord>,
    /// How many steps it has taken: shared with the branches going at the same time, which count against its limit.
    taken: Arc<std::sync::atomic::AtomicUsize>,
    deadline: Instant,
    /// The workflow's own timeout, when it has one; and the step being run, where a run stopped for it failed.
    timeout: Option<Duration>,
    at: String,
    /// The workspace's variables, read once when the run starts: `vars`.
    vars: Value,
    // forms-and-resume: what its steps that wait do, and where a run going on from a wait takes up.
    segment: pause::Segment,
    /// The files the run holds, shared with the workflows it runs.
    files: Arc<crate::files::RunFiles>,
    /// The pieces its `store: memory` steps keep, for this run only.
    vectors: Arc<crate::retrieval::RunVectors>,
    /// The trace the run is in: the caller's when its request carried one.
    trace: crate::traces::Trace,
    /// How many requests each HTTP step with batches has sent in this run, by the step's name.
    sent: Arc<std::sync::Mutex<std::collections::HashMap<String, u32>>>,
    /// What each step has besides its kind and its tries ([`crate::model::StepMore`]).
    more: &'a std::collections::HashMap<String, crate::model::StepMore>,
    /// Where in the run the steps going now are: the items of their loops, their branches ([`replay::place_in`]).
    place: String,
    /// How many of its records were handed to its journal.
    handed: usize,
    /// Whether it is undoing its steps, having failed.
    undoing: bool,
    /// The step an undo step running now undoes.
    undo_of: Option<String>,
    /// For the step that runs another workflow, as it begins: what that workflow had done before, and the answer to
    /// what it waited for ([`child::Handed`]).
    child_kept: std::sync::Mutex<Option<child::Handed>>,
    /// What a workflow a step ran did before it stopped to wait: kept with this run's steps, to go on from.
    child_paused: std::sync::Mutex<Vec<StepRecord>>,
    /// For a branch going at the same time as others: whether one of them failed, and it is to stop.
    halt: Option<Arc<together::Halt>>,
}

enum Flow {
    Next,
    Skip(String),
    End,
    // forms-and-resume
    Pause(Box<crate::waits::Waiting>),
}

/// Runs `workflow` for `event`.
pub async fn run(workflow: &Workflow, event: &Event, effects: &dyn Effects) -> RunRecord {
    // forms-and-resume, files
    run_with(
        workflow,
        event,
        effects,
        pause::Segment::plain(workflow, effects),
        Arc::default(),
    )
    .await
}

/// Runs `workflow` for `event` as its runner does: taking the steps it kept before it was cut short (or was given, to
/// run again from its failed step), writing its journal as it goes.
pub(crate) async fn run_resumed(
    workflow: &Workflow,
    event: &Event,
    effects: &dyn Effects,
    resume: crate::journal::Resume,
) -> RunRecord {
    // What does not read is not taken: the run starts from its first step.
    let journal = replay::Journal::of(&resume.given, false, resume.chain.as_ref()).unwrap_or_default();
    let segment = pause::Segment::plain(workflow, effects)
        .with_journal(journal)
        .writing(resume.progress, resume.key_base);
    run_with(workflow, event, effects, segment, Arc::default()).await
}

/// Runs `workflow` for `event`, its waits as `segment` says, holding its files in `files`.
pub(crate) async fn run_with(
    workflow: &Workflow,
    event: &Event,
    effects: &dyn Effects,
    segment: pause::Segment,
    files: Arc<crate::files::RunFiles>,
) -> RunRecord {
    let started = Instant::now();
    let limit = workflow.timeout.map_or(MAX_RUN, |t| t.min(MAX_RUN));
    let mut run = Run {
        event,
        effects,
        workflow: &workflow.id, // data tables, AI agents
        steps: Record::new(),
        records: Vec::new(),
        taken: Arc::default(),
        deadline: started + limit,
        timeout: workflow.timeout,
        at: String::new(),
        vars: match effects.variables().await {
            Ok(v @ Value::Record(_)) => v,
            _ => Value::record(Record::new()),
        },
        segment,
        files,
        vectors: Arc::default(), // vector stores
        trace: crate::traces::Trace::begin(
            &workflow.name,
            &serde_json::from_str(&event.details.to_json()).unwrap_or(Json::Null),
        ),
        sent: Arc::default(),
        more: &workflow.more,
        place: String::new(),
        handed: 0,
        undoing: false,
        undo_of: None,
        child_kept: std::sync::Mutex::default(),
        child_paused: std::sync::Mutex::default(),
        halt: None,
    };
    run.place.clone_from(&run.segment.place);
    // The caps on what its models cost, with what its steps from before a wait cost: none, or none to hold it to.
    let budget = crate::budget::open(workflow, effects, &run.segment.earlier()).await;
    let held = budget.as_ref().ok().cloned().flatten();
    // A step that is still going when the time is up is stopped where it is.
    let ran = match budget {
        Err(error) => Err((
            workflow.steps.first().map(|s| s.name.clone()).unwrap_or_default(),
            error,
        )),
        Ok(scope) => {
            let steps = tokio::time::timeout(limit, run.steps_of(&workflow.steps, &[]));
            let timed = match scope {
                Some(scope) => crate::budget::within(scope, steps).await,
                None => steps.await,
            };
            timed.unwrap_or_else(|_| Err((run.at.clone(), run.too_long())))
        }
    };
    // A run that failed undoes the steps that had ended, as their `undo` says: run/undo.rs. Within the same caps: an
    // undo step that asks a model is held to them as every other.
    if let Err((at, error)) = &ran
        && undo::any(&workflow.steps)
    {
        let undoing = run.undo(&workflow.steps, at, error);
        // Its own time: an undo step not started by then is not.
        let undoing = tokio::time::timeout(undo::UNDO_WITHIN, undoing);
        let _ = match held {
            Some(scope) => crate::budget::within(scope, undoing).await,
            None => undoing.await,
        };
    }
    let outcome = match ran {
        Ok(Flow::Skip(at)) => Outcome::Skipped { at },
        Ok(Flow::Next | Flow::End) => Outcome::Done,
        // forms-and-resume
        Ok(Flow::Pause(waiting)) => Outcome::Waiting {
            at: waiting.step.clone(),
            waiting,
        },
        Err((at, error)) => Outcome::Failed { at, error },
    };
    // What the workflow is for, measured once the run has ended well.
    let goal = match (&outcome, &workflow.runs.goal) {
        (Outcome::Done, Some(goal)) => {
            let names = run.names(&[]);
            Some(goal.measure(&Env {
                value: &event.value,
                message: &event.details,
                names: &names,
            }))
        }
        _ => None,
    };
    RunRecord {
        outcome,
        goal,
        lineage: crate::lineage::Lineage::of(workflow, &run.records, &effects.memory_prefix()),
        steps: run.records,
        ms: millis(started.elapsed()),
        trace: Some(run.trace),
    }
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

impl Run<'_> {
    /// Why a run that took too long failed.
    fn too_long(&self) -> String {
        match self.timeout {
            Some(t) if t < MAX_RUN => format!(
                "the run took longer than the workflow's timeout, {}",
                kind_name::span(t)
            ),
            _ => "the run took longer than 3 hours".to_owned(),
        }
    }

    /// The names an expression reads: `steps`, `trigger`, and a loop's `item` and `index`.
    fn names(&self, scope: &[(String, Value)]) -> Vec<(String, Value)> {
        let mut names = vec![
            ("steps".to_owned(), Value::record(self.steps.clone())),
            ("trigger".to_owned(), self.event.details.clone()),
            // forms-and-resume: the addresses of the steps that wait.
            ("links".to_owned(), Value::record(self.segment.links.clone())),
            ("vars".to_owned(), self.vars.clone()),
        ];
        names.extend(scope.iter().cloned());
        names
    }

    fn steps_of<'s>(&'s mut self, steps: &'s [Step], scope: &'s [(String, Value)]) -> Going<'s> {
        Box::pin(async move {
            for step in steps {
                // The day's spend of a workflow with a budget, read before each step and added to after it.
                crate::budget::refresh(self.effects).await;
                let flow = self.step(step, scope).await;
                crate::budget::settle(self.effects).await;
                match flow? {
                    Flow::Next => {}
                    other => return Ok(other),
                }
            }
            Ok(Flow::Next)
        })
    }

    async fn step(&mut self, step: &Step, scope: &[(String, Value)]) -> Result<Flow, (String, String)> {
        let flow = self.step_itself(step, scope).await;
        // journal: what it recorded handed over, and written once a step that acts outside has ended.
        self.hand_over();
        if let (Some(progress), Ok(_)) = (&self.segment.progress, &flow)
            && (!only_works_out(&step.kind) || progress.due())
        {
            progress.save().await;
        }
        flow
    }

    async fn step_itself(
        &mut self,
        step: &Step,
        scope: &[(String, Value)],
    ) -> Result<Flow, (String, String)> {
        let taken = self.taken.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        let fail = |why: String| (step.name.clone(), why);
        // Undoing has a bound of its own: the steps that had ended, each undone by at most a few.
        if taken > MAX_RUN_STEPS && !self.undoing {
            return Err(fail(format!("a run takes at most {MAX_RUN_STEPS} steps")));
        }
        // Switched off: passed by as a branch not taken is - no record, nothing for the steps after it to read.
        if self.more.get(&step.name).is_some_and(|m| m.off) {
            return Ok(Flow::Next);
        }
        // A branch going at the same time as one that failed starts no other step.
        if let Some(halt) = &self.halt {
            halt.check(&step.name)?;
        }
        if Instant::now() > self.deadline {
            return Err(fail(self.too_long()));
        }
        self.at.clone_from(&step.name);
        // A run going on from where it waited, or after a crash, takes its steps from before as they were.
        if let Some(flow) = self.replayed(step, scope).await? {
            return Ok(flow);
        }
        // A kept case's answer for this step, in place of running it.
        if let Some(flow) = self.stood_in(step, scope).await? {
            return Ok(flow);
        }
        // Branches and loops run their own steps, which record themselves.
        match &step.kind {
            // forms-and-resume
            Kind::Pause(pause) => return self.pause(step, pause, scope).await,
            Kind::If {
                when,
                then,
                otherwise,
            } => {
                let names = self.names(scope);
                let env = Env {
                    value: &self.event.value,
                    message: &self.event.details,
                    names: &names,
                };
                let taken = matches!(when.evaluate(&env).map_err(fail)?, Value::Bool(true));
                self.record(
                    step,
                    1,
                    0,
                    Value::from_json(&json!({ "branch": if taken { "then" } else { "else" } })),
                    None,
                );
                return self.steps_of(if taken { then } else { otherwise }, scope).await;
            }
            Kind::ForEach {
                items,
                steps,
                at_once,
            } => return self.for_each(step, items, steps, *at_once, scope).await,
            Kind::Parallel(branches) => return self.parallel(step, branches, scope).await, // run/together.rs
            Kind::Repeat(repeat) => return self.repeat(step, repeat, scope).await,         // run/repeat.rs
            Kind::Ai(ai) => return self.ai_step(step, ai, scope).await,                    // more AI steps
            Kind::Switch { cases, otherwise } => {
                let names = self.names(scope);
                let env = Env {
                    value: &self.event.value,
                    message: &self.event.details,
                    names: &names,
                };
                let mut chosen = None;
                for (i, case) in cases.iter().enumerate() {
                    if matches!(
                        case.when
                            .evaluate(&env)
                            .map_err(|e| fail(format!("{}: {e}", case.label)))?,
                        Value::Bool(true)
                    ) {
                        chosen = Some(i);
                        break;
                    }
                }
                let (label, steps) = match chosen.and_then(|i| cases.get(i)) {
                    Some(case) => (case.label.clone(), &case.steps),
                    None => ("default".to_owned(), otherwise),
                };
                self.record(step, 1, 0, Value::from_json(&json!({ "case": label })), None);
                return self.steps_of(steps, scope).await;
            }
            _ => {}
        }
        // What a workflow it runs had done before, and the answer it waited for, for it to take.
        let runs_one = matches!(step.kind, Kind::RunWorkflow { .. });
        if runs_one {
            let handed = child::Handed {
                step: step.name.clone(),
                journal: Some(self.segment.journal.take_under(&replay::place_in(
                    &self.place,
                    &step.name,
                    "run",
                ))),
                answer: self.segment.take_answer(&step.name),
            };
            if let Ok(mut slot) = self.child_kept.lock() {
                *slot = Some(handed);
            }
        }
        // What its model calls mask is counted for its record.
        let tally = crate::masking::Tally::default();
        let from = self.records.len();
        let flow = self.tries(step, scope, &tally).await;
        self.put_masked(step, from, &tally);
        if runs_one {
            self.held_by_child(matches!(flow, Ok(Flow::Pause(_))));
        }
        flow
    }

    /// A step, tried again after a wait while it fails and has tries left; what its model calls mask counted in
    /// `tally`.
    async fn tries(
        &mut self,
        step: &Step,
        scope: &[(String, Value)],
        tally: &crate::masking::Tally,
    ) -> Result<Flow, (String, String)> {
        let fail = |why: String| (step.name.clone(), why);
        let mut wait = step.retry_wait;
        let started = Instant::now();
        for attempt in 1..=step.attempts {
            // What an agent did before it failed is kept for the step's record.
            let did = crate::agent::partial::Slot::default();
            let tried = crate::agent::partial::kept(&did, self.once(step, scope));
            match crate::masking::counted(tally, tried).await {
                Ok(Done::Value(result)) => {
                    if result.size() > MAX_RESULT {
                        return Err(fail(format!("a result of more than {MAX_RESULT} bytes")));
                    }
                    self.record(step, attempt, millis(started.elapsed()), result, None);
                    return Ok(Flow::Next);
                }
                Ok(Done::Logged(result, logs)) => {
                    if result.size() > MAX_RESULT {
                        return Err(fail(format!("a result of more than {MAX_RESULT} bytes")));
                    }
                    self.record(step, attempt, millis(started.elapsed()), result, None);
                    if let Some(last) = self.records.last_mut() {
                        last.logs = logs;
                    }
                    return Ok(Flow::Next);
                }
                // test runs: a sample answer, or a table not made yet, said beside the result.
                Ok(Done::Noted(result, said)) => {
                    self.record(step, attempt, millis(started.elapsed()), result, None);
                    if let Some(last) = self.records.last_mut() {
                        last.test = Some(said);
                    }
                    return Ok(Flow::Next);
                }
                Ok(Done::Skip) => {
                    self.record(step, attempt, millis(started.elapsed()), Value::Bool(false), None);
                    return Ok(Flow::Skip(step.name.clone()));
                }
                Ok(Done::End(None)) => {
                    self.record(step, attempt, millis(started.elapsed()), Value::Null, None);
                    return Ok(Flow::End);
                }
                // Its record is made when the run goes on and the step ends.
                Ok(Done::Pause(waiting)) => return Ok(Flow::Pause(waiting)),
                Ok(Done::End(Some(error))) => {
                    self.record(
                        step,
                        attempt,
                        millis(started.elapsed()),
                        Value::Null,
                        Some(error.clone()),
                    );
                    return Err(fail(error));
                }
                Err(error) if attempt < step.attempts && not_again::worth_again(&error) => {
                    tracing::debug!(step = step.name, attempt, error, "a step failed: trying again");
                    tokio::time::sleep(wait).await;
                    wait = wait.saturating_mul(2).min(Duration::from_secs(300));
                }
                Err(error) => {
                    let mut result = json!({ "error": error });
                    if let (Some(Json::Object(did)), Some(fields)) = (did.take(), result.as_object_mut()) {
                        fields.extend(did.into_iter().filter(|(name, _)| name != "error"));
                    }
                    let result = Value::from_json(&result);
                    self.record(
                        step,
                        attempt,
                        millis(started.elapsed()),
                        result,
                        Some(error.clone()),
                    );
                    return if step.continue_on_error {
                        Ok(Flow::Next)
                    } else {
                        Err(fail(error))
                    };
                }
            }
        }
        Ok(Flow::Next)
    }

    fn record(&mut self, step: &Step, attempts: u32, ms: u64, result: Value, error: Option<String>) {
        // A loop's own record, kept from before: its journal has it.
        let journaled = self.passed(step);
        self.steps.insert(step.name.clone(), result.clone());
        self.records.push(StepRecord {
            name: step.name.clone(),
            kind: kind_name::kind_name(&step.kind),
            attempts,
            ms,
            result,
            error,
            logs: Vec::new(),
            test: None, // test runs
            ended: crate::traces::now(),
            parent: None,
            masked: std::collections::BTreeMap::new(),
            place: self.place.clone(),
            print: self.print_of(&step.name),
            undo_of: self.undo_of.clone(),
            journaled,
        });
    }

    /// The key a step's request carries, the same each time this step of this run is tried - after a retry, a
    /// crash, or run again from its failed step - so a service that takes one sees a repeat for what it is. None in
    /// a test run, and for a step that says `idempotency_key: false`.
    pub(crate) fn key_for(&self, step: &str) -> Option<String> {
        let base = self.segment.key_base.as_ref()?;
        if self.more.get(step).is_some_and(|m| m.no_key) {
            return None;
        }
        let named = format!("openduct-key\n{}\n{base}\n{}\n{step}", self.workflow, self.place);
        let digest = ring::digest::digest(&ring::digest::SHA256, named.as_bytes());
        let hex: String = digest
            .as_ref()
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect();
        Some(format!("od-{hex}"))
    }

    async fn for_each(
        &mut self,
        step: &Step,
        items: &openduct_expr::Compiled,
        steps: &[Step],
        at_once: usize,
        scope: &[(String, Value)],
    ) -> Result<Flow, (String, String)> {
        let fail = |why: String| (step.name.clone(), why);
        let names = self.names(scope);
        let env = Env {
            value: &self.event.value,
            message: &self.event.details,
            names: &names,
        };
        let list = match items.evaluate(&env).map_err(fail)? {
            Value::List(items) => items,
            Value::Null => Arc::new(Vec::new()),
            other => {
                return Err(fail(format!(
                    "for_each.items is {}, not a list",
                    other.describe()
                )));
            }
        };
        if list.len() > MAX_ITEMS {
            return Err(fail(format!(
                "a list of {} items: at most {MAX_ITEMS}",
                list.len()
            )));
        }
        // Items that go at once: run/together.rs.
        if at_once > 1 {
            return self.items_at_once(step, &list, steps, at_once, scope).await;
        }
        let started = Instant::now();
        let first = self.records.len(); // traces
        let mut results = Vec::with_capacity(list.len());
        let outer = self.place.clone();
        for (index, item) in list.iter().enumerate() {
            self.forget_inside(steps);
            let mut inner = scope.to_vec();
            inner.push(("item".to_owned(), item.clone()));
            inner.push(("index".to_owned(), Value::from_json(&json!(index))));
            self.place = replay::place_in(&outer, &step.name, &index.to_string());
            let went = self.steps_of(steps, &inner).await;
            self.place.clone_from(&outer);
            match went? {
                Flow::End => break,
                Flow::Next | Flow::Skip(_) => {}
                // forms-and-resume
                Flow::Pause(waiting) => return Ok(Flow::Pause(waiting)),
            }
            results.push(self.of_item(steps));
        }
        self.record(step, 1, millis(started.elapsed()), Value::list(results), None);
        // traces: what ran inside the loop is under it.
        let own = self.records.len().saturating_sub(1);
        for inner in self.records.iter_mut().take(own).skip(first) {
            inner.parent.get_or_insert(own);
        }
        Ok(Flow::Next)
    }

    async fn once(&self, step: &Step, scope: &[(String, Value)]) -> Result<Done, String> {
        let names = self.names(scope);
        let env = Env {
            value: &self.event.value,
            message: &self.event.details,
            names: &names,
        };
        Ok(match &step.kind {
            Kind::Set(fields) => {
                let mut out = Record::new();
                for (name, expression) in fields {
                    out.insert(
                        name.clone(),
                        expression.evaluate(&env).map_err(|e| format!("{name}: {e}"))?,
                    );
                }
                Done::Value(Value::record(out))
            }
            Kind::Where(condition) => match condition.evaluate(&env)? {
                Value::Bool(true) => Done::Value(Value::Bool(true)),
                _ => Done::Skip,
            },
            Kind::Lookup { file, matching, all } => {
                let rows = self.effects.file(file).await?;
                let mut wanted = Vec::new();
                for (column, template) in matching {
                    wanted.push((
                        column.as_str(),
                        template.render(&env).map_err(|e| format!("{column}: {e}"))?,
                    ));
                }
                let Value::List(rows) = rows else {
                    return Err(format!("{file} is not a list of rows"));
                };
                let found: Vec<Value> = rows
                    .iter()
                    .filter(|row| {
                        let Value::Record(fields) = row else { return false };
                        wanted.iter().all(|(column, text)| {
                            fields
                                .get(*column)
                                .is_some_and(|v| crate::template::as_text(v) == *text)
                        })
                    })
                    .take(if *all { crate::run::MAX_ITEMS } else { 1 })
                    .cloned()
                    .collect();
                Done::Value(if *all {
                    Value::list(found)
                } else {
                    found.into_iter().next().unwrap_or(Value::Null)
                })
            }
            Kind::Sql {
                credential: name,
                sql,
                params,
            } => {
                let credential = self.effects.credential(name)?;
                if !matches!(credential.kind.as_str(), "postgres" | "test") {
                    return Err(format!(
                        "{name} is a {} credential: a postgres step takes a postgres one",
                        credential.kind
                    ));
                }
                let mut values = Vec::with_capacity(params.len());
                for (i, param) in params.iter().enumerate() {
                    values.push(
                        match param.evaluate(&env).map_err(|e| format!("params[{i}]: {e}"))? {
                            Value::Null => None,
                            other => Some(crate::template::as_text(&other)),
                        },
                    );
                }
                let request = SqlRequest {
                    credential,
                    sql: sql.clone(),
                    params: values,
                    read_only: false,
                };
                Done::Value(self.effects.sql(request).await?)
            }
            Kind::List(ops) => Done::Value(more::list(ops, &env)?),
            Kind::Group(ops) => Done::Value(more::group(ops, &env)?),
            Kind::Merge(m) => Done::Value(merge::merge(m, &env)?),
            Kind::DateTime(ops) => Done::Value(more::datetime(ops, &env)?),
            Kind::Respond(respond) => Done::Value(self.respond(respond, &env).await?), // see run/respond.rs
            Kind::RunWorkflow { workflow, input } => {
                self.child(&step.name, workflow, input.as_ref(), &env).await? // run/child.rs
            }
            Kind::Email(mail) => {
                let credential = self.effects.credential(&mail.credential)?;
                if !matches!(credential.kind.as_str(), "smtp" | "test") {
                    return Err(format!(
                        "{} is a {} credential: an email step takes an smtp one",
                        mail.credential, credential.kind
                    ));
                }
                let render =
                    |t: &crate::Template, name: &str| t.render(&env).map_err(|e| format!("{name}: {e}"));
                let list = |t: Option<&crate::Template>, name: &str| -> Result<Vec<String>, String> {
                    Ok(match t {
                        None => Vec::new(),
                        Some(t) => render(t, name)?
                            .split([',', ';'])
                            .map(str::trim)
                            .filter(|a| !a.is_empty())
                            .map(str::to_owned)
                            .collect(),
                    })
                };
                let optional = |t: Option<&crate::Template>, name: &str| -> Result<Option<String>, String> {
                    t.map(|t| render(t, name)).transpose()
                };
                let request = EmailRequest {
                    credential,
                    to: list(Some(&mail.to), "to")?,
                    cc: list(mail.cc.as_ref(), "cc")?,
                    bcc: list(mail.bcc.as_ref(), "bcc")?,
                    reply_to: optional(mail.reply_to.as_ref(), "reply_to")?.filter(|r| !r.trim().is_empty()),
                    subject: render(&mail.subject, "subject")?,
                    text: optional(mail.text.as_ref(), "text")?,
                    html: optional(mail.html.as_ref(), "html")?,
                    // files
                    attachments: crate::files::steps::attachments(
                        self.effects,
                        &self.files,
                        &mail.attachments,
                        &env,
                    )
                    .await?,
                };
                Done::Value(self.effects.email(request).await?)
            }
            // data tables: a script given the workflow's state.
            // steps on this machine's interpreter: run there, or shown in a test run.
            Kind::Script {
                language,
                code,
                time,
                runtime: Some(on),
                ..
            } => {
                let (result, logs) =
                    crate::script_runtime::run(self.effects, (language, code, *time), on, &env).await?;
                Done::Logged(result, logs)
            }
            Kind::Script {
                language,
                code,
                time,
                state: true,
                ..
            } => {
                let (result, logs) = tables::script(self, language, code, *time, &env).await?;
                Done::Logged(result, logs)
            }
            Kind::Script {
                language, code, time, ..
            } => {
                let as_json = |v: &Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
                let mut given = serde_json::Map::new();
                given.insert("value".to_owned(), as_json(&self.event.value));
                for (name, value) in &names {
                    given.insert(name.clone(), as_json(value));
                }
                let answer = self
                    .effects
                    .script(ScriptRequest {
                        language,
                        code: code.clone(),
                        names: given,
                        time: *time,
                        runtime: None,
                    })
                    .await?;
                let Value::Record(fields) = answer else {
                    return Err("the script gave no answer".to_owned());
                };
                let logs = match fields.get("logs") {
                    Some(Value::List(lines)) => lines.iter().map(crate::template::as_text).collect(),
                    _ => Vec::new(),
                };
                Done::Logged(fields.get("result").cloned().unwrap_or(Value::Null), logs)
            }
            Kind::App(app) => self.app_step(step, app, &env).await?, // the run's files to the model
            Kind::Defined(d) => samples::app(self, d, &env, self.key_for(&step.name)).await?, // test runs: or its example
            Kind::Http(http) => self.http_step(&step.name, http, &env).await?, // see run/http.rs
            Kind::Topic { name, key, value } => {
                let key = key.as_ref().map(|k| k.render(&env)).transpose()?;
                let value = tree(value, &env)?.to_json();
                Done::Value(self.effects.write(name, key, value).await?)
            }
            Kind::Wait(wait) => {
                self.effects.sleep(*wait).await;
                Done::Value(Value::from_json(&json!({ "waited_ms": millis(*wait) })))
            }
            Kind::Stop { error } => Done::End(error.as_ref().map(|e| e.render(&env)).transpose()?),
            Kind::Agent(agent) => self.agent(step, agent, &env, scope).await?, // AI agents
            Kind::Mcp(m) => Done::Value(crate::mcp::step::run(self.effects, m, &env).await?), // MCP
            // retrieval; vector stores: the run's own memory of pieces beside the effects
            Kind::Retrieval(r) => {
                Done::Value(crate::retrieval::run(r, self.effects, &env, &self.vectors).await?)
            }
            Kind::Table(t) => samples::table(self, t, &env).await?, // data tables; test runs: or a stand-in
            Kind::State(s) => Done::Value(tables::state(self, s, &env).await?), // data tables
            Kind::Data(d) => data::run(self, d, &env).await?,       // data steps
            Kind::RunData(d) => Done::Value(crate::runs::data::run(d, &env)?), // a run's own data
            // files
            Kind::Extract(x) => {
                Done::Value(crate::files::steps::extract(self.effects, &self.files, x, &env).await?)
            }
            Kind::Convert(c) => Done::Value(
                crate::files::steps::convert(self.effects, &self.files, c, &step.name, &env).await?,
            ),
            Kind::FileDetails(d) => {
                Done::Value(crate::files::steps::details(self.effects, &self.files, d, &env).await?)
            }
            // computer use
            Kind::Computer(c) => Done::Value(
                crate::computer::run(self.effects, &self.files, c, self.workflow, &step.name, &env).await?,
            ),
            Kind::Database(q) => Done::Value(crate::databases::run(self.effects, q, &env).await?), // sql databases
            Kind::Mongo(m) => Done::Value(crate::databases::mongo::run(self.effects, m, &env).await?),
            Kind::Ldap(l) => Done::Value(crate::ldap::run(self.effects, l, &env).await?),
            Kind::Memory(m) => {
                Done::Value(crate::agent::memory_step::run(self.effects, m, self.workflow, &env).await?)
            }
            Kind::Guard(g) => Done::Value(crate::guard::run(self.effects, g, &env).await?),
            Kind::Storage(s) => {
                Done::Value(crate::storage::run(self.effects, &self.files, s, &step.name, &env).await?)
            } // storage
            Kind::Browser(b) => Done::Value(crate::browser::run(self.effects, &self.files, b, &env).await?), // browser
            Kind::Web(w) => Done::Value(crate::web::run(self.effects, &self.files, w, &env).await?), // web
            Kind::Mailbox(m) => Done::Value(crate::mailbox::run(self.effects, &self.files, m, &env).await?), // messaging
            Kind::Shell(s) => {
                Done::Value(crate::shell::run(self.effects, s, self.workflow, &step.name, &env).await?)
            } // command and SSH
            Kind::Extra(e) => Done::Value(self.extra(e, &env).await?),
            // Run elsewhere: branches and (forms-and-resume) a step that waits by `step`, AI steps by ai_step.
            Kind::If { .. }
            | Kind::ForEach { .. }
            | Kind::Switch { .. }
            | Kind::Parallel(_)
            | Kind::Repeat(_)
            | Kind::Ai(_)
            | Kind::Pause(_) => Done::Value(Value::Null),
        })
    }
}

/// Whether a step only works something out from what the run has - its record is written to the journal with the
/// next step's that acts outside - rather than reach outside, or take a while.
fn only_works_out(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Set(_)
            | Kind::Where(_)
            | Kind::If { .. }
            | Kind::Switch { .. }
            | Kind::ForEach { .. }
            | Kind::Parallel(_)
            | Kind::Repeat(_)
            | Kind::List(_)
            | Kind::Group(_)
            | Kind::Merge(_)
            | Kind::DateTime(_)
            | Kind::RunData(_)
            | Kind::Stop { .. }
            | Kind::Lookup { .. }
    )
}

enum Done {
    Value(Value),
    /// A script's answer, and what it logged.
    Logged(Value, Vec<String>),
    /// A result, and what a test run says beside it (see [`StepRecord::test`]).
    Noted(Value, Value),
    Skip,
    End(Option<String>),
    /// An agent's call waits for a person's yes: the run stops here, to go on from this step ([`crate::agent::park`]).
    Pause(Box<crate::waits::Waiting>),
}

/// A tree's value: its templates worked out.
pub(crate) fn tree(tree: &Tree, env: &Env<'_>) -> Result<Value, String> {
    Ok(match tree {
        Tree::Literal(j) => Value::from_json(j),
        Tree::Template(t) => t.value(env)?,
        Tree::List(items) => Value::list(
            items
                .iter()
                .map(|t| self::tree(t, env))
                .collect::<Result<_, _>>()?,
        ),
        Tree::Record(fields) => Value::record(
            fields
                .iter()
                .map(|(k, t)| Ok((k.clone(), self::tree(t, env).map_err(|e| format!("{k}: {e}"))?)))
                .collect::<Result<Record, String>>()?,
        ),
    })
}
