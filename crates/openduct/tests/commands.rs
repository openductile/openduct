// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Commands in `openduct start`: off by default (a run says so, and how the admin turns them on); with
//! `--allow-commands` and a program named, the builder is told what is allowed, a workflow's run starts the program
//! with its arguments whole, a test run starts nothing, and a list given wrongly stops OpenDuct before it starts.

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

use serde_json::{Value, json};
use studio::{call, owner, start_with, until};

fn echo() -> String {
    ["/bin/echo", "/usr/bin/echo"]
        .iter()
        .find(|p| std::path::Path::new(p).exists())
        .map(|p| (*p).to_owned())
        .unwrap()
}

fn make(studio: &str, signed: &[String], definition: &Value) -> String {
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

fn run_once(studio: &str, signed: &[String], id: &str, input: &Value) -> Value {
    let queued = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(&json!({ "input": input }).to_string()),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    let runs = || {
        call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    until(30, "the run", || !runs().is_empty());
    runs()[0].clone()
}

#[test]
fn commands_run_only_where_the_admin_turned_them_on_and_named_the_program() {
    let said = json!({ "name": "Say", "steps": [
        { "name": "said", "command": { "program": "echo", "args": ["{{ value.text }}", "; echo injected"] } },
    ] });

    // By default: off. The step can be saved and tested; its run fails, saying how commands are turned on.
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let allowed = call(&studio, &signed, "GET", "/api/commands", None);
    assert_eq!(allowed.status, 200, "{}", allowed.body);
    assert_eq!(allowed.body["enabled"], false);
    assert_eq!(allowed.body["programs"], json!([]));
    let id = make(&studio, &signed, &said);
    let run = run_once(&studio, &signed, &id, &json!({ "text": "hello" }));
    assert_eq!(run["status"], "failed", "{run}");
    assert!(
        run["error"]
            .as_str()
            .unwrap()
            .contains("commands are off on this installation"),
        "{run}"
    );
    studio::stop(running);

    // Turned on, with echo named.
    let data = tempfile::tempdir().unwrap();
    let named = format!("echo={}", echo());
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-commands",
            "--command",
            &named,
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let allowed = call(&studio, &signed, "GET", "/api/commands", None);
    assert_eq!(allowed.body["enabled"], true, "{}", allowed.body);
    assert_eq!(allowed.body["programs"], json!(["echo"]));
    assert_eq!(allowed.body["shells"], json!([]));
    assert_eq!(allowed.body["tools_unapproved"], false);
    let waiting = call(&studio, &signed, "GET", "/api/approvals", None);
    assert_eq!(waiting.body["approvals"], json!([]), "{}", waiting.body);
    let id = make(&studio, &signed, &said);
    // A test run starts nothing.
    let tried = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(&json!({ "definition": said, "input": { "text": "hello" } }).to_string()),
    );
    assert_eq!(
        tried.body["run"]["steps"][0]["result"]["test"], "not run",
        "{}",
        tried.body
    );
    // A real run starts the program, each argument whole.
    let run = run_once(&studio, &signed, &id, &json!({ "text": "hello $(id)" }));
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(
        run["steps"][0]["result"]["stdout"],
        "hello $(id) ; echo injected\n"
    );
    assert_eq!(run["steps"][0]["result"]["exit_code"], 0);
    // An answer to a call that does not wait is refused, plainly.
    let none = call(
        &studio,
        &signed,
        "POST",
        "/api/approvals/7",
        Some(r#"{"approve": true}"#),
    );
    assert_eq!(none.status, 404, "{}", none.body);
    studio::stop(running);

    // A list given wrongly, or without the switch: refused, saying why, before anything starts.
    for (args, why) in [
        (
            vec!["--allow-commands", "--command", "echo=bin/echo"],
            "from the top of the disk",
        ),
        (vec!["--command", named.as_str()], "without --allow-commands"),
        (
            vec!["--allow-commands", "--script-shell", "fish=/bin/sh"],
            "a shell is one of",
        ),
    ] {
        let refused = Command::new(env!("CARGO_BIN_EXE_openduct"))
            .args(["start", "--memory"])
            .args(&args)
            .output()
            .unwrap();
        assert!(!refused.status.success());
        let said =
            String::from_utf8_lossy(&refused.stderr).into_owned() + &String::from_utf8_lossy(&refused.stdout);
        assert!(said.contains(why), "{args:?}: {said}");
    }
}
