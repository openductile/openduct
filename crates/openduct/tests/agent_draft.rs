// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start`: a real run of an agent - a model on this machine that calls a tool, then answers - made into
//! a new workflow of fixed steps: switched off, its call reading the trigger's value, asking no model. Keeping
//! nothing, there is no run to make one from.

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

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

/// The paths the service was asked.
type Asked = Arc<Mutex<Vec<String>>>;

/// A service on this machine: a model that calls `order_status` once and then answers, and the shop's orders.
fn service() -> (String, Asked) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || answer(stream, &kept));
        }
    });
    (addr, asked)
}

fn answer(stream: TcpStream, asked: &Mutex<Vec<String>>) {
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
    asked.lock().unwrap().push(path.clone());
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let whole = if path.ends_with("/chat/completions") {
        let told = request["messages"].as_array().is_some_and(|m| m.iter().any(|m| m["role"] == "tool"));
        let message = if told {
            json!({ "role": "assistant", "content": "Order 1182 has shipped." })
        } else {
            json!({ "role": "assistant", "content": null, "tool_calls": [
                { "id": "call-1", "type": "function", "function": { "name": "order_status", "arguments": "{\"id\":\"1182\"}" } },
            ] })
        };
        json!({ "model": "m-1", "choices": [{ "message": message, "finish_reason": if told { "stop" } else { "tool_calls" } }],
            "usage": { "prompt_tokens": 50, "completion_tokens": 7 } })
    } else {
        json!({ "status": "shipped" })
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

/// The studio, keeping `keep`, with the agent's workflow made and turned on, and its one real run.
struct Ran {
    running: studio::Running,
    /// Where the studio keeps its data: kept as long as it runs.
    _data: tempfile::TempDir,
    signed: Vec<String>,
    /// The workflow's id.
    id: String,
    /// The run's id.
    run: String,
    asked: Asked,
}

fn one_run(keep: &str) -> Ran {
    let (service, asked) = service();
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
    let added = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&credential.to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let definition = json!({ "name": "Shop assistant", "format": 2, "trigger": { "webhook": {} }, "steps": [
        { "name": "helper", "agent": { "credential": "model", "instructions": "You answer the shop's customers.", "input": "{{ value.message }}",
            "tools": [{ "name": "order_status", "description": "An order's status, by its id.",
                "parameters": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
                "http": { "url": format!("http://{service}/orders/{{{{ args.id }}}}") } }] } },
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
    let message = r#"{"order": "1182", "message": "What happened to order 1182?"}"#;
    let sent = http(
        &studio,
        "POST",
        made.body["hook"].as_str().unwrap(),
        &[JSON],
        Some(message),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the run", || runs(&studio, &signed, &id).len() == 1);
    let run = runs(&studio, &signed, &id)[0]["run"].as_str().unwrap().to_owned();
    Ran {
        running,
        _data: data,
        signed,
        id,
        run,
        asked,
    }
}

#[test]
fn an_agent_s_run_is_made_into_a_workflow_switched_off_that_asks_no_model() {
    let Ran {
        running,
        _data,
        signed,
        id,
        run,
        asked,
    } = one_run("all");
    let studio = running.studio.clone();
    let body = json!({ "run": run }).to_string();
    let drafted = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/draft"),
        Some(&body),
    );
    assert_eq!(drafted.status, 201, "{}", drafted.body);
    assert_eq!(drafted.body["calls"], 1);
    assert_eq!(
        drafted.body["from_trigger"],
        json!(["order_status.id is the trigger's value.order"])
    );
    let made = &drafted.body["workflow"];
    assert_eq!(made["active"], false, "never switched on: {made}");
    assert_ne!(made["id"], json!(id));
    let new = made["id"].as_str().unwrap();
    let read = call(&studio, &signed, "GET", &format!("/api/workflows/{new}"), None);
    let definition = &read.body["definition"];
    assert_eq!(definition["name"], "Shop assistant - one run, fixed");
    assert!(
        definition["description"]
            .as_str()
            .unwrap()
            .contains("It asks no model")
    );
    let steps = definition["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1, "{definition}");
    assert!(
        steps[0]["http"]["url"]
            .as_str()
            .unwrap()
            .ends_with("/orders/{{ value.order }}"),
        "{definition}"
    );
    // Run by hand once switched on: the same call, for this trigger's order, and the model not asked.
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{new}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    asked.lock().unwrap().clear();
    let started = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{new}/run"),
        Some(r#"{"input": {"order": "2001"}}"#),
    );
    assert_eq!(started.status, 202, "{}", started.body);
    until(60, "the draft's run", || runs(&studio, &signed, new).len() == 1);
    assert_eq!(runs(&studio, &signed, new)[0]["status"], "done");
    assert_eq!(
        *asked.lock().unwrap(),
        ["/orders/2001"],
        "one call, and no model asked"
    );
    // A run it cannot be made from says why. A run's id is where its trigger's message sits (`<partition>-<offset>`),
    // so it names one run of ONE workflow: the new workflow's first run may have the same id as the first one's had.
    // Its own run, which has no agent step, and an id none of its runs has, each asked for by itself.
    let own = runs(&studio, &signed, new)[0]["run"].as_str().unwrap().to_owned();
    let no_agent = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{new}/draft"),
        Some(&json!({ "run": own }).to_string()),
    );
    assert_eq!(no_agent.status, 422, "{}", no_agent.body);
    assert!(
        no_agent.body.to_string().contains("no agent step"),
        "{}",
        no_agent.body
    );
    let missing = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{new}/draft"),
        Some(&json!({ "run": format!("{own}-0") }).to_string()),
    );
    assert_eq!(missing.status, 404, "{}", missing.body);
    stop(running);
}

#[test]
fn keeping_nothing_no_workflow_is_made_from_a_run() {
    let Ran {
        running,
        _data,
        signed,
        id,
        run,
        ..
    } = one_run("none");
    let studio = running.studio.clone();
    let body = json!({ "run": run }).to_string();
    let drafted = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/draft"),
        Some(&body),
    );
    assert_eq!(drafted.status, 409, "{}", drafted.body);
    let listed = call(&studio, &signed, "GET", "/api/workflows", None);
    assert_eq!(
        listed.body["workflows"].as_array().unwrap().len(),
        1,
        "nothing made"
    );
    stop(running);
}
