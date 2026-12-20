// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's steps that wait (see [`crate::waits`]): a workflow's own run stops at one, a test run or a preview stands
//! in with a sample answer, and a run that cannot wait fails there, saying why. A run going on from where it waited
//! takes its steps' results from before, up to the step that waited (see [`super::replay`]), and then runs on with
//! the answer.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Instant;

use openduct_expr::{Env, Record, Value};
use serde_json::{Value as Json, json};

use super::replay::Journal;
use super::{Flow, Run, millis};
use crate::forms::MAX_TIMEOUT;
use crate::model::{Step, Workflow};
use crate::waits::{Pause, PauseOn, Waiting};

/// What a run's steps that wait do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// They stop the run, to go on when the answer comes: a workflow's own runs.
    Pause,
    /// They stand in with a sample answer: a test run, a preview.
    StandIn,
    /// They fail: a run that cannot wait.
    Refuse,
}

/// The answer a run went on with: its step's result, how long it waited - or why the step fails instead.
#[derive(Debug, Clone)]
pub(crate) struct Answer {
    pub(crate) step: String,
    /// An answer for a step inside a workflow `step` ran: the steps down to it ([`Waiting::within`]).
    pub(crate) within: Vec<String>,
    pub(crate) result: Value,
    pub(crate) waited_ms: u64,
    pub(crate) failed: Option<String>,
    /// An agent that waited for a person's approval: where its turns stood ([`crate::agent::park`]).
    pub(crate) agent: Option<Json>,
    /// A step that waited between its checks of a service's job: what it goes on from ([`Waiting::held`]).
    pub(crate) held: Option<Json>,
}

/// What a part of a run starts with.
#[derive(Debug)]
pub(crate) struct Segment {
    /// The steps it kept from before (see [`super::replay`]).
    pub(super) journal: Journal,
    /// Taken once, by the step it is for: a step that waits, or an agent going on from its wait.
    answer: std::sync::Mutex<Option<Answer>>,
    /// `links.<step>`: each step that waits's address.
    pub(super) links: Record,
    tokens: BTreeMap<String, String>,
    mode: Mode,
    /// Where it writes its journal as it goes: a workflow's own run, run by its runner ([`crate::journal`]).
    pub(super) progress: Option<Arc<crate::journal::Progress>>,
    /// What the keys its requests carry are made from: the run's id - the first run's, for a run run again. None
    /// for a test run or a preview, whose requests are not sent.
    pub(super) key_base: Option<String>,
    /// Where in the run it is: empty for a run's own steps, the step's place for a workflow another one ran.
    pub(super) place: String,
    /// Whether its steps go inside one a stop waits for (an agent's tools, an AI step's routes): they neither stop
    /// the run nor are waited for themselves (run/handover.rs).
    pub(super) within: bool,
}

impl Segment {
    /// The results of the steps taken before the run waited, or before it was cut short, as they were: what their
    /// model calls cost is counted again in the run's spend ([`crate::budget`]).
    pub(crate) fn earlier(&self) -> Vec<&Value> {
        self.journal.iter().map(|k| &k.result).collect()
    }

    /// A run that is not a workflow's own: a test run or a preview stands in for every wait (it has no place to keep
    /// one); a run with somewhere to keep waits that is not its workflow's own (one run by another) cannot wait.
    pub(crate) fn plain(workflow: &Workflow, effects: &dyn super::Effects) -> Self {
        let mode = if effects.waits().is_some() {
            Mode::Refuse
        } else {
            Mode::StandIn
        };
        let links = crate::waits::waiting_steps(workflow)
            .into_iter()
            .map(|s| {
                (
                    s.name.clone(),
                    Value::text(format!(
                        "(the address of {}: made when the workflow runs)",
                        s.name
                    )),
                )
            })
            .collect();
        Self {
            journal: Journal::default(),
            answer: std::sync::Mutex::new(None),
            links,
            tokens: BTreeMap::new(),
            mode,
            progress: None,
            key_base: None,
            place: String::new(),
            within: false,
        }
    }

    /// A workflow's own run, or a later part of it: its steps' tokens and addresses, its steps from before, and the
    /// answer it goes on with.
    pub(crate) fn live(
        tokens: BTreeMap<String, String>,
        address: impl Fn(&str) -> String,
        journal: Journal,
        answer: Option<Answer>,
    ) -> Self {
        Self {
            journal,
            answer: std::sync::Mutex::new(answer),
            links: tokens
                .iter()
                .map(|(step, token)| (step.clone(), Value::text(address(token))))
                .collect(),
            tokens,
            mode: Mode::Pause,
            progress: None,
            key_base: None,
            place: String::new(),
            within: false,
        }
    }

