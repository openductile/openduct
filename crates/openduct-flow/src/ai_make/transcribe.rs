// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `transcribe`: a recording's words as text. The standard's `/audio/transcriptions` takes the file as a form's part
//! (OpenAI, Azure OpenAI, Groq, Together AI, servers of one's own); Mistral AI's takes it too, its timestamps asked
//! another way; Gemini offers none, and is asked through its chat API with the audio beside an instruction.

use base64::Engine as _;
use serde_json::{Value as Json, json};

use super::{Fields, Way, answered, as_json, model, post, post_json, text};
use crate::apps::Credential;
use crate::files::multipart::{Out, write};
use crate::files::{FileData, RunFiles};
use crate::run::Effects;

/// The most segments and words a result keeps (a long recording has many).
const MAX_PIECES: usize = 20_000;

pub(super) async fn run(
    effects: &dyn Effects,
    files: &RunFiles,
    credential: &Credential,
    fields: &Fields,
    way: Way,
) -> Result<Json, String> {
    let named = fields.get("file").ok_or("file: the recording to transcribe")?;
    let mut file = match named {
        // A test run's stand-in for a recording - a sample's, where a real run downloads one - may be text: taken as a
        // recording, so the step shows what it would send and the steps after it are tried too. A real run's is a file.
        openduct_expr::Value::Text(t) if effects.samples() && !crate::files::is_file(named) => FileData {
            name: "recording.wav".to_owned(),
            media_type: "audio/wav".to_owned(),
            bytes: std::sync::Arc::new(t.as_bytes().to_vec()),
        },
        _ => files
            .read(effects, named)
            .await
            .map_err(|e| format!("file: {e}"))?,
    };
    file.media_type = crate::ai_media::plain_type(&file);
    if !file.media_type.starts_with("audio/") && !file.media_type.starts_with("video/") {
        return Err(format!(
            "file: {} is {}, not a recording: give an audio or a video file",
            file.name,
            if file.media_type.is_empty() {
                "of no known kind"
            } else {
                &file.media_type
            }
        ));
    }
    let model = model(fields)?;
    let timestamps = text(fields, "timestamps");
    let timestamps = match timestamps.trim() {
        "" => None,
        t @ ("segments" | "words") => Some(t.trim_end_matches('s')),
        other => return Err(format!("timestamps: segments or words - not {other:?}")),
    };
    let language = text(fields, "language").trim().to_owned();
    let hint = text(fields, "prompt").trim().to_owned();
    let request = match way {
        Way::GeminiChat => {
            if timestamps.is_some() {
                return Err(
                    "timestamps: Google Gemini gives none through this step - leave them out, or use a service that \
                     does"
                        .to_owned(),
                );
            }
            post_json(
                credential,
                "chat/completions",
                &gemini_body(&file, &model, &language, &hint)?,
            )?
        }
        _ => {
            let mut parts = vec![Out::File("file", &file), Out::Text("model", model.clone())];
            if !language.is_empty() {
                parts.push(Out::Text("language", language.clone()));
            }
            if !hint.is_empty() {
                parts.push(Out::Text("prompt", hint.clone()));
            }
            if way == Way::Mistral {
                if let Some(t) = timestamps {
                    parts.push(Out::Text("timestamp_granularities", t.to_owned()));
                }
            } else {
                let format = if timestamps.is_some() {
                    "verbose_json"
                } else {
                    "json"
                };
                parts.push(Out::Text("response_format", format.to_owned()));
                if let Some(t) = timestamps {
                    parts.push(Out::Text("timestamp_granularities[]", t.to_owned()));
                }
            }
            let (kind, body) = write(&parts);
            post(credential, "audio/transcriptions", kind, body)?
        }
    };
    // A recording is sent as it is; a request in words has its personal data and secrets masked and put back.
    let answer = as_json(&crate::masking::send(effects, request).await?);
    let recording = json!({ "name": file.name, "type": file.media_type, "size": file.bytes.len() });
    if answer.get("test").is_some() {
        let mut shown = answer;
        super::put(&mut shown, "text", json!("(the words heard, in a real run)"));
        super::put(&mut shown, "file", recording);
        return Ok(shown);
    }
    let body = answered(&answer)?;
    let mut result = if way == Way::GeminiChat {
        let said = body
            .pointer("/choices/0/message/content")
            .and_then(Json::as_str)
            .ok_or("the service's answer holds no text")?;
        json!({ "text": said.trim() })
    } else {
        read_answer(body)?
    };
    super::put(&mut result, "file", recording);
    Ok(result)
}

