// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workspace's file links in the studio's API: `GET /api/links` lists those that still work (never their
//! addresses: those are given once, to the run that made them), and `DELETE /api/links/<id>` revokes one - its
//! address answers as one that never existed from then on, on every node, and its file is taken away.

use hyper::{Method, StatusCode};
use serde_json::json;

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;

/// A request to the links' part of the API, answered; `None` when it is not one.
pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let parts: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, parts.as_slice()) {
        (&Method::GET, ["api", "links"]) => list(state, call).await,
        (&Method::DELETE, ["api", "links", id]) => revoke(state, call, id).await,
        (_, ["api", "links", ..]) => problem(
            StatusCode::METHOD_NOT_ALLOWED,
            "GET /api/links, or DELETE /api/links/{id}",
        ),
        _ => return None,
    })
}

async fn list(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let links = &state.file_links;
    if let Err(e) = links.refresh().await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(
        StatusCode::OK,
        &json!({ "on": links.on(), "links": links.list(&access.workspace.id).await }),
    )
}

async fn revoke(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let well_formed = id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit());
    if !well_formed {
        return problem(StatusCode::NOT_FOUND, "no such link in this workspace");
    }
    match state
        .file_links
        .revoke(&access.workspace.id, id, &access.user.email)
        .await
    {
        Ok(true) => json(StatusCode::OK, &json!({ "id": id, "revoked": true })),
        Ok(false) => problem(StatusCode::NOT_FOUND, "no such link in this workspace"),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}
