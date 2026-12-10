// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Kept cases. On the command line: `openduct workflow test --cases` runs a workflow's cases - its own and those
//! of the folder beside it - and says which passed and what differed; `openduct workflow compare` runs two versions
//! on the same cases and fails when the new one is worse. In `openduct start`: the cases a workflow carries are run
//! on request, and before it is turned on, changed while on, or pushed on - one whose cases fail goes live only on
//! the word of a person signed in.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop};

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");
const PROVES: &str = "Cases run on stand-ins: nothing is sent and no model is asked. They prove the workflow's fixed steps, not a model's judgement.";

fn example(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/cases")
        .join(name)
        .to_str()
        .unwrap()
        .to_owned()
}

fn run(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(OPENDUCT).args(args).output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn the_examples_cases_pass_and_the_changed_version_is_found_worse() {
    let (file, changed) = (
        example("month-end.yaml"),
        example("month-end-counts-part-paid.yaml"),
    );
    let (code, out, err) = run(&["workflow", "check", &file]);
    assert_eq!(code, 0, "{err}");
    assert!(
        out.contains("goal: Every invoice of the month is paid in full - target at least 75%"),
        "{out}"
    );
    assert!(out.contains("3 kept case(s)"), "{out}");

    // Its own case and the folder's beside it.
    let (code, out, err) = run(&["workflow", "test", &file, "--cases"]);
    assert_eq!(code, 0, "{out}{err}");
    assert_eq!(
        out,
        format!(
            "case                result  what differed\n\
             the-sample-month    passed\n\
             a-poor-month        passed\n\
             accounting-is-down  passed\n\
             3 of 3 cases passed.\n  \
             the-sample-month: 3 of 4 invoices paid in full (75.0%) - target at least 75%: met\n  \
             a-poor-month: 1 of 2 invoices paid in full (50.0%) - target at least 75%: missed\n\
             {PROVES}\n"
        )
    );

    // The changed version on the same cases: worse, said case by case, and the command fails.
    let cases = example("month-end.cases");
    let (code, out, err) = run(&["workflow", "compare", &file, &changed, "--cases", &cases]);
    assert_eq!(code, 1, "{out}{err}");
    assert!(
        out.contains(
            "a-poor-month        worse        it passed before and fails now: expected the goal missed, it was 2 of 2 \
             invoices paid in full (100.0%) - target at least 75%: met"
        ),
        "{out}"
    );
    assert!(
        out.contains("The new version is worse: 0 better, 2 the same, 1 worse of 3 cases."),
        "{out}"
    );
    assert!(out.contains(PROVES), "{out}");
    assert!(err.contains("is worse than"), "{err}");
    // And its own test on those cases fails, saying what differed.
    let (code, out, err) = run(&["workflow", "test", &changed, "--cases", &cases]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("tally.paid: expected 1, got 2"), "{out}");
    assert!(err.contains("1 case failed"), "{err}");
    // A version compared with itself is the same.
    let (code, out, _) = run(&["workflow", "compare", &file, &file, "--cases"]);
    assert_eq!(code, 0, "{out}");
    assert!(
        out.contains("The new version is the same: 0 better, 3 the same, 0 worse of 3 cases."),
        "{out}"
    );
}

#[test]
fn an_agent_runs_on_recorded_turns_its_tools_and_limits_for_real_and_no_model_asked() {
    let file = example("shop-assistant.yaml");
    // The step's own sample turns, in a plain test run.
    let (code, out, err) = run(&["workflow", "test", &file]);
    assert_eq!(code, 0, "{err}");
    let ran: Value = serde_json::from_str(out.lines().next().unwrap()).unwrap();
    let helper = &ran["steps"][0]["result"];
    assert_eq!(ran["status"], "done", "{out}");
    assert_eq!(helper["text"], "Your order 1182 was sent on Monday.");
    assert_eq!(helper["test"], "recorded turns: no model was asked");
    assert_eq!(helper["calls"][0]["result"]["body"]["status"], "sent");
    assert_eq!(helper["usage"]["total_tokens"], 580);
    assert_eq!(
        ran["steps"][1]["result"],
        json!({ "text": "Your order 1182 was sent on Monday.", "looked_up": 1 })
    );
    // Each case's turns: a tool answered by the case, and a call to a tool the agent was never given.
    let (code, out, err) = run(&["workflow", "test", &file, "--cases"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains(
            "asks-for-a-tool-it-has-not  passed\norder-not-found             passed\n2 of 2 cases passed."
        ),
        "{out}"
    );
    // With one turn fewer allowed, the limit holds on the recording as on a model.
    let dir = tempfile::tempdir().unwrap();
    let tighter = dir.path().join("shop.yaml");
    let text = std::fs::read_to_string(&file)
        .unwrap()
        .replace("max_turns: 4", "max_turns: 2");
    std::fs::write(&tighter, text).unwrap();
    let (code, out, _) = run(&[
        "workflow",
        "test",
        tighter.to_str().unwrap(),
        "--cases",
        &example("shop-assistant.cases"),
    ]);
    assert_eq!(code, 1, "{out}");
    assert!(
        out.contains("it ended failed at helper: the agent did not finish in 2 turns (max_turns)"),
        "{out}"
    );
}

#[test]
fn a_version_that_does_better_by_the_goal_is_found_better_and_a_file_without_cases_says_how_to_write_one() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path.to_str().unwrap().to_owned()
    };
    let workflow = |answered: &str| {
        format!(
            "name: Tickets\nformat: 2\nsample: {{ open: 10 }}\ngoal: {{ what: Tickets are answered, measure: \"{{{{ steps.day.answered }}}}\", of: \"{{{{ value.open }}}}\", target: at least 50% }}\nsteps:\n  - name: day\n    set: {{ answered: \"{{{{ {answered} }}}}\" }}\n"
        )
    };
    let old = write("old.yaml", &workflow("value.open - 4"));
    let new = write("new.yaml", &workflow("value.open - 1"));
    // No cases yet: the command says where one goes.
    let (code, _, err) = run(&["workflow", "test", &new, "--cases"]);
    assert_eq!(code, 1);
    assert!(err.contains("has no cases: write one in"), "{err}");
    write("new.cases/ten-open.yaml", "expect: finishes\n");
    write(
        "new.cases/hundred-open.yaml",
        "input: { open: 100 }\nexpect: { goal: met }\n",
    );
    let (code, out, err) = run(&["workflow", "compare", &old, &new, "--cases"]);
    assert_eq!(code, 0, "{out}{err}");
    assert!(
        out.contains("hundred-open  better       the measure went from 96% to 99%"),
        "{out}"
    );
    assert!(
        out.contains("ten-open      better       the measure went from 60% to 90%"),
        "{out}"
    );
    assert!(
        out.contains("The new version is better: 2 better, 0 the same, 0 worse of 2 cases."),
        "{out}"
    );
    // A case that names a step the workflow has not is said before anything runs.
    write("new.cases/wrong.yaml", "answers: { fetch: {} }\n");
    let (code, _, err) = run(&["workflow", "test", &new, "--cases"]);
    assert_eq!(code, 1);
    assert!(err.contains("case wrong: answers names the step fetch"), "{err}");
}

