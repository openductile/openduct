// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `intake` step (*Fill in fields by conversation*): a conversation that fills in a record of fields - a
//! maintenance report, a booking, a claim - one run for each message a person sends (or each burst of them gathered),
//! the record kept under a key between runs.
//!
//! ```yaml
//! - name: report
//!   intake:
//!     key: '{{ value.from }}'                 # one record per sender
//!     store: { table: maintenance_intake }    # or postgres / redis / mongodb / broker, as agent memory takes them
//!     message: '{{ value.text }}'
//!     choice: '{{ value.button_id }}'         # a tapped button or list row, when the channel gives one
//!     credential: model                       # the model that reads what each message gives
//!     fields:
//!       - { name: unit, ask: "Which flat or unit is it?" }
//!       - { name: urgency, ask: "How urgent is it?", choices: [Emergency, Soon, Can wait] }
//!       - { name: photo, ask: "Can you send a photo? (or say skip)", type: file, required: false }
//!     attempts: 2                             # per field, then hand_off
//!     confirm: true                           # a summary, then yes or a correction
//!     expires: 2d                             # a record untouched this long starts afresh
//! ```
//!
//! A conversation run by a model forgets what it was told, asks the same question twice and gets stuck. Here the
//! model does one narrow job: it reads what one message gives for the fields ([`ask`]), and is given the message and
//! the fields - never the key, the stored record or anything said before. Everything else is rules ([`rules`]): the
//! record is loaded at the start of every run ([`store`]), a tapped choice or a restart word is read without a model,
//! the values found are checked against their fields, the next question is the first field still empty, a field that
//! gets nothing counts an attempt, past `attempts` the conversation is handed to a person, and with every field filled
//! a summary asks for a yes. The reply is worded from the step's own questions ([`words`]); the step sends nothing,
//! so it works on every channel. Each turn is kept in the record's history: the message, what was found, what was
//! asked.

use std::time::Duration;

use openduct_expr::{Env, Value};
use serde_json::Value as Json;

use crate::agent::MemoryStore;
use crate::run::Effects;
use crate::template::Template;

mod ask; // what a message gives, read by the model (or a recording, or the rules alone)
mod read; // the step's settings
mod rules; // the record, and what happens next
mod store; // where the record is kept, and one turn at a time for each key
mod words; // replies, buttons, summaries; values checked against their fields

pub use store::Held;

pub(crate) use read::read;

/// The most fields one step fills, the most choices one field offers.
pub const MAX_FIELDS: usize = 30;
pub const MAX_CHOICES: usize = 50;
/// The most turns a record's history keeps: the oldest are let go.
pub const MAX_HISTORY: usize = 50;
/// The most characters of a message the history keeps, and of one value a field takes.
pub const MAX_MESSAGE: usize = 1_000;
pub const MAX_VALUE: usize = 2_000;

/// An `intake` step.
#[derive(Debug, Clone)]
pub struct IntakeStep {
    /// Whose conversation: one record for each.
    pub(crate) key: Template,
    /// The words of the message.
    pub(crate) message: Template,
    /// A tapped button's or list row's id, when the channel gives one.
    pub(crate) choice: Option<Template>,
    /// A file the message came with (a photo's id, a run's file), for a field of type file.
    pub(crate) file: Option<Template>,
    /// The model that reads the messages: none, and each message answers the field asked, as the rules read it.
    pub(crate) credential: Option<String>,
    pub(crate) model: Option<String>,
    /// More for the model to go by, beside what the step tells it.
    pub(crate) instructions: Option<String>,
    pub(crate) fields: Vec<Field>,
    pub(crate) store: MemoryStore,
    /// The tries one field gets before the conversation is handed to a person.
    pub(crate) attempts: u32,
    pub(crate) restart_words: Vec<String>,
    pub(crate) yes_words: Vec<String>,
    pub(crate) skip_words: Vec<String>,
    /// Whether a summary asks for a yes before the record is done.
    pub(crate) confirm: bool,
    /// How long a record untouched is kept: then the next message starts afresh.
    pub(crate) expires: Duration,
    /// Whether the model words the reply in the person's language (the questions are the step's own otherwise).
    pub(crate) word_with_model: bool,
    pub(crate) texts: Texts,
}

/// One field the conversation fills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Field {
    pub(crate) name: String,
    /// What the summary calls it: its name, written plainly, unless said.
    pub(crate) label: String,
    /// The question that asks for it; a field with none is taken when given, never asked.
    pub(crate) ask: Option<String>,
    pub(crate) kind: FieldKind,
    pub(crate) required: bool,
    /// More for the model about it.
    pub(crate) description: Option<String>,
}

/// What a field holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FieldKind {
    Text,
    Number,
    Integer,
    Boolean,
    /// A day, as 2026-12-14.
    Date,
    /// A file the message came with: its id or the run's file, as the channel gives it.
    File,
    /// One of these, written as they are.
    Choice(Vec<String>),
}

/// The step's own words, beside each field's question: English unless the step says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Texts {
    /// Said before the first question of a new conversation.
    pub(crate) start: String,
    /// Said before a question asked again.
    pub(crate) again: String,
    /// Said after a restart word, before the first question.
    pub(crate) restarted: String,
    /// Said before the summary, and after it.
    pub(crate) check: String,
    pub(crate) confirm: String,
    /// Said when the person wants to change something: the fields are offered as buttons.
    pub(crate) change: String,
    /// The summary's buttons.
    pub(crate) yes_button: String,
    pub(crate) change_button: String,
    pub(crate) done: String,
    pub(crate) hand_off: String,
}

