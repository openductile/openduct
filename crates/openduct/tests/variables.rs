// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workspace's variables, end to end: `openduct start`, two workspaces and a viewer. An editor sets them; every
//! member reads them; a test run and a live run read them as `vars`; a change is read by the next run; another
//! workspace has its own; a wrong name, a value too long or a viewer's change is refused, saying why; and a change is
//! in the audit log.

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

fn in_ws(signed: &[String], workspace: &str) -> Vec<String> {
    let mut out = signed.to_vec();
    out.push(format!("x-openduct-workspace: {workspace}"));
    out
}

fn set(studio: &str, signed: &[String], values: &Value) -> studio::Answer {
    call(
        studio,
        signed,
        "PUT",
        "/api/variables",
        Some(&json!({ "values": values }).to_string()),
    )
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_workspace_s_variables_are_read_by_its_runs_and_set_by_its_editors() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let first = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workspaces",
        Some(r#"{"name": "Second"}"#),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let second = made.body["id"].as_str().unwrap().to_owned();
    let (one, two) = (in_ws(&ada, &first), in_ws(&ada, &second));

    // None yet: an empty list, and the editor may change them.
    let none = call(&studio, &one, "GET", "/api/variables", None);
    assert_eq!(none.status, 200, "{}", none.body);
    assert_eq!(none.body, json!({ "values": {}, "change": true }));
    let saved = set(
        &studio,
        &one,
        &json!({ "region": "eu-west", "support_email": "help@shop.example", "free_over": 50 }),
    );
    assert_eq!(saved.status, 200, "{}", saved.body);
    assert_eq!(saved.body["values"]["free_over"], "50", "kept as text");
    assert_eq!(set(&studio, &two, &json!({ "region": "us-east" })).status, 200);

    // Refused, saying why, and nothing changed.
    for (values, why) in [
        (json!({ "a-b": "x" }), "letters, digits and '_'"),
        (json!({ "big": "x".repeat(5000) }), "at most 4 KiB"),
        (json!({ "list": [1, 2] }), "list: a text"),
    ] {
        let refused = set(&studio, &one, &values);
        assert_eq!(refused.status, 422, "{}", refused.body);
        assert!(refused.body.to_string().contains(why), "{}", refused.body);
    }
    assert_eq!(
        call(&studio, &one, "GET", "/api/variables", None).body["values"]["region"],
        "eu-west"
    );

    // A workflow that reads them: its test run, then a live run, in each workspace.
    let definition = json!({
        "name": "Reply", "format": 2, "trigger": "manual",
        "steps": [{ "name": "reply", "set": {
            "to": "{{ vars.support_email }}", "region": "{{ vars.region }}",
            "free": "{{ value.total >= Value(vars.free_over) }}"
        } }]
    });
    let workflow = call(
        &studio,
        &one,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(workflow.status, 201, "{}", workflow.body);
    let id = workflow.body["id"].as_str().unwrap().to_owned();
    let test = call(
        &studio,
        &one,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(&json!({ "input": { "total": 72 } }).to_string()),
    );
    assert_eq!(test.status, 200, "{}", test.body);
    assert_eq!(
        test.body["run"]["steps"][0]["result"],
        json!({ "to": "help@shop.example", "region": "eu-west", "free": true }),
        "{}",
        test.body
    );
    let on = call(
        &studio,
        &one,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    // Changed, the next run reads the new value.
    assert_eq!(
        set(
            &studio,
            &one,
            &json!({ "region": "ap-south", "support_email": "help@shop.example", "free_over": "100" })
        )
        .status,
        200
    );
    let queued = call(
        &studio,
        &one,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {"total": 72}}"#),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    until(30, "the run", || !runs(&studio, &one, &id).is_empty());
    let run = runs(&studio, &one, &id)[0].clone();
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(
        run["steps"][0]["result"],
        json!({ "to": "help@shop.example", "region": "ap-south", "free": false }),
        "{run}"
    );
    // The second workspace's own: its region, and no support address.
    let theirs = call(
        &studio,
        &two,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    let theirs = theirs.body["id"].as_str().unwrap().to_owned();
    let test = call(
        &studio,
        &two,
        "POST",
        &format!("/api/workflows/{theirs}/test"),
        Some(&json!({ "input": { "total": 1 } }).to_string()),
    );
    assert_eq!(
        test.body["run"]["steps"][0]["result"]["region"], "us-east",
        "{}",
        test.body
    );
    assert_eq!(
        test.body["run"]["steps"][0]["result"]["to"],
        Value::Null,
        "{}",
        test.body
    );

    // A viewer reads them and changes nothing.
    let viewer = json!({
        "email": "vera@example.com", "name": "Vera", "password": "a viewer's long password", "role": "viewer"
    });
    let added = call(
        &studio,
        &one,
        "POST",
        &format!("/api/workspaces/{first}/members"),
        Some(&viewer.to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let signed_in = studio::http(
        &studio,
        "POST",
        "/api/sign-in",
        &[studio::JSON],
        Some(r#"{"email": "vera@example.com", "password": "a viewer's long password"}"#),
    );
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    let vera = vec![
        format!("cookie: {}", signed_in.cookie()),
        format!("x-openduct-csrf: {}", signed_in.body["csrf"].as_str().unwrap()),
        studio::JSON.to_owned(),
        format!("x-openduct-workspace: {first}"),
    ];
    let read = call(&studio, &vera, "GET", "/api/variables", None);
    assert_eq!(read.status, 200, "{}", read.body);
    assert_eq!(read.body["change"], false);
    assert_eq!(read.body["values"]["region"], "ap-south");
    assert_eq!(set(&studio, &vera, &json!({ "region": "x" })).status, 403);

    // Each change is in the audit log.
    let mut actions = Vec::new();
    until(20, "the audit entries", || {
        actions = call(&studio, &one, "GET", "/api/audit", None).body["entries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|e| e["action"].as_str().map(str::to_owned))
            .filter(|a| a == "variables.changed")
            .collect();
        actions.len() >= 2
    });
    stop(running);
}
