// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A conversation's record, and what happens next - decided by rules, never by the model, so the conversation cannot
//! repeat itself or loop: the next question is the first field still empty, a field that gets nothing counts an
//! attempt, past the step's `attempts` a person takes over, and with every field filled a summary asks for a yes.

use std::collections::BTreeMap;

use serde_json::{Map, Value as Json, json};

use super::words::{self, Reply};
use super::{FieldKind, IntakeStep, MAX_HISTORY, MAX_MESSAGE};

/// What one run was given: the message's words, a tapped choice's id, a file it came with.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Given {
    pub(crate) message: String,
    pub(crate) choice: String,
    pub(crate) file: Option<Json>,
}

/// Where a conversation stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Stage {
    /// A field is being asked.
    #[default]
    Asking,
    /// The summary is shown, waiting for a yes or a correction.
    Confirm,
    /// The person wants to change something: the fields are offered.
    Change,
    Done,
    /// A person takes it from here: nothing more is asked.
    HandOff,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::Asking => "asking",
            Self::Confirm => "confirm",
            Self::Change => "change",
            Self::Done => "done",
            Self::HandOff => "hand_off",
        }
    }

    fn of(name: &str) -> Self {
        match name {
            "confirm" => Self::Confirm,
            "change" => Self::Change,
            "done" => Self::Done,
            "hand_off" => Self::HandOff,
            _ => Self::Asking,
        }
    }
}

/// A conversation's record, as it is kept between runs.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Record {
    /// The fields filled, by name.
    pub(crate) fields: Map<String, Json>,
    /// Fields that need not be filled, asked once and passed.
    pub(crate) passed: Vec<String>,
    pub(crate) stage: Stage,
    /// The field asked last.
    pub(crate) asked: Option<String>,
    /// The tries each field has had that gave nothing.
    pub(crate) attempts: BTreeMap<String, u32>,
    /// The answers to the summary that were neither a yes nor a correction.
    pub(crate) confirm_attempts: u32,
    pub(crate) turn: u64,
    /// When it began, and when it last changed: milliseconds since 1970.
    pub(crate) started: i64,
    pub(crate) updated: i64,
    /// Each turn: the message, what was found, what was asked. The last [`MAX_HISTORY`].
    pub(crate) history: Vec<Json>,
}

impl Record {
    fn fresh(now: i64) -> Self {
        Self {
            started: now,
            updated: now,
            ..Self::default()
        }
    }

    pub(crate) fn to_json(&self) -> Json {
        json!({
            "schema": 1,
            "fields": self.fields,
            "passed": self.passed,
            "stage": self.stage.name(),
            "asked": self.asked,
            "attempts": self.attempts,
            "confirm_attempts": self.confirm_attempts,
            "turn": self.turn,
            "started": self.started,
            "updated": self.updated,
            "history": self.history,
        })
    }

    /// A record as it was kept; none when what was kept is not one.
    pub(crate) fn from_json(kept: &Json) -> Option<Self> {
        let s = kept.as_object()?;
        let number = |name: &str| s.get(name).and_then(Json::as_i64).unwrap_or_default();
        Some(Self {
            fields: s.get("fields")?.as_object()?.clone(),
            passed: s
                .get("passed")
                .and_then(Json::as_array)
                .map(|l| l.iter().filter_map(Json::as_str).map(str::to_owned).collect())
                .unwrap_or_default(),
            stage: Stage::of(s.get("stage").and_then(Json::as_str).unwrap_or_default()),
            asked: s.get("asked").and_then(Json::as_str).map(str::to_owned),
            attempts: s
                .get("attempts")
                .and_then(Json::as_object)
                .map(|a| {
                    a.iter()
                        .filter_map(|(k, v)| Some((k.clone(), u32::try_from(v.as_u64()?).ok()?)))
                        .collect()
                })
                .unwrap_or_default(),
            confirm_attempts: u32::try_from(number("confirm_attempts")).unwrap_or_default(),
            turn: u64::try_from(number("turn")).unwrap_or_default(),
            started: number("started"),
            updated: number("updated"),
            history: s
                .get("history")
                .and_then(Json::as_array)
                .cloned()
                .unwrap_or_default(),
        })
    }

    fn filled(&self, name: &str) -> bool {
        self.fields.get(name).is_some_and(|v| !v.is_null())
    }
}

/// Why a turn began on a new record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fresh {
    /// It goes on with the record kept.
    No,
    /// There was none.
    New,
    /// The one kept was untouched longer than the step's `expires`.
    Expired,
    /// The one kept was done: this message begins another.
    AfterDone,
}