/// The chat request that has Gemini write down a recording: its words and nothing else.
fn gemini_body(file: &FileData, model: &str, language: &str, hint: &str) -> Result<Json, String> {
    let format = match file.media_type.as_str() {
        "audio/wav" => "wav",
        "audio/mpeg" => "mp3",
        other => {
            return Err(format!(
                "file: {} is {} audio, and Google Gemini takes WAV and MP3 here",
                file.name,
                crate::ai_media::services::kind_word(other)
            ));
        }
    };
    let mut asked =
        "Write down every word said in this recording, in the language it is spoken in. Answer with \
                     those words only: no title, no notes, no timestamps."
            .to_owned();
    if !language.is_empty() {
        asked.push_str(&format!(" It is spoken in {language}."));
    }
    if !hint.is_empty() {
        asked.push_str(&format!(" It may hold these words or names: {hint}"));
    }
    let data = base64::engine::general_purpose::STANDARD.encode(file.bytes.as_slice());
    Ok(json!({
        "model": model,
        "messages": [{ "role": "user", "content": [
            { "type": "text", "text": asked },
            { "type": "input_audio", "input_audio": { "data": data, "format": format } },
        ] }],
    }))
}

/// The standard's answer read: its text, and the language, length, segments and words when it gives them.
pub(super) fn read_answer(body: &Json) -> Result<Json, String> {
    let words = match body {
        Json::String(t) => return Ok(json!({ "text": t.trim() })),
        Json::Object(_) => body
            .get("text")
            .and_then(Json::as_str)
            .ok_or("the service's answer holds no text")?,
        _ => return Err("the service's answer holds no text".to_owned()),
    };
    let mut result = json!({ "text": words.trim() });
    for name in ["language", "duration"] {
        if let Some(v) = body.get(name).filter(|v| !v.is_null()) {
            super::put(&mut result, name, v.clone());
        }
    }
    if let Some(segments) = body.get("segments").and_then(Json::as_array) {
        let kept: Vec<Json> = segments
            .iter()
            .take(MAX_PIECES)
            .map(|s| {
                let mut one = json!({
                    "start": s.get("start").cloned().unwrap_or(Json::Null),
                    "end": s.get("end").cloned().unwrap_or(Json::Null),
                    "text": s.get("text").and_then(Json::as_str).unwrap_or_default().trim(),
                });
                if let Some(who) = s
                    .get("speaker")
                    .or_else(|| s.get("speaker_id"))
                    .filter(|w| !w.is_null())
                {
                    super::put(&mut one, "speaker", who.clone());
                }
                one
            })
            .collect();
        super::put(&mut result, "segments", Json::Array(kept));
    }
    if let Some(words) = body.get("words").and_then(Json::as_array) {
        let kept: Vec<Json> = words
            .iter()
            .take(MAX_PIECES)
            .map(|w| {
                json!({
                    "word": w.get("word").and_then(Json::as_str).unwrap_or_default(),
                    "start": w.get("start").cloned().unwrap_or(Json::Null),
                    "end": w.get("end").cloned().unwrap_or(Json::Null),
                })
            })
            .collect();
        super::put(&mut result, "words", Json::Array(kept));
    }
    Ok(result)
}
