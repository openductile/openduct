// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The OpenAPI 3.1 description of the public API, made from [`super::PUBLIC`]: a path for each of its paths, an
//! operation for each request, the scope and role each takes, what each is sent and answers.

use serde_json::{Map, Value, json};

use super::{Area, PUBLIC, Route, VERSION};
use crate::model::Role;

/// What a part of a path given is.
fn path_part(path: &str, name: &str) -> &'static str {
    match name {
        "id" if path.starts_with("/api/folders/") => "The folder's id.",
        "id" => "The workflow's id.",
        "n" => "The version's number.",
        "name" => "The credential's name.",
        "tag" => "The tag.",
        _ => "A part of the path.",
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Viewer => "viewer",
        Role::Editor => "editor",
        Role::Admin => "admin",
    }
}

fn schema(name: &str) -> Value {
    json!({ "$ref": format!("#/components/schemas/{name}") })
}

fn operation(route: &Route) -> Value {
    let mut parameters: Vec<Value> = route
        .path
        .split('/')
        .filter_map(|p| p.strip_prefix('{').and_then(|p| p.strip_suffix('}')))
        .map(|name| {
            json!({ "name": name, "in": "path", "required": true, "description": path_part(route.path, name),
                "schema": { "type": "string" } })
        })
        .collect();
    parameters.extend(route.query.iter().map(|(name, about)| {
        json!({ "name": name, "in": "query", "required": false, "description": about, "schema": { "type": "string" } })
    }));
    let content = if route.answer == "File" {
        json!({ "application/octet-stream": { "schema": schema("File") } })
    } else {
        json!({ "application/json": { "schema": schema(route.answer) } })
    };
    let mut op = json!({
        "operationId": route.id,
        "summary": route.summary,
        "tags": [route.area.title()],
        "description": format!(
            "Takes the {} role in the workspace; a token with scopes takes the scope `{}`.",
            role_name(route.role),
            route.scope()
        ),
        "parameters": parameters,
        "responses": {
            route.status.to_string(): { "description": "Done.", "content": content },
            "4XX": { "$ref": "#/components/responses/Refused" },
            "5XX": { "$ref": "#/components/responses/Unavailable" },
        },
        "security": [{ "token": [route.scope()] }],
        "x-openduct-role": role_name(route.role),
    });
    if let (Some(body), Some(fields)) = (route.body, op.as_object_mut()) {
        fields.insert(
            "requestBody".to_owned(),
            json!({ "required": true, "content": { "application/json": { "schema": schema(body) } } }),
        );
    }
    op
}

/// The description.
pub(super) fn describe() -> Value {
    let mut paths: Map<String, Value> = Map::new();
    for route in PUBLIC {
        let entry = paths.entry(route.path.to_owned()).or_insert_with(|| json!({}));
        if let Some(methods) = entry.as_object_mut() {
            methods.insert(route.method.to_lowercase(), operation(route));
        }
    }
    let scopes: Vec<Value> = Area::ALL
        .iter()
        .flat_map(|a| {
            let read = json!({ "scope": format!("{}:read", a.name()), "reaches": format!("{}: reading", a.title()) });
            let change = json!({ "scope": a.name(), "reaches": format!("{}: reading and changing", a.title()) });
            match (a.reads(), a.changes()) {
                (true, true) => vec![read, change],
                (true, false) => vec![read],
                _ => vec![change],
            }
        })
        .collect();
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "OpenDuct studio API",
            "version": VERSION,
            "summary": "Workflows, runs, credentials by name, variables, folders and tags of a workspace.",
            "description": "The requests of the studio that programs may rely on. Each is made with an API \
                token, made by an admin of the workspace in Settings and sent as `Authorization: Bearer \
                odapi_...`: it acts in the token's workspace with the token's role (never above its maker's). A \
                token given scopes reaches only the requests of those parts of this API: `workflows:read` reads \
                workflows, `workflows` changes them too. A refusal is answered with its status and \
                `{\"error\": \"...\"}`; a token making more requests a minute than it is allowed is answered 429 \
                with `Retry-After`. Within a version, requests and fields are only added.",
            "license": { "name": "Apache-2.0", "identifier": "Apache-2.0" },
            "x-openduct-studio": env!("CARGO_PKG_VERSION"),
        },
        "servers": [{ "url": "/", "description": "This installation." }],
        "security": [{ "token": [] }],
        "tags": Area::ALL.iter().map(|a| json!({ "name": a.title(), "description": a.about() })).collect::<Vec<_>>(),
        "paths": paths,
        "components": {
            "securitySchemes": {
                "token": {
                    "type": "http", "scheme": "bearer", "bearerFormat": "odapi_...",
                    "description": "An API token of the workspace, made in Settings, API tokens.",
                },
            },
            "responses": {
                "Refused": { "description": "Refused: not signed in (401), not allowed (403), not there (404), \
                    in conflict (409), not right (422) or too many requests (429).",
                    "content": { "application/json": { "schema": schema("Problem") } } },
                "Unavailable": { "description": "The studio cannot do it now.",
                    "content": { "application/json": { "schema": schema("Problem") } } },
            },
            "schemas": super::schemas::all(),
        },
        "x-openduct-scopes": scopes,
    })
}
