// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The chat during a run, in `openduct start`: a message with a file (kept as the run's file, within the chat's size
//! and kind limits), what the run says on the way shown before its answer - as an event when the answer streams - and
//! a question that waits for the person's next message, which goes on with the same run instead of starting another.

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
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start, stop, until};

/// A message with files, as the chat's page sends one: `(status, body)`.
fn with_files(
    addr: &str,
    path: &str,
    fields: &[(&str, &str)],
    files: &[(&str, &str, &[u8])],
) -> (u16, String) {
    let boundary = "----chat-boundary-7";
    let mut body = Vec::new();
    for (name, value) in fields {
        body.extend_from_slice(
            format!("--{boundary}\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")
                .as_bytes(),
        );
    }
    for (name, kind, bytes) in files {
        body.extend_from_slice(
            format!(
                "--{boundary}\r\ncontent-disposition: form-data; name=\"files\"; filename=\"{name}\"\r\ncontent-type: {kind}\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let head = format!(
        "POST {path} HTTP/1.1\r\nhost: {addr}\r\nconnection: close\r\n\
         content-type: multipart/form-data; boundary={boundary}\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(&body).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
}

/// A message whose answer comes as events: the events' names and data, in order.
fn streamed(addr: &str, path: &str, body: &Value) -> Vec<(String, Value)> {
    let body = body.to_string();
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nhost: {addr}\r\nconnection: close\r\ncontent-type: application/json\r\n\
         accept: text/event-stream\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let mut out = Vec::new();
    let mut name = String::new();
    for line in raw.lines() {
        if let Some(n) = line.strip_prefix("event: ") {
            name = n.to_owned();
        } else if let Some(d) = line.strip_prefix("data: ")
            && let Ok(v) = serde_json::from_str::<Value>(d)
        {
            out.push((name.clone(), v));
        }
    }
    out
}

#[test]
fn a_run_says_asks_and_takes_files_in_its_chat() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let definition = json!({
        "name": "Orders",
        "trigger": { "chat": { "uploads": { "max_size": "1KB", "max_files": 2, "accept": ".txt,image/*" }, "stream": false } },
        "steps": [
            { "chat_message": { "say": "Looking up {{ value.message }}" } },
            { "name": "size", "chat_message": { "ask": "Which size for {{ value.message }}?", "timeout": "10m" } },
            { "chat_message": { "say": "Thank you" } },
            { "name": "answer", "set": {
                "text": "'Sending ' + steps.size.message + ' with ' + (size(value.files) > 0 ? value.files[0].name : 'no file')",
            } },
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
    let chat = made.body["chat"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let page = http(&studio, "GET", &chat, &[], None);
    assert_eq!(page.status, 200);
    let messages = format!("{chat}/messages");
    let session = "conversation-files-0001";

    // Files past the chat's limits: refused, saying why, and nothing run.
    let (status, body) = with_files(
        &studio,
        &messages,
        &[("message", "tea"), ("session", session)],
        &[("run.exe", "application/octet-stream", b"MZ")],
    );
    assert_eq!(status, 422, "{body}");
    assert!(body.contains("kinds"), "{body}");
    let (status, body) = with_files(
        &studio,
        &messages,
        &[("message", "tea"), ("session", session)],
        &[("big.txt", "text/plain", &[b'x'; 2048])],
    );
    assert_eq!(status, 422, "{body}");

    // A message with a file: what the run says on the way, then its question.
    let (status, body) = with_files(
        &studio,
        &messages,
        &[
            ("message", "tea"),
            ("session", session),
            ("person", r#"{"name":"Ada"}"#),
        ],
        &[("note.txt", "text/plain", b"hello")],
    );
    assert_eq!(status, 200, "{body}");
    let first: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(first["answer"], "Which size for tea?", "{first}");
    assert_eq!(first["messages"], json!(["Looking up tea"]));
    until(30, "the run to wait for the answer", || {
        let w = call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/waiting"),
            None,
        );
        w.body["waiting"].as_array().is_some_and(|w| w.len() == 1)
    });

    // The next message answers the question: the same run goes on, and its answer comes back.
    let second = http(
        &studio,
        "POST",
        &messages,
        &[JSON],
        Some(&json!({ "message": "M", "session": session }).to_string()),
    );
    assert_eq!(second.status, 200, "{}", second.body);
    assert_eq!(
        second.body["answer"], "Sending M with note.txt",
        "{}",
        second.body
    );
    assert_eq!(second.body["messages"], json!(["Thank you"]));
    assert_eq!(
        second.body["run"], first["run"],
        "one run, from its start to its end"
    );
    let runs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/runs"),
        None,
    );
    let all = runs.body["runs"].as_array().unwrap();
    assert_eq!(all.len(), 1, "{all:?}");
    assert_eq!(all[0]["steps"][1]["result"]["message"], "M");
    assert_eq!(all[0]["event"]["files"][0]["size"], 5);

    // Streamed: what the run says comes as an event before its answer.
    let events = streamed(
        &studio,
        &messages,
        &json!({ "message": "coffee", "session": "conversation-files-0002" }),
    );
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["start", "message", "answer"], "{events:?}");
    assert_eq!(events[1].1["text"], "Looking up coffee");
    assert_eq!(events[2].1["answer"], "Which size for coffee?");
    stop(running);
}