    /// A branch of this part of a run that goes at `place`, at the same time as others: starting with `journal`,
    /// writing to the same journal, with the same keys and addresses. Its steps cannot stop the run to wait.
    pub(super) fn branch(&self, journal: Journal, place: String) -> Self {
        Self {
            journal,
            answer: std::sync::Mutex::new(None),
            links: self.links.clone(),
            tokens: self.tokens.clone(),
            mode: match self.mode {
                Mode::Pause => Mode::Refuse,
                other => other,
            },
            progress: self.progress.clone(),
            key_base: self.key_base.clone(),
            place,
            within: self.within,
        }
    }

    /// The part of a workflow another one runs, for that one's step `name` (none for an agent's tool), starting with `journal`, going on with
    /// `answer`. Where that run may stop to wait, and that step has an address, the workflow's steps that wait stop
    /// it there, all at that one address (a run waits for one thing at a time); elsewhere, as for a run that is not a
    /// workflow's own ([`Segment::plain`]).
    pub(super) fn inside(
        &self,
        name: Option<&str>,
        inner: &Workflow,
        effects: &dyn super::Effects,
        journal: Journal,
        answer: Option<Answer>,
    ) -> Self {
        let token = name.and_then(|n| Some((n, self.tokens.get(n)?)));
        let mut segment = match (self.mode, token) {
            (Mode::Pause, Some((name, token))) => {
                let link = self.links.get(name).cloned().unwrap_or(Value::Null);
                let steps = crate::waits::waiting_within(&inner.steps);
                Self {
                    journal: Journal::default(),
                    answer: std::sync::Mutex::new(answer),
                    links: steps.iter().map(|s| (s.name.clone(), link.clone())).collect(),
                    tokens: steps.iter().map(|s| (s.name.clone(), token.clone())).collect(),
                    mode: Mode::Pause,
                    progress: None,
                    key_base: None,
                    place: String::new(),
                    within: false,
                }
            }
            _ => Self::plain(inner, effects),
        };
        segment.journal = journal;
        segment.progress.clone_from(&self.progress);
        segment.key_base.clone_from(&self.key_base);
        segment.within = self.within;
        segment
    }

    /// The same, starting with the steps it kept from before (a run cut short, a run run again).
    pub(crate) fn with_journal(mut self, journal: Journal) -> Self {
        self.journal = journal;
        self
    }

    /// The same, writing its journal as it goes, its requests' keys made from `key_base`.
    pub(crate) fn writing(
        mut self,
        progress: Option<Arc<crate::journal::Progress>>,
        key_base: String,
    ) -> Self {
        self.progress = progress;
        self.key_base = Some(key_base);
        self
    }
}

/// A time as a step names it: RFC 3339 text (2026-12-01T09:00:00Z), a day (2026-12-01, at midnight UTC), or
/// milliseconds since 1970.
fn time_of(value: &Value) -> Result<i64, String> {
    match value {
        Value::Number(n) => rust_decimal::prelude::ToPrimitive::to_i64(n)
            .ok_or_else(|| "until: milliseconds since 1970".to_owned()),
        // A time worked out by the expression itself: `timestamp(value.due)`, `now + duration('2h')`.
        Value::Time(t) => Ok(t.timestamp_millis()),
        Value::Text(t) => {
            let t = t.trim();
            if let Ok(at) = chrono::DateTime::parse_from_rfc3339(t) {
                return Ok(at.timestamp_millis());
            }
            if let Ok(at) = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M:%S") {
                return Ok(at.and_utc().timestamp_millis());
            }
            if let Ok(day) = chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d") {
                return Ok(day
                    .and_hms_opt(0, 0, 0)
                    .map_or(0, |d| d.and_utc().timestamp_millis()));
            }
            Err(format!("until: {t:?} is not a time, as 2026-12-01T09:00:00Z"))
        }
        other => Err(format!("until: a time, not {}", other.describe())),
    }
}

