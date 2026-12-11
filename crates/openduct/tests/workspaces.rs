// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Workspaces, end to end: `openduct start` and its owner. A workspace is made, renamed and removed - and gone from
//! the session's list once it is; one whose workflow is live is not removed until that workflow is turned off, and the
//! installation's last workspace is never removed, each refusal saying why.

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
use studio::{call, owner, start, stop};

fn send(studio: &str, signed: &[String], method: &str, path: &str, body: &Value) -> studio::Answer {
    call(studio, signed, method, path, Some(&body.to_string()))
}

/// The workspaces the session lists, by name.
fn names(studio: &str, signed: &[String]) -> Vec<String> {
    call(studio, signed, "GET", "/api/session", None).body["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_workspace_is_renamed_and_removed_but_not_while_it_runs_or_when_it_is_the_last() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let first = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // The installation's only workspace stays.
    let last = send(
        &studio,
        &ada,
        "DELETE",
        &format!("/api/workspaces/{first}"),
        &json!({}),
    );
    assert_eq!(last.status, 409, "{}", last.body);
    assert!(
        last.body["error"]
            .as_str()
            .unwrap()
            .contains("the last workspace stays"),
        "{}",
        last.body
    );

    // Another is made, and renamed.
    let made = send(
        &studio,
        &ada,
        "POST",
        "/api/workspaces",
        &json!({ "name": "Acme" }),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let acme = made.body["id"].as_str().unwrap().to_owned();
    let renamed = send(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workspaces/{acme}"),
        &json!({ "name": "Acme Ltd" }),
    );
    assert_eq!(renamed.status, 200, "{}", renamed.body);
    assert_eq!(renamed.body["name"], "Acme Ltd");
    assert!(names(&studio, &ada).contains(&"Acme Ltd".to_owned()));

    // While one of its workflows is live, it stays.
    let in_acme: Vec<String> = ada
        .iter()
        .cloned()
        .chain([format!("x-openduct-workspace: {acme}")])
        .collect();
    let workflow = send(
        &studio,
        &in_acme,
        "POST",
        "/api/workflows",
        &json!({ "definition": { "name": "Invoices", "trigger": "manual", "steps": [{ "name": "a", "set": { "x": 1 } }] } }),
    );
    assert_eq!(workflow.status, 201, "{}", workflow.body);
    let workflow = workflow.body["id"].as_str().unwrap().to_owned();
    let active = format!("/api/workflows/{workflow}/active");
    let on = send(&studio, &in_acme, "POST", &active, &json!({ "active": true }));
    assert_eq!(on.status, 200, "{}", on.body);
    let running_one = send(
        &studio,
        &ada,
        "DELETE",
        &format!("/api/workspaces/{acme}"),
        &json!({}),
    );
    assert_eq!(running_one.status, 409, "{}", running_one.body);
    assert!(
        running_one.body["error"]
            .as_str()
            .unwrap()
            .contains("make the workspace's workflows drafts first"),
        "{}",
        running_one.body
    );

    // Turned off, it is removed, and the session lists it no more.
    let off = send(&studio, &in_acme, "POST", &active, &json!({ "active": false }));
    assert_eq!(off.status, 200, "{}", off.body);
    let gone = send(
        &studio,
        &ada,
        "DELETE",
        &format!("/api/workspaces/{acme}"),
        &json!({}),
    );
    assert_eq!(gone.status, 200, "{}", gone.body);
    assert_eq!(gone.body["removed"], acme.as_str());
    assert!(!names(&studio, &ada).contains(&"Acme Ltd".to_owned()));

    // The first is the last again, and stays.
    let last = send(
        &studio,
        &ada,
        "DELETE",
        &format!("/api/workspaces/{first}"),
        &json!({}),
    );
    assert_eq!(last.status, 409, "{}", last.body);

    stop(running);
}
