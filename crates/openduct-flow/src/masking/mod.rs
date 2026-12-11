// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Personal data and secrets that have a recognisable shape are masked before any text leaves for a model, and put
//! back in what the model answers.
//!
//! Every JSON request to a model - an `ai` or `embed` step's, a classify, extract or summarise step's, each turn of an
//! agent, a chat's streamed answer, a guard's topics, a retrieval's question and its reranking, a computer step's
//! turns, a picture's description, a text read aloud - is masked here first. What the guard's finder finds
//! ([`crate::guard::find`]: e-mail addresses, phone numbers, cards that pass Luhn, IBANs that pass mod 97, IP
//! addresses, national id numbers that pass their checks, keys, tokens, private keys, bearer and basic credentials,
//! passwords in links) is replaced by a numbered placeholder - `[email 1]`, `[secret 2]` - the same value by the same
//! placeholder wherever it is in the request. The model's answer has each placeholder it names put back, in its text
//! and in the arguments of the tools it calls - there also when the whole argument is one written another way
//! (`email 1`). A placeholder it made up is left as it wrote it in its text, and a tool call given one does not run:
//! it is refused back to the model ([`calls`]).
//!
//! **What is kept, and where.** The values and their placeholders are kept in memory for the one call, in a
//! [`Masker`] dropped when the answer is back - never written, logged or put in a record. What a run's record says is
//! how many of each kind its step's calls masked (`masked: {email: 2}`), never what.
//!
//! **What is kept of a conversation.** What OpenDuct keeps of a model's conversation - an agent's while its run waits
//! for a person, an agent's memory - is masked the same way before it is written ([`Masker::mask_kept`]), so it holds
//! no more than the model was shown. A waiting agent needs the values back to go on: they are kept beside it, sealed
//! with the studio's key, and put back when it goes on ([`Masker::with_values`]).
//!
//! **On by default.** An installation turns it off with `openduct start --model-calls-unmasked`
//! (`OPENDUCT_MODEL_CALLS_UNMASKED`): its workflows' models are then sent what the steps give them, as written.
//!
//! **What is not masked.** Only what has one of those shapes is found: a person's name, a postal address, a date of
//! birth, an account number with no check to pass, and free text that says who someone is, go as they are. So do the
//! bytes of a file given to a model (a picture, a recording, a PDF) - only text is read - a request that is not JSON
//! (a recording sent as a form), and the request's own names, ids, settings and schemas, where its shape puts them.
//! What a tool was asked and what it answered is read whatever its fields are called.

mod calls;
mod send;

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::sync::OnceLock;

use regex::{Captures, Regex};
use serde_json::Value as Json;

use crate::guard::find::{self, Sensitive};

pub(crate) use calls::REFUSED;
pub(crate) use send::{Tally, counted, masked, restored, send};

/// The longest placeholder: `[national id 999999]`.
const LONGEST: usize = 24;

/// Fields of a model request that are no one's text: names, ids, settings, schemas, and files' bytes. They are passed
/// over where the request's own shape has them, and nowhere below what a tool was asked or answered ([`given`]).
const NOT_TEXT: &[&str] = &[
    "model",
    "role",
    "type",
    "id",
    "name",
    "tool_call_id",
    "tool_use_id",
    "call_id",
    "parameters",
    "input_schema",
    "schema",
    "json_schema",
    "response_format",
    "media_type",
    "mime_type",
    "data",
    "file_data",
    "file_id",
    "detail",
    "format",
    "voice",
    "encoding_format",
    "cache_control",
    "stream_options",
    "tool_choice",
    "thinking",
    "signature",
    "reasoning",
    "reasoning_effort",
    "modalities",
    "service_tier",
];

/// Whether a part of a model's answer is its thinking (a `messages` service's `thinking` or `redacted_thinking`
/// block), which is given back to the service unchanged.
fn is_thinking(fields: &serde_json::Map<String, Json>) -> bool {
    matches!(
        fields.get("type").and_then(Json::as_str),
        Some("thinking" | "redacted_thinking")
    )
}

