// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A field the workflow reads that went missing or changed kind is caught on the first run after the change: a
//! workflow reads `amount` from a bank feed at a local address, totals it and writes it; then the feed renames the
//! field. Nothing is said while the shape is learned, nor for a field that was missing in some run from the start,
//! nor for one a formula only asks about; what is kept is names and kinds; a test run keeps nothing; accepting a
//! change starts the learning again.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::shape_change::{SETTLE, accept, kept_under, shown};
use openduct_flow::tables::{MemoryTables, Tables};
use openduct_flow::{DryRun, Event, Live, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

/// A bank feed at a local address: what a GET answers is set between runs, and each POST is counted.
struct Feed {
    address: String,
    answer: Arc<Mutex<Json>>,
    written: Arc<AtomicUsize>,
}

fn feed() -> Feed {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/feed", listener.local_addr().unwrap());
    let answer = Arc::new(Mutex::new(json!({})));
    let written = Arc::new(AtomicUsize::new(0));
    let (answering, counting) = (Arc::clone(&answer), Arc::clone(&written));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut first, mut length) = (String::new(), 0_usize);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                if first.is_empty() {
                    first.clone_from(&line);
                }
                if let Some(n) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap_or(0);
                }
            }
            let mut sent = vec![0; length];
            let _ = reader.read_exact(&mut sent);
            if first.starts_with("POST") {
                counting.fetch_add(1, Ordering::SeqCst);
            }
            let body = answering.lock().unwrap().to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    Feed {
        address,
        answer,
        written,
    }
}

impl Feed {
    fn answers(&self, body: Json) {
        *self.answer.lock().unwrap() = body;
    }

    fn writes(&self) -> usize {
        self.written.load(Ordering::SeqCst)
    }
}

/// Reads the feed, totals what it read, writes the total. `settings` are the workflow's own, written at its top.
fn bank(address: &str, settings: &str) -> Workflow {
    Workflow::parse(&format!(
        r#"
name: bank feed
format: 2
{settings}
steps:
  - name: bank
    http: {{ method: GET, url: "{address}" }}
  - name: total
    set: {{ sum: "{{{{ steps.bank.body.amount * 2 }}}}" }}
  - name: write
    http: {{ method: POST, url: "{address}", json: {{ total: "{{{{ steps.total.sum }}}}" }} }}
"#
    ))
    .unwrap_or_else(|e| panic!("{e}"))
}

fn live(tables: &Arc<MemoryTables>) -> Live {
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_tables(Arc::clone(tables) as Arc<dyn Tables>)
}

