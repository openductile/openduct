// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The public API, end to end: `openduct start` serves its OpenAPI description without sign-in; every request it
//! describes is one the studio takes, with the role it says (a viewer's token reaches each viewer's request, and is
//! refused each editor's for its role); a token given scopes reaches only those parts of the API; and credentials
//! are listed by name and kind, never a value.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::{Value, json};
use studio::{call, owner, start, stop};

fn token(studio: &str, signed: &[String], body: Value) -> String {
    let made = call(studio, signed, "POST", "/api/tokens", Some(&body.to_string()));
    assert_eq!(made.status, 201, "{}", made.body);
    made.body["token"].as_str().unwrap().to_owned()
}

fn with(studio: &str, token: &str, method: &str, path: &str, body: Option<&Value>) -> studio::Answer {
    let bearer = format!("authorization: Bearer {token}");
    let text = body.map(Value::to_string);
    studio::http(studio, method, path, &[&bearer, studio::JSON], text.as_deref())
}

#[test]
fn the_public_api_is_described_by_the_studio_and_reached_as_described() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);

    // The description: no sign-in, OpenAPI 3.1, a version of its own.
    let described = studio::http(&studio, "GET", "/api/openapi.json", &[], None);
    assert_eq!(described.status, 200, "{}", described.body);
    let d = described.body;
    assert_eq!(d["openapi"], "3.1.0");
    assert_eq!(d["info"]["version"], "1.0.0");
    assert!(d["paths"]["/api/workflows"]["post"]["requestBody"].is_object());

    // Something of each kind to ask about.
    let workflow = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(
            &json!({ "definition": { "name": "Orders", "format": 2, "trigger": "manual", "steps": [
            { "name": "total", "set": { "amount": "{{ value.qty * 2 }}" } } ] } })
            .to_string(),
        ),
    );
    assert_eq!(workflow.status, 201, "{}", workflow.body);
    let id = workflow.body["id"].as_str().unwrap().to_owned();
    let folder = call(
        &studio,
        &ada,
        "POST",
        "/api/folders",
        Some(&json!({ "name": "Sales" }).to_string()),
    );
    assert_eq!(folder.status, 201, "{}", folder.body);
    let folder = folder.body["id"].as_str().unwrap().to_owned();
    let credential = call(
        &studio,
        &ada,
        "POST",
        "/api/credentials",
        Some(
            &json!({ "name": "model", "kind": "ai", "fields": {
            "base_url": "https://models.example.com/v1", "api_key": "key-SECRET-7", "model": "m-1" } })
            .to_string(),
        ),
    );
    assert_eq!(credential.status, 201, "{}", credential.body);
    let tagged = call(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workflows/{id}/tags"),
        Some(r#"{"tags": ["sales"]}"#),
    );
    assert_eq!(tagged.status, 200, "{}", tagged.body);

    // Every request described, with a viewer's token: a viewer's request is taken, an editor's refused for its role.
    let viewer = token(&studio, &ada, json!({ "name": "reader", "role": "viewer" }));
    let mut asked = 0;
    for (path, methods) in d["paths"].as_object().unwrap() {
        for (method, op) in methods.as_object().unwrap() {
            let at = path
                .replace(
                    "{id}",
                    if path.starts_with("/api/folders/") {
                        &folder
                    } else {
                        &id
                    },
                )
                .replace("{n}", "1")
                .replace("{name}", "model")
                .replace("{tag}", "sales");
            let method = method.to_uppercase();
            let body = (method != "GET").then(|| json!({}));
            let got = with(&studio, &viewer, &method, &at, body.as_ref());
            let name = op["operationId"].as_str().unwrap();
            assert_ne!(
                got.body["error"], "no such request",
                "{name}: {method} {at} is not routed"
            );
            match op["x-openduct-role"].as_str().unwrap() {
                "viewer" => assert!(
                    ![401, 403, 404, 405].contains(&got.status)
                        || at.contains("compare")
                        || at.contains("file")
                        // Served only for a workflow whose chat says a2a: this one has no chat (tests/a2a.rs).
                        || at.contains("/a2a/"),
                    "{name}: {method} {at}: {} {}",
                    got.status,
                    got.body
                ),
                _ => {
                    assert_eq!(got.status, 403, "{name}: {method} {at}: {}", got.body);
                    assert!(
                        got.body["error"].as_str().unwrap().contains("editor's role"),
                        "{name}: {}",
                        got.body
                    );
                }
            }
            asked += 1;
        }
    }
    assert!(asked >= 30, "{asked} requests");

    // Credentials: by name and kind, the names of their fields, never a value.
    let listed = with(&studio, &viewer, "GET", "/api/credentials", None);
    assert_eq!(listed.body["credentials"][0]["name"], "model");
    assert_eq!(listed.body["credentials"][0]["kind"], "ai");
    assert!(!listed.body.to_string().contains("SECRET"), "{}", listed.body);

    // Scopes: a reading token reads its part only.
    let reader = token(
        &studio,
        &ada,
        json!({ "name": "lists", "role": "editor", "scopes": ["workflows:read"] }),
    );
    assert_eq!(
        with(&studio, &reader, "GET", "/api/workflows?tag=sales", None).body["workflows"][0]["id"],
        id
    );
    let refused = with(
        &studio,
        &reader,
        "PUT",
        &format!("/api/workflows/{id}/tags"),
        Some(&json!({ "tags": [] })),
    );
    assert_eq!(refused.status, 403);
    assert!(
        refused.body["error"]
            .as_str()
            .unwrap()
            .contains("the scope folders"),
        "{}",
        refused.body
    );
    let refused = with(&studio, &reader, "GET", "/api/variables", None);
    assert!(
        refused.body["error"].as_str().unwrap().contains("variables:read"),
        "{}",
        refused.body
    );
    let refused = with(&studio, &reader, "GET", "/api/audit", None);
    assert!(
        refused.body["error"].as_str().unwrap().contains("public API"),
        "{}",
        refused.body
    );
    assert_eq!(
        with(&studio, &reader, "GET", "/api/openapi.json", None).status,
        200
    );

    // A token that changes workflows and runs makes one, turns it on and runs it: within its role.
    let builder = token(
        &studio,
        &ada,
        json!({ "name": "builder", "role": "editor", "scopes": ["workflows", "runs"] }),
    );
    let made = with(
        &studio,
        &builder,
        "POST",
        "/api/workflows",
        Some(
            &json!({ "definition": { "name": "From CI", "format": 2, "trigger": "manual", "steps": [
            { "name": "hello", "set": { "said": "hello" } } ] } }),
        ),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let new = made.body["id"].as_str().unwrap().to_owned();
    let on = with(
        &studio,
        &builder,
        "POST",
        &format!("/api/workflows/{new}/active"),
        Some(&json!({ "active": true })),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let ran = with(
        &studio,
        &builder,
        "POST",
        &format!("/api/workflows/{new}/run"),
        Some(&json!({ "input": {} })),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    assert_eq!(
        with(
            &studio,
            &builder,
            "POST",
            "/api/folders",
            Some(&json!({ "name": "x" }))
        )
        .status,
        403
    );
    let listed = call(&studio, &ada, "GET", "/api/tokens", None);
    let scopes: Vec<Value> = listed.body["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["scopes"].clone())
        .collect();
    assert!(scopes.contains(&json!(["workflows", "runs"])), "{scopes:?}");

    // Scopes asked wrong are refused, saying why.
    let wrong = call(
        &studio,
        &ada,
        "POST",
        "/api/tokens",
        Some(&json!({ "name": "x", "scopes": ["credentials"] }).to_string()),
    );
    assert_eq!(wrong.status, 422);
    assert!(
        wrong.body["error"].as_str().unwrap().contains("credentials:read"),
        "{}",
        wrong.body
    );
    stop(running);
}