/// The record this turn works on: the one kept, or a new one - when none was kept, it expired, or it was done.
pub(crate) fn begin(step: &IntakeStep, kept: Option<&Json>, now: i64) -> (Record, Fresh) {
    let Some(record) = kept.and_then(Record::from_json) else {
        return (Record::fresh(now), Fresh::New);
    };
    let expires = i64::try_from(step.expires.as_millis()).unwrap_or(i64::MAX);
    if now.saturating_sub(record.updated) >= expires {
        return (Record::fresh(now), Fresh::Expired);
    }
    if record.stage == Stage::Done {
        return (Record::fresh(now), Fresh::AfterDone);
    }
    (record, Fresh::No)
}

/// What a message is, as the rules read it before any model is asked.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Read {
    /// A restart word: the record is cleared.
    Restart,
    /// A person has the conversation: nothing is read.
    Held,
    /// A field chosen to change: asked again.
    AskAgain(String),
    /// A yes to the summary.
    Yes,
    /// The person wants to change something.
    Change,
    /// A field that need not be filled, passed.
    Skip(String),
    /// A value for a field: a choice tapped or written as it is.
    Fill(String, Json),
    /// Words to read for what they give: the model reads them (or, with none, the rules alone).
    Words,
    /// Nothing at all.
    Nothing,
}

/// The message read plainly: what it is, and a file it came with for a field that takes one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Plain {
    pub(crate) read: Read,
    pub(crate) file: Option<(String, Json)>,
}

/// Reads what needs no model: a restart word, a tap, a file, a yes, a skip, a choice written as it is.
pub(crate) fn read_plainly(step: &IntakeStep, record: &Record, given: &Given) -> Plain {
    let plain = |read| Plain { read, file: None };
    if words::is_one_of(&step.restart_words, &given.message)
        || words::is_one_of(&step.restart_words, &given.choice)
    {
        return plain(Read::Restart);
    }
    if record.stage == Stage::HandOff {
        return plain(Read::Held);
    }
    let confirming = matches!(record.stage, Stage::Confirm | Stage::Change);
    let asked = record
        .asked
        .as_deref()
        .and_then(|a| step.field(a))
        .filter(|_| !confirming);
    let choice = given.choice.as_str();
    if !choice.is_empty() {
        if let Some(name) = choice.strip_prefix(words::CHANGE_FIELD)
            && step.field(name).is_some_and(|f| f.ask.is_some())
        {
            return plain(Read::AskAgain(name.to_owned()));
        }
        if confirming && words::plain(choice) == words::YES {
            return plain(Read::Yes);
        }
        if confirming && words::plain(choice) == words::CHANGE {
            return plain(Read::Change);
        }
        if let Some(field) = asked
            && let Ok(value) = chosen(field, choice)
        {
            return plain(Read::Fill(field.name.clone(), value));
        }
        // A tap on an earlier question's button: the one field whose choices have it.
        let mut fits = step.fields.iter().filter_map(|f| match &f.kind {
            FieldKind::Choice(c) => words::choice_of(c, choice).map(|v| (f.name.clone(), Json::String(v))),
            _ => None,
        });
        if let (Some((name, value)), None) = (fits.next(), fits.next()) {
            return plain(Read::Fill(name, value));
        }
    }
    // A file, for the field asked when it takes one, else the first that does and is still empty.
    let file = given.file.as_ref().and_then(|file| {
        let target = asked.filter(|f| f.kind == FieldKind::File).or_else(|| {
            step.fields
                .iter()
                .find(|f| f.kind == FieldKind::File && !record.filled(&f.name))
        })?;
        Some((target.name.clone(), file.clone()))
    });
    let words = given.message.as_str();
    let read = if words.is_empty() {
        Read::Nothing
    } else if confirming && words::is_one_of(&step.yes_words, words) {
        Read::Yes
    } else if let Some(field) = (record.stage == Stage::Change)
        .then(|| {
            let said = words::plain(words);
            step.fields.iter().find(|f| {
                f.ask.is_some() && (words::plain(&f.label) == said || words::plain(&f.name) == said)
            })
        })
        .flatten()
    {
        Read::AskAgain(field.name.clone())
    } else if let Some(field) = asked.filter(|f| !f.required && words::is_one_of(&step.skip_words, words)) {
        Read::Skip(field.name.clone())
    } else if let Some(field) = asked.filter(|f| matches!(f.kind, FieldKind::Choice(_)))
        && let Ok(value) = chosen(field, words)
    {
        Read::Fill(field.name.clone(), value)
    } else {
        Read::Words
    };
    Plain { read, file }
}

/// A choice said for `field`, as it takes it.
fn chosen(field: &super::Field, said: &str) -> Result<Json, String> {
    match &field.kind {
        FieldKind::Choice(_) | FieldKind::Boolean => words::check(field, &Json::String(said.to_owned())),
        _ => Err("not a choice".to_owned()),
    }
}

