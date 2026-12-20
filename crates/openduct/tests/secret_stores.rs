// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Outside stores of secrets, end to end: a credential whose token is kept in a stand-in HashiCorp Vault is read
//! from it when a workflow runs - a preview and a live run - and sent to the service; a test run reads nothing; the
//! value is in no run's record, no answer of the studio's, no audit entry and no log line; a missing secret is said
//! by its path and the store's status; a store of another workspace is not found.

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

use serde_json::json;
use studio::{call, owner, start_with, stop, until};

const KEPT: &str = "vault-kept-made-up-token";

/// A stand-in server answering with `answer(path)`, keeping each request's path and Authorization or Vault token.
/// What a stand-in was sent: each request's path and its token.
type Seen = Arc<Mutex<Vec<(String, String)>>>;

fn serve(answer: fn(&str) -> (u16, String)) -> (String, Seen) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            let _ = reader.read_line(&mut first);
            let path = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
            let mut auth = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if let Some((name, value)) = line.split_once(':')
                    && (name.eq_ignore_ascii_case("authorization")
                        || name.eq_ignore_ascii_case("x-vault-token"))
                {
                    auth = value.trim().to_owned();
                }
            }
            let (status, body) = answer(&path);
            kept.lock().unwrap().push((path, auth));
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (addr, seen)
}

fn vault_answers(path: &str) -> (u16, String) {
    if path == "/v1/secret/data/shop/api" {
        (200, json!({ "data": { "data": { "token": KEPT } } }).to_string())
    } else {
        (404, json!({ "errors": [] }).to_string())
    }
}

