// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start`: an agent's whole exchange. A real run of an agent - a model on this machine that calls a
//! tool, then answers - keeps, where run data is kept, every message as the model was given it, uncut and masked,
//! beside the record's own cut texts; keeping nothing, the run keeps none of it.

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

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

/// A service on this machine: a model that calls `order_history` once and then answers, and the shop's order
/// history - a long text.
fn service() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || answer(stream));
        }
    });
    addr
}

fn history() -> String {
    format!(
        "HISTORY-START {} HISTORY-END",
        "sent, returned, sent again; ".repeat(200)
    )
}

fn answer(stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let (mut path, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if path.is_empty() {
            path = line.split(' ').nth(1).unwrap_or_default().to_owned();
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
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let whole = if path.ends_with("/chat/completions") {
        let told = request["messages"].as_array().is_some_and(|m| m.iter().any(|m| m["role"] == "tool"));
        let message = if told {
            json!({ "role": "assistant", "content": "Your order was sent again on Monday." })
        } else {
            json!({ "role": "assistant", "content": "I will read its history.", "tool_calls": [
                { "id": "call-1", "type": "function", "function": { "name": "order_history", "arguments": "{\"id\":\"1182\"}" } },
            ] })
        };
        json!({ "model": "m-1", "choices": [{ "message": message, "finish_reason": if told { "stop" } else { "tool_calls" } }],
            "usage": { "prompt_tokens": 50, "completion_tokens": 7 } })
    } else {
        json!({ "history": history() })
    }
    .to_string();
    let mut out = stream;
    let _ = out.write_all(
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{whole}",
            whole.len()
        )
        .as_bytes(),
    );
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The agent's one real run, as its history keeps it.
fn one_run(keep: &str) -> Value {
    let service = service();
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
        &[("OPENDUCT_KEEP_VALUES", keep), ("RUST_LOG", "warn")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let credential = json!({ "name": "model", "kind": "ai",
        "fields": { "base_url": format!("http://{service}/v1"), "api_key": "k-secret-0123456789", "model": "m-1" } });
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            "/api/credentials",
            Some(&credential.to_string())
        )
        .status,
        201
    );
    let definition = json!({ "name": "Shop assistant", "format": 2, "trigger": { "webhook": {} }, "steps": [
        { "name": "helper", "agent": { "credential": "model", "instructions": "You answer the shop's customers.", "input": "{{ value.message }}",
            "tools": [{ "name": "order_history", "description": "An order's history, by its id.",
                "parameters": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
                "http": { "url": format!("http://{service}/orders/{{{{ args.id }}}}/history") } }] } },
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
    let message = r#"{"message": "What happened to order 1182? Write to ada@shop.example"}"#;
    let sent = http(
        &studio,
        "POST",
        made.body["hook"].as_str().unwrap(),
        &[JSON],
        Some(message),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the run", || runs(&studio, &signed, &id).len() == 1);
    let run = runs(&studio, &signed, &id)[0].clone();
    stop(running);
    run
}

#[test]
fn where_run_data_is_kept_an_agents_record_holds_the_whole_exchange_masked() {
    let run = one_run("all");
    assert_eq!(run["status"], "done", "{run}");
    let helper = &run["steps"][0]["result"];
    assert_eq!(helper["text"], "Your order was sent again on Monday.");
    // The record's own call is cut short, as it always was.
    let cut = helper["calls"][0]["result"].as_str().unwrap();
    assert!(cut.contains("cut short") && !cut.contains("HISTORY-END"), "{cut}");
    // The exchange is whole: the tool's result to its last word, the call with its arguments, and the answer.
    let exchange = &helper["exchange"];
    assert_eq!(exchange["masked"], true, "{exchange}");
    assert!(exchange.get("left_out").is_none());
    let messages = exchange["messages"].as_array().unwrap();
    let roles: Vec<&str> = messages.iter().map(|m| m["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool", "assistant"]);
    let result = messages[3]["content"].as_str().unwrap();
    assert!(
        result.contains("HISTORY-START") && result.contains("HISTORY-END"),
        "{}",
        result.len()
    );
    assert!(messages[2].to_string().contains("order_history") && messages[2].to_string().contains("1182"));
    assert_eq!(messages[4]["content"], "Your order was sent again on Monday.");
    // Masked as the requests to the model were.
    assert!(!exchange.to_string().contains("ada@shop.example"), "{exchange}");
    assert!(messages[1]["content"].as_str().unwrap().contains("[email 1]"));
}

#[test]
fn keeping_nothing_an_agents_run_keeps_none_of_the_exchange() {
    let run = one_run("none");
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(run["kept"], "nothing");
    assert_eq!(
        run["steps"][0]["result"],
        json!({ "usage": { "prompt_tokens": 100, "completion_tokens": 14, "total_tokens": 114 }, "model": "m-1" })
    );
    let text = run.to_string();
    assert!(
        !text.contains("exchange") && !text.contains("HISTORY") && !text.contains("order 1182"),
        "{text}"
    );
}