/// What the rules alone read in the words: the message is the answer to the field asked. What a test run, a step
/// with no model and a preview without one go by.
pub(crate) fn stand_in(step: &IntakeStep, record: &Record, message: &str) -> Map<String, Json> {
    let mut found = Map::new();
    if let Some(field) = record
        .asked
        .as_deref()
        .and_then(|a| step.field(a))
        .filter(|f| record.stage == Stage::Asking && f.kind != FieldKind::File)
    {
        found.insert(field.name.clone(), Json::String(message.to_owned()));
    }
    found
}

/// What a turn came to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Outcome {
    pub(crate) record: Record,
    /// As the result says it: asking, confirm, done, hand_off, or restarted.
    pub(crate) stage: &'static str,
    pub(crate) reply: Reply,
    pub(crate) buttons: Vec<Json>,
    /// What this message gave, as the fields took it; and what was found that they did not take, with why.
    pub(crate) found: Map<String, Json>,
    pub(crate) refused: Map<String, Json>,
}

/// One turn: what the message gave (`found`, when its words were read) put in the record, and what happens next.
pub(crate) fn turn(
    step: &IntakeStep,
    mut record: Record,
    fresh: Fresh,
    plain: Plain,
    found: Option<Map<String, Json>>,
    now: i64,
) -> Outcome {
    let texts = &step.texts;
    let (asked_before, stage_before) = (record.asked.clone(), record.stage);
    let mut accepted = Map::new();
    let mut refused = Map::new();
    let mut reply = Reply::default();
    let mut said = None;
    let mut answered = false; // a skip passes the field asked
    if let Some((name, file)) = plain.file {
        accepted.insert(name, file);
    }
    match plain.read {
        Read::Restart => {
            record = Record::fresh(now);
            accepted.clear();
            said = Some("restarted");
            reply.say(&texts.restarted);
        }
        Read::Held => {
            // Nothing more is said: a person has it. The message is kept in the history for them.
            record.turn += 1;
            record.updated = now;
            return finish(
                record,
                ("hand_off", reply, Vec::new()),
                (accepted, refused),
                asked_before,
                now,
            );
        }
        Read::AskAgain(name) => {
            record.fields.remove(&name);
            record.passed.retain(|p| *p != name);
            record.attempts.remove(&name);
            record.confirm_attempts = 0;
            record.stage = Stage::Asking;
            record.asked = Some(name.clone());
            record.turn += 1;
            record.updated = now;
            let buttons = step.field(&name).map(words::choice_buttons).unwrap_or_default();
            if let Some(ask) = step.field(&name).and_then(|f| f.ask.as_deref()) {
                reply.say(ask);
            }
            return finish(
                record,
                ("asking", reply, buttons),
                (accepted, refused),
                asked_before,
                now,
            );
        }
        Read::Yes => {
            record.stage = Stage::Done;
            record.asked = None;
            record.turn += 1;
            record.updated = now;
            reply.say(&texts.done);
            return finish(
                record,
                ("done", reply, Vec::new()),
                (accepted, refused),
                asked_before,
                now,
            );
        }
        Read::Change => {
            record.stage = Stage::Change;
            record.asked = None;
            record.turn += 1;
            record.updated = now;
            reply.say(&texts.change);
            let buttons = words::change_buttons(step);
            return finish(
                record,
                ("confirm", reply, buttons),
                (accepted, refused),
                asked_before,
                now,
            );
        }
        Read::Skip(name) => {
            if !record.passed.contains(&name) {
                record.passed.push(name);
            }
            answered = true;
        }
        Read::Fill(name, value) => {
            accepted.insert(name, value);
        }
        Read::Words => {
            for (name, value) in found.unwrap_or_default() {
                let Some(field) = step.field(&name).filter(|f| f.kind != FieldKind::File) else {
                    continue;
                };
                if value.is_null() {
                    continue;
                }
                match words::check(field, &value) {
                    Ok(v) => {
                        accepted.insert(name, v);
                    }
                    Err(why) => {
                        refused.insert(name, Json::String(why));
                    }
                }
            }
        }
        Read::Nothing => {}
    }
    // What was found replaces what was there: a correction ("actually it's flat 12") is a value like any other.
    for (name, value) in &accepted {
        record.fields.insert(name.clone(), value.clone());
        record.passed.retain(|p| p != name);
        record.attempts.remove(name);
    }
    // The field asked that got nothing - with nothing else given, or what was given for it refused - counts a try;
    // one that need not be filled is passed instead.
    let mut tried_again = false;
    if said.is_none() {
        match stage_before {
            Stage::Asking => {
                if let Some(field) = asked_before.as_deref().and_then(|a| step.field(a))
                    && !answered
                    && !accepted.contains_key(&field.name)
                    && (accepted.is_empty() || refused.contains_key(&field.name))
                    && !record.filled(&field.name)
                {
                    if field.required {
                        *record.attempts.entry(field.name.clone()).or_default() += 1;
                        tried_again = true;
                    } else if !record.passed.contains(&field.name) {
                        record.passed.push(field.name.clone());
                    }
                }
            }
            Stage::Confirm | Stage::Change => {
                if accepted.is_empty() {
                    record.confirm_attempts += 1;
                    tried_again = true;
                } else {
                    record.confirm_attempts = 0;
                }
            }
            Stage::Done | Stage::HandOff => {}
        }
    }
    record.turn += 1;
    record.updated = now;
    let (stage, buttons) = next(step, &mut record, &mut reply, fresh, tried_again);
    let stage = said.unwrap_or(stage);
    finish(
        record,
        (stage, reply, buttons),
        (accepted, refused),
        asked_before,
        now,
    )
}

