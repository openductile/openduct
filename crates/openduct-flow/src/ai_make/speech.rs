// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `speak`: a text read aloud, as an audio run file. The standard's `/audio/speech` (OpenAI, Azure OpenAI, Groq,
//! servers of one's own) answers with the audio's bytes; Mistral AI's names the voice `voice_id` and answers with
//! the audio as Base64 in JSON.

use serde_json::{Value as Json, json};

use super::{FORMATS, Fields, MAX_SPOKEN, Way, as_json, decoded, model, post_json, put, refusal, text};
use crate::apps::Credential;
use crate::files::RunFiles;
use crate::run::Effects;

pub(super) async fn run(
    effects: &dyn Effects,
    files: &RunFiles,
    credential: &Credential,
    fields: &Fields,
    way: Way,
) -> Result<Json, String> {
    let said = text(fields, "text");
    if said.trim().is_empty() {
        return Err("text: what to say".to_owned());
    }
    let length = said.chars().count();
    if length > MAX_SPOKEN {
        return Err(format!(
            "text: {length} characters, and this step speaks at most {MAX_SPOKEN} at once - split it (Split text) and \
             speak each piece"
        ));
    }
    let format = text(fields, "format").trim().to_ascii_lowercase();
    if !format.is_empty() && !FORMATS.contains(&format.as_str()) {
        return Err(format!("format: {} - not {format:?}", FORMATS.join(", ")));
    }
    let voice = text(fields, "voice").trim().to_owned();
    let instructions = text(fields, "instructions").trim().to_owned();
    let mut body = json!({ "model": model(fields)?, "input": said });
    match way {
        Way::Mistral => {
            if !instructions.is_empty() {
                return Err("instructions: Mistral AI's speech takes none - leave them out".to_owned());
            }
            if !voice.is_empty() {
                put(&mut body, "voice_id", json!(voice));
            }
            // Its answer does not say its format: it is asked for one.
            let format = if format.is_empty() { "mp3" } else { format.as_str() };
            put(&mut body, "response_format", json!(format));
        }
        _ => {
            if voice.is_empty() {
                return Err("voice: the voice that speaks, by the service's name for it".to_owned());
            }
            put(&mut body, "voice", json!(voice));
            if !format.is_empty() {
                put(&mut body, "response_format", json!(format));
            }
            if !instructions.is_empty() {
                put(&mut body, "instructions", json!(instructions));
            }
        }
    }
    // The text has its personal data and secrets masked, as every model's request: a placeholder is read out as it
    // is, there being no answer in words to put the value back in.
    let (request, _) = crate::masking::masked(effects, post_json(credential, "audio/speech", &body)?);
    let raw = effects.http_bytes(request).await?;
    let answer = as_json(&raw.answer);
    if answer.get("test").is_some() {
        return Ok(answer); // a test run's request, shown
    }
    let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
    let sent_as = answer
        .pointer("/headers/content-type")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    // The answer's body: its bytes as they came, or JSON when it came whole.
    let whole = match &raw.body {
        Some(bytes) if sent_as.contains("json") || !(200..300).contains(&status) => {
            Some(serde_json::from_slice::<Json>(bytes).unwrap_or(Json::Null))
        }
        Some(_) => None,
        None => Some(answer.get("body").cloned().unwrap_or(Json::Null)),
    };
    if !(200..300).contains(&status) {
        return Err(refusal(status, whole.as_ref().unwrap_or(&Json::Null)));
    }
    let (audio, media_type) = match (whole, raw.body) {
        (Some(body), _) => {
            let b64 = body
                .get("audio_data")
                .or_else(|| body.get("audio"))
                .and_then(Json::as_str)
                .ok_or("the service's answer holds no audio")?;
            (decoded(b64, "the audio")?, String::new())
        }
        (None, bytes) => (
            bytes.unwrap_or_default(),
            if sent_as.starts_with("audio/") {
                sent_as
            } else {
                String::new()
            },
        ),
    };
    if audio.is_empty() {
        return Err("the service's answer holds no audio".to_owned());
    }
    let (media_type, extension) = match format.as_str() {
        "" if way == Way::Mistral => ("audio/mpeg".to_owned(), "mp3"),
        "" => match media_type.as_str() {
            "" => ("audio/mpeg".to_owned(), "mp3"),
            other => (other.to_owned(), extension_of(other)),
        },
        f => (type_of(f).to_owned(), f),
    };
    let name = text(fields, "name");
    let name = if name.trim().is_empty() {
        "speech".to_owned()
    } else {
        name.trim().to_owned()
    };
    let file = files
        .make(effects, &format!("{name}.{extension}"), &media_type, audio)
        .await?;
    Ok(json!({ "file": serde_json::from_str::<Json>(&file.to_json()).unwrap_or(Json::Null) }))
}

/// The media type of an audio format the step asks for.
fn type_of(format: &str) -> &'static str {
    match format {
        "wav" => "audio/wav",
        "opus" => "audio/ogg",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "pcm" => "audio/pcm",
        _ => "audio/mpeg",
    }
}

/// A file's extension for audio sent as this media type.
fn extension_of(media_type: &str) -> &'static str {
    match media_type {
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/ogg" | "audio/opus" => "opus",
        "audio/aac" => "aac",
        "audio/flac" => "flac",
        "audio/pcm" | "audio/l16" => "pcm",
        _ => "mp3",
    }
}
