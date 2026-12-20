// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A shared workflow's contract in `openduct start`: one workflow called by another's `run_workflow` step, by a
//! webhook and by an AI assistant over MCP, the same contract held each way - an input that does not fit refused
//! before anything runs, naming what to correct; each answer saying which workflow, version and run gave it, the
//! version changing with a save; the workflows that call it listed with what a change would break. And on the
//! command line: `workflow check` naming a caller that lost `timezone`, `workflow test` showing a refused sample.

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
use studio::{JSON, OPENDUCT, call, http, owner, start_with, stop, until};

/// The shared workflow: a slot for a repair, none for anything else - its contract the same for every caller.
fn rules(reason: &str) -> Value {
    json!({
        "format": 2,
        "name": "Booking rules",
        "trigger": { "webhook": {} },
        "tool": { "description": "The first free slot for a lead, and who takes it" },
        "contract": {
            "input": {
                "lead_id": { "type": "string", "required": true },
                "service": { "type": "string", "required": true, "choices": ["consult", "repair"] },
                "timezone": { "type": "string", "required": true, "format": "timezone" },
            },
            "answer": { "reason": { "type": "string", "required": true } },
            "outcomes": {
                "booked": {
                    "slot_start": { "type": "string", "format": "datetime", "required": true },
                    "assignee": { "type": "string", "required": true },
                },
                "no_slot": {},
            },
        },
        "steps": [{
            "name": "found",
            "if": {
                "when": "{{ value.service = \"repair\" }}",
                "then": [{ "name": "booked", "respond": { "body": {
                    "outcome": "booked", "slot_start": "2026-12-15T09:00:00+01:00", "assignee": "Sam", "reason": reason,
                } } }],
                "else": [{ "name": "none", "respond": { "body": { "outcome": "no_slot", "reason": "nothing free" } } }],
            },
        }],
    })
}

/// A workflow that runs the shared one at its step `book`, giving it the fields `input` names.
fn caller(name: &str, rules_id: &str, input: &str) -> Value {
    json!({
        "format": 2,
        "name": name,
        "trigger": "manual",
        "steps": [{ "name": "book", "run_workflow": { "workflow": rules_id, "input": input } }],
    })
}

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

/// A header of an answer, by its name.
fn header(answer: &studio::Answer, name: &str) -> Option<String> {
    answer.headers.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
    })
}

/// A tool call over MCP, as an assistant sends it.
fn tool_call(studio: &str, path: &str, token: &str, arguments: &Value) -> Value {
    let mut body = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "booking_rules", "arguments": arguments,
    } });
    body["params"]["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": { "name": "raw", "version": "1" },
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    let auth = format!("authorization: Bearer {token}");
    let answer = http(
        studio,
        "POST",
        path,
        &[
            JSON,
            &auth,
            "mcp-protocol-version: 2026-07-28",
            "mcp-method: tools/call",
            "mcp-name: booking_rules",
        ],
        Some(&body.to_string()),
    );
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.body["result"].clone()
}

/// The result of a run's step `name`.
fn step<'a>(run: &'a Value, name: &str) -> &'a Value {
    let steps = run["steps"].as_array().unwrap();
    &steps
        .iter()
        .find(|s| s["name"] == name)
        .unwrap_or_else(|| panic!("no step {name}: {run}"))["result"]
}

/// A run of workflow `id` on `input`, started through the API: its record once it has ended.
fn ran(studio: &str, signed: &[String], id: &str, input: &Value) -> Value {
    let queued = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(&json!({ "input": input }).to_string()),
    );
    assert_eq!(queued.status, 202, "{}", queued.body);
    let run = queued.body["run"].as_str().unwrap().to_owned();
    let ended = || {
        let all = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
        all.body["runs"]
            .as_array()
            .and_then(|runs| runs.iter().find(|r| r["run"] == run.as_str()).cloned())
            .filter(|r| r["status"] == "done" || r["status"] == "failed")
    };
    until(30, "the run to end", || ended().is_some());
    ended().unwrap()
}