fn ms(d: std::time::Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

impl Segment {
    /// The answer this part of the run goes on with, when it is the step's: taken, so it is used once.
    pub(crate) fn take_answer(&self, step: &str) -> Option<Answer> {
        let mut answer = self.answer.lock().ok()?;
        answer
            .as_ref()
            .is_some_and(|a| a.step == step)
            .then(|| answer.take())
            .flatten()
    }

    /// What its steps that wait do.
    pub(crate) fn mode(&self) -> Mode {
        self.mode
    }

    /// The token of a step's one-time address, in a workflow's own run.
    pub(crate) fn token(&self, step: &str) -> Option<String> {
        self.tokens.get(step).cloned()
    }
}

impl Run<'_> {
    /// A step that waits.
    pub(super) async fn pause(
        &mut self,
        step: &Step,
        pause: &Pause,
        scope: &[(String, Value)],
    ) -> Result<Flow, (String, String)> {
        let fail = |why: String| (step.name.clone(), why);
        // The answer this part of the run goes on with.
        if let Some(answer) = self.segment.take_answer(&step.name) {
            if let Some(error) = answer.failed {
                let result = Value::from_json(&json!({ "error": error, "timed_out": true }));
                self.record(step, 1, answer.waited_ms, result, Some(error.clone()));
                return if step.continue_on_error {
                    Ok(Flow::Next)
                } else {
                    Err(fail(error))
                };
            }
            self.record(step, 1, answer.waited_ms, answer.result, None);
            return Ok(Flow::Next);
        }
        let started = Instant::now();
        let names = self.names(scope);
        let env = Env {
            value: &self.event.value,
            message: &self.event.details,
            names: &names,
        };
        let mut form = match &pause.on {
            PauseOn::Form(spec) => Some(spec.render(&env).map_err(fail)?),
            _ => None,
        };
        // chat during a run: the question, as the person reads it.
        let question = match &pause.on {
            PauseOn::Chat(q) => Some(crate::chat::during::question_text(q, &env).map_err(fail)?),
            _ => None,
        };
        let now = crate::runner::now_ms();
        // Working hours: counted when the step says `hours: business`; their zone shows its times.
        let workspace_hours = crate::working_hours::Hours::of(&self.vars);
        let hours = match pause.remind.as_ref().filter(|r| r.business) {
            Some(_) => Some(workspace_hours.clone().map_err(fail)?),
            None => None,
        };
        let zone = workspace_hours.map_or(chrono_tz::Tz::UTC, |h| h.zone());
        let until = match &pause.on {
            PauseOn::Until(at) => time_of(&at.evaluate(&env).map_err(fail)?).map_err(fail)?,
            PauseOn::For(d) => now.saturating_add(ms(*d)),
            PauseOn::Form(_) | PauseOn::Webhook | PauseOn::Chat(_) => {
                crate::working_hours::Hours::after(hours.as_ref(), now, pause.timeout).map_err(fail)?
            }
        };
        if until > now.saturating_add(ms(MAX_TIMEOUT)) {
            return Err(fail("a run waits at most 90 days".to_owned()));
        }
        let is_time = matches!(pause.on, PauseOn::Until(_) | PauseOn::For(_));
        // A time already past: nothing to wait for.
        if is_time && until <= now && self.segment.mode != Mode::Refuse {
            let result = json!({ "until": crate::runner::iso(until), "timed_out": false });
            self.record(
                step,
                1,
                millis(started.elapsed()),
                Value::from_json(&result),
                None,
            );
            return Ok(Flow::Next);
        }
        if self.segment.mode == Mode::Refuse {
            return Err(fail(
                "this run cannot wait for an answer: a workflow run by another one waits only where that one may - not \
                 in steps that go at the same time, nor as an agent's tool, nor under a workflow started by a topic or \
                 by failures"
                    .to_owned(),
            ));
        }
        // Reminders before it expires: their times and words worked out now, sent while it waits.
        let reminders = match (&pause.remind, &form) {
            (Some(r), Some(shown)) => {
                let plan = crate::messenger_wait::remind::Plan {
                    since: now,
                    until,
                    hours: hours.as_ref(),
                    zone,
                    title: &shown.title,
                };
                r.plan(&plan, &env).map_err(fail)?
            }
            _ => Vec::new(),
        };
        // send and wait in a messenger: the question sent, with its page's address, before the run waits.
        let link = self
            .segment
            .links
            .get(&step.name)
            .map(crate::template::as_text)
            .unwrap_or_default();
        let (sent, m, requester) = match (&pause.via, form.as_mut()) {
            (Some(via), Some(shown)) => {
                let asking = crate::messenger_wait::Asking {
                    link: &link,
                    workflow: self.workflow,
                    step: &step.name,
                    until_ms: until,
                };
                let (m, answer) =
                    crate::messenger_wait::ask(self.effects, &self.files, via, shown, &asking, &env)
                        .await
                        .map_err(fail)?;
                // Answered in the chat the run came from: whose message started it.
                let run = (
                    &serde_json::from_str::<Json>(&self.event.value.to_json()).unwrap_or(Json::Null),
                    &serde_json::from_str::<Json>(&self.event.details.to_json()).unwrap_or(Json::Null),
                );
                let requester =
                    crate::messenger_wait::in_chat::requester(via, &m.to, run, shown.approval.as_mut());
                let sent = serde_json::from_str::<Json>(&answer.to_json()).unwrap_or(Json::Null);
                (Some(sent), Some(m), requester)
            }
            _ => (None, None, None),
        };
        let asked = match (&form, pause.via.as_deref()) {
            (Some(_), via) if via.is_some() || !reminders.is_empty() => {
                let mut asked =
                    crate::messenger_wait::remind::asked(via, m.as_ref(), pause.waits_for(), zone, reminders);
                asked.requester = requester;
                Some(Box::new(asked))
            }
            _ => None,
        };
        match self.segment.mode {
            Mode::Refuse => Err(fail("this run cannot wait for an answer".to_owned())),
            Mode::StandIn => {
                let mut result = match (&pause.on, &form) {
                    (PauseOn::Form(_), Some(form)) => crate::forms::sample(form),
                    (PauseOn::Chat(_), _) => crate::chat::during::sample(),
                    (PauseOn::Webhook, _) => {
                        json!({ "method": "POST", "body": {}, "query": {}, "headers": {} })
                    }
                    _ => json!({ "until": crate::runner::iso(until) }),
                };
                if let Some(fields) = result.as_object_mut() {
                    fields.insert("timed_out".to_owned(), json!(false));
                    fields.insert("preview".to_owned(), json!(true));
                    if let Some(sent) = sent {
                        fields.insert("sent".to_owned(), sent);
                    }
                }
                self.record(
                    step,
                    1,
                    millis(started.elapsed()),
                    Value::from_json(&result),
                    None,
                );
                Ok(Flow::Next)
            }
            Mode::Pause => {
                let token = self
                    .segment
                    .tokens
                    .get(&step.name)
                    .cloned()
                    .ok_or_else(|| fail("this step has no address to wait at".to_owned()))?;
                let form = match &question {
                    Some(q) => Some(crate::chat::during::waiting_form(q, &self.event.details).map_err(fail)?),
                    None => form.map(|f| f.to_json()),
                };
                Ok(Flow::Pause(Box::new(Waiting {
                    step: step.name.clone(),
                    kind: pause.waits_for().to_owned(),
                    token,
                    form,
                    until,
                    on_timeout: pause.on_timeout,
                    since: now,
                    sent,
                    asked,
                    agent: None,
                    held: None,
                    within: Vec::new(),
                })))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

    use super::*;

    #[test]
    fn a_wait_takes_a_time_an_expression_worked_out() {
        let at = chrono::DateTime::parse_from_rfc3339("2026-12-01T09:00:00Z").map(|t| t.to_utc());
        assert_eq!(
            time_of(&Value::text("2026-12-01T09:00:00Z")),
            Ok(1_796_115_600_000)
        );
        assert_eq!(at.map(|t| time_of(&Value::Time(t))), Ok(Ok(1_796_115_600_000)));
        assert!(time_of(&Value::Bool(true)).is_err());
    }

    use crate::run::{DryRun, Event, Outcome, run_with};

    const ASK: &str = "name: w\ntrigger: manual\nsteps:\n  - name: big\n    if:\n      when: \"value.total > 100\"\n      then: [{ name: hi, set: { x: \"1\" } }]\n      else: [{ name: lo, set: { x: \"2\" } }]\n  - name: ok\n    approval: { title: Fine? }\n  - name: after\n    set: { got: \"steps.ok.approved\", way: \"steps.big.branch\" }\n";

    fn kept(name: &str, kind: &str, result: Json) -> Json {
        json!({ "name": name, "kind": kind, "attempts": 1, "ms": 3, "result": result, "error": null })
    }

    fn answer() -> Option<Answer> {
        Some(Answer {
            step: "ok".to_owned(),
            within: Vec::new(),
            result: Value::from_json(&json!({ "approved": true })),
            waited_ms: 9,
            failed: None,
            agent: None,
            held: None,
        })
    }

    async fn go_on(journal: &[Json]) -> crate::run::RunRecord {
        let workflow = Workflow::parse(ASK).unwrap();
        let tokens: BTreeMap<String, String> = [("ok".to_owned(), "t".repeat(22))].into();
        let journal = Journal::of(journal, true, None).unwrap();
        let segment = Segment::live(tokens, |t| format!("http://x/waits/{t}"), journal, answer());
        // The value would take the other branch now: the run takes the one it took.
        let event = Event {
            value: Value::from_json(&json!({ "total": 500 })),
            details: Value::Null,
        };
        run_with(&workflow, &event, &DryRun::default(), segment, Default::default()).await
    }

    #[tokio::test]
    async fn a_run_going_on_takes_its_steps_from_before_and_its_answer() {
        let journal = [
            kept("big", "if", json!({ "branch": "else" })),
            kept("lo", "set", json!({ "x": 2 })),
        ];
        let record = go_on(&journal).await;
        assert_eq!(record.outcome, Outcome::Done);
        let names: Vec<&str> = record.steps.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["big", "lo", "ok", "after"]);
        assert_eq!(
            (record.steps[0].ms, record.steps[2].ms),
            (3, 9),
            "kept as they were; the wait's time"
        );
        assert_eq!(record.steps[3].result.to_json(), r#"{"got":true,"way":"else"}"#);
    }

    #[tokio::test]
    async fn a_run_whose_workflow_changed_before_its_wait_fails_saying_so() {
        let record = go_on(&[kept("gone", "set", json!({}))]).await;
        let Outcome::Failed { at, error } = record.outcome else {
            panic!("it goes on as if nothing changed")
        };
        assert_eq!(at, "big");
        assert!(
            error.contains("the workflow changed while this run waited"),
            "{error}"
        );
    }

    #[test]
    fn a_time_is_rfc_3339_a_day_or_milliseconds() {
        assert_eq!(time_of(&Value::text("1970-01-01T00:00:01Z")), Ok(1000));
        assert_eq!(time_of(&Value::text("1970-01-02")), Ok(86_400_000));
        assert_eq!(time_of(&Value::from_json(&json!(5))), Ok(5));
        assert!(time_of(&Value::text("soon")).is_err());
        assert!(time_of(&Value::Null).is_err());
    }

    #[test]
    fn a_workflow_run_by_another_waits_at_that_ones_step_where_it_may_wait() {
        let inner = Workflow::parse(
            "name: ask\ntrigger: manual\nsteps:\n  - name: tell\n    set: { a: '1' }\n  - name: ok\n    \
             approval: { title: Ok? }\n  - name: deeper\n    run_workflow: { workflow: more }\n",
        )
        .unwrap();
        let tokens: BTreeMap<String, String> = [("call".to_owned(), "t".repeat(22))].into();
        let outer = Segment::live(
            tokens,
            |t| format!("http://x/waits/{t}"),
            Journal::default(),
            None,
        );
        let inside = outer.inside(Some("call"), &inner, &DryRun::default(), Journal::default(), None);
        assert_eq!(inside.mode, Mode::Pause);
        let at: Vec<(&str, String)> = inside
            .links
            .iter()
            .map(|(step, link)| (step.as_str(), crate::template::as_text(link)))
            .collect();
        let link = format!("http://x/waits/{}", "t".repeat(22));
        assert_eq!(
            at,
            [("ok", link.clone()), ("deeper", link)],
            "the step's one address"
        );
        assert_eq!(inside.tokens.get("ok"), Some(&"t".repeat(22)));
        // As an agent's tool, from a step with no address, or in a run that cannot wait: as a run not its own.
        for (name, segment) in [(None, &outer), (Some("other"), &outer)] {
            let not = segment.inside(name, &inner, &DryRun::default(), Journal::default(), None);
            assert_ne!(not.mode, Mode::Pause);
        }
        let branch = outer.branch(Journal::default(), "both:a".to_owned());
        let not = branch.inside(Some("call"), &inner, &DryRun::default(), Journal::default(), None);
        assert_ne!(not.mode, Mode::Pause);
    }
}
