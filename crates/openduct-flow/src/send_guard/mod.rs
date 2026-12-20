// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The send guard: a development or test workspace's runs reach only the people on its test list.
//!
//! It is kept by the effects of a real run ([`crate::Live`]), the one place every run of a workspace sends from -
//! a step's, a sub-workflow's, an agent's tool's, an approval's message - so there is no path around it:
//!
//! - **An app's action** whose definition marks inputs as recipients ([`recipients`]) is checked before anything is
//!   sent ([`action`]): every recipient on the list - sent, its text and subject marked `[TEST]` (unless the
//!   workspace turned the mark off); any one not on it - held whole, never half sent: nothing goes, and the step's
//!   result says what would have (`{held: true, would_send, recipients_blocked}`), its secrets masked. A calendar
//!   event's attendees not on the list are taken off the event instead, and the service is told to send no
//!   invitation. The run carries on.
//! - **The `email` step** (and an approval's e-mail) is checked the same way, by its `to`, `cc` and `bcc` ([`mail`]).
//! - **Any other request** to a host the app catalogue knows as a messaging service's - an HTTP step to
//!   `api.twilio.com` - is held, unless the workspace allows that host ([`raw`]).
//! - **A production account's credential** is refused ([`accounts`]).
//!
//! A production workspace has no guard: its sends go as they always did. Its test customers ([`identities`]) are
//! still known, in every workspace.

pub mod accounts; // production accounts: marked, or known by their keys
pub(crate) mod action; // an app's action checked before it is sent
pub mod identities; // test customers
pub(crate) mod mail; // the email step checked
pub mod raw; // requests to messaging services no action checked
pub mod recipients; // who an input names, and the test list
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};

use openduct_expr::{Record, Value};
use serde_json::Value as Json;

pub use recipients::{Allowed, Kind, Recipient};

/// A workspace's guard, as its settings are now.
#[derive(Debug, Clone, Default)]
pub struct Guard {
    /// The workspace's environment: `development`, `test`, `production`, or none.
    pub environment: Option<String>,
    /// The test list: who its runs may reach.
    pub allowed: Allowed,
    /// `[TEST]` at the start of what a test send says: its text, its subject, an event's title.
    pub mark: bool,
    /// The hosts of messaging services an HTTP step may reach anyway (`allow_raw`), each its admin's choice.
    pub raw_hosts: Vec<String>,
    /// The workspace's test customers.
    pub identities: identities::Identities,
}

impl Guard {
    /// Whether it holds sends to anyone not on the test list: a development or test workspace's.
    pub fn holds(&self) -> bool {
        matches!(self.environment.as_deref(), Some("development" | "test"))
    }

    /// Whether `r` may be reached: on the test list, or one of the workspace's test customers.
    pub fn allows(&self, r: &Recipient) -> bool {
        self.allowed.allows(r) || self.identities.named(r)
    }

    /// The environment, in words: `test`, `development`.
    pub(crate) fn environment_word(&self) -> &str {
        self.environment.as_deref().unwrap_or("test")
    }
}

/// Where a run's effects read their workspace's guard: the studio's settings as they are now, so a change applies to
/// the next send.
pub trait Source: Send + Sync + std::fmt::Debug {
    /// The guard now; none for a workspace that has none (no environment, no test customers).
    fn guard(&self) -> Option<Arc<Guard>>;
}

/// What a held send's step says in its run's history.
pub const NOT_ON_THE_LIST: &str = "not on the test list";
/// What `[TEST]` marks are written as.
pub const MARK: &str = "[TEST] ";

/// The result of a send held: `would_send` (what it would have sent, its secrets masked), whom it was held for, and
/// why.
pub(crate) fn held(would_send: Json, blocked: &[String], why: &str) -> Value {
    Value::from_json(&serde_json::json!({
        "held": true, "would_send": would_send, "recipients_blocked": blocked, "why": why,
    }))
}

/// Whether `answer` is a held send's.
pub(crate) fn is_held(answer: &Value) -> bool {
    matches!(answer, Value::Record(r) if matches!(r.get("held"), Some(Value::Bool(true))) && r.contains_key("would_send"))
}

/// What a step's record says beside a held send's result: `held` and why. None for any other answer.
pub(crate) fn held_note(answer: &Value) -> Option<Value> {
    let Value::Record(r) = answer else {
        return None;
    };
    if !is_held(answer) {
        return None;
    }
    let why = r
        .get("why")
        .map(crate::template::as_text)
        .unwrap_or_else(|| NOT_ON_THE_LIST.to_owned());
    let mut note = Record::new();
    note.insert("held".to_owned(), Value::text(why.as_str()));
    Some(Value::record(note))
}

tokio::task_local! {
    /// What the guard says of the step being run, beside its result: attendees taken off, a test customer reached.
    static SAID: Arc<Mutex<Record>>;
}

/// Runs `step`, gathering what the guard says of it as it is sent: the note for its record, none when it said
/// nothing.
pub(crate) async fn noting<F: Future>(step: F) -> (F::Output, Option<Value>) {
    let said = Arc::new(Mutex::new(Record::new()));
    // On the heap: a step's future is large, and a run within a run (a sub-workflow, an agent's tool) nests them.
    let out = SAID.scope(Arc::clone(&said), Box::pin(step)).await;
    let note = said.lock().ok().map(|r| r.clone()).filter(|r| !r.is_empty());
    (out, note.map(Value::record))
}

/// Says `name: value` of the step being run, where its note is gathered (a step's own run; not an approval's
/// message, whose step is not the send).
pub(crate) fn say(name: &str, value: Value) {
    let _ = SAID.try_with(|said| {
        if let Ok(mut said) = said.lock() {
            said.insert(name.to_owned(), value);
        }
    });
}

/// The steps of `workflow` that send to people, as the guard sees them: each `email` step, each app action that
/// marks a recipient or is a messaging service's change, and each HTTP step to a messaging service's host. What a
/// guard check ("Try the guard") expects held.
pub fn sends(workflow: &crate::Workflow) -> Vec<String> {
    let mut out = Vec::new();
    crate::preflight::each(&workflow.steps, &mut |step| {
        let sends = match &step.kind {
            crate::Kind::Email(_) => true,
            crate::Kind::Defined(d) => d.app.action(Some(&d.action)).is_some_and(|(_, a)| {
                a.write && (a.inputs.iter().any(|i| i.recipient.is_some()) || raw::reaches_people(d.app))
            }),
            crate::Kind::Http(http) => raw::warnings_of(http).is_some(),
            _ => false,
        };
        if sends {
            out.push(step.name.clone());
        }
    });
    out
}

/// What a run outline keeps of a step's guard note (Keep nothing): whether it was held, went to a test customer,
/// had attendees taken off - words and counts the workflow itself gives, never a recipient.
pub fn outlined(step: &Json, out: &mut serde_json::Map<String, Json>) {
    if step.get("held").is_some_and(|h| !h.is_null()) {
        out.insert("held".to_owned(), Json::Bool(true));
    }
    for name in [identities::FIELD, "attendees_removed"] {
        if let Some(v) = step.get(name).filter(|v| v.is_boolean() || v.is_number()) {
            out.insert(name.to_owned(), v.clone());
        }
    }
}