fn service_answers(_: &str) -> (u16, String) {
    (200, json!({ "ok": true }).to_string())
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_credential_kept_in_a_vault_is_read_when_it_is_used_and_kept_nowhere() {
    let (vault, vault_seen) = serve(vault_answers);
    let (service, service_seen) = serve(service_answers);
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

    let store = json!({ "name": "vault", "kind": "hashicorp_vault", "fields": { "address": vault, "token": "hvs.made-up-root" } });
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            "/api/credentials",
            Some(&store.to_string())
        )
        .status,
        201
    );
    for (name, reference) in [
        ("shop", "secret://vault/shop/api#token"),
        ("gone", "secret://vault/shop/gone#token"),
    ] {
        let made = json!({ "name": name, "kind": "bearer", "fields": { "token": reference } });
        let made = call(&studio, &ada, "POST", "/api/credentials", Some(&made.to_string()));
        assert_eq!(made.status, 201, "{}", made.body);
    }
    let bad = json!({ "name": "bad", "kind": "bearer", "fields": { "token": "secret://vault/../sys/raw" } });
    assert_eq!(
        call(&studio, &ada, "POST", "/api/credentials", Some(&bad.to_string())).status,
        201,
        "kept: refused when used"
    );

    let asking = |credential: &str| {
        json!({ "definition": {
            "name": format!("Ask with {credential}"), "trigger": "webhook",
            "steps": [{ "name": "ask", "http": { "url": format!("{service}/orders"), "credential": credential } }]
        }})
        .to_string()
    };
    let made = call(&studio, &ada, "POST", "/api/workflows", Some(&asking("shop")));
    let id = made.body["id"].as_str().unwrap().to_owned();

    // A test run reads no store.
    let tested = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(tested.status, 200, "{}", tested.body);
    assert!(vault_seen.lock().unwrap().is_empty(), "a test run read the vault");

    // A preview reads it, with the store's token, and sends the value to the service.
    let shown = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/preview"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(shown.body["run"]["status"], "done", "{}", shown.body);
    assert_eq!(
        vault_seen.lock().unwrap()[0],
        (
            "/v1/secret/data/shop/api".to_owned(),
            "hvs.made-up-root".to_owned()
        )
    );
    assert_eq!(service_seen.lock().unwrap()[0].1, format!("Bearer {KEPT}"));
    assert!(!shown.body.to_string().contains(KEPT));

    // A live run too; its record holds no value.
    call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    let ran = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(60, "the live run reaches the service", || {
        service_seen.lock().unwrap().len() >= 2
    });
    assert_eq!(service_seen.lock().unwrap()[1].1, format!("Bearer {KEPT}"));
    let mut runs = serde_json::Value::Null;
    until(30, "the run is recorded", || {
        runs = call(&studio, &ada, "GET", &format!("/api/workflows/{id}/runs"), None).body;
        runs["runs"].as_array().is_some_and(|r| !r.is_empty())
    });
    assert!(!runs.to_string().contains(KEPT), "{runs}");

    // What cannot be read is said by its path and the store's status.
    let gone = call(&studio, &ada, "POST", "/api/workflows", Some(&asking("gone")));
    let gone = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{}/preview", gone.body["id"].as_str().unwrap()),
        Some(r#"{"input": {}}"#),
    );
    let said = gone.body["run"].to_string();
    assert!(
        said.contains("shop/gone") && said.contains("HashiCorp Vault answered 404"),
        "{said}"
    );
    let bad = call(&studio, &ada, "POST", "/api/workflows", Some(&asking("bad")));
    let bad = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{}/preview", bad.body["id"].as_str().unwrap()),
        Some(r#"{"input": {}}"#),
    );
    assert!(bad.body["run"].to_string().contains("'..'"), "{}", bad.body);
    let read: Vec<String> = vault_seen
        .lock()
        .unwrap()
        .iter()
        .map(|(path, _)| path.clone())
        .collect();
    // The value that was read is kept a minute, so the preview and the live run asked once between them; one that
    // could not be read is asked again by whatever reads the credential next; and the path that would leave its
    // mount was never sent.
    assert_eq!(
        read.iter().filter(|p| p.ends_with("/shop/api")).count(),
        1,
        "{read:?}"
    );
    assert!(
        read.iter()
            .all(|p| p.ends_with("/shop/api") || p.ends_with("/shop/gone")),
        "{read:?}"
    );
    assert!(!read.iter().any(|p| p.contains("..")), "{read:?}");

    // Another workspace has no such store.
    let other = call(
        &studio,
        &ada,
        "POST",
        "/api/workspaces",
        Some(r#"{"name": "Other"}"#),
    );
    let other_id = other.body["id"].as_str().unwrap().to_owned();
    let mut there: Vec<String> = ada
        .iter()
        .filter(|h| !h.starts_with("x-openduct-workspace"))
        .cloned()
        .collect();
    there.push(format!("x-openduct-workspace: {other_id}"));
    let borrowed =
        json!({ "name": "shop", "kind": "bearer", "fields": { "token": "secret://vault/shop/api#token" } });
    assert_eq!(
        call(
            &studio,
            &there,
            "POST",
            "/api/credentials",
            Some(&borrowed.to_string())
        )
        .status,
        201
    );
    let theirs = call(&studio, &there, "POST", "/api/workflows", Some(&asking("shop")));
    let theirs = call(
        &studio,
        &there,
        "POST",
        &format!("/api/workflows/{}/preview", theirs.body["id"].as_str().unwrap()),
        Some(r#"{"input": {}}"#),
    );
    assert!(
        theirs.body["run"]
            .to_string()
            .contains("no store called \\\"vault\\\""),
        "{}",
        theirs.body
    );

    // Nowhere kept: not in the audit log, not in the studio's log.
    let audit = call(&studio, &ada, "GET", "/api/audit", None).body.to_string();
    assert!(
        !audit.contains(KEPT) && !audit.contains("hvs.made-up-root"),
        "{audit}"
    );
    stop(running);
    let log = std::fs::read_to_string(data.path().join("openduct.log")).unwrap_or_default();
    assert!(
        !log.contains(KEPT) && !log.contains("hvs.made-up-root"),
        "a secret in the log"
    );
}