#[test]
fn one_contract_holds_for_a_workflow_a_webhook_and_an_assistant_and_each_answer_says_its_version() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[("OPENDUCT_KEEP_VALUES", "all"), ("RUST_LOG", "warn")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let id = make(&studio, &signed, &rules("The first free slot"), true);
    let hook = call(&studio, &signed, "GET", &format!("/api/workflows/{id}"), None).body["hook"]
        .as_str()
        .unwrap()
        .to_owned();
    let good = json!({ "lead_id": "L-7", "service": "repair", "timezone": "Europe/Berlin" });
    let lost = json!({ "lead_id": "L-7", "service": "repair" });

    // The website, over the webhook: a body that does not fit is refused 422 with every problem; one that does is
    // answered with the slot, the workflow, its version and the run.
    let refused = http(
        &studio,
        "POST",
        &hook,
        &[JSON],
        Some(&json!({ "lead_id": "L-7", "service": "paint", "tz": "UTC" }).to_string()),
    );
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(
        refused.body["problems"],
        json!([
            "tz: not a field this workflow takes (lead_id, service, timezone)",
            "service: one of \"consult\", \"repair\"",
            "timezone: it is needed",
        ])
    );
    let answered = http(&studio, "POST", &hook, &[JSON], Some(&good.to_string()));
    assert_eq!(answered.status, 200, "{}", answered.body);
    assert_eq!(answered.body["outcome"], "booked");
    assert_eq!(answered.body["assignee"], "Sam");
    assert_eq!(
        header(&answered, "openduct-workflow").as_deref(),
        Some(id.as_str())
    );
    assert_eq!(header(&answered, "openduct-version").as_deref(), Some("1"));
    assert!(
        header(&answered, "openduct-run").is_some_and(|r| !r.is_empty()),
        "{}",
        answered.headers
    );
    // A run started through the API is held to it too.
    let by_hand = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(&json!({ "input": lost }).to_string()),
    );
    assert_eq!(by_hand.status, 422, "{}", by_hand.body);
    assert_eq!(by_hand.body["problems"], json!(["timezone: it is needed"]));

    // Another workflow, by its run_workflow step: refused naming the field and the caller; answered with the
    // workflow and its version.
    let intake = make(
        &studio,
        &signed,
        &caller(
            "Lead intake",
            &id,
            "{{ { lead_id: value.lead, service: value.service, timezone: value.tz } }}",
        ),
        true,
    );
    let run = ran(
        &studio,
        &signed,
        &intake,
        &json!({ "lead": "L-7", "service": "repair", "tz": "Europe/Berlin" }),
    );
    assert_eq!(run["status"], "done", "{run}");
    let book = step(&run, "book");
    assert_eq!(book["answer"]["outcome"], "booked", "{book}");
    assert_eq!(book["workflow"], json!({ "id": id, "name": "Booking rules" }));
    assert_eq!(book["version"], 1);
    let run = ran(
        &studio,
        &signed,
        &intake,
        &json!({ "lead": "L-7", "service": "repair" }),
    );
    assert_eq!(run["status"], "failed", "{run}");
    let said =
        "Booking rules does not take this input - timezone: it is needed (called by Lead intake at book)";
    assert_eq!(run["error"], said, "{run}");
    let failed = run["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "book")
        .unwrap();
    assert_eq!(failed["error"], said, "{run}");

    // An assistant over MCP: the same contract is the tool's input; its answer says where it came from.
    let page = call(&studio, &signed, "GET", "/api/mcp", None);
    let path = page.body["path"].as_str().unwrap().to_owned();
    let issued = call(
        &studio,
        &signed,
        "POST",
        "/api/mcp/tokens",
        Some(r#"{"name": "agent"}"#),
    );
    assert_eq!(issued.status, 201, "{}", issued.body);
    let token = issued.body["token"].as_str().unwrap().to_owned();
    let wrong = tool_call(&studio, &path, &token, &lost);
    assert_eq!(wrong["isError"], true, "{wrong}");
    assert!(
        wrong["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("timezone: it is needed"),
        "{wrong}"
    );
    let right = tool_call(&studio, &path, &token, &good);
    assert_eq!(right["structuredContent"]["outcome"], "booked", "{right}");
    assert_eq!(
        right["_meta"]["workflow"],
        json!({ "id": id, "name": "Booking rules" })
    );
    assert_eq!(right["_meta"]["version"], 1);
    assert!(
        right["_meta"]["run"].as_str().is_some_and(|r| !r.is_empty()),
        "{right}"
    );
    assert!(
        !right["_meta"]["io.modelcontextprotocol/serverInfo"].is_null(),
        "the server's own _meta is kept: {right}"
    );

    // A save is a new version: each answer says so from then on.
    let saved = call(
        &studio,
        &signed,
        "PUT",
        &format!("/api/workflows/{id}"),
        Some(&json!({ "definition": rules("The first free slot, after the change") }).to_string()),
    );
    assert_eq!(saved.status, 200, "{}", saved.body);
    let answered = http(&studio, "POST", &hook, &[JSON], Some(&good.to_string()));
    assert_eq!(answered.status, 200, "{}", answered.body);
    assert_eq!(header(&answered, "openduct-version").as_deref(), Some("2"));
    let run = ran(
        &studio,
        &signed,
        &intake,
        &json!({ "lead": "L-8", "service": "consult", "tz": "UTC" }),
    );
    assert_eq!(step(&run, "book")["version"], 2, "{run}");
    assert_eq!(step(&run, "book")["answer"]["outcome"], "no_slot");
    until(20, "the tool answers as version 2", || {
        tool_call(&studio, &path, &token, &good)["_meta"]["version"] == 2
    });

    // Used by: the workflows that run it, and what of their calls its contract - saved, or a draft's - would break.
    make(
        &studio,
        &signed,
        &caller(
            "Old intake",
            &id,
            "{{ { lead_id: value.lead, service: \"repair\" } }}",
        ),
        false,
    );
    let used = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/callers"),
        None,
    );
    assert_eq!(used.status, 200, "{}", used.body);
    assert_eq!(used.body["breaks"], 1, "{}", used.body);
    let names: Vec<&str> = used.body["callers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Lead intake", "Old intake"]);
    assert_eq!(used.body["callers"][0]["problems"], json!([]));
    assert_eq!(used.body["callers"][1]["steps"], json!(["book"]));
    assert_eq!(
        used.body["callers"][1]["problems"],
        json!(["book: it does not give `timezone`"])
    );
    // A draft that no longer takes a timezone: the caller that gives one would break, before anything is saved.
    let mut draft = rules("x");
    draft["contract"]["input"]
        .as_object_mut()
        .unwrap()
        .remove("timezone");
    let would = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/callers"),
        Some(&json!({ "definition": draft }).to_string()),
    );
    assert_eq!(would.status, 200, "{}", would.body);
    assert_eq!(
        would.body["callers"][0]["problems"],
        json!(["book: `timezone` is not a field it takes"])
    );
    assert_eq!(would.body["callers"][1]["problems"], json!([]));
    stop(running);
}

