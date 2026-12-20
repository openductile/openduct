// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Credential sharing, end to end, against a stand-in service that says which token it was sent: a personal
//! credential is used only by workflows its owner (or someone it is shared with) saved, live runs included; no one
//! else changes, shares or uses it; a credential shared with another workspace is used there under its name, never
//! over a name that workspace has; and a share ended is ended for the next run.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

const GRACE_TOKEN: &str = "grace-made-up-token";

/// A service that answers each request with the Authorization it was sent, and keeps them.
fn service() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut auth = String::from("none");
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && name.eq_ignore_ascii_case("authorization")
                {
                    auth = value.trim().to_owned();
                }
            }
            kept.lock().unwrap().push(auth.clone());
            let body = json!({ "auth": auth }).to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (addr, seen)
}

fn sign_in(studio: &str, email: &str, workspace: &str) -> Vec<String> {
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
        format!("x-openduct-workspace: {workspace}"),
    ]
}

fn here(signed: &[String], workspace: &str) -> Vec<String> {
    let mut out: Vec<String> = signed
        .iter()
        .filter(|h| !h.starts_with("x-openduct-workspace"))
        .cloned()
        .collect();
    out.push(format!("x-openduct-workspace: {workspace}"));
    out
}

fn asking(service: &str, credential: &str) -> Value {
    json!({ "definition": {
        "name": format!("Ask with {credential}"), "trigger": "webhook",
        "steps": [{ "name": "ask", "http": { "url": format!("http://{service}/who"), "credential": credential } }]
    }})
}

