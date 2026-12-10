// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start`: a workflow its chat trigger serves to other agents over A2A 1.0 - its agent card, given only
//! with a workspace API token; a message answered with a completed task, a second in the same conversation given the
//! first turn; the task read again; and what is not served said with A2A's codes.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, until};

fn rpc(method: &str, params: &Value) -> String {
    json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params }).to_string()
}

fn message(text: &str, context: Option<&str>) -> Value {
    let mut m = json!({ "messageId": format!("m-{text}"), "role": "ROLE_USER", "parts": [{ "text": text }] });
    if let Some(c) = context {
        m["contextId"] = json!(c);
    }
    json!({ "message": m })
}

#[test]
fn a_workflow_its_chat_serves_over_a2a_answers_other_agents_with_a_workspace_token() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[("RUST_LOG", "warn")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let definition = json!({
        "name": "Order desk",
        "description": "Answers questions about orders.",
        "trigger": { "chat": { "a2a": { "examples": ["Where is A-1?"] } } },
        "steps": [{ "name": "answer", "set": { "answer": "'Got: ' + value.message" } }],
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
    let token = call(
        &studio,
        &signed,
        "POST",
        "/api/tokens",
        Some(r#"{"name": "Agents", "role": "editor"}"#),
    );
    assert_eq!(token.status, 201, "{}", token.body);
    let bearer = format!("authorization: Bearer {}", token.body["token"].as_str().unwrap());
    let with_token: [&str; 3] = [&bearer, JSON, "a2a-version: 1.0"];
    let card_path = format!("/api/workflows/{id}/a2a/.well-known/agent-card.json");
    let endpoint = format!("/api/workflows/{id}/a2a");

    // The card: only with a token.
    let anonymous = http(&studio, "GET", &card_path, &[], None);
    assert_eq!(anonymous.status, 401, "{}", anonymous.body);
    let card = http(&studio, "GET", &card_path, &with_token, None);
    assert_eq!(card.status, 200, "{}", card.body);
    assert_eq!(card.body["name"], "Order desk");
    assert_eq!(card.body["description"], "Answers questions about orders.");
    let interface = &card.body["supportedInterfaces"][0];
    assert_eq!(
        (
            interface["protocolBinding"].as_str(),
            interface["protocolVersion"].as_str()
        ),
        (Some("JSONRPC"), Some("1.0"))
    );
    assert!(
        interface["url"].as_str().unwrap().ends_with(&endpoint),
        "{interface}"
    );
    assert_eq!(card.body["skills"][0]["examples"], json!(["Where is A-1?"]));
    assert_eq!(card.body["capabilities"]["streaming"], false);

    // A message: a completed task, the answer its artifact.
    let sent = http(
        &studio,
        "POST",
        &endpoint,
        &with_token,
        Some(&rpc("SendMessage", &message("Where is A-1?", None))),
    );
    assert_eq!(sent.status, 200, "{}", sent.body);
    assert_eq!(sent.body["id"], 7);
    let task = &sent.body["result"]["task"];
    assert_eq!(task["status"]["state"], "TASK_STATE_COMPLETED", "{}", sent.body);
    assert_eq!(task["artifacts"][0]["parts"][0]["text"], "Got: Where is A-1?");
    let context = task["contextId"].as_str().unwrap().to_owned();
    let first = task["id"].as_str().unwrap().to_owned();
    // The next in the same conversation: given the first turn.
    let next = http(
        &studio,
        "POST",
        &endpoint,
        &with_token,
        Some(&rpc("SendMessage", &message("And A-2?", Some(&context)))),
    );
    assert_eq!(
        next.body["result"]["task"]["artifacts"][0]["parts"][0]["text"], "Got: And A-2?",
        "{}",
        next.body
    );
    until(30, "both runs in the history", || {
        call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/runs"),
            None,
        )
        .body["runs"]
            .as_array()
            .is_some_and(|r| r.len() == 2)
    });
    let runs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/runs"),
        None,
    )
    .body["runs"]
        .clone();
    let second = runs
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["run"] != json!(first))
        .unwrap();
    // The first turn: its message and its answer.
    assert_eq!(
        second["event"]["history"][1]["content"], "Got: Where is A-1?",
        "{second}"
    );
    assert_eq!(second["trigger"]["via"], "a2a");
    assert_eq!(second["trigger"]["caller"], "Agents");

    // The task read again.
    let read = http(
        &studio,
        "POST",
        &endpoint,
        &with_token,
        Some(&rpc("GetTask", &json!({ "id": first }))),
    );
    assert_eq!(
        read.body["result"]["status"]["state"], "TASK_STATE_COMPLETED",
        "{}",
        read.body
    );
    assert_eq!(read.body["result"]["contextId"], json!(context));
    let missing = http(
        &studio,
        "POST",
        &endpoint,
        &with_token,
        Some(&rpc("GetTask", &json!({ "id": "1-999999" }))),
    );
    assert_eq!(missing.body["error"]["code"], -32001, "{}", missing.body);

    // What is not served, in A2A's words.
    for (body, code) in [
        (rpc("ListTasks", &json!({})), -32004),
        (rpc("CancelTask", &json!({ "id": first })), -32002),
        (rpc("Unheard", &json!({})), -32601),
        (
            rpc(
                "SendMessage",
                &json!({ "message": { "parts": [{ "url": "https://files.example.com/a.pdf" }] } }),
            ),
            -32005,
        ),
    ] {
        let answer = http(&studio, "POST", &endpoint, &with_token, Some(&body));
        assert_eq!(answer.body["error"]["code"], code, "{body}: {}", answer.body);
    }
    let later: [&str; 3] = [&bearer, JSON, "a2a-version: 2.0"];
    let other = http(
        &studio,
        "POST",
        &endpoint,
        &later,
        Some(&rpc("SendMessage", &message("hi", None))),
    );
    assert_eq!(other.body["error"]["code"], -32009, "{}", other.body);

    // A workflow whose chat does not say a2a is not served.
    let plain = json!({ "name": "Plain chat", "trigger": { "chat": {} }, "steps": [{ "name": "answer", "set": { "answer": "'hi'" } }] });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": plain }).to_string()),
    );
    let plain_id = made.body["id"].as_str().unwrap();
    let refused = http(
        &studio,
        "GET",
        &format!("/api/workflows/{plain_id}/a2a/.well-known/agent-card.json"),
        &with_token,
        None,
    );
    assert_eq!(refused.status, 404, "{}", refused.body);
}
