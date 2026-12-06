// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A request to a model masked, in `openduct start`: a preview of an `ai` step against a stand-in model on this
//! machine - the model is sent `[email 1]` and `[secret 1]`, the step's answer has the values back, and the step's
//! record counts what was masked; and an installation started with `--model-calls-unmasked` sends the text as it is.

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
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop};

/// A stand-in model on this machine: it answers with the person's message, as it was sent, and keeps each message.
fn echoing_model() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut got = Vec::new();
            let mut buf = vec![0u8; 65536];
            let body = loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break String::new();
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if rest.len() >= length {
                        break rest.to_owned();
                    }
                }
            };
            let asked: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let said = asked["messages"]
                .as_array()
                .and_then(|m| m.last())
                .and_then(|m| m["content"].as_str())
                .unwrap_or_default()
                .to_owned();
            kept.lock().unwrap().push(said.clone());
            let answer = json!({
                "model": "stand-in-1",
                "choices": [{ "message": { "content": format!("You said: {said}") }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 20, "completion_tokens": 5 },
            })
            .to_string();
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (addr, seen)
}

const TEXT: &str = "Write to ann.lee@mail.example with the key sk_live_4111111111111111111111.";

/// A preview of a workflow whose `ai` step is given [`TEXT`], in an installation started with `extra`: its run, and
/// what the model was sent.
fn previewed(extra: &[&str]) -> (Value, Vec<String>) {
    let data = tempfile::tempdir().unwrap();
    let mut args = vec![
        "--listen",
        "127.0.0.1:0",
        "--studio-listen",
        "127.0.0.1:0",
        "--allow-private-network",
    ];
    args.extend_from_slice(extra);
    let running = start_with(data.path(), &args, &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (model, seen) = echoing_model();
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(
            &json!({ "name": "model", "kind": "ai", "fields": {
                "base_url": format!("http://{model}/v1"), "api_key": "key-SECRET-7", "model": "stand-in-1",
            } })
            .to_string(),
        ),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let definition = json!({ "name": "Reply", "trigger": { "webhook": {} }, "steps": [
        { "name": "reply", "ai": { "credential": "model", "prompt": "{{ value.text }}" } },
    ] });
    let saved = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(saved.status, 201, "{}", saved.body);
    let id = saved.body["id"].as_str().unwrap().to_owned();
    let preview = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/preview"),
        Some(&json!({ "input": { "text": TEXT } }).to_string()),
    );
    assert_eq!(preview.status, 200, "{}", preview.body);
    let sent = seen.lock().unwrap().clone();
    stop(running);
    (preview.body["run"].clone(), sent)
}

#[test]
fn a_model_is_sent_placeholders_and_its_answer_has_the_values_back() {
    let (run, sent) = previewed(&[]);
    assert_eq!(run["status"], "done", "{run:#}");
    assert_eq!(
        sent,
        ["Write to [email 1] with the key [secret 1]."],
        "the model saw no value"
    );
    let step = &run["steps"][0];
    assert_eq!(step["result"]["text"], format!("You said: {TEXT}"));
    assert_eq!(step["masked"], json!({ "email": 1, "secret": 1 }));
    assert!(!run.to_string().contains("[email 1]"), "{run:#}");
}

#[test]
fn an_installation_may_send_its_models_the_text_as_it_is() {
    let (run, sent) = previewed(&["--model-calls-unmasked"]);
    assert_eq!(run["status"], "done", "{run:#}");
    assert_eq!(sent, [TEXT]);
    let step = &run["steps"][0];
    assert_eq!(step["result"]["text"], format!("You said: {TEXT}"));
    assert!(step.get("masked").is_none(), "{step:#}");
}
