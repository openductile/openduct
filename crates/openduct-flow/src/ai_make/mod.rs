// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The model steps that are not a conversation: `transcribe` (a recording's words, as text), `make_image` (pictures
//! from a description, as run files), `speak` (a text read aloud, as an audio run file) and `make_video` (a video
//! from a description, as a run file: [`video`]). Each goes to the credential's service the way its own
//! documentation says (read 2026-12-04; for videos, 2026-12-13); a service that documents no way to do it is refused
//! before anything is sent, saying so.

mod picture;
mod speech;
mod transcribe;
pub(crate) mod video;

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::apps::{Credential, put};
use crate::files::RunFiles;
use crate::run::{Effects, HttpRequest};

pub(crate) type Fields = BTreeMap<String, Value>;

/// The steps made here.
pub(crate) const KINDS: &[&str] = &["transcribe", "make_image", "speak", "make_video"];

/// The most pictures one step makes.
pub(crate) const MAX_PICTURES: u64 = 4;
/// The longest description of a picture, and the longest text read aloud at once.
const MAX_PROMPT: usize = 32_000;
pub(crate) const MAX_SPOKEN: usize = 10_000;
/// The audio formats a `speak` step may ask for.
pub(crate) const FORMATS: &[&str] = &["mp3", "wav", "opus", "aac", "flac", "pcm"];

/// How a service does one of these: the standard's own paths, Mistral AI's own fields, or Gemini's chat API.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Standard,
    Mistral,
    GeminiChat,
}

/// The way the credential's service does `kind`, or why it cannot.
pub(crate) fn way(kind: &str, credential: &Credential) -> Result<Way, String> {
    let id = crate::ai_media::services::id(credential);
    let name = crate::ai_media::services::of(credential).name;
    let (what, offered) = match kind {
        "transcribe" => (
            "transcribe audio",
            "OpenAI, Azure OpenAI, Groq, Mistral AI, Google Gemini, or a server of your own with the standard \
             /audio/transcriptions",
        ),
        "make_image" => (
            "make pictures",
            "OpenAI, Azure OpenAI, Google Gemini, xAI, Together AI, or a server of your own with the standard \
             /images/generations",
        ),
        "make_video" => ("make videos", video::OFFERED),
        _ => (
            "speak a text",
            "OpenAI, Azure OpenAI, Groq, Mistral AI, or a server of your own with the standard /audio/speech",
        ),
    };
    let refused = match (kind, id.as_str()) {
        // Videos are made in each service's own API, not the standard's: only where one is documented.
        ("make_video", id) => !matches!(id, "gemini" | "xai"),
        (_, "anthropic" | "deepseek" | "bedrock" | "openrouter") => true,
        ("transcribe" | "speak", "xai") => true,
        ("make_image", "groq" | "mistral") => true,
        ("speak", "gemini") => true,
        // Another service in the messages shape has none of the standard's paths.
        _ => crate::ai_media::services::messages_shape(credential) && id == "other",
    };
    if refused {
        return Err(format!(
            "{name} does not {what} through an API this step uses: use a credential of a service that does ({offered})"
        ));
    }
    Ok(match (kind, id.as_str()) {
        ("transcribe", "gemini") => Way::GeminiChat,
        ("transcribe" | "speak", "mistral") => Way::Mistral,
        _ => Way::Standard,
    })
}

/// A setting's value checked as the workflow is read, when it is written out rather than worked out by a formula.
pub(crate) fn check(kind: &str, name: &str, value: &Json, at: &str) -> Result<(), String> {
    if value.as_str().is_some_and(|t| t.contains("{{")) {
        return Ok(());
    }
    let text = value.as_str().unwrap_or_default();
    match (kind, name) {
        ("transcribe", "timestamps") if !matches!(text, "segments" | "words") => {
            Err(format!("{at}: segments or words"))
        }
        ("make_image", "count") => match value.as_u64() {
            Some(n) if (1..=MAX_PICTURES).contains(&n) => Ok(()),
            _ => Err(format!("{at}: how many pictures, 1 to {MAX_PICTURES}")),
        },
        ("speak", "format") if !FORMATS.contains(&text) => Err(format!("{at}: {}", FORMATS.join(", "))),
        ("make_video", "duration") => {
            match value.as_u64().or_else(|| text.trim_end_matches('s').parse().ok()) {
                Some(n) if (1..=15).contains(&n) => Ok(()),
                _ => Err(format!("{at}: the video's length in seconds, 1 to 15")),
            }
        }
        ("make_video", "audio") if !value.is_boolean() => Err(format!("{at}: true or false")),
        ("make_video", "timeout") => match crate::model::duration(text) {
            Some(d) if (video::EVERY..=video::MOST_TIMEOUT).contains(&d) => Ok(()),
            _ => Err(format!(
                "{at}: how long to wait for the video, 5s to {}",
                video::shown(video::MOST_TIMEOUT)
            )),
        },
        _ => Ok(()),
    }
}

