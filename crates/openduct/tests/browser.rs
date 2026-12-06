// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The browser in `openduct start`: without `--browser` the builder is told none is set up and a run says how one
//! is; with it the builder is told where it is (never more of its address than host and port); a test run opens
//! nothing; and an address given wrongly stops OpenDuct before it starts.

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
use studio::{call, owner, start_with, until};

#[test]
fn a_browser_is_used_only_where_the_admin_gave_one() {
    let page = json!({ "name": "Page", "steps": [
        { "name": "page", "browser": { "url": "https://example.com/", "actions": [ { "text": "all" } ] } },
    ] });
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let set_up = call(&studio, &signed, "GET", "/api/browser", None);
    assert_eq!(set_up.status, 200, "{}", set_up.body);
    assert_eq!(set_up.body["set_up"], false);
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": page }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    // A test run opens nothing.
    let tried = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(&json!({ "definition": page, "input": {} }).to_string()),
    );
    assert_eq!(
        tried.body["run"]["steps"][0]["result"]["test"], "not opened",
        "{}",
        tried.body
    );
    // A real run says no browser is set up, and how one is.
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let queued = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {}}"#),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    let runs = || {
        call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/runs"),
            None,
        )
        .body["runs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    until(30, "the run", || !runs().is_empty());
    let run = runs()[0].clone();
    assert!(
        run["error"]
            .as_str()
            .unwrap()
            .contains("no browser is set up on this installation"),
        "{run}"
    );
    studio::stop(running);

    // With an address: the builder is told the browser's host and port, and nothing else of its address.
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--browser",
            "wss://browsers.example.com/session?token=stand-in-token",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let set_up = call(&studio, &signed, "GET", "/api/browser", None);
    assert_eq!(set_up.body["set_up"], true, "{}", set_up.body);
    assert_eq!(set_up.body["address"], "wss://browsers.example.com:443");
    assert!(!set_up.body.to_string().contains("stand-in-token"));
    studio::stop(running);

    // An address given wrongly: refused, saying why, before anything starts.
    let refused = Command::new(env!("CARGO_BIN_EXE_openduct"))
        .args(["start", "--memory", "--browser", "127.0.0.1:9222"])
        .output()
        .unwrap();
    assert!(!refused.status.success());
    let said =
        String::from_utf8_lossy(&refused.stderr).into_owned() + &String::from_utf8_lossy(&refused.stdout);
    assert!(
        said.contains("the browser's DevTools address, as ws://127.0.0.1:9222"),
        "{said}"
    );
}
