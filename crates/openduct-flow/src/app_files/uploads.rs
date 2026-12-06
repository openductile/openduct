// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Files in an action's request. `body: multipart` sends `send`'s fields as a form's parts - text, and a run's file
//! as a file with its name and type; `body: raw` sends a run's file as the whole body (see [`super::follow_ups`]).
//! (`response: file` keeps what the app answers as a file of the run: see [`crate::run`].) All within the run's
//! limits on its files.

use openduct_expr::Value;
use serde_json::Value as Json;

use crate::files::multipart::{MAX_PARTS, Out, write};
use crate::files::{FileData, RunFiles};
use crate::run::Effects;

/// What a multipart body is marked as until its parts - the files' bytes among them - take its place.
pub(super) const MULTIPART_BODY: &str = "application/x-openduct-multipart";

/// The text a part is: itself for text, JSON for a number, a boolean, a list or a record.
fn text_of(v: &Value) -> String {
    match v {
        Value::Text(t) => t.to_string(),
        other => other.to_json(),
    }
}

/// A multipart body's parts as `send` gave them, the files read from where the run keeps them: its content type
/// (naming its boundary) and its bytes. A field left empty is left out; a list is one part for each of its items. A
/// test run, which keeps no files, writes each file's part with no bytes.
pub(super) async fn multipart(
    effects: &dyn Effects,
    files: &RunFiles,
    fields: &Value,
) -> Result<(String, Vec<u8>), String> {
    let Value::Record(fields) = fields else {
        return Err("a multipart body is a record of its parts".to_owned());
    };
    let mut flat: Vec<(&str, &Value)> = Vec::new();
    for (name, value) in fields.iter() {
        match value {
            Value::Null => {}
            Value::List(items) => flat.extend(
                items
                    .iter()
                    .filter(|i| !matches!(i, Value::Null))
                    .map(|i| (name.as_str(), i)),
            ),
            other => flat.push((name.as_str(), other)),
        }
    }
    if flat.len() > MAX_PARTS {
        return Err(format!("a multipart body has at most {MAX_PARTS} parts"));
    }
    let mut held: Vec<(usize, FileData)> = Vec::new();
    for (at, (name, value)) in flat.iter().enumerate() {
        if !crate::files::is_file(value) {
            continue;
        }
        let file = if effects.samples() {
            let named: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
            let field = |k: &str| named.get(k).and_then(Json::as_str).unwrap_or_default().to_owned();
            FileData {
                name: field("name"),
                media_type: field("type"),
                bytes: std::sync::Arc::default(),
            }
        } else {
            files
                .read(effects, value)
                .await
                .map_err(|e| format!("{name}: {e}"))?
        };
        held.push((at, file));
    }
    let parts: Vec<Out<'_>> = flat
        .iter()
        .enumerate()
        .map(|(at, (name, value))| match held.iter().find(|(i, _)| *i == at) {
            Some((_, file)) => Out::File(name, file),
            None => Out::Text(name, text_of(value)),
        })
        .collect();
    Ok(write(&parts))
}
