// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Computer use in `openduct start`: the desktops `--desktop` names offered to the builder with the sessions that
//! run (none), a stop for a session that does not run refused, a test run that connects to nothing, and a desktop
//! given wrongly refused before anything starts.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::process::Command;

use serde_json::json;
use studio::{call, owner, start_with};

#[test]
fn desktops_are_the_ones_the_admin_named() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--desktop",
            "office=10.0.0.12:5900,lab=desk.internal:5901",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let computer = call(&studio, &signed, "GET", "/api/computer", None);
    assert_eq!(computer.status, 200, "{}", computer.body);
    assert_eq!(computer.body["desktops"], json!(["office", "lab"]));
    assert_eq!(computer.body["sessions"], json!([]));
    let none = call(
        &studio,
        &signed,
        "POST",
        "/api/computer/sessions/3/stop",
        Some("{}"),
    );
    assert_eq!(none.status, 404, "{}", none.body);
    let desk = json!({ "name": "Desk", "steps": [
        { "name": "desk", "computer": { "credential": "model", "desktop": "office", "input": "Export the report" } },
    ] });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": desk }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let tried = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(&json!({ "definition": desk, "input": {} }).to_string()),
    );
    assert_eq!(
        tried.body["run"]["steps"][0]["result"]["test"], "not run",
        "{}",
        tried.body
    );
    studio::stop(running);

    let refused = Command::new(env!("CARGO_BIN_EXE_openduct"))
        .args(["start", "--memory", "--desktop", "office"])
        .output()
        .unwrap();
    assert!(!refused.status.success());
    let said =
        String::from_utf8_lossy(&refused.stderr).into_owned() + &String::from_utf8_lossy(&refused.stdout);
    assert!(
        said.contains("name=host:port, as office=10.0.0.12:5900"),
        "{said}"
    );
}
