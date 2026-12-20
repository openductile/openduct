// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow that runs another, run inside a request - Test, Preview, Run here, its kept cases: in a debug build the
//! deep run, under the HTTP server's own frames, used to overflow the worker's stack and take the whole studio down
//! (queued runs never did: each is a task of its own). Now each is a task of its own too.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::json;
use studio::{call, owner, start, stop};

#[test]
fn a_workflow_that_runs_another_runs_inside_a_request_and_the_studio_stays_up() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let sub = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(r#"{"definition": {"name": "Sub", "steps": [{"set": {"a": 1}}]}}"#),
    );
    assert_eq!(sub.status, 201, "{}", sub.body);
    let sub_id = sub.body["id"].as_str().unwrap().to_owned();
    let caller = json!({ "definition": {
        "name": "Caller",
        "steps": [{ "name": "other", "run_workflow": { "workflow": sub_id } }],
        "cases": [{ "name": "runs-the-other", "expect": { "steps": { "other": { "a": 1 } } } }],
    } });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&caller.to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();

    for (path, body) in [
        ("test", json!({})),
        ("preview", json!({ "input": {} })),
        ("run", json!({ "here": true, "input": {} })),
        ("cases/run", json!({})),
    ] {
        let answer = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/{path}"),
            Some(&body.to_string()),
        );
        assert_eq!(answer.status, 200, "{path}: {}", answer.body);
        // Still up after each: a crash in one would have ended the process.
        let alive = call(&studio, &signed, "GET", "/api/workflows", None);
        assert_eq!(alive.status, 200, "the studio stopped answering after {path}");
    }
    stop(running);
}
