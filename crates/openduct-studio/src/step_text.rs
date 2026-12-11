// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A part of a workflow as YAML, and YAML read back: what a step's window shows when its settings are flipped to
//! text. It is written as a workflow's file writes it (`workflow pull`, a review's diff), and read as a workflow's
//! file is read, so the text a person edits there means what it means in a file. Nothing is kept.
//!
//! - `POST /api/yaml/written` `{value}`: `{text}`, the value as YAML.
//! - `POST /api/yaml/read` `{text}`: `{value}`, the YAML read; a text that is not YAML is refused with where it fails.

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use crate::State;
use crate::api::signed_in;
use crate::http::{Answer, Call, json, problem};

/// The longest text read back: a step's settings, never a workflow's data.
const MOST: usize = 256 * 1024;

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    let answer = match (&call.method, segments.as_slice()) {
        (&Method::POST, ["api", "yaml", "written"]) | (&Method::POST, ["api", "yaml", "read"]) => {
            if let Err(answer) = signed_in(state, call).await {
                return Some(answer);
            }
            if segments.last() == Some(&"written") {
                written(call)
            } else {
                read(call)
            }
        }
        _ => return None,
    };
    Some(answer)
}

fn written(call: &Call) -> Answer {
    let Some(value) = call.body.get("value") else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "value: what to write as YAML");
    };
    json(
        StatusCode::OK,
        &json!({ "text": crate::workflow_files::to_yaml(value) }),
    )
}

fn read(call: &Call) -> Answer {
    let Some(text) = call.body.get("text").and_then(Value::as_str) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "text: the YAML to read");
    };
    if text.len() > MOST {
        return problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            &format!("text: at most {} KiB", MOST / 1024),
        );
    }
    match openduct_flow::yaml_to_json(text) {
        Ok(value) => json(StatusCode::OK, &json!({ "value": value })),
        Err(e) => problem(StatusCode::UNPROCESSABLE_ENTITY, &format!("text: {e}")),
    }
}
