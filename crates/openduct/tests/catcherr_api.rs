// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! CatchErr one record at a time, in `openduct start`: records answered 503 are held for a try later, each with its
//! state, tries and next try, and the workflow's page says how many and since when; a person resolves one with a note
//! and runs another again once the service is back; each leaves CatchErr, and one already gone cannot be taken twice.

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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

/// The bodies of the requests the service took.
type Took = Arc<Mutex<Vec<String>>>;

/// A service that answers 503 - or 201 once `up`.
fn service(up: Arc<AtomicBool>) -> (String, Took) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let took: Took = Arc::default();
    let taking = Arc::clone(&took);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0usize;
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && !line.trim().is_empty() {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    length = v.trim().parse().unwrap_or(0);
                }
                line.clear();
            }
            let mut body = vec![0u8; length];
            let _ = std::io::Read::read_exact(&mut reader, &mut body);
            taking
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&body).into_owned());
            let status = if up.load(Ordering::SeqCst) {
                "201 Created"
            } else {
                "503 Service Unavailable"
            };
            let _ = stream.write_all(
                format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}")
                    .as_bytes(),
            );
        }
    });
    (at, took)
}

fn failed(studio: &str, signed: &[String], id: &str) -> Value {
    let answer = call(
        studio,
        signed,
        "GET",
        &format!("/api/workflows/{id}/failed"),
        None,
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.body
}

#[test]
fn a_person_resolves_one_record_and_runs_another_again_and_each_leaves_catcherr() {
    let up = Arc::new(AtomicBool::new(false));
    let (at, took) = service(Arc::clone(&up));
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
        &[("OPENDUCT_KEEP_VALUES", "all"), ("RUST_LOG", "warn")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    // Tried again an hour on: nothing is tried by itself while the test runs.
    let definition = json!({
        "name": "Orders to the CRM",
        "trigger": { "webhook": {} },
        "catcherr": { "run_again": { "times": 2, "first": "1h" }, "alert": { "oldest_over": "2h" } },
        "steps": [{
            "name": "add",
            "http": { "method": "PUT", "url": format!("{at}/orders"), "json": { "order": "{{ value.order }}" } },
        }],
    });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let hook = call(&studio, &signed, "GET", &format!("/api/workflows/{id}"), None).body["hook"]
        .as_str()
        .unwrap()
        .to_owned();
    for order in ["A-1", "A-2"] {
        let sent = http(
            &studio,
            "POST",
            &hook,
            &[JSON],
            Some(&json!({ "order": order }).to_string()),
        );
        assert_eq!(sent.status, 202, "{}", sent.body);
    }
    until(30, "both records in CatchErr", || {
        failed(&studio, &signed, &id)["failed"]
            .as_array()
            .is_some_and(|f| f.len() == 2)
    });

    // Held for a try later: each says so, and the page says how many and since when.
    let shown = failed(&studio, &signed, &id);
    let records = shown["failed"].as_array().unwrap().clone();
    for r in &records {
        assert_eq!((&r["state"], &r["tries"]), (&json!("held"), &json!(0)), "{r}");
        assert!(
            r["next_try"].as_i64().unwrap() > r["at"].as_i64().unwrap() + 3_500_000,
            "{r}"
        );
        assert_eq!(r["error_kind"], "answered");
    }
    assert_eq!(shown["summary"]["held"], 2);
    assert_eq!(shown["summary"]["review"], 0);
    assert!(shown["summary"]["oldest_since"].is_i64());
    let place = |order: &str| {
        records.iter().find(|r| r["event"]["order"] == order).unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    let (first, second) = (place("A-1"), place("A-2"));

    // The first resolved by hand, with a note: it leaves CatchErr.
    let resolved = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/failed/{first}/resolve"),
        Some(r#"{"note": "added to the CRM by hand"}"#),
    );
    assert_eq!(resolved.status, 200, "{}", resolved.body);
    assert_eq!(resolved.body["note"], "added to the CRM by hand");
    let left = failed(&studio, &signed, &id);
    assert_eq!(left["failed"].as_array().unwrap().len(), 1);
    assert_eq!(left["failed"][0]["id"], second);

    // The second run again once the service is back: it goes through and leaves CatchErr.
    up.store(true, Ordering::SeqCst);
    let calls_before = took.lock().unwrap().len();
    let again = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/failed/{second}/run"),
        Some("{}"),
    );
    assert_eq!(
        (again.status, &again.body["queued"]),
        (202, &json!(1)),
        "{}",
        again.body
    );
    until(30, "the record run again", || {
        took.lock().unwrap().len() > calls_before
    });
    until(30, "CatchErr empty", || {
        failed(&studio, &signed, &id)["failed"]
            .as_array()
            .is_some_and(Vec::is_empty)
    });
    assert!(took.lock().unwrap().last().unwrap().contains("A-2"));

    // Each record is taken once: one already resolved or run again is not found.
    for (place, what) in [(first, "run"), (second, "resolve"), (999, "run")] {
        let twice = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/failed/{place}/{what}"),
            Some("{}"),
        );
        assert_eq!(twice.status, 404, "{place}/{what}: {}", twice.body);
    }
    // A note too long is refused.
    let long = json!({ "note": "x".repeat(1_001) }).to_string();
    let refused = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/failed/{first}/resolve"),
        Some(&long),
    );
    assert_eq!(refused.status, 400, "{}", refused.body);
    stop(running);
}
