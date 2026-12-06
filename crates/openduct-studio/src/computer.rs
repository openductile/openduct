// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Computer use in the studio: the desktops the installation's admin gave and the workspace's sessions that run now
//! (`GET /api/computer`), and the stop button (`POST /api/computer/sessions/<id>/stop`, an editor's): the session
//! ends before its next action. Sessions are those of the node that answers.

use hyper::{Method, StatusCode};
use serde_json::json;

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let answer = match (&call.method, call.path.as_str()) {
        (&Method::GET, "/api/computer") => match access(state, call, Role::Viewer).await {
            Ok(a) => json(
                StatusCode::OK,
                &json!({ "desktops": state.desktops.names(), "sessions": state.desktops.sessions(&a.workspace.id) }),
            ),
            Err(answer) => answer,
        },
        (&Method::POST, path) if path.starts_with("/api/computer/sessions/") && path.ends_with("/stop") => {
            let a = match access(state, call, Role::Editor).await {
                Ok(a) => a,
                Err(answer) => return Some(answer),
            };
            let id = path
                .trim_start_matches("/api/computer/sessions/")
                .trim_end_matches("/stop")
                .parse::<u64>()
                .ok();
            match id {
                Some(id) if state.desktops.stop(&a.workspace.id, id) => {
                    tracing::info!(
                        target: "openduct::audit",
                        workspace = a.workspace.id.as_str(), by = a.user.email.as_str(), session = id,
                        "a desktop session was asked to stop"
                    );
                    json(StatusCode::OK, &json!({ "stopping": true }))
                }
                _ => problem(StatusCode::NOT_FOUND, "no such session runs: it has ended"),
            }
        }
        _ => return None,
    };
    Some(answer)
}