/// A placeholder as a model may write it back: `[email 1]`, `[Email 1]`, `[NATIONAL ID 3]`.
fn placeholder() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)\[(email|phone|card|iban|ip|national id|secret) (\d{1,6})\]").ok())
        .as_ref()
}

/// The kind a placeholder's label names.
fn kind_of(label: &str) -> Option<Sensitive> {
    let label = label.to_ascii_lowercase();
    Sensitive::ALL.into_iter().find(|k| k.label() == label)
}

/// The values one call masked, by their placeholders. It lives as long as the call - its request masked, its answer
/// put back - and says nothing of them: its `Debug` gives the counts alone.
#[derive(Default)]
pub struct Masker {
    /// `[email 1]` (small letters) -> the value.
    values: HashMap<String, String>,
    /// The value, of its kind -> its placeholder.
    placeholders: HashMap<(Sensitive, String), String>,
    /// The number the next value of each kind is given: past any placeholder the request had in it already.
    next: BTreeMap<Sensitive, u64>,
    /// The values masked, of each kind.
    counts: BTreeMap<Sensitive, u64>,
}

impl fmt::Debug for Masker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Masker")
            .field("masked", &self.counts())
            .finish_non_exhaustive()
    }
}

impl Masker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether nothing was masked.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// How many values of each kind were masked: `{email: 2, secret: 1}`.
    pub fn counts(&self) -> BTreeMap<&'static str, u64> {
        self.counts.iter().map(|(k, n)| (k.name(), *n)).collect()
    }

    /// A placeholder `text` holds already is not one this call gives: numbering goes on past it.
    fn reserve(&mut self, text: &str) {
        let Some(re) = placeholder() else { return };
        for caps in re.captures_iter(text) {
            let (Some(kind), Some(n)) = (
                caps.get(1).and_then(|m| kind_of(m.as_str())),
                caps.get(2).and_then(|m| m.as_str().parse::<u64>().ok()),
            ) else {
                continue;
            };
            let next = self.next.entry(kind).or_insert(1);
            *next = (*next).max(n.saturating_add(1));
        }
    }

    /// The placeholder of `value`: the one it was given, or the next of its kind.
    fn placeholder_of(&mut self, kind: Sensitive, value: &str) -> String {
        if let Some(known) = self.placeholders.get(&(kind, value.to_owned())) {
            return known.clone();
        }
        let next = self.next.entry(kind).or_insert(1);
        let shown = format!("[{} {}]", kind.label(), next);
        *next += 1;
        *self.counts.entry(kind).or_insert(0) += 1;
        self.values.insert(shown.to_ascii_lowercase(), value.to_owned());
        self.placeholders.insert((kind, value.to_owned()), shown.clone());
        shown
    }

    /// `text` with what it holds of personal data and secrets replaced by placeholders.
    pub fn mask_text(&mut self, text: &str) -> String {
        let hits = find::find(text, &Sensitive::ALL);
        if hits.is_empty() {
            return text.to_owned();
        }
        let mut out = String::with_capacity(text.len());
        let mut from = 0;
        for hit in hits {
            let Some(value) = text.get(hit.start..hit.end) else {
                continue;
            };
            out.push_str(text.get(from..hit.start).unwrap_or_default());
            out.push_str(&self.placeholder_of(hit.kind, value));
            from = hit.end;
        }
        out.push_str(text.get(from..).unwrap_or_default());
        out
    }

    /// A request's body masked: every text in it, but for the request's own fields ([`NOT_TEXT`], where the request's
    /// shape puts them - never inside what a tool was asked or answered) and files' bytes. Placeholders the body has
    /// already are kept out of this call's numbering first, so one is never taken for another.
    pub fn mask_json(&mut self, body: &mut Json) {
        each_text(body, false, &mut |s| self.reserve(s));
        each_text(body, false, &mut |s| {
            let masked = self.mask_text(s);
            *s = masked;
        });
    }

    /// `text` with each placeholder of this call's put back; any other left as it is.
    pub fn restore_text(&self, text: &str) -> String {
        let Some(re) = placeholder() else {
            return text.to_owned();
        };
        if self.values.is_empty() || !re.is_match(text) {
            return text.to_owned();
        }
        re.replace_all(text, |caps: &Captures<'_>| {
            let whole = caps.get(0).map_or("", |m| m.as_str());
            self.values
                .get(&whole.to_ascii_lowercase())
                .cloned()
                .unwrap_or_else(|| whole.to_owned())
        })
        .into_owned()
    }

    /// An answer with each placeholder of this call's put back, wherever it is: its text, its tools' arguments. A
    /// text that is JSON (a tool call's arguments) stays JSON: a value with a quote or a line break in it is put back
    /// as JSON says it.
    pub fn restore_json(&self, answer: &mut Json) {
        if self.values.is_empty() {
            return;
        }
        match answer {
            Json::String(s) => *s = self.restore_in(s),
            Json::Array(items) => items.iter_mut().for_each(|i| self.restore_json(i)),
            // A model's thinking block goes back to its service as it came: its signature holds it to its words.
            Json::Object(fields) if is_thinking(fields) => {}
            Json::Object(fields) => fields.values_mut().for_each(|v| self.restore_json(v)),
            _ => {}
        }
    }

    fn restore_in(&self, text: &str) -> String {
        let plain = self.restore_text(text);
        if plain == text {
            return plain;
        }
        let was_json = matches!(
            serde_json::from_str::<Json>(text),
            Ok(Json::Object(_) | Json::Array(_))
        );
        if was_json
            && serde_json::from_str::<Json>(&plain).is_err()
            && let Ok(mut parsed) = serde_json::from_str::<Json>(text)
        {
            self.restore_json(&mut parsed);
            return parsed.to_string();
        }
        plain
    }

    /// A stream of the answer's text, put back as it comes ([`Restoring`]).
    pub fn restoring(&self) -> Restoring<'_> {
        Restoring {
            masker: self,
            held: String::new(),
        }
    }
}

