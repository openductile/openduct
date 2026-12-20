// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The security report, end to end: a workspace's admin reads their workspace's - workflows open to anyone, keys
//! written into steps, code run, credentials named nowhere or without TLS, admins with a password alone - and the
//! installation's admin reads every workspace's with the installation's settings; nobody else reads it, and it says
//! no value.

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
use studio::{JSON, call, http, owner, start_with, stop};

const PASSWORD: &str = "made-up-database-password";
const KEY: &str = "sk_live_4111111111111111111111";

fn sign_in(studio: &str, email: &str, ws: &str) -> Vec<String> {
    let signed = http(
        studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(&json!({ "email": email, "password": "a long first password" }).to_string()),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
        format!("x-openduct-workspace: {ws}"),
    ]
}

fn codes(report: &Value) -> Vec<String> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["code"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn the_report_finds_what_is_weak_and_says_no_value() {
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
    let mut ada = owner(&studio);
    let ws = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ada.push(format!("x-openduct-workspace: {ws}"));

    // A workflow on, open to anyone, a key written in, a script, a database without TLS; a credential unused.
    for credential in [
        json!({ "name": "db", "kind": "postgres", "fields": { "url": "postgres://db.example.com/shop", "username": "shop", "password": PASSWORD, "tls": "disable" } }),
        json!({ "name": "spare", "kind": "bearer", "fields": { "token": "made-up-spare-token" } }),
    ] {
        let made = call(
            &studio,
            &ada,
            "POST",
            "/api/credentials",
            Some(&credential.to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
    }
    let definition = json!({ "definition": {
        "name": "Orders", "trigger": "webhook",
        "steps": [
            { "name": "ask", "http": { "url": "https://api.example.com/orders", "headers": { "Authorization": format!("Bearer {KEY}") } } },
            { "name": "keep", "postgres": { "credential": "db", "sql": "select 1" } },
            { "name": "total", "javascript": "return 1" }
        ]
    }});
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(&definition.to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);

    // Grace, the workspace's admin; Bob, an editor.
    for (email, role) in [("grace@example.com", "admin"), ("bob@example.com", "editor")] {
        let member =
            json!({ "email": email, "name": "Someone", "password": "a long first password", "role": role });
        let added = call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workspaces/{ws}/members"),
            Some(&member.to_string()),
        );
        assert_eq!(added.status, 201, "{}", added.body);
    }
    let grace = sign_in(&studio, "grace@example.com", &ws);
    let bob = sign_in(&studio, "bob@example.com", &ws);

    let mine = call(&studio, &grace, "GET", "/api/security-report", None);
    assert_eq!(mine.status, 200, "{}", mine.body);
    assert_eq!(mine.body["scope"], "workspace");
    let found = codes(&mine.body);
    for code in [
        "open-webhook",
        "key-in-step",
        "runs-code",
        "credential-unencrypted",
        "credential-unused",
        "member-without-two-factor",
    ] {
        assert!(found.iter().any(|c| c == code), "{code} not in {found:?}");
    }
    assert!(
        !found.iter().any(|c| c == "private-network"),
        "the installation's settings are its admin's"
    );
    assert_eq!(mine.body["findings"][0]["severity"], "high", "the worst first");
    let unused: Vec<&Value> = mine.body["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["code"] == "credential-unused")
        .collect();
    assert_eq!(unused.len(), 1);
    assert_eq!(unused[0]["target"]["name"], "spare", "db is named by Orders");
    let said = mine.body.to_string();
    assert!(
        !said.contains(PASSWORD) && !said.contains(KEY) && !said.contains("made-up-spare-token"),
        "{said}"
    );

    // Not Bob's to read; the installation's only its admin's.
    assert_eq!(
        call(&studio, &bob, "GET", "/api/security-report", None).status,
        403
    );
    assert_eq!(
        call(
            &studio,
            &grace,
            "GET",
            "/api/security-report?scope=installation",
            None
        )
        .status,
        403
    );
    assert_eq!(
        http(&studio, "GET", "/api/security-report", &[], None).status,
        401
    );

    let whole = call(
        &studio,
        &ada,
        "GET",
        "/api/security-report?scope=installation",
        None,
    );
    assert_eq!(whole.status, 200, "{}", whole.body);
    assert_eq!(whole.body["scope"], "installation");
    let found = codes(&whole.body);
    for code in [
        "private-network",
        "admin-without-two-factor",
        "audit-kept-here-only",
        "open-webhook",
    ] {
        assert!(found.iter().any(|c| c == code), "{code} not in {found:?}");
    }
    assert!(whole.body["high"].as_u64().unwrap() >= 3, "{}", whole.body);

    // Mended: the webhook asks for a token, the key moves out, the script goes - those findings go too.
    let mended = json!({ "definition": {
        "name": "Orders", "trigger": { "webhook": { "token": "{{ vars.hook_token }}" } },
        "steps": [{ "name": "keep", "postgres": { "credential": "db", "sql": "select 1" } }]
    }});
    let saved = call(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workflows/{id}"),
        Some(&mended.to_string()),
    );
    assert_eq!(saved.status, 200, "{}", saved.body);
    let found = codes(&call(&studio, &grace, "GET", "/api/security-report", None).body);
    for gone in ["open-webhook", "key-in-step", "runs-code"] {
        assert!(!found.iter().any(|c| c == gone), "{gone} still in {found:?}");
    }
    stop(running);
}
