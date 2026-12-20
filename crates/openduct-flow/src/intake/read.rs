// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An `intake` step's settings, read and checked when the workflow is read.

use std::time::Duration;

use serde_json::{Map, Value as Json, json};

use super::{Field, FieldKind, IntakeStep, MAX_CHOICES, MAX_FIELDS, TEXTS, Texts};
use crate::agent::MemoryStore;
use crate::template::Template;

/// The settings an intake step takes.
const SETTINGS: &[&str] = &[
    "key",
    "message",
    "choice",
    "file",
    "credential",
    "model",
    "instructions",
    "fields",
    "store",
    "attempts",
    "restart_words",
    "yes_words",
    "skip_words",
    "confirm",
    "expires",
    "word_with_model",
    "texts",
];
/// What one field says.
const FIELD: &[&str] = &[
    "name",
    "label",
    "ask",
    "type",
    "choices",
    "required",
    "description",
];
/// The kinds of field: and a field with `choices` is one of them.
const TYPES: &[&str] = &["string", "number", "integer", "boolean", "date", "file"];
/// The tries one field gets: unless said, and at most.
const ATTEMPTS: u32 = 2;
const MOST_ATTEMPTS: u32 = 10;
/// How long a record untouched is kept: unless said, and the least and most.
const EXPIRES: Duration = Duration::from_secs(2 * 86_400);
const LEAST_EXPIRES: Duration = Duration::from_secs(60);
const MOST_EXPIRES: Duration = Duration::from_secs(365 * 86_400);
/// The data table records are kept in when the step names no store.
pub(crate) const TABLE: &str = "intake";
/// The longest question, description, label, choice and word.
const LONGEST: usize = 1_000;
const LONGEST_NAME: usize = 100;
/// The most words in one list of words.
const MOST_WORDS: usize = 20;

/// The words read without a model, unless the step gives its own.
const RESTART_WORDS: &[&str] = &["start over", "restart", "reset"];
const YES_WORDS: &[&str] = &[
    "yes",
    "y",
    "yeah",
    "yep",
    "ok",
    "okay",
    "confirm",
    "correct",
    "that's right",
];
const SKIP_WORDS: &[&str] = &["skip", "no", "none", "no thanks", "nope"];

fn text<'a>(s: &'a Map<String, Json>, name: &str) -> Option<&'a str> {
    s.get(name)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn short(value: Option<&Json>, at: &str, most: usize) -> Result<Option<String>, String> {
    match value {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(t)) if t.chars().count() <= most => {
            Ok(Some(t.trim().to_owned()).filter(|t| !t.is_empty()))
        }
        Some(_) => Err(format!("{at}: a text of at most {most} characters")),
    }
}

fn flag(s: &Map<String, Json>, name: &str, at: &str, default: bool) -> Result<bool, String> {
    match s.get(name) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{at}.{name}: true or false")),
    }
}

/// A field's name as the summary says it: `issue_type` is "Issue type".
fn plain(name: &str) -> String {
    let spaced = name.replace('_', " ");
    let mut chars = spaced.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// Reads an `intake` step written at `at`; `template` reads its formulas as the workflow does.
pub(crate) fn read(
    body: &Json,
    at: &str,
    template: impl Fn(&Json, &str) -> Result<Template, String>,
) -> Result<IntakeStep, String> {
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: a set of settings"))?;
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of intake ({})",
            SETTINGS.join(", ")
        ));
    }
    let formula = |name: &str, what: &str| -> Result<Option<Template>, String> {
        match s.get(name) {
            None | Some(Json::Null) => Ok(None),
            Some(v) if v.as_str().is_some_and(|t| t.trim().is_empty()) => Ok(None),
            Some(v) => template(v, &format!("{at}.{name}")).map(Some),
        }
        .and_then(|t| match t {
            None if !what.is_empty() => Err(format!("{at}.{name}: {what}")),
            other => Ok(other),
        })
    };
    let key = formula(
        "key",
        "whose conversation it is, as '{{ value.from }}' - one record for each",
    )?;
    let message = formula("message", "the message's words, as '{{ value.text }}'")?;
    let (Some(key), Some(message)) = (key, message) else {
        return Err(format!("{at}: key and message"));
    };
    let credential = text(s, "credential").map(str::to_owned);
    let word_with_model = flag(s, "word_with_model", at, false)?;
    if word_with_model && credential.is_none() {
        return Err(format!(
            "{at}.word_with_model: the model that words the replies (credential)"
        ));
    }
    let fields = fields(s.get("fields"), &format!("{at}.fields"))?;
    let attempts = match s.get("attempts") {
        None | Some(Json::Null) => ATTEMPTS,
        Some(n) => n
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1..=MOST_ATTEMPTS).contains(n))
            .ok_or_else(|| format!("{at}.attempts: the tries one field gets, 1 to {MOST_ATTEMPTS}"))?,
    };
    let expires = match s.get("expires") {
        None | Some(Json::Null) => EXPIRES,
        Some(Json::String(t)) => crate::duration(t)
            .filter(|d| (LEAST_EXPIRES..=MOST_EXPIRES).contains(d))
            .ok_or_else(|| {
                format!("{at}.expires: how long a record untouched is kept, as 2d - 1m to 365d")
            })?,
        Some(_) => return Err(format!("{at}.expires: as 2d - 1m to 365d")),
    };
    Ok(IntakeStep {
        key,
        message,
        choice: formula("choice", "")?,
        file: formula("file", "")?,
        credential,
        model: short(s.get("model"), &format!("{at}.model"), LONGEST_NAME)?,
        instructions: short(s.get("instructions"), &format!("{at}.instructions"), LONGEST * 4)?,
        fields,
        store: store(s.get("store"), &format!("{at}.store"))?,
        attempts,
        restart_words: words(
            s.get("restart_words"),
            &format!("{at}.restart_words"),
            RESTART_WORDS,
        )?,
        yes_words: words(s.get("yes_words"), &format!("{at}.yes_words"), YES_WORDS)?,
        skip_words: words(s.get("skip_words"), &format!("{at}.skip_words"), SKIP_WORDS)?,
        confirm: flag(s, "confirm", at, true)?,
        expires,
        word_with_model,
        texts: texts(s.get("texts"), &format!("{at}.texts"))?,
    })
}