#[test]
fn workflow_check_names_a_caller_that_lost_timezone_and_workflow_test_shows_a_refused_sample() {
    let dir = tempfile::tempdir().unwrap();
    let write = |file: &str, text: &str| {
        let path = dir.path().join(file);
        std::fs::write(&path, text).unwrap();
        path
    };
    let shared = write(
        "booking-rules.yaml",
        &serde_yaml_like(&rules("The first free slot")),
    );
    let intake = write(
        "lead-intake.yaml",
        "format: 2\nname: Lead intake\ntrigger: manual\nsteps:\n  - name: book\n    run_workflow:\n      \
         workflow: booking-rules\n      input: '{{ { lead_id: value.lead, service: value.service } }}'\n",
    );
    let check = |file: &std::path::Path| {
        Command::new(OPENDUCT)
            .args([
                "workflow",
                "check",
                file.to_str().unwrap(),
                "--workflows-dir",
                dir.path().to_str().unwrap(),
            ])
            .output()
            .unwrap()
    };
    let named = "Lead intake (lead-intake.yaml), step book: it does not give `timezone`";
    for file in [&shared, &intake] {
        let checked = check(file);
        let out = String::from_utf8_lossy(&checked.stdout);
        let err = String::from_utf8_lossy(&checked.stderr);
        assert!(!checked.status.success(), "{out}\n{err}");
        assert!(out.contains(named), "{out}\n{err}");
        assert!(err.contains("do not fit a contract"), "{err}");
    }
    // Given its timezone again, the caller passes.
    std::fs::write(
        &intake,
        "format: 2\nname: Lead intake\ntrigger: manual\nsteps:\n  - name: book\n    run_workflow:\n      \
         workflow: booking-rules\n      input: '{{ { lead_id: value.lead, service: value.service, timezone: value.tz } }}'\n",
    )
    .unwrap();
    let checked = check(&shared);
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    assert!(String::from_utf8_lossy(&checked.stdout).contains("called by 1 workflow(s)"));

    // A sample the contract refuses is shown with its problems, in place of its run.
    let events = write(
        "events.jsonl",
        &format!(
            "{}\n{}\n",
            json!({ "lead_id": "L-7", "service": "repair", "timezone": "Europe/Berlin" }),
            json!({ "lead_id": "L-7" })
        ),
    );
    let tested = Command::new(OPENDUCT)
        .args([
            "workflow",
            "test",
            shared.to_str().unwrap(),
            "--input",
            events.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&tested.stdout);
    assert!(
        tested.status.success(),
        "{}",
        String::from_utf8_lossy(&tested.stderr)
    );
    let lines: Vec<Value> = out.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines[0]["status"], "done", "{out}");
    assert_eq!(lines[1]["status"], "refused", "{out}");
    assert_eq!(lines[1]["line"], 2);
    assert_eq!(
        lines[1]["problems"],
        json!(["service: it is needed", "timezone: it is needed"])
    );
}

/// A definition as a file holds it: JSON is YAML too.
fn serde_yaml_like(definition: &Value) -> String {
    serde_json::to_string_pretty(definition).unwrap()
}
