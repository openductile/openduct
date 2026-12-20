// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `make_image`: pictures from a description, each a run file. The standard's `/images/generations` (OpenAI, Azure
//! OpenAI, Gemini, xAI, Together AI, servers of one's own) answers each picture as Base64 or as an address to fetch
//! it from; either is read.

use std::time::Duration;

use serde_json::{Value as Json, json};

use super::{Fields, MAX_PICTURES, MAX_PROMPT, answered, as_json, decoded, model, post_json, put, text};
use crate::apps::Credential;
use crate::files::RunFiles;
use crate::run::{Effects, HttpRequest};

pub(super) async fn run(
    effects: &dyn Effects,
    files: &RunFiles,
    credential: &Credential,
    fields: &Fields,
) -> Result<Json, String> {
    let prompt = text(fields, "prompt");
    if prompt.trim().is_empty() {
        return Err("prompt: what the picture shows".to_owned());
    }
    let length = prompt.chars().count();
    if length > MAX_PROMPT {
        return Err(format!(
            "prompt: {length} characters, and a picture's description is at most {MAX_PROMPT}"
        ));
    }
    let count = match fields.get("count").map(crate::template::as_text) {
        None => 1,
        Some(n) => match n.trim().parse::<u64>() {
            Ok(n) if (1..=MAX_PICTURES).contains(&n) => n,
            _ => {
                return Err(format!(
                    "count: how many pictures, 1 to {MAX_PICTURES} - not {n:?}"
                ));
            }
        },
    };
    let mut body = json!({ "model": model(fields)?, "prompt": prompt });
    if count > 1 {
        put(&mut body, "n", json!(count));
    }
    for name in ["size", "quality"] {
        let value = text(fields, name);
        if !value.trim().is_empty() {
            put(&mut body, name, json!(value.trim()));
        }
    }
    // Gemini's own page asks for Base64 so; the others answer as they do by default, and both forms are read.
    if crate::ai_media::services::id(credential) == "gemini" {
        put(&mut body, "response_format", json!("b64_json"));
    }
    // The description has its personal data and secrets masked, as every model's request.
    let answer =
        as_json(&crate::masking::send(effects, post_json(credential, "images/generations", &body)?).await?);
    let base = text(fields, "name");
    let base = if base.trim().is_empty() {
        "picture".to_owned()
    } else {
        base.trim().to_owned()
    };
    if answer.get("test").is_some() {
        // A test run's request, shown - and a stand-in for each picture, one transparent dot named as a real run
        // names it, so that what is done with it (an upload, an e-mail's attachment, a resize) is tried too.
        let mut made = Vec::new();
        for i in 1..=count {
            let name = if count == 1 {
                format!("{base}.png")
            } else {
                format!("{base}-{i}.png")
            };
            let file = files.make(effects, &name, "image/png", STAND_IN.to_vec()).await?;
            made.push(serde_json::from_str::<Json>(&file.to_json()).unwrap_or(Json::Null));
        }
        let mut shown = answer;
        put(&mut shown, "file", made.first().cloned().unwrap_or(Json::Null));
        put(&mut shown, "files", Json::Array(made));
        return Ok(shown);
    }
    let pictures = answered(&answer)?
        .get("data")
        .and_then(Json::as_array)
        .filter(|d| !d.is_empty())
        .ok_or("the service's answer holds no pictures")?
        .clone();
    let mut made = Vec::new();
    let mut revised = Vec::new();
    for (i, picture) in pictures.iter().take(MAX_PICTURES as usize).enumerate() {
        let what = format!("picture {}", i + 1);
        let (bytes, said_type) = match (
            picture.get("b64_json").and_then(Json::as_str),
            picture.get("url").and_then(Json::as_str),
        ) {
            (Some(b64), _) => (decoded(b64, &what)?, String::new()),
            (None, Some(url)) => fetched(effects, url, &what).await?,
            _ => return Err(format!("{what} came with neither its bytes nor an address")),
        };
        let media_type = kind_of(&bytes).map_or(said_type, str::to_owned);
        let extension = match media_type.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            "image/svg+xml" => "svg",
            _ => "bin",
        };
        let name = if pictures.len() == 1 {
            format!("{base}.{extension}")
        } else {
            format!("{base}-{}.{extension}", i + 1)
        };
        let media_type = if media_type.is_empty() {
            "application/octet-stream"
        } else {
            &media_type
        };
        made.push(files.make(effects, &name, media_type, bytes).await?.to_json());
        if let Some(r) = picture.get("revised_prompt").and_then(Json::as_str) {
            revised.push(Json::String(r.to_owned()));
        }
    }
    let made: Vec<Json> = made
        .iter()
        .map(|m| serde_json::from_str(m).unwrap_or(Json::Null))
        .collect();
    let mut result = json!({ "file": made.first().cloned().unwrap_or(Json::Null), "files": made });
    if !revised.is_empty() {
        put(&mut result, "revised_prompts", Json::Array(revised));
    }
    if let Some(usage) = answered(&answer)?.get("usage").filter(|u| !u.is_null()) {
        put(&mut result, "usage", usage.clone());
    }
    Ok(result)
}

/// A real picture for a test run: one transparent dot, as a PNG.
pub(super) const STAND_IN: [u8; 68] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00,
    0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00,
    0x00, 0x00, 0x0B, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x60, 0x00, 0x02, 0x00, 0x00, 0x05, 0x00,
    0x01, 0xE9, 0xFA, 0xDC, 0xD8, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// A picture fetched from the address the service gave: its bytes and the type it was sent as.
async fn fetched(effects: &dyn Effects, url: &str, what: &str) -> Result<(Vec<u8>, String), String> {
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(format!("{what} came at an address that is not a web address"));
    }
    let raw = effects
        .http_bytes(HttpRequest {
            read: true,
            method: "GET".to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            query: Vec::new(),
            body: None,
            timeout: Duration::from_secs(60),
        })
        .await
        .map_err(|e| format!("{what} could not be fetched: {e}"))?;
    let answer = as_json(&raw.answer);
    let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
    let bytes = match raw.body {
        Some(bytes) if (200..300).contains(&status) => bytes,
        _ => {
            return Err(format!(
                "{what} could not be fetched: its address answered {status}"
            ));
        }
    };
    let said = answer
        .pointer("/headers/content-type")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    Ok((
        bytes,
        if said.starts_with("image/") {
            said
        } else {
            String::new()
        },
    ))
}

/// A picture's kind by its first bytes.
pub(super) fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    let start = |b: &[u8]| bytes.starts_with(b);
    if start(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if start(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if start(b"GIF87a") || start(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && start(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()) {
        Some("image/webp")
    } else {
        let head = String::from_utf8_lossy(bytes.get(..bytes.len().min(512)).unwrap_or_default());
        let head = head.trim_start();
        (head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")))
            .then_some("image/svg+xml")
    }
}
