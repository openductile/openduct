// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Send and wait in a messenger, in `openduct start`: an approval asked through Telegram (a stand-in Bot API here)
//! sends its question with a button for each choice; a button opens the approval's page with its choice made, one
//! press sends it, and the run goes on with the answer and what Telegram answered when the question went.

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
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop, until};

/// A stand-in for Telegram's Bot API: each request's body kept, each answered as Telegram answers a sent message.
fn bot_api() -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut length = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            kept.lock()
                .unwrap()
                .push(serde_json::from_slice(&body).unwrap_or(Value::Null));
            let answer = r#"{"ok":true,"result":{"message_id":7,"chat":{"id":42}}}"#;
            let mut stream = reader.into_inner();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (address, seen)
}

/// A request whose answer is read as text: a page.
fn page(addr: &str, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let body = body.unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nconnection: close\r\nhost: {addr}\r\n\
         content-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
}

#[test]
fn an_approval_asked_in_telegram_goes_on_with_the_button_pressed() {
    let (api, seen) = bot_api();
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
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&json!({ "name": "bot", "kind": "telegram", "fields": { "bot_token": "123:made-up", "base_url": api } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let definition = json!({
        "name": "Refunds",
        "trigger": "manual",
        "steps": [
            { "name": "ok", "approval": {
                "title": "Refund {{ value.amount }}?",
                "via": { "app": "telegram", "credential": "bot", "to": "42" },
                "timeout": "1d",
            } },
            { "name": "after", "set": { "decision": "steps.ok.decision", "message": "steps.ok.sent.message.message_id" } },
        ],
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
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {"amount": 40}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(30, "the question sent to Telegram", || {
        !seen.lock().unwrap().is_empty()
    });
    let sent = seen.lock().unwrap()[0].clone();
    assert_eq!(
        (sent["chat_id"].as_str(), sent["text"].as_str()),
        (Some("42"), Some("Refund 40?"))
    );
    let buttons = &sent["reply_markup"]["inline_keyboard"][0];
    assert_eq!(buttons[0]["text"], "Approve");
    let approve = buttons[0]["url"].as_str().unwrap();
    assert!(
        approve.contains("/waits/") && approve.ends_with("?choice=approve"),
        "{approve}"
    );
    let path = format!("/waits/{}", approve.rsplit("/waits/").next().unwrap());

    // Opening the button's address (as a link preview does) answers nothing: the page shows the choice made.
    let (status, html) = page(&studio, "GET", &path, None);
    assert_eq!(status, 200, "{html}");
    assert!(
        html.contains("value=\"approve\"") && !html.contains("value=\"reject\""),
        "{html}"
    );
    let waiting = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/waiting"),
        None,
    );
    assert_eq!(waiting.body["waiting"][0]["answered"], Value::Null);

    let at = html.find("name=\"_form\" value=\"").unwrap() + "name=\"_form\" value=\"".len();
    let token = html[at..].split('"').next().unwrap();
    let (status, html) = page(
        &studio,
        "POST",
        &path,
        Some(&format!("_form={token}&_decision=approve")),
    );
    assert_eq!(status, 200, "{html}");
    until(40, "the run to go on", || {
        let runs = call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/runs"),
            None,
        );
        runs.body["runs"]
            .as_array()
            .is_some_and(|r| r.iter().any(|r| r["status"] == "done"))
    });
    let runs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/runs"),
        None,
    );
    assert_eq!(
        runs.body["runs"][0]["steps"][1]["result"],
        json!({ "decision": "approved", "message": 7 })
    );
    // The question is sent once; once answered, its message is changed to say so (its buttons gone).
    until(20, "the message to be changed", || {
        seen.lock().unwrap().len() >= 2
    });
    let seen = seen.lock().unwrap().clone();
    let sent: Vec<&Value> = seen.iter().filter(|b| b.get("message_id").is_none()).collect();
    assert_eq!(sent.len(), 1, "the question is sent once: {seen:?}");
    let changed: Vec<&Value> = seen.iter().filter(|b| b.get("message_id").is_some()).collect();
    assert_eq!(changed.len(), 1, "{seen:?}");
    assert!(
        changed[0]["text"].as_str().unwrap().contains("Approved") && changed[0].get("reply_markup").is_none(),
        "{seen:?}"
    );
    stop(running);
}
