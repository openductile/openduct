// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start`: a workflow's goal. Each run that ends well says whether it met the goal, in numbers and one
//! sentence; a run that missed is not failed, and is sent to the workflow `on_missed` names; the workflow's metrics
//! count the runs that met and missed, by day. Keeping nothing, the measured numbers are kept with the run's outline
//! and no value of the record is.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::path::{Path, PathBuf};
use std::time::Duration;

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

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A month's invoices counted, held to "at least 95% paid in full".
fn month_end(on_missed: Option<&str>) -> Value {
    let mut goal = json!({
        "what": "Every invoice of the month is paid in full",
        "measure": "{{ steps.tally.paid }}",
        "of": "{{ steps.tally.invoices }}",
        "target": "at least 95%",
        "unit": "invoices paid in full",
    });
    if let Some(to) = on_missed {
        goal["on_missed"] = json!(to);
    }
    json!({ "name": "Month end", "format": 2, "trigger": { "webhook": {} }, "goal": goal, "steps": [
        { "name": "tally", "set": { "paid": "{{ value.paid }}", "invoices": "{{ value.invoices }}", "clerk": "{{ value.clerk }}" } },
    ] })
}

fn post(studio: &str, hook: &str, paid: u64, invoices: u64, clerk: &str) {
    let body = json!({ "paid": paid, "invoices": invoices, "clerk": clerk }).to_string();
    let sent = http(studio, "POST", hook, &[JSON], Some(&body));
    assert_eq!(sent.status, 202, "{}", sent.body);
}

#[test]
fn a_run_says_whether_it_met_its_goal_a_miss_is_sent_on_and_the_metrics_count_both() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);

    // The workflow that hears of a missed goal: the one that looks after failures.
    let finance = make(
        &studio,
        &signed,
        &json!({ "name": "Tell finance", "format": 2, "trigger": { "failed": {} }, "steps": [
            { "name": "said", "set": { "from": "{{ trigger.name }}", "step": "{{ trigger.step }}", "why": "{{ trigger.error }}",
                "status": "{{ trigger.goal.status }}", "paid": "{{ trigger.goal.value }}" } },
        ] }),
    );
    assert_eq!(finance.status, 201, "{}", finance.body);
    let finance = finance.body["id"].as_str().unwrap().to_owned();
    turn_on(&studio, &signed, &finance);

    // Only a workflow of the workspace started by the runs sent to it may be named.
    let other = make(
        &studio,
        &signed,
        &json!({ "name": "Other", "trigger": "manual", "steps": [{ "set": { "a": "1" } }] }),
    );
    let other = other.body["id"].as_str().unwrap().to_owned();
    let refused = make(&studio, &signed, &month_end(Some(&other)));
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert!(
        refused
            .body
            .to_string()
            .contains("goal.on_missed: Other is not started by failed runs"),
        "{}",
        refused.body
    );
    // A goal that does not read is refused in plain words.
    let mut wrong = month_end(None);
    wrong["goal"]["target"] = json!("mostly");
    let refused = make(&studio, &signed, &wrong);
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert!(
        refused
            .body
            .to_string()
            .contains("write at least, at most or exactly"),
        "{}",
        refused.body
    );

    let made = make(&studio, &signed, &month_end(Some(&finance)));
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    turn_on(&studio, &signed, &id);
    let hook = made.body["hook"].as_str().unwrap().to_owned();
    post(&studio, &hook, 412, 415, "ana");
    until(60, "the first run", || runs(&studio, &signed, &id).len() == 1);
    post(&studio, &hook, 300, 415, "sam");
    until(60, "two runs of Month end", || {
        runs(&studio, &signed, &id).len() == 2
    });

    let shown = runs(&studio, &signed, &id);
    let (missed, met) = (&shown[0], &shown[1]);
    assert_eq!(met["status"], "done");
    assert_eq!(met["goal"]["status"], "met", "{met}");
    assert_eq!(
        met["goal"]["says"],
        "412 of 415 invoices paid in full (99.3%) - target at least 95%: met"
    );
    // A missed goal is said, and the run is not failed: nothing is set aside to run again.
    assert_eq!(missed["status"], "done", "{missed}");
    assert_eq!(
        missed["goal"]["says"],
        "300 of 415 invoices paid in full (72.3%) - target at least 95%: missed"
    );
    let aside = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/failed"),
        None,
    );
    assert_eq!(aside.body["failed"], json!([]), "{}", aside.body);
    // Every workflow's runs say it too.
    let all = call(&studio, &signed, "GET", "/api/runs", None);
    assert!(
        all.body.to_string().contains("target at least 95%: missed"),
        "{}",
        all.body
    );

    // The miss went to the workflow that looks after it, with the numbers.
    until(60, "the miss sent on", || {
        !runs(&studio, &signed, &finance).is_empty()
    });
    let handled = runs(&studio, &signed, &finance);
    assert_eq!(handled.len(), 1, "only the run that missed: {handled:?}");
    let said = &handled[0]["steps"][0]["result"];
    assert_eq!(said["from"], "Month end");
    assert_eq!(said["step"], "goal");
    assert_eq!(
        said["why"],
        "goal missed: 300 of 415 invoices paid in full (72.3%) - target at least 95%: missed"
    );
    assert_eq!(said["status"], "missed");
    assert_eq!(said["paid"], 300);

    // The workflow's metrics: runs that met and missed, in all and by day.
    let metrics = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/metrics"),
        None,
    );
    let goal = &metrics.body["metrics"]["goal"];
    assert_eq!(
        (goal["met"].as_u64(), goal["missed"].as_u64()),
        (Some(1), Some(1)),
        "{goal}"
    );
    assert_eq!(goal["met_percent"], 50.0);
    assert_eq!(goal["target"], "at least 95%");
    assert_eq!(goal["by_day"][0]["met"], 1);
    assert_eq!(goal["by_day"][0]["value"], 712.0);
    assert_eq!(goal["by_day"][0]["of"], 830.0);
    // A workflow with no goal says none.
    let theirs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{finance}/metrics"),
        None,
    );
    assert_eq!(theirs.body["metrics"]["goal"], Value::Null);
    stop(running);
}

