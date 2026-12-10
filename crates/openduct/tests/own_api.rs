// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The openduct step in `openduct start`: a workflow reads the workspace's workflows, a workflow's runs and its
//! metrics with an API token of the workspace, and turns another workflow off - with the token's own role, on a
//! studio at this machine's own address without --allow-private-network, and a preview that turns nothing off. And it
//! lists the workspace's credentials - names, kinds and when each was made and last changed, never a value - and reads
//! a workflow's definition and version.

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
use studio::{call, owner, start, stop, until};

fn made(studio: &str, signed: &[String], definition: &Value) -> String {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    id
}

/// A workflow made and left off.
fn made_off(studio: &str, signed: &[String], definition: &Value) -> String {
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

fn token_credential(studio: &str, signed: &[String], name: &str, role: &str) {
    let issued = call(
        studio,
        signed,
        "POST",
        "/api/tokens",
        Some(&json!({ "name": name, "role": role }).to_string()),
    );
    assert_eq!(issued.status, 201, "{}", issued.body);
    let token = issued.body["token"].as_str().unwrap();
    let kept = call(
        studio,
        signed,
        "POST",
        "/api/credentials",
        Some(&json!({ "name": name, "kind": "openduct", "fields": { "token": token } }).to_string()),
    );
    assert_eq!(kept.status, 201, "{}", kept.body);
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

fn active(studio: &str, signed: &[String], id: &str) -> bool {
    let answer = call(studio, signed, "GET", "/api/workflows", None);
    assert_eq!(answer.status, 200, "{}", answer.body);
    let all = answer.body["workflows"].as_array().cloned().unwrap_or_default();
    let found = all
        .iter()
        .find(|w| w["id"] == id)
        .expect("the workflow is listed");
    found["active"].as_bool().unwrap_or(false)
}

#[test]
fn a_workflow_reads_the_workspaces_runs_and_turns_another_off_with_a_token() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);

    let writer = made(
        &studio,
        &signed,
        &json!({ "name": "Writer", "trigger": "manual", "steps": [{ "name": "say", "set": { "x": "1" } }] }),
    );
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{writer}/run"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(30, "the writer's run", || {
        runs(&studio, &signed, &writer)
            .iter()
            .any(|r| r["status"] == "done")
    });

    token_credential(&studio, &signed, "studio", "editor");
    token_credential(&studio, &signed, "look", "viewer");
    let watch = made(
        &studio,
        &signed,
        &json!({
            "name": "Watch",
            "trigger": "manual",
            "steps": [
                { "name": "all", "openduct": { "credential": "studio", "action": "list_workflows" } },
                { "name": "done", "openduct": { "credential": "studio", "action": "list_runs", "workflow": "{{ value.id }}", "status": "done" } },
                { "name": "every", "openduct": { "credential": "look", "action": "list_runs" } },
                { "name": "measured", "openduct": { "credential": "look", "action": "metrics", "workflow": "{{ value.id }}" } },
                { "name": "viewer", "on_error": "continue", "openduct": { "credential": "look", "action": "turn_off", "workflow": "{{ value.id }}" } },
                { "name": "off", "openduct": { "credential": "studio", "action": "turn_off", "workflow": "{{ value.id }}" } },
            ],
        }),
    );
    let input = json!({ "input": { "id": writer } });

    // A preview reads for real and turns nothing off.
    let previewed = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{watch}/preview"),
        Some(&input.to_string()),
    );
    assert_eq!(previewed.status, 200, "{}", previewed.body);
    let run = &previewed.body["run"];
    assert_eq!(run["status"], "done", "{run:#}");
    assert_eq!(run["steps"][1]["result"]["count"], 1, "{run:#}");
    assert_eq!(run["steps"][5]["result"]["test"], "not sent", "{run:#}");
    assert!(
        !run["steps"][5]["result"].to_string().contains("odapi_"),
        "the token is hidden in what a preview shows"
    );
    assert!(active(&studio, &signed, &writer), "a preview turned nothing off");

    // Run: the editor's token turns it off; the viewer's may read and is refused the change.
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{watch}/run"),
        Some(&input.to_string()),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(30, "the watch's run", || {
        runs(&studio, &signed, &watch)
            .iter()
            .any(|r| r["status"] != "running")
    });
    let run = runs(&studio, &signed, &watch).remove(0);
    assert_eq!(run["status"], "done", "{run:#}");
    let steps = run["steps"].as_array().unwrap();
    assert!(
        steps[0]["result"].to_string().contains("Writer"),
        "{:#}",
        steps[0]
    );
    let done = &steps[1]["result"];
    assert_eq!(done["count"], 1, "{done:#}");
    assert_eq!(done["runs"][0]["status"], "done");
    assert_eq!(
        done["runs"][0]["steps"][0],
        json!({ "name": "say", "kind": "set", "ms": done["runs"][0]["steps"][0]["ms"], "error": null })
    );
    assert!(
        steps[2]["result"]["runs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["workflow"]["name"] == "Writer"),
        "every workflow's runs: {:#}",
        steps[2]
    );
    assert_eq!(steps[3]["result"]["runs"], 1, "{:#}", steps[3]);
    let refused = steps[4]["error"].as_str().unwrap_or_default();
    assert!(refused.contains("403") && refused.contains("editor"), "{refused}");
    assert_eq!(steps[5]["error"], Value::Null, "{:#}", steps[5]);
    assert!(!active(&studio, &signed, &writer), "turned off by the workflow");

    // What the tokens did is in the audit log, as the tokens'.
    let audit = call(&studio, &signed, "GET", "/api/audit", None);
    assert!(
        audit.body.to_string().contains("/api/workflows/"),
        "{}",
        audit.body
    );
    stop(running);
}

