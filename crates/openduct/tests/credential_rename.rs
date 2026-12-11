// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A credential renamed, end to end: `openduct start`, an owner, a service on this machine that says which key it was
//! called with. The workflows that name it get a new version naming the new name - nothing else in them changed - and
//! run with the same key; its tags and the alert channels follow it; the old name is gone.
//! A pipeline naming it in its text holds the rename back, saying which; a name taken, a bad one and one that is not
//! there are refused, and nothing changes.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{Read, Write};

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop, until};

/// A service that answers each call with the `Authorization` it was called with.
fn service() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut seen = Vec::new();
            let mut buf = [0u8; 8192];
            while !String::from_utf8_lossy(&seen).contains("\r\n\r\n") {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                }
            }
            let head = String::from_utf8_lossy(&seen).into_owned();
            let auth = head
                .lines()
                .find_map(|l| {
                    l.split_once(':')
                        .filter(|(k, _)| k.eq_ignore_ascii_case("authorization"))
                })
                .map(|(_, v)| v.trim().to_owned())
                .unwrap_or_default();
            let body = json!({ "auth": auth }).to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    addr
}

fn post(studio: &str, signed: &[String], path: &str, body: &Value) -> studio::Answer {
    call(studio, signed, "POST", path, Some(&body.to_string()))
}

fn put(studio: &str, signed: &[String], path: &str, body: &Value) -> studio::Answer {
    call(studio, signed, "PUT", path, Some(&body.to_string()))
}