/// The token a preview of workflow `id` sent, as the person signed in: none if the step had no credential to use.
fn previewed(studio: &str, signed: &[String], id: &str) -> String {
    let shown = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/preview"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(shown.status, 200, "{}", shown.body);
    let text = shown.body["run"].to_string();
    if text.contains(GRACE_TOKEN) {
        GRACE_TOKEN.to_owned()
    } else {
        "none".to_owned()
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_credential_is_used_only_where_and_by_whom_it_is_allowed() {
    let (service, seen) = service();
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
    let ops = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sales = call(
        &studio,
        &ada,
        "POST",
        "/api/workspaces",
        Some(r#"{"name": "Sales"}"#),
    );
    let sales = sales.body["id"].as_str().unwrap().to_owned();
    let ada = here(&ada, &ops);
    for (email, workspace) in [
        ("grace@example.com", &ops),
        ("bob@example.com", &ops),
        ("grace@example.com", &sales),
    ] {
        let added = call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workspaces/{workspace}/members"),
            Some(&json!({ "email": email, "name": "Someone", "password": "a long first password", "role": "editor" }).to_string()),
        );
        assert_eq!(added.status, 201, "{}", added.body);
    }
    let grace = sign_in(&studio, "grace@example.com", &ops);
    let bob = sign_in(&studio, "bob@example.com", &ops);

    // Grace's own key, in the team's workspace.
    let personal = json!({ "name": "grace-key", "kind": "bearer", "personal": true, "fields": { "token": GRACE_TOKEN } });
    let made = call(
        &studio,
        &grace,
        "POST",
        "/api/credentials",
        Some(&personal.to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    assert_eq!(made.body["personal"], true);
    let listed = call(&studio, &bob, "GET", "/api/credentials", None);
    let shown = &listed.body["credentials"][0];
    assert_eq!(
        (shown["owner"].as_str(), &shown["usable"]),
        (Some("grace@example.com"), &json!(false))
    );

    // Bob neither names it in a workflow, nor changes, shares or removes it.
    let bobs = call(
        &studio,
        &bob,
        "POST",
        "/api/workflows",
        Some(&asking(&service, "grace-key").to_string()),
    );
    assert_eq!(bobs.status, 403, "{}", bobs.body);
    let change = json!({ "fields": { "token": "stolen" } }).to_string();
    assert_eq!(
        call(&studio, &bob, "PUT", "/api/credentials/grace-key", Some(&change)).status,
        403
    );
    let share = r#"{"people": ["bob@example.com"]}"#;
    assert_eq!(
        call(
            &studio,
            &bob,
            "PUT",
            "/api/credentials/grace-key/sharing",
            Some(share)
        )
        .status,
        403
    );
    assert_eq!(
        call(&studio, &bob, "DELETE", "/api/credentials/grace-key", None).status,
        403
    );
    // Nor check it against its service, which would use it; nor give it another name.
    assert_eq!(
        call(&studio, &bob, "POST", "/api/credentials/grace-key/test", None).status,
        403
    );
    let renamed = r#"{"to": "bobs-now"}"#;
    assert_eq!(
        call(
            &studio,
            &bob,
            "POST",
            "/api/credentials/grace-key/rename",
            Some(renamed)
        )
        .status,
        403
    );

    // Grace's workflow uses it; a preview by anyone else, the admin too, does not.
    let mine = call(
        &studio,
        &grace,
        "POST",
        "/api/workflows",
        Some(&asking(&service, "grace-key").to_string()),
    );
    assert_eq!(mine.status, 201, "{}", mine.body);
    let id = mine.body["id"].as_str().unwrap().to_owned();
    assert_eq!(previewed(&studio, &grace, &id), GRACE_TOKEN);
    assert_eq!(previewed(&studio, &bob, &id), "none");
    assert_eq!(previewed(&studio, &ada, &id), "none");
    // Bob saving it would make it his: refused, so it keeps running as Grace's.
    let resave = call(
        &studio,
        &bob,
        "PUT",
        &format!("/api/workflows/{id}"),
        Some(&asking(&service, "grace-key").to_string()),
    );
    assert_eq!(resave.status, 403, "{}", resave.body);
    // Turned on by Ada and run by hand by Bob, it runs as Grace saved it.
    let on = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let before = seen.lock().unwrap().len();
    let ran = call(
        &studio,
        &bob,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(60, "the live run reaches the service", || {
        seen.lock().unwrap().len() > before
    });
    assert_eq!(
        seen.lock().unwrap().last().unwrap(),
        &format!("Bearer {GRACE_TOKEN}")
    );

    // Shared with Bob: his own workflow uses it - until the share ends.
    let shared = call(
        &studio,
        &grace,
        "PUT",
        "/api/credentials/grace-key/sharing",
        Some(share),
    );
    assert_eq!(shared.status, 200, "{}", shared.body);
    assert_eq!(shared.body["people"], json!(["bob@example.com"]));
    let his = call(
        &studio,
        &bob,
        "POST",
        "/api/workflows",
        Some(&asking(&service, "grace-key").to_string()),
    );
    assert_eq!(his.status, 201, "{}", his.body);
    let his = his.body["id"].as_str().unwrap().to_owned();
    assert_eq!(previewed(&studio, &bob, &his), GRACE_TOKEN);
    let ended = call(
        &studio,
        &grace,
        "PUT",
        "/api/credentials/grace-key/sharing",
        Some(r#"{"people": []}"#),
    );
    assert_eq!(ended.status, 200, "{}", ended.body);
    assert_eq!(previewed(&studio, &bob, &his), "none");
    let stranger = call(
        &studio,
        &grace,
        "PUT",
        "/api/credentials/grace-key/sharing",
        Some(r#"{"people": ["nobody@example.com"]}"#),
    );
    assert_eq!(stranger.status, 422, "{}", stranger.body);

    // A workspace's credential: shared with workspaces, not people; only where the sharer may change credentials.
    let shop = json!({ "name": "shop", "kind": "bearer", "fields": { "token": "shop-made-up" } }).to_string();
    assert_eq!(
        call(&studio, &ada, "POST", "/api/credentials", Some(&shop)).status,
        201
    );
    let to_people = call(
        &studio,
        &ada,
        "PUT",
        "/api/credentials/shop/sharing",
        Some(r#"{"people": ["bob@example.com"]}"#),
    );
    assert_eq!(to_people.status, 422, "{}", to_people.body);
    let not_his = json!({ "workspaces": [sales] }).to_string();
    assert_eq!(
        call(
            &studio,
            &bob,
            "PUT",
            "/api/credentials/shop/sharing",
            Some(&not_his)
        )
        .status,
        403
    );

    // Grace shares hers with Sales, where she is too: used there by her workflows, under its name.
    let grace_sales = here(&grace, &sales);
    let with_sales = call(
        &studio,
        &grace,
        "PUT",
        "/api/credentials/grace-key/sharing",
        Some(&not_his),
    );
    assert_eq!(with_sales.status, 200, "{}", with_sales.body);
    let there = call(&studio, &grace_sales, "GET", "/api/credentials", None);
    assert_eq!(
        there.body["credentials"][0]["shared_from"]["id"],
        json!(ops),
        "{}",
        there.body
    );
    let in_sales = call(
        &studio,
        &grace_sales,
        "POST",
        "/api/workflows",
        Some(&asking(&service, "grace-key").to_string()),
    );
    assert_eq!(in_sales.status, 201, "{}", in_sales.body);
    assert_eq!(
        previewed(&studio, &grace_sales, in_sales.body["id"].as_str().unwrap()),
        GRACE_TOKEN
    );
    // Sales keeps its own names: none made over one shared with it, nor changed there.
    let ada_sales = here(&ada, &sales);
    let over = json!({ "name": "grace-key", "kind": "bearer", "fields": { "token": "other" } }).to_string();
    assert_eq!(
        call(&studio, &ada_sales, "POST", "/api/credentials", Some(&over)).status,
        409
    );
    assert_eq!(
        call(
            &studio,
            &grace_sales,
            "PUT",
            "/api/credentials/grace-key",
            Some(&change)
        )
        .status,
        404
    );
    // Ada, who changes credentials in Sales, shares the workspace's own with it.
    let shop_to_sales = call(
        &studio,
        &ada,
        "PUT",
        "/api/credentials/shop/sharing",
        Some(&not_his),
    );
    assert_eq!(shop_to_sales.status, 200, "{}", shop_to_sales.body);
    // Shared, it keeps its name: Sales's workflows name it, and a rename here would not reach them. Nor is a
    // credential of Sales's own renamed over the name it finds the shared one under.
    let held = call(
        &studio,
        &ada,
        "POST",
        "/api/credentials/shop/rename",
        Some(r#"{"to": "store"}"#),
    );
    assert_eq!(held.status, 409, "{}", held.body);
    let own = json!({ "name": "till", "kind": "bearer", "fields": { "token": "till-made-up" } }).to_string();
    assert_eq!(
        call(&studio, &ada_sales, "POST", "/api/credentials", Some(&own)).status,
        201
    );
    let over = call(
        &studio,
        &ada_sales,
        "POST",
        "/api/credentials/till/rename",
        Some(r#"{"to": "shop"}"#),
    );
    assert_eq!(over.status, 409, "{}", over.body);

    // Grace leaves: the workspace's admin removes her key.
    assert_eq!(
        call(&studio, &ada, "DELETE", "/api/credentials/grace-key", None).status,
        200
    );
    let audit = call(&studio, &ada, "GET", "/api/audit", None).body.to_string();
    assert!(audit.contains("credential.shared"), "{audit}");
    assert!(
        !audit.contains(GRACE_TOKEN) && !audit.contains("shop-made-up"),
        "no secret in the audit log"
    );
    stop(running);
}
