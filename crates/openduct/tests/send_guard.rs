// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The send guard, in `openduct start`: a workspace marked test reaches only the people on its test list. A text to a
//! number on it goes, marked `[TEST]`; one to a number kept for fiction (555-0100) is held - nothing reaches the
//! messaging service, and the step's result says what would have gone - whether the workflow sends it, a workflow it
//! runs does, or an agent's tool does. The same workflow in a production workspace sends. A credential marked a
//! production account is refused there, and a push or a promotion says so; Try the guard runs a workflow and finds
//! every send held; the daily check finds a test customer met in production.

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
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop, until};

/// The messages the stand-in for the messaging service took, as their bodies.
type Took = Arc<Mutex<Vec<Value>>>;

/// A stand-in for WhatsApp's API (it counts each message), and for a model (it asks for the `text_customer` tool once,
/// then answers).
fn service() -> (String, Took) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let took: Took = Arc::default();
    let taking = Arc::clone(&took);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            answer(stream, &taking);
        }
    });
    (at, took)
}

fn answer(stream: TcpStream, took: &Took) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let (mut path, mut length) = (String::new(), 0usize);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if path.is_empty() {
            path = line.split(' ').nth(1).unwrap_or_default().to_owned();
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap_or(0);
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    let _ = reader.read_exact(&mut body);
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    let whole = if path.ends_with("/chat/completions") {
        let told = request["messages"]
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["role"] == "tool"));
        let message = if told {
            json!({ "role": "assistant", "content": "I have texted them." })
        } else {
            json!({ "role": "assistant", "content": "", "tool_calls": [
                { "id": "call-1", "type": "function", "function": { "name": "text_customer", "arguments": "{\"to\":\"15550100\"}" } },
            ] })
        };
        json!({ "model": "m-1", "choices": [{ "message": message, "finish_reason": if told { "stop" } else { "tool_calls" } }],
            "usage": { "prompt_tokens": 20, "completion_tokens": 5 } })
    } else {
        took.lock().unwrap().push(request);
        json!({ "messaging_product": "whatsapp", "messages": [{ "id": "wamid.TEST1" }] })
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

fn in_ws(signed: &[String], workspace: &str) -> Vec<String> {
    let mut out = signed.to_vec();
    out.push(format!("x-openduct-workspace: {workspace}"));
    out
}

fn made(studio: &str, signed: &[String], definition: &Value) -> String {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    made.body["id"].as_str().unwrap().to_owned()
}

/// A run made here, on `input`: what it came to.
fn ran(studio: &str, signed: &[String], id: &str, input: &Value) -> Value {
    let answer = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(&json!({ "here": true, "input": input }).to_string()),
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.body["run"].clone()
}

fn credential(studio: &str, signed: &[String], at: &str) {
    let wa = json!({ "name": "wa", "kind": "whatsapp", "fields": {
        "access_token": "EAAG-secret-token", "phone_number_id": "1055", "api_version": "v21.0", "base_url": at } });
    let added = call(studio, signed, "POST", "/api/credentials", Some(&wa.to_string()));
    assert_eq!(added.status, 201, "{}", added.body);
}

fn environment(studio: &str, signed: &[String], body: &str) {
    let set = call(studio, signed, "PUT", "/api/cicd/settings", Some(body));
    assert_eq!(set.status, 200, "{}", set.body);
}

#[test]
fn a_test_workspace_reaches_only_its_test_list_by_every_path() {
    let (at, took) = service();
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
    let session = call(&studio, &signed, "GET", "/api/session", None);
    let test_ws = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();
    let test = in_ws(&signed, &test_ws);
    assert_eq!(
        call(
            &studio,
            &test,
            "PUT",
            &format!("/api/workspaces/{test_ws}"),
            Some(r#"{"name": "Test"}"#)
        )
        .status,
        200
    );
    credential(&studio, &test, &at);
    environment(&studio, &test, r#"{"environment": "test", "order": 1}"#);
    // The test list: a number of the team's own. Written without its country code, it is refused.
    let wrong = call(
        &studio,
        &test,
        "PUT",
        "/api/testing/settings",
        Some(r#"{"allow": {"phones": ["555-0111"]}}"#),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    let listed = call(
        &studio,
        &test,
        "PUT",
        "/api/testing/settings",
        Some(r#"{"allow": {"phones": ["+1 555 0111"]}}"#),
    );
    assert_eq!(
        (listed.status, &listed.body["holds"]),
        (200, &json!(true)),
        "{}",
        listed.body
    );

    let confirm = made(
        &studio,
        &test,
        &json!({ "name": "Confirm booking", "format": 2, "trigger": "manual", "steps": [
            { "name": "text", "whatsapp": { "action": "send", "credential": "wa", "to": "{{ value.phone }}",
                "text": "Your appointment is confirmed: {{ value.booking }}" } },
        ] }),
    );

    // On the list: sent, marked.
    let run = ran(
        &studio,
        &test,
        &confirm,
        &json!({ "phone": "+15550111", "booking": "TEST 3" }),
    );
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(took.lock().unwrap().len(), 1);
    assert_eq!(
        took.lock().unwrap()[0]["text"]["body"],
        "[TEST] Your appointment is confirmed: TEST 3"
    );

    // A number kept for fiction: held - nothing sent, what would have gone recorded, its token masked.
    let run = ran(
        &studio,
        &test,
        &confirm,
        &json!({ "phone": "555-0100", "booking": "TEST 3" }),
    );
    assert_eq!(run["status"], "done", "the run carries on: {run}");
    let step = &run["steps"][0];
    assert_eq!(step["held"], "not on the test list", "{step}");
    assert_eq!(step["result"]["held"], true);
    assert_eq!(step["result"]["recipients_blocked"], json!(["555-0100"]));
    assert!(
        step["result"]["would_send"]["url"]
            .as_str()
            .unwrap()
            .ends_with("/v21.0/1055/messages"),
        "{step}"
    );
    assert_eq!(step["result"]["would_send"]["body"]["content"]["to"], "555-0100");
    assert!(!run.to_string().contains("EAAG-secret-token"), "{run}");
    assert_eq!(took.lock().unwrap().len(), 1, "the service took nothing more");

    // A workflow it runs sends its own text: held as well.
    let booking = made(
        &studio,
        &test,
        &json!({ "name": "Booking", "format": 2, "trigger": "manual", "steps": [
            { "name": "confirm", "run_workflow": { "workflow": confirm, "input": "{{ { phone: value.phone, booking: \"TEST 4\" } }}" } },
        ] }),
    );
    let on = call(
        &studio,
        &test,
        "POST",
        &format!("/api/workflows/{booking}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let queued = call(
        &studio,
        &test,
        "POST",
        &format!("/api/workflows/{booking}/run"),
        Some(r#"{"input": {"phone": "+1 555 0100"}}"#),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    let runs = || {
        call(
            &studio,
            &test,
            "GET",
            &format!("/api/workflows/{booking}/runs"),
            None,
        )
        .body
    };
    until(60, "the booking's run", || {
        runs()["runs"].as_array().is_some_and(|r| !r.is_empty())
    });
    let run = runs()["runs"][0].clone();
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(run["steps"][0]["result"]["steps"]["text"]["held"], true, "{run}");
    assert_eq!(
        took.lock().unwrap().len(),
        1,
        "the sub-workflow's text is held: {run}"
    );

    // An agent's tool, the number the model's: held.
    let model = json!({ "name": "model", "kind": "ai",
        "fields": { "base_url": format!("{at}/v1"), "api_key": "k-model-0123456789", "model": "m-1" } });
    assert_eq!(
        call(
            &studio,
            &test,
            "POST",
            "/api/credentials",
            Some(&model.to_string())
        )
        .status,
        201
    );
    let helper = made(
        &studio,
        &test,
        &json!({ "name": "Front desk", "format": 2, "trigger": "manual", "steps": [
            { "name": "helper", "agent": { "credential": "model", "instructions": "You confirm bookings.",
                "input": "Confirm the booking.", "tools": [{ "name": "text_customer", "description": "Texts a customer.",
                    "whatsapp": { "action": "send", "credential": "wa", "text": "Your table is booked" } }] } },
        ] }),
    );
    let run = ran(&studio, &test, &helper, &json!({}));
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(took.lock().unwrap().len(), 1, "the agent's text is held: {run}");

    // Try the guard: every send of the workflow held, its recipients made ones not on the list.
    let tried = call(
        &studio,
        &test,
        "POST",
        "/api/testing/try",
        Some(
            &json!({ "workflow": confirm, "input": { "phone": "+1 555 0111", "booking": "TEST 5" },
            "label": "returning customer", "keep": true })
            .to_string(),
        ),
    );
    assert_eq!(tried.status, 200, "{}", tried.body);
    assert_eq!(tried.body["passed"], true, "{}", tried.body);
    assert_eq!(tried.body["checks"][0]["input"]["phone"], "+1 555 0100");
    assert_eq!(took.lock().unwrap().len(), 1);
    let kept = call(
        &studio,
        &test,
        "POST",
        "/api/testing/try",
        Some(r#"{"kept": true}"#),
    );
    assert_eq!(
        (kept.status, &kept.body["passed"]),
        (200, &json!(true)),
        "{}",
        kept.body
    );

    // The sends held, counted from the runs' history.
    let on = call(
        &studio,
        &test,
        "POST",
        &format!("/api/workflows/{confirm}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let queued = call(
        &studio,
        &test,
        "POST",
        &format!("/api/workflows/{confirm}/run"),
        Some(r#"{"input": {"phone": "555-0100", "booking": "TEST 6"}}"#),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    until(60, "the held send counted", || {
        call(&studio, &test, "GET", "/api/testing/held", None).body["held"] == 1
    });
    let held = call(&studio, &test, "GET", "/api/testing/held", None).body;
    assert_eq!(held["workflows"][0]["name"], "Confirm booking", "{held}");
    assert_eq!(held["workflows"][0]["steps"][0]["why"], "not on the test list");

    production_account(&studio, &test, &confirm, &took);

    // A promotion from it says so too, of the workspace it comes from.
    let prod_ws = call(
        &studio,
        &signed,
        "POST",
        "/api/workspaces",
        Some(r#"{"name": "Production"}"#),
    )
    .body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prod = in_ws(&signed, &prod_ws);
    credential(&studio, &prod, &at);
    environment(&studio, &prod, r#"{"environment": "production", "order": 2}"#);
    let promoted = call(
        &studio,
        &test,
        "POST",
        "/api/cicd/promote",
        Some(r#"{"from": "Test", "to": "Production", "workflows": ["Confirm booking"], "dry_run": true}"#),
    );
    assert_eq!(promoted.status, 200, "{}", promoted.body);
    assert!(
        promoted.body["warnings"]
            .to_string()
            .contains("Test: this is a test workspace and wa is a production account"),
        "{}",
        promoted.body
    );

    in_production(&studio, &prod, &took);
    stop(running);
}

/// A production account in the test workspace: refused before anything is sent, and a push says so.
fn production_account(studio: &str, test: &[String], confirm: &str, took: &Took) {
    let marked = call(
        studio,
        test,
        "POST",
        "/api/credentials/wa/production",
        Some(r#"{"production": true}"#),
    );
    assert_eq!(marked.status, 200, "{}", marked.body);
    let listed = call(studio, test, "GET", "/api/credentials", None).body;
    let wa = listed["credentials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "wa")
        .unwrap();
    assert_eq!(wa["production"], true, "{wa}");
    let run = ran(
        studio,
        test,
        confirm,
        &json!({ "phone": "+15550111", "booking": "TEST 7" }),
    );
    assert_eq!(run["status"], "failed", "{run}");
    assert!(
        run["error"]
            .as_str()
            .unwrap()
            .contains("this is a test workspace and wa is a production account"),
        "{run}"
    );
    assert_eq!(took.lock().unwrap().len(), 1);
    let push = json!({ "dry_run": true, "workflows": [{ "file": "hello.yaml", "definition": {
        "name": "Hello", "format": 2, "trigger": "manual", "steps": [{ "name": "hi", "set": { "hi": true } }] } }] });
    let pushed = call(studio, test, "POST", "/api/cicd/push", Some(&push.to_string()));
    assert_eq!(pushed.status, 200, "{}", pushed.body);
    assert!(
        pushed.body["warnings"]
            .to_string()
            .contains("this is a test workspace and wa is a production account"),
        "{}",
        pushed.body
    );
}

/// In production: no guard. A test customer listed there is known: the run says so, the daily check finds it.
fn in_production(studio: &str, prod: &[String], took: &Took) {
    let people = call(
        studio,
        prod,
        "PUT",
        "/api/testing/settings",
        Some(
            r#"{"identities": [{"name": "ZZ Test", "phones": ["+1 555 0142"], "emails": ["zz.test@shop.example"]}]}"#,
        ),
    );
    assert_eq!(people.status, 200, "{}", people.body);
    let confirm_prod = made(
        studio,
        prod,
        &json!({ "name": "Confirm booking", "format": 2, "trigger": "manual", "steps": [
            { "name": "text", "whatsapp": { "action": "send", "credential": "wa", "to": "{{ value.phone }}",
                "text": "Your appointment is confirmed: {{ value.booking }}" } },
        ] }),
    );
    let run = ran(
        studio,
        prod,
        &confirm_prod,
        &json!({ "phone": "555-0100", "booking": "B-1" }),
    );
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(took.lock().unwrap().len(), 2, "production sends");
    assert_eq!(
        took.lock().unwrap()[1]["text"]["body"],
        "Your appointment is confirmed: B-1",
        "no mark"
    );
    let on = call(
        studio,
        prod,
        "POST",
        &format!("/api/workflows/{confirm_prod}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let queued = call(
        studio,
        prod,
        "POST",
        &format!("/api/workflows/{confirm_prod}/run"),
        Some(r#"{"input": {"phone": "+15550142", "booking": "B-2"}}"#),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    until(60, "the daily check", || {
        call(studio, prod, "GET", "/api/testing/seen", None).body["drift"] == 1
    });
    let seen = call(studio, prod, "GET", "/api/testing/seen", None).body;
    assert_eq!(seen["workflows"][0]["runs"], 1, "{seen}");
    assert_eq!(seen["workflows"][0]["sends"], 1, "{seen}");
    assert_eq!(seen["workflows"][0]["tagged_test"], false, "{seen}");
    let runs = call(
        studio,
        prod,
        "GET",
        &format!("/api/workflows/{confirm_prod}/runs"),
        None,
    )
    .body;
    assert_eq!(runs["runs"][0]["event"]["test_identity"], true, "{runs}");
    // Try the guard is for a workspace whose sends are held.
    let refused = call(
        studio,
        prod,
        "POST",
        "/api/testing/try",
        Some(&json!({ "workflow": confirm_prod }).to_string()),
    );
    assert_eq!(refused.status, 409, "{}", refused.body);
}
