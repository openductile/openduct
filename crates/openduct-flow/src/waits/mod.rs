// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Runs that wait for something outside: a form filled in, an approval, a call to a one-time address, a time. Such a
//! run is not held in memory: it stops at the step that waits, what it has done so far is kept on the log (with the
//! one-time address of its step), and the run's event is committed as any finished run's is. When the answer comes -
//! the first answer, or the timeout, whichever the log holds first - the run goes on from that step: the steps before
//! it are not run again, their results taken as they were. A restart, or the loss of the node it ran on, changes
//! nothing: what waits is on the log, and any node takes the answer.
//!
//! Each step that waits has its address before the run reaches it, as `links.<step>`, so an earlier step can send it
//! (an e-mail with the form's link, an HTTP call that hands a callback address over). An address is used once.

use std::collections::BTreeMap;
use std::time::Duration;

use openduct_expr::Compiled;
use ring::hmac;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::forms::FormSpec;
use crate::model::{Kind, Step, Trigger};

mod follow; // reminders sent, and the question changed once it is decided
mod resume;
mod store;

pub(crate) use resume::{Taken, is_reminder, is_resume, launch, takes};
pub(crate) use store::LaneNow; // one at a time: a sender's run that waits, and what waits behind it
pub use store::{
    Answered, Closed, KEEP_NOTHING_MOST, MAX_STATE, MAX_WAITING, Pressed, Seal, Summary, TOPIC, Waits,
    keep_sweeping,
};

/// A step that waits: what for, how long, and what then.
#[derive(Debug, Clone)]
pub struct Pause {
    pub on: PauseOn,
    /// How long it waits for its answer (a time comes when it comes: it has none).
    pub timeout: Duration,
    pub on_timeout: OnTimeout,
    /// A form or an approval asked in a messenger: where it is sent.
    pub via: Option<Box<crate::messenger_wait::Via>>,
    /// A form's or an approval's reminders before it expires, and whether its waits count working hours.
    pub remind: Option<Box<crate::messenger_wait::Reminders>>,
}

/// What a step waits for.
#[derive(Debug, Clone)]
pub enum PauseOn {
    /// A form filled in (an approval is one too: approve or reject).
    Form(Box<FormSpec>),
    /// A call to its one-time address.
    Webhook,
    /// A time, as an expression: text such as 2026-12-01T09:00:00Z, or milliseconds since 1970.
    Until(Compiled),
    /// A while: longer than a run is held for.
    For(Duration),
    /// The person's next message in the chat the run came from, after this question.
    Chat(crate::template::Template),
}

/// What a run does when its answer does not come in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnTimeout {
    /// The step fails (and the run with it, unless the step goes on when it fails).
    Fail,
    /// The run goes on: the step's result says `timed_out: true`.
    Continue,
}

impl Pause {
    /// The step's kind, as a run's record names it.
    pub fn kind_name(&self) -> &'static str {
        match &self.on {
            PauseOn::Form(spec) if spec.is_approval() => "approval",
            PauseOn::Form(_) => "form",
            PauseOn::Chat(_) => "chat_message",
            PauseOn::Webhook | PauseOn::Until(_) | PauseOn::For(_) => "wait",
        }
    }

    /// What it waits for, as its record says it.
    pub(crate) fn waits_for(&self) -> &'static str {
        match &self.on {
            PauseOn::Form(spec) if spec.is_approval() => "approval",
            PauseOn::Form(_) => "form",
            PauseOn::Webhook => "webhook",
            PauseOn::Chat(_) => "chat",
            PauseOn::Until(_) | PauseOn::For(_) => "time",
        }
    }
}

/// What a run that stopped waits for: kept with it, and shown with its run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    /// The step that waits.
    pub step: String,
    /// `form`, `approval`, `webhook` or `time`.
    pub kind: String,
    /// Its one-time address's last part: `/waits/<token>`.
    pub token: String,
    /// The form its page shows (a form's, an approval's), its texts worked out from the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<Json>,
    /// When it goes on by itself (milliseconds since 1970): its time, or when its answer is too late.
    pub until: i64,
    pub on_timeout: OnTimeout,
    /// When it began to wait.
    pub since: i64,
    /// What the messenger answered when the question was sent (`via`): its message, to change or answer later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<Json>,
    /// A question asked in a messenger, or with reminders: where it went, its reminders, and whether its message is
    /// changed once it is decided ([`crate::messenger_wait::Asked`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked: Option<Box<crate::messenger_wait::Asked>>,
    /// An agent that waits for a person to approve a tool's call: where its turns stood, to go on from
    /// ([`crate::agent::park`]). Kept with the run, never shown on its page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<Json>,
    /// A step that waits on a service's job between its checks - a video being made ([`crate::ai_make::video`]):
    /// what it goes on from (the service, the job's id, when it was asked for). Kept with the run, never shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<Json>,
    /// A wait inside a workflow `step` ran (`run_workflow`): the step that waits there, after the steps that ran the
    /// workflows between - `[deeper, ask]` for a step `ask` of a workflow run by a step `deeper` of the one `step` ran.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub within: Vec<String>,
}