/// Every file under `dir` that holds `text`.
fn holding(dir: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut todo: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(at) = todo.pop() {
        for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if std::fs::read(&path)
                .unwrap_or_default()
                .windows(text.len())
                .any(|w| w == text.as_bytes())
            {
                found.push(path.strip_prefix(dir).unwrap().display().to_string());
            }
        }
    }
    found
}

#[test]
fn keeping_nothing_the_measured_numbers_are_kept_and_no_value_of_the_record_is() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[
            ("OPENDUCT_KEEP_VALUES", "none"),
            ("OPENDUCT_TRIM_EVERY_SECS", "1"),
            ("RUST_LOG", "warn"),
        ],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let made = make(&studio, &signed, &month_end(None));
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    turn_on(&studio, &signed, &id);
    let hook = made.body["hook"].as_str().unwrap().to_owned();
    post(&studio, &hook, 412, 415, "clerk-ana-7781");
    until(60, "the run", || runs(&studio, &signed, &id).len() == 1);
    let run = &runs(&studio, &signed, &id)[0];
    assert_eq!(run["kept"], "nothing", "{run}");
    assert_eq!(run["event"], Value::Null);
    assert_eq!(run["steps"][0]["result"], Value::Null);
    assert_eq!(run["goal"]["status"], "met", "{run}");
    assert_eq!(
        (run["goal"]["value"].as_u64(), run["goal"]["of"].as_u64()),
        (Some(412), Some(415))
    );
    assert_eq!(
        run["goal"]["says"],
        "412 of 415 invoices paid in full (99.3%) - target at least 95%: met"
    );
    let metrics = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/metrics"),
        None,
    );
    assert_eq!(metrics.body["metrics"]["goal"]["met"], 1, "{}", metrics.body);
    // The record's own value is nowhere on the disk once the event is taken away.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    loop {
        let found = holding(data.path(), "clerk-ana-7781");
        if found.is_empty() {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "still in {found:?}");
        std::thread::sleep(Duration::from_millis(250));
    }
    stop(running);
}