fn go(workflow: &Workflow, effects: &dyn openduct_flow::Effects) -> RunRecord {
    let event = Event {
        value: Value::from_json(&json!({})),
        details: Value::from_json(&json!({ "trigger": "manual" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(workflow, &event, effects))
}

fn state(tables: &Arc<MemoryTables>, workflow: &Workflow) -> Json {
    let state = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(tables.state(&kept_under(&workflow.id)))
        .unwrap();
    serde_json::from_str(&Value::record((*state).clone()).to_json()).unwrap()
}

/// `runs` runs that end well, the feed answering `body`.
fn learn(feed: &Feed, workflow: &Workflow, effects: &dyn openduct_flow::Effects, body: &Json, runs: u32) {
    feed.answers(body.clone());
    for n in 1..=runs {
        let record = go(workflow, effects);
        assert_eq!(record.outcome, Outcome::Done, "run {n}: {}", record.to_json());
        assert!(!record.changed(), "run {n}: {}", record.to_json());
    }
}

#[test]
fn a_field_gone_after_learning_stops_the_run_before_the_write() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    let workflow = bank(&feed.address, "");
    let effects = live(&tables);
    learn(
        &feed,
        &workflow,
        &effects,
        &json!({ "amount": 120.5, "date": "2026-12-01" }),
        SETTLE + 1,
    );
    assert_eq!(feed.writes(), 6);
    // The feed renames the field: nothing fails there, and the old name reads as null.
    feed.answers(json!({ "amount_eur": 120.5, "date": "2026-12-02" }));
    let record = go(&workflow, &effects);
    let Outcome::Failed { at, error } = &record.outcome else {
        panic!("{}", record.to_json());
    };
    assert_eq!(at, "bank");
    assert!(
        error.starts_with(
            "Step `bank`: `body.amount` is not in its answer any more. It was there in every run since 2"
        ),
        "{error}"
    );
    assert!(
        error.ends_with("`total` reads it. The run stopped before `write`."),
        "{error}"
    );
    // Nothing after the step ran: the total was not worked out, and nothing was written.
    assert_eq!(feed.writes(), 6);
    assert!(
        record.steps.iter().all(|s| s.name == "bank"),
        "{}",
        record.to_json()
    );
    let shown = record.to_json();
    assert_eq!(shown["changed"], true);
    let change = &shown["steps"][0]["shape_change"];
    assert_eq!(change["says"], json!(error));
    assert_eq!(change["then"], "stop");
    assert_eq!(
        change["changes"][0],
        json!({ "path": "body.amount", "what": "gone", "was": "number", "now": "absent",
                "since": change["changes"][0]["since"], "read_by": ["total"], "beside": ["amount_eur", "date"] })
    );
    // It is said again on the next run: a change is not learned.
    assert!(matches!(go(&workflow, &effects).outcome, Outcome::Failed { .. }));
    assert_eq!(feed.writes(), 6);
}

#[test]
fn nothing_is_said_while_the_shape_is_learned() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    let workflow = bank(&feed.address, "");
    let effects = live(&tables);
    learn(&feed, &workflow, &effects, &json!({ "amount": 3 }), SETTLE - 1);
    // One run short of settled: the field going away is no change, and from then on it was never always there.
    feed.answers(json!({ "amount_eur": 3 }));
    let record = go(&workflow, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(!record.changed());
    learn(&feed, &workflow, &effects, &json!({ "amount": 3 }), SETTLE * 2);
    feed.answers(json!({ "amount_eur": 3 }));
    assert!(!go(&workflow, &effects).changed());
}

#[test]
fn with_note_the_run_goes_on_and_its_record_holds_the_change() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    let workflow = bank(&feed.address, "on_shape_change: note");
    let effects = live(&tables);
    learn(&feed, &workflow, &effects, &json!({ "amount": 10 }), SETTLE);
    feed.answers(json!({ "amount": null }));
    let record = go(&workflow, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(record.changed());
    assert_eq!(feed.writes(), 6);
    let shown = record.to_json();
    assert_eq!(shown["steps"][0]["shape_change"]["then"], "note");
    let says = shown["steps"][0]["shape_change"]["says"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        says.contains("`body.amount` is empty in its answer now. It was filled in in every run"),
        "{says}"
    );
    assert!(says.ends_with("The run went on."), "{says}");
    assert_eq!(shown["steps"][0]["error"], Json::Null);
}

#[test]
fn a_kind_that_changed_is_a_change() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    let workflow = bank(&feed.address, "");
    let effects = live(&tables);
    learn(&feed, &workflow, &effects, &json!({ "amount": 1234 }), SETTLE);
    feed.answers(json!({ "amount": "1,234.00" }));
    let record = go(&workflow, &effects);
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{}", record.to_json());
    };
    assert!(
        error.contains("`body.amount` is text now. It was a number in every run"),
        "{error}"
    );
    assert_eq!(
        record.to_json()["steps"][0]["shape_change"]["changes"][0]["what"],
        "kind"
    );
}

#[test]
fn a_step_can_say_what_happens_and_off_says_nothing() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    // The workflow notes; the step that reads the bank stops.
    let noted = bank(&feed.address, "on_shape_change: note");
    let text = format!(
        "name: bank feed\nformat: 2\non_shape_change: note\nsteps:\n  - name: bank\n    http: {{ method: GET, url: \"{}\" }}\n    \
         on_shape_change: stop\n  - name: total\n    set: {{ sum: \"{{{{ steps.bank.body.amount }}}}\" }}\n",
        feed.address
    );
    let stops = Workflow::parse(&text).unwrap();
    let effects = live(&tables);
    learn(&feed, &noted, &effects, &json!({ "amount": 1 }), SETTLE);
    feed.answers(json!({}));
    assert!(matches!(go(&stops, &effects).outcome, Outcome::Failed { .. }));
    let off = bank(&feed.address, "on_shape_change: off");
    let record = go(&off, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(!record.changed());
    assert!(
        Workflow::parse(&text.replace("on_shape_change: stop", "on_shape_change: maybe"))
            .unwrap_err()
            .contains("stop, note or off")
    );
}

