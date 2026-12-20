// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! E-mail sent once and kept off the suppression list, through the studio: a workflow whose webhook is called twice
//! for one sign-up sends one welcome to a mail server on this machine, the second run answering what the first sent;
//! the ledger shows the run's send; an address a person puts on the list is left out of the next send, which sends
//! nothing, and is sent to again once taken off. A sending domain that is not a domain is refused before any lookup.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod studio;

use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

/// A mail server on this machine that takes each message and says so; answers its port and how many it took.
fn mail_server() -> (u16, Arc<AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let took = Arc::new(AtomicUsize::new(0));
    let taking = Arc::clone(&took);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let mut out = stream.try_clone().unwrap();
            let mut lines = BufReader::new(stream);
            let _ = out.write_all(b"220 stand-in ESMTP\r\n");
            let mut line = String::new();
            loop {
                line.clear();
                if lines.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let command = line.trim_end().to_ascii_uppercase();
                let answer: &[u8] = if command == "DATA" {
                    let _ = out.write_all(b"354 go on\r\n");
                    loop {
                        line.clear();
                        if lines.read_line(&mut line).unwrap_or(0) == 0 || line == ".\r\n" {
                            break;
                        }
                    }
                    taking.fetch_add(1, Ordering::SeqCst);
                    b"250 taken\r\n"
                } else if command.starts_with("EHLO") || command.starts_with("HELO") {
                    b"250-stand-in\r\n250 8BITMIME\r\n"
                } else if command == "QUIT" {
                    let _ = out.write_all(b"221 bye\r\n");
                    break;
                } else {
                    b"250 ok\r\n"
                };
                let _ = out.write_all(answer);
            }
        }
    });
    (port, took)
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_welcome_is_sent_once_and_never_to_an_address_on_the_list() {
    let (port, took) = mail_server();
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
    let credential = json!({ "name": "mail", "kind": "smtp", "fields": {
        "host": "127.0.0.1", "port": port.to_string(), "security": "none", "from": "Shop <hello@shop.example>",
    } });
    let added = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&credential.to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let definition = json!({ "name": "Welcome", "format": 2, "trigger": { "webhook": {} }, "steps": [
        { "name": "send", "email": { "credential": "mail", "to": "{{ value.to }}", "subject": "Welcome",
            "text": "Hello, and welcome.", "once": "welcome:{{ value.user }}" } },
    ] });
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
    let send = |user: &str, to: &str, runs_after: usize| {
        let sent = http(
            &studio,
            "POST",
            &hook,
            &[JSON],
            Some(&json!({ "user": user, "to": to }).to_string()),
        );
        assert_eq!(sent.status, 202, "{}", sent.body);
        until(60, "the run", || runs(&studio, &signed, &id).len() == runs_after);
        let all = runs(&studio, &signed, &id);
        let newest = all
            .iter()
            .max_by_key(|r| r["at"].as_i64().unwrap_or_default())
            .unwrap()
            .clone();
        assert_eq!(newest["status"], "done", "{newest}");
        newest["steps"][0]["result"].clone()
    };

    // The same sign-up twice: one welcome; the second run answers what the first sent.
    let first = send("u-1", "ann@example.com", 1);
    assert_eq!(first["sent"], true, "{first}");
    let second = send("u-1", "ann@example.com", 2);
    assert_eq!(second["already_sent"], true, "{second}");
    assert_eq!(second["message_id"], first["message_id"], "{second}");
    assert_eq!(took.load(Ordering::SeqCst), 1);
    let run = second["run"].as_str().unwrap();
    let ledger = call(&studio, &signed, "GET", &format!("/api/sends?run={run}"), None);
    assert_eq!(ledger.status, 200, "{}", ledger.body);
    assert_eq!(
        ledger.body["sends"].as_array().unwrap().len(),
        1,
        "{}",
        ledger.body
    );

    // An address a person puts on the list: left out, so nothing is sent.
    let listed = call(
        &studio,
        &signed,
        "POST",
        "/api/suppressions",
        Some(r#"{"address": "Bo <bo@example.com>", "reason": "complaint"}"#),
    );
    assert_eq!(listed.status, 200, "{}", listed.body);
    let wrong = call(
        &studio,
        &signed,
        "POST",
        "/api/suppressions",
        Some(r#"{"address": "bo@example.com", "reason": "bored"}"#),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    let list = call(&studio, &signed, "GET", "/api/suppressions", None).body;
    assert_eq!(
        (&list["total"], &list["addresses_kept"]),
        (&json!(1), &json!(true)),
        "{list}"
    );
    assert_eq!(list["listed"][0]["address"], "bo@example.com", "{list}");
    assert_eq!(list["listed"][0]["reason"], "complaint", "{list}");
    let left_out = send("u-2", "bo@example.com", 3);
    assert_eq!(left_out["sent"], false, "{left_out}");
    assert_eq!(
        left_out["suppressed"],
        json!([{ "to": "bo@example.com", "reason": "complaint" }])
    );
    assert_eq!(took.load(Ordering::SeqCst), 1);

    // Taken off the list: sent to again.
    let digest = list["listed"][0]["digest"].as_str().unwrap();
    let removed = call(
        &studio,
        &signed,
        "DELETE",
        &format!("/api/suppressions/{digest}"),
        None,
    );
    assert_eq!(removed.status, 200, "{}", removed.body);
    assert_eq!(
        call(&studio, &signed, "GET", "/api/suppressions", None).body["total"],
        0
    );
    let again = send("u-3", "bo@example.com", 4);
    assert_eq!(again["sent"], true, "{again}");
    assert_eq!(took.load(Ordering::SeqCst), 2);

    // A sending domain that is not one is refused before anything is looked up.
    let domain = call(
        &studio,
        &signed,
        "GET",
        "/api/email/domain?name=not%20a%20domain",
        None,
    );
    assert_eq!(domain.status, 422, "{}", domain.body);
    stop(running);
}
