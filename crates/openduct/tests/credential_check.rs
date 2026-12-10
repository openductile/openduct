// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A credential checked from the studio (`POST /api/credentials/{name}/test`), against a stand-in service on this
//! machine: a key that works and one refused, each asked once through the app's `check` action and never through a
//! write; a sign-in started and never finished, said without asking anything; a model's service by its models; a kind
//! with no check; and a step's settings written as YAML and read back.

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
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop};

/// A stand-in service: `GET /v1/whoami` answers 200 to the key `good` and 401 to any other; `GET /v1/models` lists
/// two models; anything else is counted as a request that should not have come. Each request's line is kept.
fn service(seen: Arc<Mutex<Vec<String>>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let line = head.lines().next().unwrap_or_default().to_owned();
            seen.lock().unwrap().push(line.clone());
            let keyed = head.to_ascii_lowercase().contains("authorization: bearer good");
            let (status, text) = if line.starts_with("GET /v1/whoami") && keyed {
                (200, r#"{"id": "u-1", "email": "ada@example.com"}"#)
            } else if line.starts_with("GET /v1/whoami") {
                (401, r#"{"message": "the key is not one we know"}"#)
            } else if line.starts_with("GET /v1/models") {
                (200, r#"{"data": [{"id": "small"}, {"id": "large"}]}"#)
            } else {
                (500, r#"{"message": "not this"}"#)
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            );
        }
    });
    addr
}

#[test]
fn a_credential_is_checked_as_a_step_would_ask_it_and_nothing_is_written() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let at = service(Arc::clone(&seen));
    let apps = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(apps.path().join("keyed")).unwrap();
    // `check` names the read; the write before it in the file is never asked.
    std::fs::write(
        apps.path().join("keyed/app.yaml"),
        format!(
            "app: keyed\nname: Keyed\nhosts: [127.0.0.1]\nbase_url: http://{at}/v1\nsign_in:\n  - id: keyed\n    label: An API key\n    fields:\n      - {{ name: api_key, label: The API key, secret: true }}\n    headers: {{ Authorization: \"Bearer {{{{ credential.api_key }}}}\" }}\ncheck: whoami\nactions:\n  add_thing:\n    label: Add a thing\n    write: true\n    method: POST\n    path: /things\n  whoami:\n    label: Who I am\n    method: GET\n    path: /whoami\n    output: {{ id: text, plan: text }}\n"
        ),
    )
    .unwrap();
    std::fs::create_dir_all(apps.path().join("signs")).unwrap();
    std::fs::write(
        apps.path().join("signs/app.yaml"),
        format!(
            "app: signs\nname: Signs\nhosts: [127.0.0.1]\nbase_url: http://{at}/v1\nsign_in:\n  - id: signs\n    label: Sign in at Signs\n    oauth2:\n      authorize: http://{at}/authorize\n      token: http://{at}/token\n    headers: {{ Authorization: \"Bearer {{{{ credential.access_token }}}}\" }}\nactions:\n  whoami:\n    label: Who I am\n    method: GET\n    path: /whoami\n"
        ),
    )
    .unwrap();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
            "--apps-dir",
            apps.path().to_str().unwrap(),
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let add = |name: &str, kind: &str, fields: Value| {
        let made = call(
            &studio,
            &signed,
            "POST",
            "/api/credentials",
            Some(&json!({ "name": name, "kind": kind, "fields": fields }).to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
    };
    let check = |name: &str| {
        let got = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/credentials/{name}/test"),
            Some("{}"),
        );
        assert_eq!(got.status, 200, "{}", got.body);
        got.body
    };

    // A key that works: the check asks the read it names, once, and says so - never what the service answered.
    add("good", "keyed", json!({ "api_key": "good" }));
    let works = check("good");
    assert_eq!(
        (
            works["works"].clone(),
            works["state"].clone(),
            works["asked"].clone()
        ),
        (json!(true), json!("works"), json!("Who I am"))
    );
    assert!(!works.to_string().contains("ada@example.com"), "{works}");

    // A key refused: the service's words, asked once (a refused key is not tried again).
    add("bad", "keyed", json!({ "api_key": "nope" }));
    let before = seen.lock().unwrap().len();
    let refused = check("bad");
    assert_eq!(
        (refused["works"].clone(), refused["state"].clone()),
        (json!(false), json!("failed"))
    );
    let words = refused["words"].as_str().unwrap();
    assert!(
        words.contains("401") && words.contains("the key is not one we know"),
        "{words}"
    );
    assert_eq!(
        seen.lock().unwrap().len() - before,
        1,
        "{:?}",
        seen.lock().unwrap()
    );

    // A sign-in started and never finished: said at once, the service never asked.
    let started = call(
        &studio,
        &signed,
        "POST",
        "/api/oauth/start",
        Some(&json!({ "sign_in": "signs", "name": "half", "fields": { "client_id": "cid", "client_secret": "cs" } }).to_string()),
    );
    assert_eq!(started.status, 200, "{}", started.body);
    let before = seen.lock().unwrap().len();
    let half = check("half");
    assert_eq!(
        (half["works"].clone(), half["state"].clone()),
        (json!(false), json!("not_connected"))
    );
    assert!(
        half["words"].as_str().unwrap().starts_with("Not connected yet"),
        "{half}"
    );
    assert_eq!(seen.lock().unwrap().len(), before);

    // A model's service: by the models it lists.
    add(
        "model",
        "ai",
        json!({ "base_url": format!("http://{at}/v1"), "api": "chat_completions", "api_key": "k" }),
    );
    let model = check("model");
    assert_eq!(
        (model["works"].clone(), model["state"].clone()),
        (json!(true), json!("works"))
    );
    assert!(model["words"].as_str().unwrap().contains("2 models"), "{model}");

    // A kind with no check yet: nothing asked, and it says how to try it.
    add(
        "mail",
        "smtp",
        json!({ "host": "127.0.0.1", "from": "ops@example.com" }),
    );
    let none = check("mail");
    assert_eq!(
        (none["works"].clone(), none["state"].clone()),
        (Value::Null, json!("no_check"))
    );

    // No such credential.
    let missing = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials/nobody/test",
        Some("{}"),
    );
    assert_eq!(missing.status, 404, "{}", missing.body);

    // Nothing that writes was ever sent.
    assert!(
        !seen.lock().unwrap().iter().any(|l| l.starts_with("POST")),
        "{:?}",
        seen.lock().unwrap()
    );

    // A step's settings as YAML, and back as they were; a text that is not YAML is refused.
    let step = json!({ "name": "email", "gmail": { "action": "read_email_text", "credential": "gmail", "message_id": "{{ id }}" }, "retry": { "attempts": 3, "wait": "10s" }, "off": true });
    let text = call(
        &studio,
        &signed,
        "POST",
        "/api/yaml/written",
        Some(&json!({ "value": step }).to_string()),
    );
    assert_eq!(text.status, 200, "{}", text.body);
    let yaml = text.body["text"].as_str().unwrap();
    assert!(
        yaml.contains("name: email") && yaml.contains("off\": true"),
        "{yaml}"
    );
    let back = call(
        &studio,
        &signed,
        "POST",
        "/api/yaml/read",
        Some(&json!({ "text": yaml }).to_string()),
    );
    assert_eq!(back.status, 200, "{}", back.body);
    assert_eq!(back.body["value"], step);
    let wrong = call(
        &studio,
        &signed,
        "POST",
        "/api/yaml/read",
        Some(&json!({ "text": "a: [1, 2" }).to_string()),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);

    // The step's window says what an action gives back, as its definition says it.
    let apps = call(&studio, &signed, "GET", "/api/apps", None);
    assert_eq!(apps.status, 200, "{}", apps.body);
    let keyed = apps.body["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == "keyed")
        .unwrap();
    let whoami = keyed["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "whoami")
        .unwrap();
    assert_eq!(
        whoami["output"],
        json!([{ "name": "id", "kind": "text" }, { "name": "plan", "kind": "text" }])
    );
    let add = keyed["actions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == "add_thing")
        .unwrap();
    assert_eq!(add["output"], json!([]));
    stop(running);
}