/// What is asked next, put in `reply`: a person takes over past the tries, else the first field still to ask, else
/// the summary (or done).
fn next(
    step: &IntakeStep,
    record: &mut Record,
    reply: &mut Reply,
    fresh: Fresh,
    tried_again: bool,
) -> (&'static str, Vec<Json>) {
    let texts = &step.texts;
    let spent =
        record.attempts.values().any(|n| *n >= step.attempts) || record.confirm_attempts >= step.attempts;
    if spent {
        record.stage = Stage::HandOff;
        record.asked = None;
        reply.pieces.clear();
        reply.say(&texts.hand_off);
        return ("hand_off", Vec::new());
    }
    let to_ask = step.fields.iter().find(|f| {
        f.ask.is_some() && !record.filled(&f.name) && !(!f.required && record.passed.contains(&f.name))
    });
    if let Some(field) = to_ask {
        if fresh != Fresh::No && record.turn <= 1 {
            reply.say(&texts.start);
        }
        if tried_again && record.asked.as_deref() == Some(field.name.as_str()) {
            reply.say(&texts.again);
        }
        reply.say(field.ask.as_deref().unwrap_or_default());
        record.stage = Stage::Asking;
        record.asked = Some(field.name.clone());
        return ("asking", words::choice_buttons(field));
    }
    record.asked = None;
    if step.confirm {
        if tried_again {
            reply.say(&texts.again);
        }
        let summary = words::summary(step, &record.fields, texts);
        if !reply.pieces.is_empty() && !summary.pieces.is_empty() {
            reply.pieces.push((" ".to_owned(), false));
        }
        reply.pieces.extend(summary.pieces);
        record.stage = Stage::Confirm;
        return ("confirm", words::confirm_buttons(texts));
    }
    record.stage = Stage::Done;
    reply.say(&texts.done);
    ("done", Vec::new())
}

/// What a turn says: its stage as the result names it, the reply and its buttons.
type Said = (&'static str, Reply, Vec<Json>);

/// The turn kept in the record's history - what was asked before it, what it found and refused - and the outcome.
fn finish(
    mut record: Record,
    (stage, reply, buttons): Said,
    (found, refused): (Map<String, Json>, Map<String, Json>),
    asked_before: Option<String>,
    now: i64,
) -> Outcome {
    let at = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(now)
        .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
        .unwrap_or_default();
    let mut entry = json!({ "turn": record.turn, "at": at, "asked": asked_before, "found": found, "stage": stage, "next": record.asked });
    if !refused.is_empty()
        && let Some(e) = entry.as_object_mut()
    {
        e.insert("refused".to_owned(), Json::Object(refused.clone()));
    }
    record.history.push(entry);
    if record.history.len() > MAX_HISTORY {
        let over = record.history.len() - MAX_HISTORY;
        record.history.drain(..over);
    }
    Outcome {
        record,
        stage,
        reply,
        buttons,
        found,
        refused,
    }
}

/// The message as the history keeps it, with the turn just added: its words cut short, the choice and whether a
/// file came. Put in after the turn, so a turn that is replayed is kept the same.
pub(crate) fn note_message(record: &mut Record, given: &Given) {
    if let Some(Json::Object(entry)) = record.history.last_mut() {
        let message: String = given.message.chars().take(MAX_MESSAGE).collect();
        entry.insert("message".to_owned(), Json::String(message));
        if !given.choice.is_empty() {
            entry.insert("choice".to_owned(), Json::String(given.choice.clone()));
        }
        if given.file.is_some() {
            entry.insert("file".to_owned(), Json::Bool(true));
        }
    }
}