fn credentials(studio: &str, signed: &[String]) -> Vec<Value> {
    call(studio, signed, "GET", "/api/credentials", None).body["credentials"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let got = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    got.body["runs"].as_array().cloned().unwrap_or_default()
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_credential_renamed_takes_what_names_it_along_and_its_old_name_is_gone() {
    let at = service();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let workspace = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let key = json!({ "name": "shop", "kind": "header", "fields": { "name": "Authorization", "value": "Bearer s3cret" } });
    assert_eq!(post(&studio, &ada, "/api/credentials", &key).status, 201);
    let taken = json!({ "name": "taken", "kind": "header", "fields": { "name": "X-Key", "value": "other" } });
    assert_eq!(post(&studio, &ada, "/api/credentials", &taken).status, 201);
    let model = json!({ "name": "model", "kind": "ai", "fields": { "base_url": format!("http://{at}/v1"), "api_key": "k", "model": "small-1" } });
    let made = post(&studio, &ada, "/api/credentials", &model);
    assert_eq!(made.status, 201, "{}", made.body);
    assert_eq!(
        put(
            &studio,
            &ada,
            "/api/credentials/shop/tags",
            &json!({ "tags": ["Billing"] })
        )
        .status,
        200
    );
    let alerts = put(
        &studio,
        &ada,
        &format!("/api/workspaces/{workspace}/alerts"),
        &json!({ "channels": [
            { "kind": "slack", "credential": "shop", "target": "#ops", "on": false },
            { "kind": "telegram", "credential": "taken", "target": "1", "on": false },
        ] }),
    );
    assert_eq!(alerts.status, 200, "{}", alerts.body);

    // One workflow names it twice, one in a branch; another names another credential.
    let reader = json!({ "name": "Reader", "steps": [
        { "name": "me", "http": { "credential": "shop", "url": format!("http://{at}/me") } },
        { "name": "check", "if": { "when": "{{ true }}", "then": [
            { "name": "again", "http": { "credential": "shop", "url": format!("http://{at}/again") } },
        ], "else": [] } },
    ] });
    let made = post(&studio, &ada, "/api/workflows", &json!({ "definition": reader }));
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let other = json!({ "name": "Other", "steps": [{ "name": "me", "http": { "credential": "taken", "url": format!("http://{at}/me") } }] });
    let made = post(&studio, &ada, "/api/workflows", &json!({ "definition": other }));
    assert_eq!(made.status, 201, "{}", made.body);
    let other_id = made.body["id"].as_str().unwrap().to_owned();

    // Refused, and nothing changes: a bad name, a name taken, its own name, one that is not there.
    for (path, to, status, says) in [
        ("shop", "no spaces", 422, "letters, digits"),
        ("shop", "taken", 409, "has this name already"),
        ("shop", "shop", 422, "its name already"),
        ("nobody", "fine", 404, "no such credential"),
    ] {
        let refused = post(
            &studio,
            &ada,
            &format!("/api/credentials/{path}/rename"),
            &json!({ "to": to }),
        );
        assert_eq!(refused.status, status, "{to}: {}", refused.body);
        assert!(refused.body.to_string().contains(says), "{to}: {}", refused.body);
    }

    // A pipeline names it in its text: the rename waits for it, saying which.
    let source = format!(
        "name: orders-in\nfrom:\n  http:\n    url: http://{at}/orders\n    headers: {{ Authorization: secret:shop.value }}\nto:\n  topic: orders-in\n"
    );
    let pipeline = post(&studio, &ada, "/api/pipelines", &json!({ "source": source }));
    assert_eq!(pipeline.status, 201, "{}", pipeline.body);
    let pipeline = pipeline.body["id"].as_str().unwrap().to_owned();
    let held = post(
        &studio,
        &ada,
        "/api/credentials/shop/rename",
        &json!({ "to": "shop-live" }),
    );
    assert_eq!(held.status, 409, "{}", held.body);
    assert!(held.body.to_string().contains("orders-in"), "{}", held.body);
    let names: Vec<Value> = credentials(&studio, &ada)
        .iter()
        .map(|c| c["name"].clone())
        .collect();
    assert_eq!(
        names,
        json!(["model", "shop", "taken"]).as_array().unwrap().clone()
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "DELETE",
            &format!("/api/pipelines/{pipeline}"),
            None
        )
        .status,
        200
    );

    // Renamed: the workflow that names it gets a new version naming the new name; the other is left as it was.
    let renamed = post(
        &studio,
        &ada,
        "/api/credentials/shop/rename",
        &json!({ "to": "shop-live" }),
    );
    assert_eq!(renamed.status, 200, "{}", renamed.body);
    assert_eq!(
        renamed.body["workflows"],
        json!([{ "id": id, "name": "Reader", "version": 2 }])
    );
    assert_eq!(renamed.body["alert_channels"], 1);
    let now = call(&studio, &ada, "GET", &format!("/api/workflows/{id}"), None);
    assert_eq!(now.body["version"], 2, "{}", now.body);
    let definition = &now.body["definition"];
    assert_eq!(definition["steps"][0]["http"]["credential"], "shop-live");
    assert_eq!(
        definition["steps"][1]["if"]["then"][0]["http"]["credential"],
        "shop-live"
    );
    assert_eq!(
        definition["steps"][0]["http"]["url"],
        format!("http://{at}/me"),
        "nothing else changed"
    );
    let untouched = call(&studio, &ada, "GET", &format!("/api/workflows/{other_id}"), None);
    assert_eq!(untouched.body["version"], 1);

    // The old name is gone; the new one has its kind, its fields and its tags.
    let listed = credentials(&studio, &ada);
    let names: Vec<&str> = listed.iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["model", "shop-live", "taken"]);
    let live = listed.iter().find(|c| c["name"] == "shop-live").unwrap();
    assert_eq!(live["kind"], "header");
    assert_eq!(live["tags"], json!(["Billing"]));
    let channels = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workspaces/{workspace}/alerts"),
        None,
    );
    assert_eq!(
        channels.body["channels"][0]["credential"], "shop-live",
        "{}",
        channels.body
    );
    assert_eq!(channels.body["channels"][1]["credential"], "taken");

    // It runs with the same key, under its new name.
    assert_eq!(
        post(
            &studio,
            &ada,
            &format!("/api/workflows/{id}/active"),
            &json!({ "active": true })
        )
        .status,
        200
    );
    assert_eq!(
        post(&studio, &ada, &format!("/api/workflows/{id}/run"), &json!({})).status,
        202
    );
    until(30, "the run", || runs(&studio, &ada, &id).len() == 1);
    let run = &runs(&studio, &ada, &id)[0];
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(
        run["steps"][0]["result"]["body"]["auth"], "Bearer s3cret",
        "{run}"
    );

    // The old name can be given to a new credential, which starts with nothing of the old one's.
    assert_eq!(post(&studio, &ada, "/api/credentials", &key).status, 201);
    let fresh = credentials(&studio, &ada);
    assert_eq!(
        fresh.iter().find(|c| c["name"] == "shop").unwrap()["tags"],
        json!([])
    );
    stop(running);
}
