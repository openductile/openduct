// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The chat during a run, in the studio: a message sent as a form with files (`multipart/form-data`, when the chat
//! takes uploads) read and its files kept as the run's; a message that answers a run's question in the conversation
//! given to that run instead of starting another.

use std::sync::Arc;

use openduct_flow::chat::during::Uploads;
use openduct_flow::files::{FileStore, multipart};
use serde_json::{Map, Value as Json};

use crate::State;

/// A message as the chat's page or a front end sent it.
#[derive(Debug, Default)]
pub(super) struct Sent {
    /// Its fields: `message`, `session`, `person`, `password`.
    pub fields: Map<String, Json>,
    /// The files it brought, kept: each `{file, name, type, size}`.
    pub files: Vec<Json>,
}

/// A message sent as a form with files: its fields, and its files checked against the chat's limits and kept.
pub(super) async fn read_form(
    state: &State,
    workspace: &str,
    uploads: Option<&Uploads>,
    content_type: &str,
    raw: &[u8],
) -> Result<Sent, String> {
    let parts = multipart::parse(content_type, raw)?;
    let mut sent = Sent::default();
    let mut files = Vec::new();
    for part in parts {
        match &part.file_name {
            // A file input left empty sends a part with no name and no bytes.
            Some(name) if name.is_empty() && part.bytes.is_empty() => {}
            Some(name) => files.push((name.clone(), part)),
            None => {
                let text = String::from_utf8_lossy(&part.bytes).into_owned();
                let value = if part.name == "person" {
                    serde_json::from_str(&text).map_err(|_| "person: as JSON, {\"name\": ...}".to_owned())?
                } else {
                    Json::String(text)
                };
                sent.fields.insert(part.name.clone(), value);
            }
        }
    }
    if files.is_empty() {
        return Ok(sent);
    }
    let Some(uploads) = uploads else {
        return Err("this chat takes no files".to_owned());
    };
    if files.len() > uploads.max_files {
        return Err(format!("at most {} files with a message", uploads.max_files));
    }
    for (name, part) in &files {
        let media_type = part.media_type.as_deref().unwrap_or("application/octet-stream");
        uploads.check(name, media_type, part.bytes.len())?;
    }
    let store = crate::run_files::Store::new(Arc::clone(&state.shared), workspace);
    for (name, part) in files {
        let media_type = part
            .media_type
            .clone()
            .unwrap_or_else(|| "application/octet-stream".to_owned());
        let bytes = Arc::new(part.bytes);
        let place = store.keep(Arc::clone(&bytes)).await?;
        let value = openduct_flow::files::value_of(&place, &name, &media_type, &bytes);
        sent.files
            .push(serde_json::from_str(&value.to_json()).unwrap_or(Json::Null));
    }
    Ok(sent)
}

/// A run of this chat's workflow waiting for the next message of `session`: its token, the reply its answer goes
/// to, and the run.
pub(super) async fn question(
    state: &State,
    workflow: &str,
    session: &str,
) -> Result<Option<(String, String, String)>, String> {
    state.waits.chat_question(workflow, session).await
}

/// Gives a run's question its answer: whether it was taken (another answer, or its timeout, may have come first).
pub(super) async fn answer(
    state: &State,
    token: &str,
    message: &str,
    files: &[Json],
) -> Result<bool, String> {
    let answer = openduct_flow::chat::during::answer(message, &Json::Array(files.to_vec()));
    Ok(matches!(
        state.waits.answer(token, "answer", &answer).await?,
        openduct_flow::waits::Answered::Taken
    ))
}