#[test]
fn a_field_a_formula_only_asks_about_is_never_a_change() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    // Expressions as written before formulas: `has()` asks whether the field is there.
    let workflow = Workflow::parse(&format!(
        "name: asks\nsteps:\n  - name: bank\n    http: {{ method: GET, url: \"{}\" }}\n  - name: total\n    set:\n      \
         sum: \"has(steps.bank.body.amount) ? 1 : 0\"\n      day: steps.bank.body.date\n",
        feed.address
    ))
    .unwrap();
    let effects = live(&tables);
    learn(
        &feed,
        &workflow,
        &effects,
        &json!({ "amount": 5, "date": "2026-12-01" }),
        SETTLE,
    );
    feed.answers(json!({ "date": "2026-12-02" }));
    let record = go(&workflow, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert!(!record.changed());
    // Only the path that is read is kept.
    let kept = state(&tables, &workflow);
    assert_eq!(
        kept["bank"].as_object().unwrap().keys().collect::<Vec<_>>(),
        ["body.date"]
    );
}

#[test]
fn only_names_and_kinds_are_kept_and_accepting_starts_again() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    let workflow = bank(&feed.address, "");
    let effects = live(&tables);
    learn(
        &feed,
        &workflow,
        &effects,
        &json!({ "amount": 987_654, "iban": "DE00 0000" }),
        SETTLE,
    );
    let kept = state(&tables, &workflow);
    // Names the workflow's own text writes, and their kinds: no value, and no name from the answer.
    let text = kept.to_string();
    assert!(
        !text.contains("987654") && !text.contains("iban") && !text.contains("DE00"),
        "{text}"
    );
    assert_eq!(kept["bank"]["body.amount"]["kind"], "number");
    assert_eq!(kept["bank"]["body.amount"]["runs"], SETTLE);
    assert_eq!(kept["total"]["sum"]["kind"], "number");
    // Settled: a run that finds everything as it was writes nothing more.
    learn(&feed, &workflow, &effects, &json!({ "amount": 1 }), 3);
    assert_eq!(state(&tables, &workflow), kept);
    // Keeping it does not make the workflow one that keeps values between runs.
    assert_eq!(openduct_flow::keep_values::needs::what_keeps(&workflow), None);

    feed.answers(json!({ "amount_eur": 5 }));
    assert!(matches!(go(&workflow, &effects).outcome, Outcome::Failed { .. }));
    // Accepted: what was kept of the step is taken away, and its shape is learned again.
    let renamed = Workflow::parse(
        &format!(
            "name: bank feed\nformat: 2\nsteps:\n  - name: bank\n    http: {{ method: GET, url: \"{0}\" }}\n  - name: total\n    \
             set: {{ sum: \"{{{{ steps.bank.body.amount_eur * 2 }}}}\" }}\n  - name: write\n    http: {{ method: POST, url: \"{0}\", \
             json: {{ total: \"{{{{ steps.total.sum }}}}\" }} }}\n",
            feed.address
        ),
    )
    .unwrap();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(tables.change_state(
        &kept_under(&workflow.id),
        Box::new(|current| Ok((accept(current, Some("bank")), Value::Null))),
    ))
    .unwrap();
    let after = state(&tables, &workflow);
    assert!(
        after.get("bank").is_none() && after.get("total").is_some(),
        "{after}"
    );
    let record = go(&renamed, &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let now = rt.block_on(tables.state(&kept_under(&workflow.id))).unwrap();
    // The workflow's own state holds nothing of it.
    assert!(rt.block_on(tables.state(&workflow.id)).unwrap().is_empty());
    assert_eq!(
        shown(&now)["bank"][0],
        json!({ "path": "body.amount_eur", "kind": "number",
        "since": shown(&now)["bank"][0]["since"], "settled": false, "sometimes_missing": false })
    );
}

#[test]
fn a_test_run_compares_and_keeps_nothing() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    let workflow = bank(&feed.address, "");
    let test_run = DryRun {
        tables: Some(Arc::clone(&tables) as Arc<dyn Tables>),
        ..DryRun::default()
    };
    feed.answers(json!({ "amount": 1 }));
    for _ in 0..SETTLE + 2 {
        go(&workflow, &test_run);
    }
    assert_eq!(state(&tables, &workflow), json!({}));
    assert_eq!(feed.writes(), 0);
}

#[test]
fn two_runs_at_once_are_each_counted_once() {
    let (feed, tables) = (feed(), Arc::new(MemoryTables::new()));
    let workflow = bank(&feed.address, "");
    let effects = live(&tables);
    feed.answers(json!({ "amount": 1 }));
    let event = Event {
        value: Value::from_json(&json!({})),
        details: Value::from_json(&json!({ "trigger": "manual" })),
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let (a, b, c) = tokio::join!(
            run(&workflow, &event, &effects),
            run(&workflow, &event, &effects),
            run(&workflow, &event, &effects)
        );
        for record in [a, b, c] {
            assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
        }
    });
    assert_eq!(state(&tables, &workflow)["bank"]["body.amount"]["runs"], 3);
}
