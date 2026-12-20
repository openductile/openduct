// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The workspace's own tools on its MCP server (`openduct_...`): a token whose maker gave it a `workflows` scope lists
//! the workflows, reads one, tries it in a test run that sends nothing, reads its runs and - with `run` - runs one that
//! is on. A token without the scope has none of them; one narrowed to some workflows reaches no other; a workflow that
//! hides its runs' values shows none here either.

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
use studio::{JSON, call, http, owner, start_with};

fn make(studio: &str, signed: &[String], definition: &Value, on: bool) -> String {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    if on {
        let turned = call(
            studio,
            signed,
            "POST",
            &format!("/api/workflows/{id}/active"),
            Some(r#"{"active": true}"#),
        );
        assert_eq!(turned.status, 200, "{}", turned.body);
    }
    id
}

fn token(studio: &str, signed: &[String], body: &Value) -> String {
    let issued = call(studio, signed, "POST", "/api/mcp/tokens", Some(&body.to_string()));
    assert_eq!(issued.status, 201, "{}", issued.body);
    issued.body["token"].as_str().unwrap().to_owned()
}

/// One request to the MCP server with `token`: its JSON-RPC answer.
fn ask(studio: &str, path: &str, token: &str, method: &str, params: Value) -> Value {
    let auth = format!("authorization: Bearer {token}");
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let answer = http(
        studio,
        "POST",
        path,
        &[JSON, &auth, "mcp-protocol-version: 2025-06-18"],
        Some(&body.to_string()),
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.body
}

fn names(studio: &str, path: &str, token: &str) -> Vec<String> {
    ask(studio, path, token, "tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_owned())
        .collect()
}

/// A call of one of the workspace's own tools: what it answered, structured.
fn used(studio: &str, path: &str, token: &str, name: &str, arguments: Value) -> Value {
    ask(
        studio,
        path,
        token,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )["result"]
        .clone()
}

#[test]
fn a_token_given_the_scope_sees_tries_and_runs_the_workflows_it_reaches_and_no_more() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let total = |name: &str| {
        json!({
            "name": name,
            "trigger": "manual",
            "sample": { "qty": 2 },
            "steps": [{ "name": "line", "set": { "total": "value.qty * 12" } }],
        })
    };
    let priced = make(&studio, &signed, &total("Price"), true);
    let off = make(&studio, &signed, &total("Not on yet"), false);
    let mut secret = total("Payroll");
    secret["hide_values"] = json!(true);
    let hidden = make(&studio, &signed, &secret, true);
    let path = call(&studio, &signed, "GET", "/api/mcp", None).body["path"]
        .as_str()
        .unwrap()
        .to_owned();

    // A scope that is not one is refused; a token says its scope when listed, never more.
    let bad = call(
        &studio,
        &signed,
        "POST",
        "/api/mcp/tokens",
        Some(r#"{"name": "x", "workflows": "everything"}"#),
    );
    assert_eq!(bad.status, 422, "{}", bad.body);
    let plain = token(&studio, &signed, &json!({ "name": "plain" }));
    let reader = token(
        &studio,
        &signed,
        &json!({ "name": "reader", "workflows": "read" }),
    );
    let runner = token(&studio, &signed, &json!({ "name": "runner", "workflows": "run" }));
    let listed = call(&studio, &signed, "GET", "/api/mcp", None).body;
    let scopes: Vec<&Value> = listed["tokens"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| &t["workflows"])
        .collect();
    assert!(
        scopes.contains(&&json!("read")) && scopes.contains(&&json!("run")),
        "{listed}"
    );

    // Without the scope: none of the workspace's own tools, listed or called.
    assert!(
        names(&studio, &path, &plain)
            .iter()
            .all(|n| !n.starts_with("openduct_"))
    );
    let refused = ask(
        &studio,
        &path,
        &plain,
        "tools/call",
        json!({ "name": "openduct_list_workflows", "arguments": {} }),
    );
    assert_eq!(
        refused["error"]["message"], "Unknown tool: openduct_list_workflows",
        "{refused}"
    );

    // To read: five tools, and no way to run one for real.
    let reads = names(&studio, &path, &reader);
    assert_eq!(
        reads.iter().filter(|n| n.starts_with("openduct_")).count(),
        5,
        "{reads:?}"
    );
    assert!(!reads.contains(&"openduct_run_workflow".to_owned()));
    let no_run = ask(
        &studio,
        &path,
        &reader,
        "tools/call",
        json!({ "name": "openduct_run_workflow", "arguments": { "workflow": priced } }),
    );
    assert_eq!(
        no_run["error"]["message"], "Unknown tool: openduct_run_workflow",
        "{no_run}"
    );

    // The workflows, one of them, and a test run on its sample that sends nothing.
    let all = used(&studio, &path, &reader, "openduct_list_workflows", json!({}));
    let all = all["structuredContent"]["workflows"].as_array().unwrap().clone();
    assert_eq!(all.len(), 3, "{all:?}");
    assert_eq!(all[0]["name"], "Price");
    assert_eq!(all[0]["trigger"], "manual");
    assert_eq!(
        (all[0]["active"].clone(), all[1]["active"].clone()),
        (json!(true), json!(false))
    );
    let one = used(
        &studio,
        &path,
        &reader,
        "openduct_get_workflow",
        json!({ "workflow": priced }),
    );
    assert_eq!(
        one["structuredContent"]["definition"]["steps"][0]["name"], "line",
        "{one}"
    );
    let tried = used(
        &studio,
        &path,
        &reader,
        "openduct_test_workflow",
        json!({ "workflow": priced }),
    );
    assert_eq!(tried["structuredContent"]["test"], true, "{tried}");
    assert_eq!(tried["structuredContent"]["run"]["status"], "done", "{tried}");
    assert!(
        tried.to_string().contains("24"),
        "the sample's quantity of 2: {tried}"
    );
    let with_input = used(
        &studio,
        &path,
        &reader,
        "openduct_test_workflow",
        json!({ "workflow": priced, "input": { "qty": 5 } }),
    );
    assert!(with_input.to_string().contains("60"), "{with_input}");
    // A test run made no run: the history is empty.
    let none = used(
        &studio,
        &path,
        &reader,
        "openduct_list_runs",
        json!({ "workflow": priced }),
    );
    assert_eq!(none["structuredContent"]["runs"], json!([]), "{none}");
    // A workflow that is not there, or another workspace's, reads the same: not one this token reaches.
    let missing = used(
        &studio,
        &path,
        &reader,
        "openduct_get_workflow",
        json!({ "workflow": "nope" }),
    );
    assert_eq!(missing["isError"], true, "{missing}");

    // To run: one that is on runs for real and is in its history; one that is off does not.
    let ran = used(
        &studio,
        &path,
        &runner,
        "openduct_run_workflow",
        json!({ "workflow": priced, "input": { "qty": 3 } }),
    );
    assert_eq!(ran["isError"], false, "{ran}");
    assert_eq!(ran["structuredContent"]["status"], "done", "{ran}");
    assert_eq!(ran["structuredContent"]["trigger"]["token"], "runner", "{ran}");
    let run = ran["structuredContent"]["run"].as_str().unwrap().to_owned();
    let runs = used(
        &studio,
        &path,
        &reader,
        "openduct_list_runs",
        json!({ "workflow": priced }),
    );
    let runs = runs["structuredContent"]["runs"].as_array().unwrap().clone();
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(
        (runs[0]["run"].as_str(), runs[0]["steps"].as_u64()),
        (Some(run.as_str()), Some(1))
    );
    assert!(runs[0].get("result").is_none(), "a list holds no step's result");
    let whole = used(
        &studio,
        &path,
        &reader,
        "openduct_get_run",
        json!({ "workflow": priced, "run": run }),
    );
    assert!(
        whole["structuredContent"]["steps"][0].to_string().contains("36"),
        "{whole}"
    );
    let not_on = used(
        &studio,
        &path,
        &runner,
        "openduct_run_workflow",
        json!({ "workflow": off }),
    );
    assert_eq!(not_on["isError"], true, "{not_on}");
    assert!(not_on.to_string().contains("is off"), "{not_on}");

    // A workflow that hides its runs' values: not tried here, and its run is given without them.
    let no_test = used(
        &studio,
        &path,
        &reader,
        "openduct_test_workflow",
        json!({ "workflow": hidden }),
    );
    assert_eq!(no_test["isError"], true, "{no_test}");
    assert!(
        no_test.to_string().contains("hides its runs' values"),
        "{no_test}"
    );
    let quiet = used(
        &studio,
        &path,
        &runner,
        "openduct_run_workflow",
        json!({ "workflow": hidden, "input": { "qty": 7 } }),
    );
    assert_eq!(quiet["isError"], false, "{quiet}");
    assert!(
        !quiet.to_string().contains("84"),
        "its values are not given: {quiet}"
    );
    let kept = used(
        &studio,
        &path,
        &reader,
        "openduct_list_runs",
        json!({ "workflow": hidden }),
    );
    let kept_run = kept["structuredContent"]["runs"][0]["run"]
        .as_str()
        .unwrap()
        .to_owned();
    let read = used(
        &studio,
        &path,
        &reader,
        "openduct_get_run",
        json!({ "workflow": hidden, "run": kept_run }),
    );
    assert!(!read.to_string().contains("84"), "{read}");

    // A policy that comes to refuse a step: neither tried nor run, and the assistant is told why.
    let policy = json!({ "steps": { "mode": "except", "names": ["set"] } }).to_string();
    let set = call(
        &studio,
        &signed,
        "PUT",
        "/api/policies/installation",
        Some(&policy),
    );
    assert_eq!(set.status, 200, "{}", set.body);
    for tool in ["openduct_test_workflow", "openduct_run_workflow"] {
        let refused = used(&studio, &path, &runner, tool, json!({ "workflow": priced }));
        assert_eq!(refused["isError"], true, "{tool}: {refused}");
        assert!(refused.to_string().contains("polic"), "{tool}: {refused}");
    }
    // It is still listed and read: what is there is shown.
    let still = used(&studio, &path, &reader, "openduct_list_workflows", json!({}));
    assert_eq!(
        still["structuredContent"]["workflows"].as_array().unwrap().len(),
        3,
        "{still}"
    );
    studio::stop(running);
}

#[test]
fn a_token_narrowed_to_some_workflows_reaches_no_other() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let offered = |name: &str| {
        json!({
            "name": name,
            "trigger": "manual",
            "tool": { "description": "A tool" },
            "steps": [{ "name": "line", "set": { "a": "1" } }],
        })
    };
    let mine = make(&studio, &signed, &offered("Mine"), true);
    let other = make(&studio, &signed, &offered("Other"), true);
    let path = call(&studio, &signed, "GET", "/api/mcp", None).body["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let narrow = token(
        &studio,
        &signed,
        &json!({ "name": "narrow", "workflows": "run", "tools": [mine] }),
    );
    let seen = used(&studio, &path, &narrow, "openduct_list_workflows", json!({}));
    let seen = seen["structuredContent"]["workflows"].as_array().unwrap().clone();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0]["name"], "Mine");
    for tool in [
        "openduct_get_workflow",
        "openduct_test_workflow",
        "openduct_list_runs",
        "openduct_run_workflow",
    ] {
        let answer = used(&studio, &path, &narrow, tool, json!({ "workflow": other }));
        assert_eq!(answer["isError"], true, "{tool}: {answer}");
        assert!(
            answer.to_string().contains("this token reaches"),
            "{tool}: {answer}"
        );
    }
    studio::stop(running);
}