/// The texts every step has unless it says otherwise.
pub(crate) const TEXTS: [(&str, &str); 10] = [
    ("start", ""),
    ("again", "Sorry, I did not get that."),
    ("restarted", "Let us start again."),
    ("check", "Please check:"),
    ("confirm", "Is this right? Reply yes, or say what to change."),
    ("change", "What should be changed?"),
    ("yes_button", "Yes"),
    ("change_button", "Change something"),
    ("done", "Thank you, that is everything."),
    (
        "hand_off",
        "Thank you. Someone from our team will take it from here.",
    ),
];

impl IntakeStep {
    /// The field called `name`.
    pub(crate) fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// Where its records are kept, when that is OpenDuct itself: a data table, or the broker.
    pub(crate) fn kept_by_openduct(&self) -> bool {
        matches!(self.store, MemoryStore::Broker | MemoryStore::Table { .. })
    }

    /// The data table its records are kept in, with the columns it needs: what the studio offers to make.
    pub(crate) fn table(&self) -> Option<(String, Vec<crate::tables::Column>)> {
        let MemoryStore::Table { table } = &self.store else {
            return None;
        };
        let columns = crate::agent::TABLE_COLUMNS
            .iter()
            .map(|(name, kind)| crate::tables::Column {
                name: (*name).to_owned(),
                kind: *kind,
            })
            .collect();
        Some((table.clone(), columns))
    }

    /// Runs one turn - of the workflow `asked_by.0`, step `asked_by.1` - on the message this run was given. Boxed: a
    /// turn's future is large, and the code that runs any step would otherwise make room for it on the stack in every
    /// run, intake or not.
    pub(crate) fn run<'a>(
        &'a self,
        effects: &'a dyn Effects,
        asked_by: (&'a str, &'a str),
        env: &'a Env<'_>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>> {
        Box::pin(self.turned(effects, asked_by, env))
    }

    async fn turned(
        &self,
        effects: &dyn Effects,
        asked_by: (&str, &str),
        env: &Env<'_>,
    ) -> Result<Value, String> {
        let said = |t: Option<&Template>, name: &str| -> Result<String, String> {
            match t {
                Some(t) => Ok(t
                    .render(env)
                    .map_err(|e| format!("{name}: {e}"))?
                    .trim()
                    .to_owned()),
                None => Ok(String::new()),
            }
        };
        let key = said(Some(&self.key), "key")?;
        let given = rules::Given {
            message: said(Some(&self.message), "message")?,
            choice: said(self.choice.as_ref(), "choice")?,
            file: match &self.file {
                Some(t) => match t.value(env).map_err(|e| format!("file: {e}"))? {
                    Value::Null => None,
                    Value::Text(s) if s.trim().is_empty() => None,
                    other => Some(crate::ai_steps::as_json(&other)),
                },
                None => None,
            },
        };
        let place = store::Place::of(asked_by, &key)?;
        let held = effects.intake_held();
        let turned = store::turn(self, effects, &place, held, asked_by.1, given, ask::Asking::AsSet).await?;
        Ok(Value::from_json(&turned))
    }
}

/// The most messages one conversation played in the studio holds.
pub const MAX_PLAYED: usize = 50;

/// Plays a conversation through an intake step's settings, as the studio's preview does: each message in turn
/// (`{message, choice, file}`), the record held only for this, nothing kept. The settings are read as a workflow
/// file of `format` reads them. With `model`, the step's model reads the messages (through `effects`, a preview's,
/// which ask a model for real and write nothing); without, each message answers the field asked, as the rules read
/// it. Each turn's result, in order.
pub async fn play(
    settings: &Json,
    format: Option<&Json>,
    messages: &[Json],
    effects: &dyn Effects,
    model: bool,
) -> Result<Vec<Json>, String> {
    let file = serde_json::json!({
        "name": "Played", "format": format, "trigger": "manual",
        "steps": [{ "name": "intake", "intake": settings }],
    });
    let workflow = crate::model::Workflow::from_json(&file, None)?;
    let Some(crate::model::Kind::Extra(extra)) = workflow.steps.first().map(|s| &s.kind) else {
        return Err("not an intake step".to_owned());
    };
    let crate::extra_steps::ExtraStep::Intake(intake) = &**extra else {
        return Err("not an intake step".to_owned());
    };
    if messages.is_empty() || messages.len() > MAX_PLAYED {
        return Err(format!(
            "messages: 1 to {MAX_PLAYED}, each a message, a choice or a file"
        ));
    }
    let held = Held::default();
    let place = store::Place::held("played");
    let asking = if model {
        ask::Asking::AsSet
    } else {
        ask::Asking::Rules
    };
    let mut turns = Vec::new();
    for (i, m) in messages.iter().enumerate() {
        let text = |name: &str| match m.get(name) {
            Some(Json::String(s)) => s.trim().to_owned(),
            Some(Json::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        let given = rules::Given {
            message: text("message"),
            choice: text("choice"),
            file: m.get("file").filter(|f| !f.is_null()).cloned(),
        };
        if given.message.is_empty() && given.choice.is_empty() && given.file.is_none() {
            return Err(format!("messages[{i}]: a message, a choice or a file"));
        }
        turns.push(store::turn(intake, effects, &place, Some(&held), "intake", given, asking).await?);
    }
    Ok(turns)
}

#[cfg(test)]
mod tests;
