// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook's answer sent as an AI step writes it, in `openduct start`, against a stand-in model on this machine: as
//! events and as text, the stand-in holding back the rest of its answer until the first piece has reached the caller;
//! and an agent with a guard refused a stream when the workflow is saved.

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
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop};

/// A model's API on this machine, streaming "You asked: <prompt>" in two pieces: the second only once `seen` says the
/// first reached the webhook's caller (or after 20 seconds); `held` says whether it waited for that.
struct Model {
    addr: String,
    seen: Arc<AtomicBool>,
    held: Arc<AtomicBool>,
}

fn model() -> Model {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (seen, held) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
    let (s, h) = (Arc::clone(&seen), Arc::clone(&held));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (s, h) = (Arc::clone(&s), Arc::clone(&h));
            std::thread::spawn(move || answer(stream, &s, &h));
        }
    });
    Model { addr, seen, held }
}

fn answer(stream: TcpStream, seen: &AtomicBool, held: &AtomicBool) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let request: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(request["stream"], true, "a streamed step asks for events");
    let prompt = request["messages"]
        .as_array()
        .and_then(|m| m.last())
        .and_then(|m| m["content"].as_str())
        .unwrap_or_default()
        .to_owned();
    let mut out = stream;
    out.write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n")
        .unwrap();
    out.write_all(b"data: {\"model\":\"m-1\",\"choices\":[{\"delta\":{\"content\":\"You asked: \"}}]}\n\n")
        .unwrap();
    out.flush().unwrap();
    let until = Instant::now() + Duration::from_secs(20);
    while !seen.load(Ordering::SeqCst) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    held.store(seen.load(Ordering::SeqCst), Ordering::SeqCst);
    let rest = json!({ "choices": [{ "delta": { "content": prompt }, "finish_reason": "stop" }] });
    let usage = json!({ "choices": [], "usage": { "prompt_tokens": 9, "completion_tokens": 4 } });
    let _ = out.write_all(format!("data: {rest}\n\ndata: {usage}\n\ndata: [DONE]\n\n").as_bytes());
}

/// A POST whose answer is read chunk by chunk, `on` told of each: its status, head, body and trailers.
fn posted(
    addr: &str,
    path: &str,
    headers: &[&str],
    body: &str,
    mut on: impl FnMut(&str),
) -> (u16, String, String, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
    let mut request = format!(
        "POST {path} HTTP/1.1\r\nhost: {addr}\r\nconnection: close\r\ncontent-type: application/json\r\n"
    );
    for h in headers {
        request.push_str(&format!("{h}\r\n"));
    }
    request.push_str(&format!("content-length: {}\r\n\r\n{body}", body.len()));
    stream.write_all(request.as_bytes()).unwrap();
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line == "\r\n" {
            break;
        }
        head.push_str(&line);
    }
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let (mut text, mut trailers) = (String::new(), String::new());
    if !head.to_ascii_lowercase().contains("transfer-encoding: chunked") {
        reader.read_to_string(&mut text).unwrap();
        on(&text);
        return (status, head, text, trailers);
    }
    loop {
        let mut size = String::new();
        if reader.read_line(&mut size).unwrap() == 0 {
            break;
        }
        let size = usize::from_str_radix(size.trim(), 16).unwrap();
        if size == 0 {
            reader.read_to_string(&mut trailers).unwrap();
            break;
        }
        let mut chunk = vec![0; size + 2];
        reader.read_exact(&mut chunk).unwrap();
        let piece = String::from_utf8_lossy(&chunk[..size]).into_owned();
        on(&piece);
        text.push_str(&piece);
    }
    (status, head, text, trailers)
}

/// A workflow with this webhook and these steps, saved and turned on: its webhook's address.
fn made(studio: &str, signed: &[String], name: &str, webhook: Value, steps: Value) -> String {
    let definition = json!({ "format": 2, "name": name, "trigger": { "webhook": webhook }, "steps": steps });
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    made.body["hook"].as_str().unwrap().to_owned()
}

fn ask() -> Value {
    json!({ "name": "answer", "ai": { "credential": "model", "prompt": "{{ value.q }}" } })
}