/// Where the records are kept: a data table unless the step says - `{table}`, or a store as an agent's memory takes
/// one (`{store: postgres, credential, table, create}`, `{store: redis, credential}`, `{store: mongodb, credential,
/// collection, create}`, `{store: broker}`).
fn store(value: Option<&Json>, at: &str) -> Result<MemoryStore, String> {
    let mut s = match value {
        None | Some(Json::Null) => {
            return Ok(MemoryStore::Table {
                table: TABLE.to_owned(),
            });
        }
        Some(Json::String(kind)) => {
            let mut s = Map::new();
            s.insert("store".to_owned(), json!(kind));
            s
        }
        Some(Json::Object(s)) => s.clone(),
        Some(_) => {
            return Err(format!(
                "{at}: where the records are kept, as {{ table: intake }}"
            ));
        }
    };
    if !s.contains_key("store") {
        s.insert("store".to_owned(), json!("table"));
    }
    if s.get("store").and_then(Json::as_str) == Some("table") && !s.contains_key("table") {
        s.insert("table".to_owned(), json!(TABLE));
    }
    if let Some(k) = s
        .keys()
        .find(|k| !crate::agent::stores::SETTINGS.contains(&k.as_str()))
    {
        return Err(format!(
            "{at}.{k}: not a setting of where records are kept ({})",
            crate::agent::stores::SETTINGS.join(", ")
        ));
    }
    crate::agent::stores::read(&s, at)
}

/// A list of words read without a model; `default` when none is given. Compared as [`super::words::plain`] has them.
fn words(value: Option<&Json>, at: &str, default: &[&str]) -> Result<Vec<String>, String> {
    let list = match value {
        None | Some(Json::Null) => return Ok(default.iter().map(|w| super::words::plain(w)).collect()),
        Some(Json::Array(list)) => list,
        Some(_) => return Err(format!("{at}: a list of words")),
    };
    if list.len() > MOST_WORDS {
        return Err(format!("{at}: at most {MOST_WORDS} words"));
    }
    list.iter()
        .enumerate()
        .map(|(i, w)| match w.as_str().map(super::words::plain) {
            Some(w) if !w.is_empty() && w.chars().count() <= LONGEST_NAME => Ok(w),
            _ => Err(format!(
                "{at}[{i}]: a word or a few, at most {LONGEST_NAME} characters"
            )),
        })
        .collect()
}

