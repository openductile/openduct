// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The chat during a run: what a run says to the person as it goes (`chat_message: {say}`), a question that waits for the
//! person's next message in the conversation (`chat_message: {ask}`, a step that waits: see [`crate::waits`]), and the files
//! a person sends with a message (`uploads:` on the trigger), given to the run as its files.
//!
//! What a run says is told at once to the chat that is waiting on this node, and is part of the run's answer either
//! way: a run on another node of a cluster says it with its answer. A question is the answer of the run's part
//! before it; the person's next message in that conversation is its answer - not a new run - and the run goes on.

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use crate::files::MAX_FILE;

/// The most files one message brings, and the most a chat may take.
pub const MAX_UPLOADS: usize = 10;
/// A file's largest size unless the chat says.
const UPLOAD_SIZE: usize = 5 * 1024 * 1024;
/// The longest a run's message to the person is, in characters.
pub const MAX_SAID: usize = 8_000;
/// How long a question waits for its answer unless it says.
pub const ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3600);

/// What files a chat takes with a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uploads {
    /// The largest file, in bytes (at most a run's file, 10 MiB).
    pub max_size: usize,
    /// The most files one message brings.
    pub max_files: usize,
    /// The kinds it takes, as a page's `accept` (`.pdf,image/*`); none: any.
    pub accept: String,
}

impl Uploads {
    /// Whether this file may come: its name, its type and its size against the chat's limits.
    pub fn check(&self, name: &str, media_type: &str, size: usize) -> Result<(), String> {
        if size > self.max_size {
            return Err(format!(
                "{name}: a file of at most {} KB",
                self.max_size.div_ceil(1024)
            ));
        }
        if !crate::forms::accepts(&self.accept, name, media_type) {
            return Err(format!(
                "{name}: the chat takes files of the kinds {}",
                self.accept
            ));
        }
        Ok(())
    }
}

/// A size: bytes as a number, or `500KB`, `5MB`.
fn size(v: &Json) -> Option<usize> {
    if let Some(n) = v.as_u64() {
        return usize::try_from(n).ok();
    }
    let t = v.as_str()?.trim().to_ascii_uppercase();
    let digits: String = t.chars().take_while(char::is_ascii_digit).collect();
    let n: usize = digits.parse().ok()?;
    match t.get(digits.len()..)?.trim() {
        "" | "B" => Some(n),
        "KB" | "KIB" => n.checked_mul(1024),
        "MB" | "MIB" => n.checked_mul(1024 * 1024),
        _ => None,
    }
}

/// A chat trigger's `uploads`: `true` (the defaults), `false`, or `{max_size, max_files, accept}`.
pub(crate) fn uploads(v: &Json) -> Result<Option<Uploads>, String> {
    let defaults = Uploads {
        max_size: UPLOAD_SIZE,
        max_files: 3,
        accept: String::new(),
    };
    let s = match v {
        Json::Null | Json::Bool(false) => return Ok(None),
        Json::Bool(true) => return Ok(Some(defaults)),
        Json::Object(s) => s,
        _ => return Err("chat.uploads: true, or {max_size, max_files, accept}".to_owned()),
    };
    if let Some(k) = s
        .keys()
        .find(|k| !matches!(k.as_str(), "max_size" | "max_files" | "accept"))
    {
        return Err(format!(
            "chat.uploads.{k}: not a setting of uploads (max_size, max_files, accept)"
        ));
    }
    let mut out = defaults;
    if let Some(v) = s.get("max_size") {
        out.max_size = size(v)
            .filter(|n| (1..=MAX_FILE).contains(n))
            .ok_or("chat.uploads.max_size: up to 10MB, as 500KB or 5MB")?;
    }
    if let Some(v) = s.get("max_files") {
        out.max_files = v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (1..=MAX_UPLOADS).contains(n))
            .ok_or_else(|| format!("chat.uploads.max_files: 1 to {MAX_UPLOADS}"))?;
    }
    if let Some(v) = s.get("accept") {
        let accept = v.as_str().unwrap_or("\u{0}");
        if accept.len() > 200
            || accept
                .chars()
                .any(|c| !(c.is_ascii_alphanumeric() || ".,/*+-_ ".contains(c)))
        {
            return Err("chat.uploads.accept: file kinds, as .pdf,image/*".to_owned());
        }
        accept.clone_into(&mut out.accept);
    }
    Ok(Some(out))
}

/// The steps of a run's record, as its history keeps them.
fn steps(run: &Json) -> &[Json] {
    run.get("steps")
        .and_then(Json::as_array)
        .map_or(&[][..], Vec::as_slice)
}