#[test]
fn a_webhook_answers_as_its_ai_step_writes_as_events_or_as_text() {
    let model = model();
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
    let credential = json!({
        "name": "model", "kind": "ai",
        "fields": { "base_url": format!("http://{}/v1", model.addr), "api_key": "k-made-up", "model": "m-1" },
    });
    let made_credential = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&credential.to_string()),
    );
    assert_eq!(made_credential.status, 201, "{}", made_credential.body);

    // As events, with a respond step after: its status and body come in the last event.
    let respond =
        json!({ "name": "reply", "respond": { "status": 201, "body": { "order": "{{ value.order }}" } } });
    let hook = made(
        &studio,
        &signed,
        "Ask as events",
        json!({ "stream": "answer" }),
        json!([ask(), respond]),
    );
    let seen = Arc::clone(&model.seen);
    let (status, head, body, _) = posted(
        &studio,
        &hook,
        &[],
        r#"{"q": "Where is A-1?", "order": "A-1"}"#,
        |piece| {
            if piece.contains("event: text") {
                seen.store(true, Ordering::SeqCst);
            }
        },
    );
    assert_eq!(status, 200, "{body}");
    assert!(
        head.to_ascii_lowercase()
            .contains("content-type: text/event-stream"),
        "{head}"
    );
    let events: Vec<(String, Value)> = body
        .split("\n\n")
        .filter_map(|e| {
            let name = e.lines().find_map(|l| l.strip_prefix("event: "))?;
            let data = e.lines().find_map(|l| l.strip_prefix("data: "))?;
            Some((name.to_owned(), serde_json::from_str(data).unwrap()))
        })
        .collect();
    let names: Vec<&str> = events.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names.first(), Some(&"start"), "{names:?}");
    assert_eq!(names.last(), Some(&"answer"), "{names:?}");
    let shown: String = events
        .iter()
        .filter(|(n, _)| n == "text")
        .map(|(_, d)| d["text"].as_str().unwrap())
        .collect();
    assert_eq!(shown, "You asked: Where is A-1?");
    let last = &events.last().unwrap().1;
    assert_eq!(
        (last["text"].as_str(), last["status"].as_u64()),
        (Some(shown.as_str()), Some(201))
    );
    assert_eq!(last["body"], json!({ "order": "A-1" }));
    assert!(
        model.held.load(Ordering::SeqCst),
        "the first piece reached the caller while the rest was still to come"
    );

    // As text: the words alone, in chunks; how it ended in a trailer for a caller that asks for one.
    model.seen.store(false, Ordering::SeqCst);
    model.held.store(false, Ordering::SeqCst);
    let hook = made(
        &studio,
        &signed,
        "Ask as text",
        json!({ "stream": { "step": "answer", "as": "text" } }),
        json!([ask()]),
    );
    let seen = Arc::clone(&model.seen);
    let (status, head, text, trailers) = posted(
        &studio,
        &hook,
        &["te: trailers"],
        r#"{"q": "Open on Sunday?"}"#,
        |_| {
            seen.store(true, Ordering::SeqCst);
        },
    );
    assert_eq!(status, 200, "{text}");
    assert!(
        head.to_ascii_lowercase().contains("content-type: text/plain"),
        "{head}"
    );
    assert_eq!(text, "You asked: Open on Sunday?");
    assert!(
        trailers.to_ascii_lowercase().contains("x-openduct-outcome: done"),
        "{trailers:?}"
    );
    assert!(
        model.held.load(Ordering::SeqCst),
        "the first piece reached the caller while the rest was still to come"
    );

    // An agent with a guard is never streamed: refused when it is saved.
    let agent = json!({ "name": "helper", "agent": {
        "credential": "model", "instructions": "Answer briefly.", "input": "{{ value.q }}", "guard": { "mask": "personal" },
    } });
    let definition = json!({ "format": 2, "name": "Guarded", "trigger": { "webhook": { "stream": "helper" } }, "steps": [agent] });
    let refused = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert!(
        refused.body.to_string().contains("is an agent with a guard"),
        "{}",
        refused.body
    );
    stop(running);
}