/// An answer's text as it comes, piece by piece, its placeholders put back: a piece that ends inside what may be a
/// placeholder is held until the next says what it is.
#[derive(Debug)]
pub struct Restoring<'m> {
    masker: &'m Masker,
    held: String,
}

impl Restoring<'_> {
    /// What of the text so far may be shown.
    pub fn push(&mut self, piece: &str) -> String {
        self.held.push_str(piece);
        let cut = match self.held.rfind('[') {
            Some(at)
                if self.held.len() - at < LONGEST
                    && !self.held.get(at..).unwrap_or_default().contains(']') =>
            {
                at
            }
            _ => self.held.len(),
        };
        let ready: String = self.held.drain(..cut).collect();
        self.masker.restore_text(&ready)
    }

    /// The rest, at the answer's end.
    pub fn finish(&mut self) -> String {
        let rest = std::mem::take(&mut self.held);
        self.masker.restore_text(&rest)
    }
}

/// Fields of a kept conversation that are its own and not anyone's text: who spoke, ids, names, a turn's end.
const KEPT_OWN: &[&str] = &[
    "role",
    "type",
    "id",
    "tool_call_id",
    "tool_use_id",
    "call_id",
    "name",
    "tool",
    "model",
    "finish_reason",
    "signature",
    "media_type",
    "mime_type",
];

impl Masker {
    /// What OpenDuct keeps of a conversation - its messages, calls and record - masked as a request is: every text
    /// and each field's name, but for the conversation's own fields ([`KEPT_OWN`]), files' bytes, and a model's
    /// thinking, which goes back to its service as it came. Placeholders it holds already are kept out of the
    /// numbering, so one is never taken for another.
    pub fn mask_kept(&mut self, kept: &mut Json) {
        each_kept(kept, &mut |s| self.reserve(s));
        each_kept(kept, &mut |s| {
            let masked = self.mask_text(s);
            *s = masked;
        });
    }