impl Waiting {
    /// A question in the chat: what it asks.
    pub(crate) fn question(&self) -> Option<&str> {
        (self.kind == "chat")
            .then(|| self.form.as_ref()?.get("title")?.as_str())
            .flatten()
    }
}

/// Every step of these (and of their branches and loops) that waits.
pub(crate) fn pauses(steps: &[Step]) -> Vec<&Step> {
    let mut out = Vec::new();
    walk(steps, &mut out, &|k| matches!(k, Kind::Pause(_)));
    out
}

/// The names of a workflow's steps that wait - a form, an approval, a time, a call, a message - in its branches and
/// loops too. A run made outside the runner cannot wait: it names them before it starts, rather than failing at the
/// first of them once the steps before it have made their changes.
pub fn steps_that_wait(workflow: &crate::model::Workflow) -> Vec<String> {
    pauses(&workflow.steps)
        .into_iter()
        .map(|s| s.name.clone())
        .collect()
}

/// Whether a workflow's runs may stop to wait under its trigger. A run that waits goes on when an event on its
/// workflow's own topic says its answer is in: a workflow started by another topic, or by another workflow's
/// failures, reads that topic for those events alone, and only when its trigger says `may_wait` - for then the
/// messages after one that waits are not held back behind it, as they are behind a run still going.
pub(crate) fn may_wait(trigger: &Trigger) -> bool {
    match trigger {
        Trigger::Topic { may_wait, .. } | Trigger::Failed { may_wait, .. } => *may_wait,
        _ => true,
    }
}

/// Every step of a workflow that may stop its run to wait: those that wait, and - in a workflow whose runs may wait
/// ([`may_wait`]) - an agent with tools a person approves first, whose run waits for each such call
/// ([`crate::agent::park`]), a step that runs another workflow, whose run waits while that one does, and a step that
/// makes a video, whose run waits between its checks of the service's job ([`crate::ai_make::video`]).
pub(crate) fn waiting_steps(workflow: &crate::model::Workflow) -> Vec<&Step> {
    if !workflow.triggers.iter().all(|t| may_wait(&t.trigger)) {
        return pauses(&workflow.steps);
    }
    waiting_within(&workflow.steps)
}

/// The same, for a workflow run by a step of a run that may wait: whatever its own trigger, each of these waits.
pub(crate) fn waiting_within(steps: &[Step]) -> Vec<&Step> {
    let mut out = Vec::new();
    walk(steps, &mut out, &|k| match k {
        Kind::Pause(_) | Kind::RunWorkflow { .. } => true,
        Kind::Agent(a) => !a.approve.is_empty(),
        Kind::App(a) => a.app == "make_video",
        _ => false,
    });
    out
}

/// A parallel step's branches are not walked: they hold no step that waits (refused when the workflow is read), and an
/// agent there that asks a person first asks in the studio, as one in a workflow another runs does.
fn walk<'a>(steps: &'a [Step], out: &mut Vec<&'a Step>, waits: &dyn Fn(&Kind) -> bool) {
    for step in steps {
        if waits(&step.kind) {
            out.push(step);
        }
        match &step.kind {
            Kind::If { then, otherwise, .. } => {
                walk(then, out, waits);
                walk(otherwise, out, waits);
            }
            Kind::ForEach { steps, .. } => walk(steps, out, waits),
            // Rounds of changes: each round's approval waits (a repeat's tries do not).
            Kind::Repeat(r) if r.rounds.is_some() => walk(&r.steps, out, waits),
            Kind::Switch { cases, otherwise } => {
                for case in cases {
                    walk(&case.steps, out, waits);
                }
                walk(otherwise, out, waits);
            }
            _ => {}
        }
    }
}

/// Whether a workflow's steps that wait may wait under its trigger ([`may_wait`]).
pub(crate) fn check(trigger: &Trigger, steps: &[Step]) -> Result<(), String> {
    let Some(first) = pauses(steps).first().map(|s| s.name.clone()) else {
        return Ok(());
    };
    if may_wait(trigger) {
        return Ok(());
    }
    let kind = if matches!(trigger, Trigger::Topic { .. }) {
        "topic"
    } else {
        "failed"
    };
    Err(format!(
        "steps.{first}: a run of a workflow started by a topic or by another workflow's failures waits for an answer \
         only when its trigger says so ({kind}: {{ ..., may_wait: true }}) - and then the messages after one that \
         waits run without waiting for it"
    ))
}