#[test]
fn a_workflow_lists_the_credentials_with_their_times_and_no_value_and_reads_a_definition() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);

    token_credential(&studio, &signed, "look", "viewer");
    let kept = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(
            &json!({ "name": "crm", "kind": "bearer", "fields": { "token": "first-secret-value" } })
                .to_string(),
        ),
    );
    assert_eq!(kept.status, 201, "{}", kept.body);
    let (made_at, first_change) = (
        kept.body["created"].as_u64().unwrap(),
        kept.body["changed"].as_u64().unwrap(),
    );
    assert!(made_at > 0 && first_change >= made_at, "{}", kept.body);
    // A person changes the key: its making stays, its change moves.
    std::thread::sleep(std::time::Duration::from_millis(1100)); // times are kept to the second
    let changed = call(
        &studio,
        &signed,
        "PUT",
        "/api/credentials/crm",
        Some(&json!({ "fields": { "token": "second-secret-value" } }).to_string()),
    );
    assert_eq!(changed.status, 200, "{}", changed.body);
    assert_eq!(changed.body["created"].as_u64(), Some(made_at));
    assert!(
        changed.body["changed"].as_u64().unwrap() > first_change,
        "{}",
        changed.body
    );

    let subject = made_off(
        &studio,
        &signed,
        &json!({
            "name": "Orders", "description": "Tells the team of an order.", "trigger": "manual",
            "steps": [{ "name": "tell", "http": { "url": "https://example.com/hook", "method": "POST", "credential": "crm" }, "retry": { "attempts": 2, "wait": "1s" } }],
        }),
    );
    let reader = made(
        &studio,
        &signed,
        &json!({
            "name": "Reader",
            "trigger": "manual",
            "steps": [
                { "name": "keys", "openduct": { "credential": "look", "action": "list_credentials", "sample": { "credentials": [] } } },
                { "name": "one", "openduct": { "credential": "look", "action": "get_workflow", "workflow": "{{ value.id }}" } },
            ],
        }),
    );
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{reader}/run"),
        Some(&json!({ "input": { "id": subject } }).to_string()),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(30, "the reader's run", || {
        runs(&studio, &signed, &reader)
            .iter()
            .any(|r| r["status"] != "running")
    });
    let run = runs(&studio, &signed, &reader).remove(0);
    assert_eq!(run["status"], "done", "{run:#}");
    let steps = run["steps"].as_array().unwrap();
    // A real run asks the studio, whatever sample the step holds: both credentials, by name, with their times.
    let keys = steps[0]["result"]["credentials"].as_array().unwrap();
    let names: Vec<&str> = keys.iter().filter_map(|c| c["name"].as_str()).collect();
    assert!(names.contains(&"crm") && names.contains(&"look"), "{names:?}");
    let crm = keys.iter().find(|c| c["name"] == "crm").unwrap();
    assert_eq!(crm["kind"], "bearer");
    assert_eq!(crm["fields"], json!(["token"]));
    assert_eq!(crm["created"].as_u64(), Some(made_at));
    assert_eq!(crm["changed"], changed.body["changed"]);
    assert_eq!(crm["first_seen"], Value::Null);
    assert_eq!(crm["expires"], Value::Null);
    let all = run.to_string();
    assert!(
        !all.contains("secret-value") && !all.contains("odapi_"),
        "no value of a credential is in the run"
    );
    // The workflow read: its definition as it was saved, its version and when it changed.
    let one = &steps[1]["result"];
    assert_eq!(one["version"], 1, "{one:#}");
    assert_eq!(one["definition"]["steps"][0]["http"]["credential"], "crm");
    assert_eq!(one["definition"]["description"], "Tells the team of an order.");
    assert!(one["updated"].as_u64().unwrap() > 0 && one["active"] == false);
    stop(running);
}