/// The step's own words, each in place of the one it has unless said ([`TEXTS`]).
fn texts(value: Option<&Json>, at: &str) -> Result<Texts, String> {
    let given = match value {
        None | Some(Json::Null) => Map::new(),
        Some(Json::Object(s)) => s.clone(),
        Some(_) => return Err(format!("{at}: the step's own words, by name")),
    };
    let names: Vec<&str> = TEXTS.iter().map(|(n, _)| *n).collect();
    if let Some(k) = given.keys().find(|k| !names.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not one of the step's words ({})",
            names.join(", ")
        ));
    }
    let mut out = Vec::new();
    for (name, default) in TEXTS {
        let said = match given.get(name) {
            None | Some(Json::Null) => default.to_owned(),
            Some(Json::String(t)) if t.chars().count() <= LONGEST => t.trim().to_owned(),
            Some(_) => return Err(format!("{at}.{name}: a text of at most {LONGEST} characters")),
        };
        out.push(said);
    }
    let mut out = out.into_iter();
    let mut next = || out.next().unwrap_or_default();
    let texts = Texts {
        start: next(),
        again: next(),
        restarted: next(),
        check: next(),
        confirm: next(),
        change: next(),
        yes_button: next(),
        change_button: next(),
        done: next(),
        hand_off: next(),
    };
    if texts.yes_button.is_empty() || texts.change_button.is_empty() {
        return Err(format!(
            "{at}: yes_button and change_button are a button's words, not empty"
        ));
    }
    Ok(texts)
}

/// The fields, in the order they are asked.
fn fields(value: Option<&Json>, at: &str) -> Result<Vec<Field>, String> {
    let list = match value {
        Some(Json::Array(list)) if !list.is_empty() && list.len() <= MAX_FIELDS => list,
        _ => {
            return Err(format!(
                "{at}: the fields it fills, 1 to {MAX_FIELDS} - each a name and its question (ask)"
            ));
        }
    };
    let mut out: Vec<Field> = Vec::new();
    for (i, one) in list.iter().enumerate() {
        let at = format!("{at}[{i}]");
        let field = field(one, &at)?;
        if out.iter().any(|f| f.name == field.name) {
            return Err(format!("{at}.name: {:?} is named twice", field.name));
        }
        out.push(field);
    }
    Ok(out)
}

fn field(value: &Json, at: &str) -> Result<Field, String> {
    let s = value
        .as_object()
        .ok_or_else(|| format!("{at}: a field - its name, its question (ask), its type or choices"))?;
    if let Some(k) = s.keys().find(|k| !FIELD.contains(&k.as_str())) {
        return Err(format!("{at}.{k}: not part of a field ({})", FIELD.join(", ")));
    }
    let name = text(s, "name").ok_or_else(|| format!("{at}.name: the field's name, as unit"))?;
    if let Some(why) = crate::tables::name_problem(name) {
        return Err(format!("{at}.name: {why}"));
    }
    let choices = match s.get("choices") {
        None | Some(Json::Null) => None,
        Some(Json::Array(list)) if !list.is_empty() && list.len() <= MAX_CHOICES => {
            let mut out: Vec<String> = Vec::new();
            for (n, c) in list.iter().enumerate() {
                let choice = match c {
                    Json::String(t) => t.trim().to_owned(),
                    Json::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                if choice.is_empty() || choice.chars().count() > LONGEST_NAME {
                    return Err(format!(
                        "{at}.choices[{n}]: a choice, at most {LONGEST_NAME} characters"
                    ));
                }
                let same = super::words::plain(&choice);
                if out.iter().any(|o| super::words::plain(o) == same) {
                    return Err(format!("{at}.choices[{n}]: {choice:?} is there twice"));
                }
                out.push(choice);
            }
            Some(out)
        }
        Some(_) => return Err(format!("{at}.choices: a list of 1 to {MAX_CHOICES} choices")),
    };
    let written = text(s, "type").unwrap_or("string");
    if !TYPES.contains(&written) {
        return Err(format!("{at}.type: {}, not {written:?}", TYPES.join(", ")));
    }
    let kind = match (choices, written) {
        (Some(c), "string") => FieldKind::Choice(c),
        (Some(_), other) => {
            return Err(format!(
                "{at}.choices: a field with choices is a string, not a {other}"
            ));
        }
        (None, "number") => FieldKind::Number,
        (None, "integer") => FieldKind::Integer,
        (None, "boolean") => FieldKind::Boolean,
        (None, "date") => FieldKind::Date,
        (None, "file") => FieldKind::File,
        (None, _) => FieldKind::Text,
    };
    let required = flag(s, "required", at, true)?;
    let ask = short(s.get("ask"), &format!("{at}.ask"), LONGEST)?;
    if required && ask.is_none() {
        return Err(format!(
            "{at}.ask: the question that asks for it - a field that must be filled is asked"
        ));
    }
    Ok(Field {
        name: name.to_owned(),
        label: short(s.get("label"), &format!("{at}.label"), LONGEST_NAME)?.unwrap_or_else(|| plain(name)),
        ask,
        kind,
        required,
        description: short(s.get("description"), &format!("{at}.description"), LONGEST)?,
    })
}