    /// What [`Self::mask_kept`] masked, put back: field names, texts, and JSON written in a text.
    pub fn restore_kept(&self, kept: &mut Json) {
        if self.values.is_empty() {
            return;
        }
        each_kept(kept, &mut |s| {
            let plain = self.restore_in(s);
            *s = plain;
        });
    }

    /// The values masked, by their placeholders: what a waiting run keeps, sealed, to go on with.
    pub fn values(&self) -> BTreeMap<String, String> {
        self.values.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    /// A masker that puts back `values` ([`Self::values`]).
    pub fn with_values(values: BTreeMap<String, String>) -> Self {
        Self {
            values: values
                .into_iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v))
                .collect(),
            ..Self::default()
        }
    }
}

/// Each text of a kept conversation, and each field's name, given to `each` to read or to change.
fn each_kept(value: &mut Json, each: &mut dyn FnMut(&mut String)) {
    match value {
        Json::String(s) if !bytes(s) => each(s),
        Json::Array(items) => items.iter_mut().for_each(|i| each_kept(i, each)),
        Json::Object(fields) if is_thinking(fields) => {}
        Json::Object(fields) => {
            for (mut name, mut v) in std::mem::take(fields) {
                if !KEPT_OWN.contains(&name.as_str()) {
                    each(&mut name);
                    each_kept(&mut v, each);
                }
                fields.insert(name, v);
            }
        }
        _ => {}
    }
}

/// Whether a string is a file's bytes (Base64, or a `data:` address), not text.
fn bytes(s: &str) -> bool {
    s.starts_with("data:")
        || (s.len() >= 256
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')))
}

/// Whether `key`, a field of `fields`, holds what a tool was asked or what it answered - a call's arguments, a
/// result - in any shape of request: the chat completions shape's `arguments` (JSON text, or an object from the
/// servers that write it so), the messages shape's `input` of a `tool_use` block and `content` of a `tool_result`
/// block, the responses shape's `output`, and `args` and `response` of the shape that names a call `functionCall`.
/// Below one, nothing is the request's own: every text is read, whatever its field is called.
fn given(fields: &serde_json::Map<String, Json>, key: &str) -> bool {
    let kind = fields.get("type").and_then(Json::as_str).unwrap_or_default();
    match key {
        "arguments" | "args" | "response" | "output" => true,
        "input" => kind.ends_with("tool_use"),
        "content" => kind.ends_with("tool_result"),
        _ => false,
    }
}

/// Whether `key`, a field of `fields`, is the request's own - a name, an id, a setting, a schema, a file's bytes -
/// and not text ([`NOT_TEXT`]). `data` is text where its block says so (a document given as plain text).
fn own(fields: &serde_json::Map<String, Json>, key: &str) -> bool {
    if key == "data" && fields.get("type").and_then(Json::as_str) == Some("text") {
        return false;
    }
    NOT_TEXT.contains(&key)
}

/// Each text of a request's body that may hold someone's data, given to `each` to read or to change. `asked`: the
/// body is what a tool was asked or answered ([`given`]), where every text is read and so is each field's name.
fn each_text(body: &mut Json, asked: bool, each: &mut dyn FnMut(&mut String)) {
    match body {
        Json::String(s) if !bytes(s) => each(s),
        Json::Array(items) => items.iter_mut().for_each(|i| each_text(i, asked, each)),
        Json::Object(fields) if asked => {
            for (mut name, mut value) in std::mem::take(fields) {
                each(&mut name);
                each_text(&mut value, true, each);
                fields.insert(name, value);
            }
        }
        Json::Object(fields) => {
            let names: Vec<String> = fields.keys().cloned().collect();
            for name in names {
                let asked = given(fields, &name);
                if !asked && own(fields, &name) {
                    continue;
                }
                if let Some(value) = fields.get_mut(&name) {
                    each_text(value, asked, each);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wire_tests;
