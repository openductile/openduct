// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A write that may have arrived, in `openduct start`: a post answered 502 is sent once though its step has three
//! tries, its run and its record in CatchErr say so, and running it again asks first - refused until the request says
//! it is confirmed, then sent with the same key. Keeping nothing, the run's outline still says it may have arrived.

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
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{JSON, Running, call, http, owner, start_with, stop, until};

/// The Idempotency-Key of each request the service took.
type Took = Arc<Mutex<Vec<Option<String>>>>;

/// A service that reads each request whole and answers 502 - or 201 once `up`.
fn service(up: Arc<AtomicBool>) -> (String, Took) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let took: Took = Arc::default();
    let taking = Arc::clone(&took);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut key, mut length) = (None, 0usize);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && !line.trim().is_empty() {
                if let Some((k, v)) = line.split_once(':') {
                    if k.trim().eq_ignore_ascii_case("idempotency-key") {
                        key = Some(v.trim().to_owned());
                    }
                    if k.trim().eq_ignore_ascii_case("content-length") {
                        length = v.trim().parse().unwrap_or(0);
                    }
                }
                line.clear();
            }
            let mut body = vec![0u8; length];
            let _ = std::io::Read::read_exact(&mut reader, &mut body);
            taking.lock().unwrap().push(key);
            let status = if up.load(Ordering::SeqCst) {
                "201 Created"
            } else {
                "502 Bad Gateway"
            };
            let _ = stream.write_all(
                format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}")
                    .as_bytes(),
            );
        }
    });
    (at, took)
}

fn engine(data: &Path, keep: &str) -> Running {
    start_with(
        data,
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[("OPENDUCT_KEEP_VALUES", keep), ("RUST_LOG", "warn")],
    )
}

/// A workflow started by a webhook that posts what it is given, tried 3 times: made, turned on, its webhook.
fn posting(studio: &str, signed: &[String], at: &str) -> (String, String) {
    let definition = json!({
        "name": "Post it",
        "trigger": { "webhook": {} },
        "steps": [{
            "name": "post",
            "retry": { "attempts": 3, "wait": "10ms" },
            "http": { "method": "POST", "url": format!("{at}/posts"), "json": { "text": "{{ value.text }}" } },
        }],
    });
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
    let got = call(studio, signed, "GET", &format!("/api/workflows/{id}"), None);
    (id, got.body["hook"].as_str().unwrap().to_owned())
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_post_that_may_have_arrived_is_sent_once_marked_and_run_again_only_when_confirmed() {
    let up = Arc::new(AtomicBool::new(false));
    let (at, took) = service(Arc::clone(&up));
    let data = tempfile::tempdir().unwrap();
    let running = engine(data.path(), "all");
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (id, hook) = posting(&studio, &signed, &at);
    let sent = http(&studio, "POST", &hook, &[JSON], Some(r#"{"text": "hello"}"#));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(30, "the run in the history", || {
        runs(&studio, &signed, &id).len() == 1
    });

    // Sent once, though it had three tries; the run says what became of it.
    assert_eq!(took.lock().unwrap().len(), 1);
    let run = runs(&studio, &signed, &id).remove(0);
    assert_eq!(run["status"], "failed");
    assert!(
        run["error"]
            .as_str()
            .unwrap()
            .contains("may have arrived, so it was not sent again"),
        "{run}"
    );
    let step = &run["steps"][0];
    assert_eq!(
        (
            &step["error_kind"],
            &step["error_status"],
            &step["may_send_twice"],
            &step["attempts"]
        ),
        (&json!("may_have_arrived"), &json!(502), &json!(true), &json!(1))
    );
    assert_eq!(run["error_kind"], "may_have_arrived");

    // CatchErr marks it.
    let failed = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/failed"),
        None,
    );
    let aside = failed.body["failed"].as_array().unwrap().clone();
    assert_eq!(aside.len(), 1, "{}", failed.body);
    assert_eq!(
        (&aside[0]["error_kind"], &aside[0]["may_send_twice"]),
        (&json!("may_have_arrived"), &json!(true))
    );

    // Run again: refused until confirmed, from the failed step and from the start alike; nothing moves.
    for asked in [
        json!({}),
        json!({ "from": "start" }),
        json!({ "confirm_may_send_twice": false }),
    ] {
        let again = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/failed/run"),
            Some(&asked.to_string()),
        );
        assert_eq!(again.status, 409, "{asked}: {}", again.body);
        assert_eq!(again.body["may_send_twice"], 1);
        assert!(
            again.body["error"]
                .as_str()
                .unwrap()
                .contains("confirm_may_send_twice")
        );
    }
    let still = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/failed"),
        None,
    );
    assert_eq!(still.body["failed"].as_array().unwrap().len(), 1);
    assert_eq!(runs(&studio, &signed, &id).len(), 1);

    // Confirmed, once the service is checked: run again from the failed step, with the same key.
    up.store(true, Ordering::SeqCst);
    let again = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/failed/run"),
        Some(r#"{"confirm_may_send_twice": true}"#),
    );
    assert_eq!(
        (again.status, again.body["queued"].clone()),
        (202, json!(1)),
        "{}",
        again.body
    );
    until(30, "the record run again", || {
        runs(&studio, &signed, &id).len() == 2
    });
    assert_eq!(runs(&studio, &signed, &id)[0]["status"], "done");
    let keys = took.lock().unwrap().clone();
    assert_eq!(keys.len(), 2);
    assert!(keys[0].is_some() && keys[0] == keys[1], "{keys:?}");
    stop(running);
}

#[test]
fn keeping_nothing_the_runs_outline_says_its_post_may_have_arrived() {
    let (at, took) = service(Arc::new(AtomicBool::new(false)));
    let data = tempfile::tempdir().unwrap();
    let running = engine(data.path(), "none");
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (id, hook) = posting(&studio, &signed, &at);
    let sent = http(
        &studio,
        "POST",
        &hook,
        &[JSON],
        Some(r#"{"text": "a@x.example"}"#),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(30, "the run's outline in the history", || {
        runs(&studio, &signed, &id).len() == 1
    });
    assert_eq!(took.lock().unwrap().len(), 1);
    let run = runs(&studio, &signed, &id).remove(0);
    assert_eq!(run["kept"], "nothing");
    assert!(!run.to_string().contains("a@x.example"), "{run}");
    let step = &run["steps"][0];
    assert_eq!(
        step["error_kind"],
        json!({ "kind": "may have arrived", "status": 502 })
    );
    assert_eq!(step["may_send_twice"], true);
    assert_eq!(
        step["error"],
        "answered 502: may have arrived; its words are not kept: this installation keeps no record values"
    );
    stop(running);
}