fn is_question(step: &Json) -> bool {
    step.get("kind").and_then(Json::as_str) == Some("chat_message")
        && step.pointer("/result/message").is_some()
}

/// What the run said to the person (its `chat_message: {say}` steps), after the last question it had an answer to: what was
/// said before that was shown with the question.
pub fn said(run: &Json) -> Vec<String> {
    let steps = steps(run);
    let from = steps.iter().rposition(is_question).map_or(0, |i| i + 1);
    steps
        .get(from..)
        .unwrap_or_default()
        .iter()
        .filter(|s| s.get("kind").and_then(Json::as_str) == Some("chat_message") && s["error"].is_null())
        .filter_map(|s| s.pointer("/result/said").and_then(Json::as_str))
        .map(str::to_owned)
        .collect()
}

/// The question a run that waits for the person's next message asks: its answer, for now.
pub fn question(run: &Json) -> Option<String> {
    if run.get("status").and_then(Json::as_str) != Some("waiting")
        || run.pointer("/waiting/kind").and_then(Json::as_str) != Some("chat")
    {
        return None;
    }
    run.pointer("/waiting/question")
        .and_then(Json::as_str)
        .map(str::to_owned)
}

/// What the person last wrote in a run that went on from a question: the answer to it, for the conversation's
/// history (the run's own message was the turn before).
pub fn last_reply(run: &Json) -> Option<String> {
    steps(run)
        .iter()
        .rev()
        .find(|s| is_question(s))
        .and_then(|s| s.pointer("/result/message").and_then(Json::as_str))
        .map(str::to_owned)
}

/// What a run's chat says now: told to the chat listening under `reply` on this node, when one is.
pub(crate) fn say(details: &Value, text: &str) -> Json {
    let reply = match details {
        Value::Record(d) if d.get("trigger").map(crate::template::as_text).as_deref() == Some("chat") => {
            d.get("reply").map(crate::template::as_text)
        }
        _ => None,
    };
    if let Some(reply) = &reply {
        super::live::tell_said(reply, text);
    }
    json!({ "said": text })
}

/// The answer to a question, as the step's result: the person's message and the files it brought.
pub fn answer(message: &str, files: &Json) -> Json {
    json!({ "message": message, "files": files })
}

/// A question as the person reads it: its text worked out, at most [`MAX_SAID`] characters, never empty.
pub(crate) fn question_text(
    q: &crate::template::Template,
    env: &openduct_expr::Env<'_>,
) -> Result<String, String> {
    let text = q.render(env).map_err(|e| format!("ask: {e}"))?;
    let text = super::cut(text.trim(), MAX_SAID);
    if text.is_empty() {
        return Err("ask: the question worked out to nothing".to_owned());
    }
    Ok(text)
}

/// A question's sample answer, for a test run or a preview.
pub(crate) fn sample() -> Json {
    json!({ "message": "(a sample answer)", "files": [] })
}

/// A chat question's place, kept with the run that waits: the question, and the conversation it waits in.
pub(crate) fn waiting_form(question: &str, details: &Value) -> Result<Json, String> {
    let Value::Record(d) = details else {
        return Err("a question waits in a chat: this run did not come from one".to_owned());
    };
    let field = |name: &str| {
        d.get(name)
            .map(crate::template::as_text)
            .filter(|t| !t.is_empty())
    };
    match (field("trigger").as_deref(), field("session"), field("reply")) {
        (Some("chat"), Some(session), Some(reply)) => {
            Ok(json!({ "title": question, "session": session, "reply": reply }))
        }
        _ => Err("a question waits in a chat: this run did not come from one".to_owned()),
    }
}

/// The settings of a `chat` step, as given: `say`, or `ask` with how long it waits.
pub(crate) fn settings<'a>(body: &'a Json, at: &str) -> Result<&'a Map<String, Json>, String> {
    let s = body.as_object().ok_or_else(|| {
        format!("{at}: say (a message to the person) or ask (a question that waits for the answer)")
    })?;
    if let Some(k) = s
        .keys()
        .find(|k| !matches!(k.as_str(), "say" | "ask" | "timeout" | "on_timeout"))
    {
        return Err(format!(
            "{at}.{k}: not a setting of chat_message (say, ask, timeout, on_timeout)"
        ));
    }
    if s.contains_key("say") == s.contains_key("ask") {
        return Err(format!(
            "{at}: one of say (a message to the person) or ask (a question that waits for the answer)"
        ));
    }
    if s.contains_key("say") && (s.contains_key("timeout") || s.contains_key("on_timeout")) {
        return Err(format!("{at}: a message said does not wait: no timeout"));
    }
    Ok(s)
}

#[cfg(test)]
#[path = "during_tests.rs"]
mod tests;