/// Runs one of these steps: its fields worked out, its credential's.
pub(crate) async fn run(
    kind: &str,
    effects: &dyn Effects,
    files: &RunFiles,
    credential: &Credential,
    fields: &Fields,
) -> Result<Value, String> {
    let way = way(kind, credential)?;
    let asked = std::time::Instant::now();
    let mut result = match kind {
        "transcribe" => transcribe::run(effects, files, credential, fields, way).await?,
        "make_image" => picture::run(effects, files, credential, fields).await?,
        "speak" => speech::run(effects, files, credential, fields, way).await?,
        // A video is asked for, then waited on: the run's to do ([`crate::run`]).
        other => return Err(format!("{other} is made by the run, not here")),
    };
    if let Some(record) = result.as_object_mut()
        && !record.contains_key("test")
    {
        let ms = u64::try_from(asked.elapsed().as_millis()).unwrap_or(u64::MAX);
        record.insert("model".to_owned(), Json::String(model(fields)?));
        record.insert("metrics".to_owned(), json!({ "latency_ms": ms }));
    }
    Ok(Value::from_json(&result))
}

/// A field's value as text, empty when it is not there.
fn text(fields: &Fields, name: &str) -> String {
    fields.get(name).map(crate::template::as_text).unwrap_or_default()
}

/// The model the step names: these steps name theirs, since a credential's own model is one to talk to.
fn model(fields: &Fields) -> Result<String, String> {
    let model = text(fields, "model");
    if model.trim().is_empty() {
        return Err("model: the model that does it, by the service's name for it".to_owned());
    }
    Ok(model.trim().to_owned())
}

/// A model asked: a read, which a preview sends.
fn post(credential: &Credential, path: &str, kind: String, body: Vec<u8>) -> Result<HttpRequest, String> {
    Ok(HttpRequest {
        read: true,
        method: "POST".to_owned(),
        url: format!("{}/{path}", crate::ai::base(credential)?),
        headers: crate::ai::headers(credential)?,
        query: Vec::new(),
        body: Some((kind, body)),
        timeout: Duration::from_secs(120),
    })
}

fn post_json(credential: &Credential, path: &str, body: &Json) -> Result<HttpRequest, String> {
    post(
        credential,
        path,
        "application/json".to_owned(),
        body.to_string().into_bytes(),
    )
}

/// An answer as JSON: `{status, headers, body}`, or a test run's `{test, request}`.
fn as_json(answer: &Value) -> Json {
    serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null)
}

/// Why a service refused, from its answer: its status and its own words.
fn refusal(status: u64, body: &Json) -> String {
    let said = body
        .pointer("/error/message")
        .or_else(|| body.get("message"))
        .or_else(|| body.get("detail"))
        .or_else(|| body.get("error"))
        .unwrap_or(body);
    let said = said.as_str().map_or_else(|| said.to_string(), str::to_owned);
    format!(
        "the service answered {status}: {}",
        said.chars().take(300).collect::<String>()
    )
}

/// The body of an answer that is JSON, or why the service refused.
fn answered(answer: &Json) -> Result<&Json, String> {
    let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
    let body = answer.get("body").unwrap_or(&Json::Null);
    if !(200..300).contains(&status) {
        return Err(refusal(status, body));
    }
    Ok(body)
}

/// Base64 read back as bytes, no more than a run's file may hold.
fn decoded(text: &str, what: &str) -> Result<Vec<u8>, String> {
    if text.len() / 4 * 3 > crate::files::MAX_FILE {
        return Err(format!(
            "{what} is larger than a run's file may be ({} MB)",
            crate::files::MAX_FILE / 1024 / 1024
        ));
    }
    base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .map_err(|_| format!("{what} came as Base64 that does not read"))
}

#[cfg(test)]
mod tests;
