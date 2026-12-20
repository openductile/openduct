// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A conversation played through an intake step's settings, as its window's preview plays it: a few messages a person
//! might send, each turn's reply, stage and record shown. Nothing is kept and nothing is sent.
//!
//! - `POST /api/intake/play` `{intake, messages, model, format}`: `{turns}`. `intake` is the step's settings,
//!   `messages` each `{message, choice, file}`, `format` the workflow's (2 unless said). With `model: true` the step's
//!   model reads the messages for real, through a preview's effects (which ask a model and write nothing); without,
//!   each message answers the field asked, as the rules read it.

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    if call.method != Method::POST || call.path.trim_matches('/') != "api/intake/play" {
        return None;
    }
    Some(play(state, call).await)
}

async fn play(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(settings) = call.body.get("intake").filter(|s| s.is_object()) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "intake: the step's settings");
    };
    let Some(messages) = call.body.get("messages").and_then(Value::as_array) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "messages: what the person sends, in order",
        );
    };
    let format = call.body.get("format").cloned().unwrap_or(json!(2));
    let model = call.body.get("model").and_then(Value::as_bool) == Some(true);
    let played = if model {
        let live = match state.effects_for(&access.workspace.id) {
            Ok(e) => e,
            Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
        };
        let preview = openduct_flow::Preview::new(live);
        openduct_flow::intake::play(settings, Some(&format), messages, &preview, true).await
    } else {
        let rules = openduct_flow::DryRun::default();
        openduct_flow::intake::play(settings, Some(&format), messages, &rules, false).await
    };
    match played {
        Ok(turns) => json(StatusCode::OK, &json!({ "turns": turns })),
        Err(e) => problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}