/// The token of a step's one-time address: the same for the same workflow, part of a run and step, on every node -
/// so a run cut short and run again hands out the same address - and never guessed without the key.
pub(crate) fn token(key: &hmac::Key, workflow: &str, seed: &str, step: &str) -> String {
    use base64::Engine as _;
    let tag = hmac::sign(
        key,
        format!("openduct-wait\n{workflow}\n{seed}\n{step}").as_bytes(),
    );
    let bytes = tag.as_ref().get(..16).unwrap_or_default();
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// Whether text is a token as [`token`] makes them: 22 letters, digits, `-` and `_`.
pub fn is_token(text: &str) -> bool {
    text.len() == 22
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// The tokens of a part of a run, step by step: each step that waits gets one made from `seed` (the run's id for its
/// first part, the token it went on from for a later one); those in `kept` are kept as they were handed out.
pub(crate) fn tokens(
    key: &hmac::Key,
    workflow: &crate::model::Workflow,
    seed: &str,
    kept: &BTreeMap<String, String>,
    fresh: &str,
) -> BTreeMap<String, String> {
    waiting_steps(workflow)
        .into_iter()
        .map(|s| {
            let made = match kept.get(&s.name) {
                Some(t) if s.name != fresh => t.clone(),
                _ => token(key, &workflow.id, seed, &s.name),
            };
            (s.name.clone(), made)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_token_is_the_same_for_the_same_run_and_step_and_unlike_any_other() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"a key of the store's own");
        let a = token(&key, "w1", "1-7", "approve");
        assert_eq!(a, token(&key, "w1", "1-7", "approve"));
        assert!(is_token(&a), "{a}");
        for other in [
            token(&key, "w1", "1-8", "approve"),
            token(&key, "w2", "1-7", "approve"),
            token(&key, "w1", "1-7", "other"),
            token(
                &hmac::Key::new(hmac::HMAC_SHA256, b"another key"),
                "w1",
                "1-7",
                "approve",
            ),
        ] {
            assert_ne!(a, other);
        }
        assert!(!is_token("short") && !is_token("../../../etc/passwd/xx"));
    }

    #[test]
    fn a_workflow_started_by_a_topic_waits_only_when_its_trigger_says_so() {
        let w = |trigger: &str| {
            crate::Workflow::parse(&format!(
                "name: w\ntrigger: {trigger}\nsteps:\n  - name: ok\n    approval: {{ title: Fine? }}\n"
            ))
        };
        assert!(w("webhook").is_ok());
        assert!(w("manual").is_ok());
        let refused = w("{ topic: { name: orders } }").unwrap_err();
        assert!(
            refused.contains("only when its trigger says so (topic:"),
            "{refused}"
        );
        assert!(w("{ topic: { name: orders, may_wait: true } }").is_ok());
    }

    #[test]
    fn an_agent_whose_calls_a_person_approves_waits_in_a_workflow_started_by_a_topic_only_when_it_may() {
        let w = |trigger: &str| {
            crate::Workflow::parse(&format!(
                "name: w\ntrigger: {trigger}\nsteps:\n  - name: desk\n    agent:\n      credential: model\n      \
                 input: hi\n      approve: [refund]\n      tools:\n        - name: refund\n          description: \
                 Refunds.\n          http: {{ url: 'https://shop.example.com/refund' }}\n"
            ))
            .unwrap()
        };
        // Without may_wait its run asks in the studio, holding its place, as it did.
        assert!(waiting_steps(&w("{ topic: { name: orders } }")).is_empty());
        assert!(waiting_steps(&w("{ failed: { workflow: orders } }")).is_empty());
        for may in [
            "{ topic: { name: orders, may_wait: true } }",
            "{ failed: { workflow: orders, may_wait: true } }",
            "webhook",
        ] {
            assert_eq!(waiting_steps(&w(may)).len(), 1, "{may}");
        }
    }

    #[test]
    fn a_workflow_another_runs_waits_with_it_in_a_workflow_started_by_a_topic_only_when_it_may() {
        let w = |trigger: &str| {
            crate::Workflow::parse(&format!(
                "name: w\ntrigger: {trigger}\nsteps:\n  - name: refund\n    run_workflow: {{ workflow: refunds }}\n"
            ))
            .unwrap()
        };
        assert!(waiting_steps(&w("{ topic: { name: orders } }")).is_empty());
        assert_eq!(
            waiting_steps(&w("{ topic: { name: orders, may_wait: true } }")).len(),
            1
        );
        assert_eq!(
            waiting_steps(&w("{ failed: { workflow: orders, may_wait: true } }")).len(),
            1
        );
    }
}
