// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start`: a workflow reads `amount` from a bank feed at a local address, doubles it and writes it. After
//! six runs the feed renames the field. The seventh run fails at the read with the change in words, the workflow
//! that hears of failures gets the sentence, and nothing is written. Accepted, and the formula changed to the new
//! name, the eighth run passes. With `note`, the run goes on, marked changed.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, until};

/// A bank feed at a local address: what a GET answers is set between runs, and each POST is counted.
fn feed() -> (String, Arc<Mutex<Value>>, Arc<AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/feed", listener.local_addr().unwrap());
    let answer = Arc::new(Mutex::new(json!({})));
    let written = Arc::new(AtomicUsize::new(0));
    let (answering, counting) = (Arc::clone(&answer), Arc::clone(&written));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut first, mut length) = (String::new(), 0_usize);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if first.is_empty() {
                    first.clone_from(&line);
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap_or(0);
                }
            }
            let mut sent = vec![0; length];
            let _ = reader.read_exact(&mut sent);
            if first.starts_with("POST") {
                counting.fetch_add(1, Ordering::SeqCst);
            }
            let body = answering.lock().unwrap().to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, answer, written)
}

/// Reads the feed's `field`, doubles it, writes it.
fn bank(name: &str, address: &str, field: &str, mode: Option<&str>) -> Value {
    let mut workflow = json!({ "name": name, "format": 2, "trigger": { "webhook": {} }, "steps": [
        { "name": "bank", "http": { "method": "GET", "url": address } },
        { "name": "total", "set": { "sum": format!("{{{{ steps.bank.body.{field} * 2 }}}}") } },
        { "name": "write", "http": { "method": "POST", "url": address, "json": { "total": "{{ steps.total.sum }}" } } },
    ] });
    if let Some(mode) = mode {
        workflow["on_shape_change"] = json!(mode);
    }
    workflow
}

fn make(studio: &str, signed: &[String], definition: &Value) -> (String, String) {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    (id, made.body["hook"].as_str().unwrap_or_default().to_owned())
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One more run of the workflow at `hook`, waited for: the newest run.
fn run_once(studio: &str, signed: &[String], id: &str, hook: &str) -> Value {
    let before = runs(studio, signed, id).len();
    let sent = http(studio, "POST", hook, &[JSON], Some("{}"));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "one more run", || {
        runs(studio, signed, id).len() == before + 1
    });
    runs(studio, signed, id)[0].clone()
}

#[test]
fn a_renamed_field_stops_the_first_run_after_it_and_is_accepted() {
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
    let signed = owner(&studio);
    let (address, answer, written) = feed();

    // The workflow that hears of failures.
    let (hears, _) = make(
        &studio,
        &signed,
        &json!({ "name": "Hears of failures", "format": 2, "trigger": { "failed": {} }, "steps": [
            { "name": "said", "set": { "from": "{{ trigger.name }}", "step": "{{ trigger.step }}", "why": "{{ trigger.error }}" } },
        ] }),
    );
    let mut feeds = bank("Bank feed", &address, "amount", None);
    feeds["on_failure"] = json!(hears);
    let (id, hook) = make(&studio, &signed, &feeds);

    *answer.lock().unwrap() = json!({ "amount": 120.5, "date": "2026-12-01" });
    for n in 1..=6 {
        let run = run_once(&studio, &signed, &id, &hook);
        assert_eq!(run["status"], "done", "run {n}: {run}");
        assert!(run.get("changed").is_none(), "run {n}: {run}");
    }
    assert_eq!(written.load(Ordering::SeqCst), 6);
    let kept = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/shape"),
        None,
    );
    assert_eq!(
        kept.body["shape"]["bank"][0]["path"], "body.amount",
        "{}",
        kept.body
    );
    assert_eq!(kept.body["shape"]["bank"][0]["settled"], true);

    // The feed renames the field: the seventh run fails at the read, and nothing is written.
    *answer.lock().unwrap() = json!({ "amount_eur": 120.5, "date": "2026-12-02" });
    let seventh = run_once(&studio, &signed, &id, &hook);
    assert_eq!(seventh["status"], "failed", "{seventh}");
    assert_eq!(seventh["changed"], true, "{seventh}");
    let error = seventh["error"].as_str().unwrap().to_owned();
    assert!(
        error.starts_with(
            "Step `bank`: `body.amount` is not in its answer any more. It was there in every run since 2"
        ) && error.ends_with("`total` reads it. The run stopped before `write`."),
        "{error}"
    );
    assert_eq!(seventh["steps"][0]["shape_change"]["says"], json!(error));
    assert_eq!(
        seventh["steps"][0]["shape_change"]["changes"][0]["beside"],
        json!(["amount_eur", "date"])
    );
    assert_eq!(written.load(Ordering::SeqCst), 6);
    until(60, "the failure sent on", || {
        !runs(&studio, &signed, &hears).is_empty()
    });
    let said = runs(&studio, &signed, &hears)[0]["steps"][0]["result"].clone();
    assert_eq!(said["from"], "Bank feed");
    assert_eq!(said["step"], "bank");
    assert_eq!(said["why"], json!(error));

    // Accepted, and the formula changed to the new name: the eighth run passes.
    let accepted = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/shape/accept"),
        Some(r#"{"step": "bank"}"#),
    );
    assert_eq!(accepted.status, 200, "{}", accepted.body);
    assert!(accepted.body["shape"].get("bank").is_none(), "{}", accepted.body);
    let mut mended = bank("Bank feed", &address, "amount_eur", None);
    mended["on_failure"] = json!(hears);
    let changed = call(
        &studio,
        &signed,
        "PUT",
        &format!("/api/workflows/{id}"),
        Some(&json!({ "definition": mended }).to_string()),
    );
    assert_eq!(changed.status, 200, "{}", changed.body);
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let eighth = run_once(&studio, &signed, &id, &hook);
    assert_eq!(eighth["status"], "done", "{eighth}");
    assert_eq!(written.load(Ordering::SeqCst), 7);

    // The same with `note`: the run passes, marked changed.
    let (noted, noted_hook) = make(
        &studio,
        &signed,
        &bank("Bank feed noted", &address, "amount_eur", Some("note")),
    );
    for _ in 0..5 {
        assert_eq!(run_once(&studio, &signed, &noted, &noted_hook)["status"], "done");
    }
    *answer.lock().unwrap() = json!({ "amount": 120.5 });
    let run = run_once(&studio, &signed, &noted, &noted_hook);
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(run["changed"], true, "{run}");
    assert_eq!(run["steps"][0]["shape_change"]["then"], "note");
    studio::stop(running);
}
