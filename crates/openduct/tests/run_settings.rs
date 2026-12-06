// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start`: what a workflow says of its runs. Its failed runs go to one workflow that handles the
//! failures of many (only one of its workspace started by them may be named); a step saves data with the run and the
//! Runs page finds runs by it; a workflow that hides its values shows its runs' steps only, and its last record is not
//! previewed; the time its runs save is totalled on the dashboard; the installation says how long runs are kept.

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
use studio::{JSON, call, http, owner, start_with, stop, until};

fn make(studio: &str, signed: &[String], definition: &Value) -> studio::Answer {
    call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    )
}

fn turn_on(studio: &str, signed: &[String], id: &str) {
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
}

fn runs(studio: &str, signed: &[String], path: &str) -> Vec<Value> {
    call(studio, signed, "GET", path, None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[test]
fn failed_runs_go_to_one_workflow_runs_are_found_by_their_data_hidden_and_their_time_saved_totalled() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--keep-runs",
            "for=30d",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);

    // The workflow that looks after the failures of the others.
    let alerts = make(
        &studio,
        &signed,
        &json!({ "name": "Tell the team", "trigger": { "failed": {} }, "steps": [
            { "name": "said", "set": { "from": "{{ trigger.name }}", "step": "{{ trigger.step }}", "why": "{{ trigger.error }}", "order": "{{ value.id }}" } },
        ] }),
    );
    assert_eq!(alerts.status, 201, "{}", alerts.body);
    let alerts = alerts.body["id"].as_str().unwrap().to_owned();
    turn_on(&studio, &signed, &alerts);

    let orders = |on_failure: &str| {
        json!({ "name": "Orders", "trigger": { "webhook": {} }, "on_failure": on_failure, "hide_values": true, "time_saved": "5m",
            "steps": [
                { "name": "label", "run_data": { "order": "{{ value.id }}" } },
                { "name": "check", "if": { "when": "{{ value.fail == true }}", "then": [
                    { "name": "refuse", "stop": { "error": "refused {{ value.email }}" } },
                ] } },
                { "name": "seen", "set": { "email": "{{ value.email }}" } },
            ] })
    };
    // Only a workflow of the workspace started by failed runs takes them.
    let other = make(
        &studio,
        &signed,
        &json!({ "name": "Other", "trigger": "manual", "steps": [{ "set": { "a": "1" } }] }),
    );
    let other = other.body["id"].as_str().unwrap().to_owned();
    let refused = make(&studio, &signed, &orders(&other));
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert!(
        refused.body.to_string().contains("not started by failed runs"),
        "{}",
        refused.body
    );
    let refused = make(&studio, &signed, &orders("no-such-workflow"));
    assert_eq!(refused.status, 422, "{}", refused.body);

    let made = make(&studio, &signed, &orders(&alerts));
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    turn_on(&studio, &signed, &id);
    let hook = made.body["hook"].as_str().unwrap().to_owned();
    for (n, fail) in [("A-1", false), ("B-2", true)] {
        let body = json!({ "id": n, "fail": fail, "email": format!("{}@shop.example", n.to_lowercase()) })
            .to_string();
        let sent = http(&studio, "POST", &hook, &[JSON], Some(&body));
        assert_eq!(sent.status, 202, "{}", sent.body);
    }
    let mine = format!("/api/workflows/{id}/runs");
    until(60, "two runs of Orders", || {
        runs(&studio, &signed, &mine).len() == 2
    });

    // Hidden: steps, how they ended and the data saved to find them by - none of their values.
    let shown = runs(&studio, &signed, &mine);
    let text = serde_json::to_string(&shown).unwrap();
    assert!(!text.contains("shop.example"), "{text}");
    assert!(shown.iter().all(|r| r["hidden"] == true), "{text}");
    let failed = shown.iter().find(|r| r["status"] == "failed").unwrap();
    assert_eq!(failed["data"], json!({ "order": "B-2" }));
    assert_eq!(failed["steps"][0]["name"], "label");
    let all = call(&studio, &signed, "GET", "/api/runs", None);
    assert!(!all.body.to_string().contains("shop.example"), "{}", all.body);

    // Found by their data, and by how they ended.
    let found = runs(&studio, &signed, &format!("{mine}?data.order=b-2"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["status"], "failed");
    assert_eq!(
        runs(&studio, &signed, &format!("{mine}?status=done&data.order=A-1")).len(),
        1
    );
    assert!(runs(&studio, &signed, "/api/runs?data.order=C-3").is_empty());
    assert_eq!(
        call(&studio, &signed, "GET", "/api/runs?data.a%20b=1", None).status,
        400
    );

    // The failure went to the workflow that looks after them: its record, its step and why.
    let theirs = format!("/api/workflows/{alerts}/runs");
    until(60, "the failure handled", || {
        !runs(&studio, &signed, &theirs).is_empty()
    });
    let handled = &runs(&studio, &signed, &theirs)[0];
    assert_eq!(handled["status"], "done", "{handled}");
    // The failure of a workflow that hides its values is shown hidden in the workflow that handled it.
    assert_eq!(handled["hidden"], true, "{handled}");
    assert!(!handled.to_string().contains("shop.example"), "{handled}");

    // Its last real record is not previewed: it would show its values.
    let preview = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/preview"),
        Some(r#"{"from": "last"}"#),
    );
    assert_eq!(preview.status, 409, "{}", preview.body);
    // CatchErr shows which run failed, not what it held.
    let aside = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/failed"),
        None,
    );
    assert_eq!(aside.body["failed"][0]["event"], Value::Null, "{}", aside.body);

    // The run that ended well saved five minutes.
    let board = call(&studio, &signed, "GET", "/api/dashboard?range=1d", None);
    assert_eq!(board.body["time_saved_ms"], 300_000, "{}", board.body);
    stop(running);
}