/// A workflow carrying one case: the tally of an order's lines, expected to be `expected`.
fn orders(expected: u64) -> Value {
    json!({ "name": "Orders", "format": 2, "trigger": { "webhook": {} }, "sample": { "lines": [1, 2, 3] },
        "cases": [{ "name": "three-lines", "expect": { "steps": { "tally": { "lines": expected } } } }],
        "steps": [{ "name": "tally", "set": { "lines": "{{ length(value.lines) }}" } }] })
}

fn active(studio: &str, headers: &[String], id: &str, body: &Value) -> studio::Answer {
    call(
        studio,
        headers,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(&body.to_string()),
    )
}

#[test]
fn a_workflow_whose_cases_fail_goes_live_only_on_the_word_of_a_person_signed_in() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let make = |definition: &Value| {
        call(
            &studio,
            &signed,
            "POST",
            "/api/workflows",
            Some(&json!({ "definition": definition }).to_string()),
        )
    };

    // Cases that pass hold nothing up.
    let good = make(&orders(3));
    assert_eq!(good.status, 201, "{}", good.body);
    let good = good.body["id"].as_str().unwrap().to_owned();
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{good}/cases/run"),
        Some("{}"),
    );
    assert_eq!(ran.status, 200, "{}", ran.body);
    assert_eq!(
        (ran.body["passed"].as_u64(), ran.body["failed"].as_u64()),
        (Some(1), Some(0))
    );
    assert_eq!(ran.body["proves"], PROVES);
    assert_eq!(
        active(&studio, &signed, &good, &json!({ "active": true })).status,
        200
    );

    // A change to it while it is on, with a case that now fails: refused, saying which case and what differed.
    let save = |definition: &Value, confirm: bool| {
        let body = json!({ "definition": definition, "confirm_failing_cases": confirm });
        call(
            &studio,
            &signed,
            "PUT",
            &format!("/api/workflows/{good}"),
            Some(&body.to_string()),
        )
    };
    let refused = save(&orders(4), false);
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert_eq!(refused.body["failing_cases"][0]["case"], "three-lines");
    assert_eq!(
        refused.body["failing_cases"][0]["differed"][0],
        "tally.lines: expected 4, got 3"
    );
    assert!(
        refused.body["error"]
            .as_str()
            .unwrap()
            .starts_with("1 of its 1 kept cases fails (three-lines: tally.lines: expected 4, got 3)"),
        "{}",
        refused.body
    );
    assert_eq!(
        call(&studio, &signed, "GET", &format!("/api/workflows/{good}"), None).body["version"],
        1
    );
    // The person says to go on all the same.
    assert_eq!(save(&orders(4), true).status, 200);

    // A new workflow with a failing case is saved (it is off), and not turned on.
    let bad = make(
        &json!({ "name": "Orders two", "format": 2, "trigger": "manual", "sample": { "lines": [1] },
        "cases": [{ "name": "one-line", "expect": { "steps": { "tally": { "lines": 2 } } } }],
        "steps": [{ "name": "tally", "set": { "lines": "{{ length(value.lines) }}" } }] }),
    );
    assert_eq!(bad.status, 201, "{}", bad.body);
    let bad = bad.body["id"].as_str().unwrap().to_owned();
    let refused = active(&studio, &signed, &bad, &json!({ "active": true }));
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert_eq!(
        refused.body["failing_cases"][0]["differed"][0],
        "tally.lines: expected 2, got 1"
    );

    // A token cannot say "all the same": that is a person's.
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/tokens",
        Some(r#"{"name": "CI", "role": "editor"}"#),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let token = [
        format!("authorization: Bearer {}", made.body["token"].as_str().unwrap()),
        JSON.to_owned(),
    ];
    let headers: Vec<&str> = token.iter().map(String::as_str).collect();
    let by_token = http(
        &studio,
        "POST",
        &format!("/api/workflows/{bad}/active"),
        &headers,
        Some(r#"{"active": true, "confirm_failing_cases": true}"#),
    );
    assert_eq!(by_token.status, 409, "{}", by_token.body);
    assert!(
        by_token.body["error"]
            .as_str()
            .unwrap()
            .contains("only a person signed in to the studio"),
        "{}",
        by_token.body
    );
    // Nor can a push turn it on: the whole push is refused.
    let push = json!({ "workflows": [{ "file": "orders-three.yaml", "on": true, "definition": {
        "name": "Orders three", "format": 2, "trigger": "manual", "sample": { "lines": [1] },
        "cases": [{ "name": "one-line", "expect": { "steps": { "tally": { "lines": 2 } } } }],
        "steps": [{ "name": "tally", "set": { "lines": "{{ length(value.lines) }}" } }] } }] });
    let pushed = http(
        &studio,
        "POST",
        "/api/cicd/push",
        &headers,
        Some(&push.to_string()),
    );
    assert_eq!(pushed.status, 422, "{}", pushed.body);
    assert!(
        pushed.body["error"]
            .as_str()
            .unwrap()
            .contains("1 of its 1 kept cases fails (one-line: tally.lines: expected 2, got 1)"),
        "{}",
        pushed.body
    );

    // A workflow that is not saved at all is tried the same way: a test run, and its cases, with nothing kept.
    let draft = json!({ "definition": orders(4), "cases": true }).to_string();
    let tried = call(&studio, &signed, "POST", "/api/test", Some(&draft));
    assert_eq!(tried.status, 200, "{}", tried.body);
    assert_eq!(tried.body["run"]["status"], "done");
    assert_eq!(
        tried.body["run"]["steps"][0]["result"]["lines"], 3,
        "on its own sample"
    );
    assert_eq!(tried.body["cases"]["failed"], 1);
    assert_eq!(
        tried.body["cases"]["cases"][0]["differed"][0],
        "tally.lines: expected 4, got 3"
    );
    let with_input = json!({ "definition": orders(3), "input": { "lines": [1] } }).to_string();
    let tried = call(&studio, &signed, "POST", "/api/test", Some(&with_input));
    assert_eq!(tried.body["run"]["steps"][0]["result"]["lines"], 1);
    assert!(tried.body.get("cases").is_none());
    let wrong = call(
        &studio,
        &signed,
        "POST",
        "/api/test",
        Some(r#"{"definition": {"name": "A", "steps": [{"nope": {}}]}}"#),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    let listed = call(&studio, &signed, "GET", "/api/workflows", None);
    assert_eq!(
        listed.body["workflows"].as_array().unwrap().len(),
        2,
        "nothing was saved by trying"
    );

    // The person turns it on all the same; turning off never asks.
    let on = active(
        &studio,
        &signed,
        &bad,
        &json!({ "active": true, "confirm_failing_cases": true }),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    assert_eq!(on.body["active"], true);
    assert_eq!(
        active(&studio, &signed, &bad, &json!({ "active": false })).status,
        200
    );
    stop(running);
}
