// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `compare` step against last time, run after run over a page whose brands change between runs: the first run
//! keeps the list quietly, the next ones are told what changed field by field, what is new, what is gone and what
//! could not be read - kept with the workflow's state, or in a data table. A test run reads what is kept and keeps
//! nothing; settings that do not go together are refused.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::tables::{Column, ColumnType, MemoryTables, Tables};
use openduct_flow::{DryRun, Event, Live, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

/// A page of brands at a local address: what it answers is set between runs.
fn page() -> (String, Arc<Mutex<Json>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/brands", listener.local_addr().unwrap());
    let answer = Arc::new(Mutex::new(json!({})));
    let answering = Arc::clone(&answer);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
            }
            let body = answering.lock().unwrap().to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, answer)
}

fn workflow(address: &str, keep: &str) -> Workflow {
    Workflow::parse(&format!(
        r#"
name: brand drift
format: 2
steps:
  - name: read
    http: {{ method: GET, url: "{address}" }}
  - name: drift
    compare:
      a: "{{{{ steps.read.body.sites }}}}"
      against: last_time
      on: site
      ignore: [checked_at]
      rules:
        palette: set
        primary_colour: {{ as: colour, within: 3 }}
        logo_url: url
      failed: "{{{{ item.error != null }}}}"
      keep: {keep}
      gone_after: 2
"#
    ))
    .unwrap_or_else(|e| panic!("{e}"))
}

fn site(name: &str, colour: &str, font: &str, logo: &str) -> Json {
    json!({ "site": name, "brand_name": name, "primary_colour": colour, "heading_font": font,
            "palette": ["#ffffff", colour], "logo_url": logo, "checked_at": "now", "error": null })
}

fn go(workflow: &Workflow, n: u32, effects: &dyn openduct_flow::Effects) -> RunRecord {
    let event = Event {
        value: Value::from_json(&json!({})),
        details: Value::from_json(
            &json!({ "trigger": "schedule", "at": format!("2026-12-{n:02}T09:00:00Z") }),
        ),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(workflow, &event, effects))
}

fn drift(record: &RunRecord) -> Json {
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let step = record.steps.iter().find(|s| s.name == "drift").unwrap();
    serde_json::from_str(&step.result.to_json()).unwrap()
}

/// The same days told the same, wherever the list is kept.
fn days(keep: &str, tables: &Arc<MemoryTables>) {
    let (address, answer) = page();
    let workflow = workflow(&address, keep);
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_tables(Arc::clone(tables) as Arc<dyn Tables>);
    let set = |sites: Vec<Json>| *answer.lock().unwrap() = json!({ "sites": sites });
    set(vec![
        site("acme.com", "#0B5FBF", "Inter", "https://acme.com/logo.png?v=1"),
        site("bolt.io", "#12864A", "Lato", "https://bolt.io/l.svg"),
    ]);
    let first = drift(&go(&workflow, 1, &live));
    assert_eq!(first["first_run"], true);
    assert_eq!(first["summary"], "");
    // A shade apart, the palette reordered, the logo busting its cache: nothing to tell. A new site is new.
    let mut acme = site("acme.com", "#0C5FBF", "Inter", "https://acme.com/logo.png?v=2");
    acme["palette"] = json!(["#0B5FBF", "#ffffff"]);
    set(vec![
        acme,
        site("bolt.io", "#12864A", "Lato", "https://bolt.io/l.svg"),
        site("cyan.dev", "#00FFFF", "Mono", "https://cyan.dev/c.png"),
    ]);
    let second = drift(&go(&workflow, 2, &live));
    assert_eq!(second["unchanged"], json!(["acme.com", "bolt.io"]), "{second}");
    assert_eq!(second["new"][0]["site"], "cyan.dev");
    assert_eq!(second["summary"], "New: cyan.dev.");
    // acme.com rebrands; bolt.io cannot be read; cyan.dev is missing once.
    let mut down = site("bolt.io", "", "", "");
    down["error"] = json!("timed out");
    set(vec![
        site("acme.com", "#1A73E8", "Roboto", "https://acme.com/logo-2.png"),
        down,
    ]);
    let third = drift(&go(&workflow, 3, &live));
    let changes = &third["changed"][0]["changes"];
    assert_eq!(
        changes[0],
        json!({"field": "primary_colour", "before": "#0B5FBF", "after": "#1A73E8"})
    );
    assert_eq!(
        changes[1],
        json!({"field": "heading_font", "before": "Inter", "after": "Roboto"})
    );
    assert_eq!(third["failed"][0]["error"], "timed out");
    assert_eq!(third["failed"][0]["last"]["heading_font"], "Lato");
    assert_eq!(third["missing"][0]["key"], "cyan.dev");
    assert_eq!(
        third["counts"],
        json!({"new": 0, "changed": 1, "unchanged": 0, "missing": 1, "gone": 0, "failed": 1})
    );
    // The same day again, as after a crash: told the same.
    let again = drift(&go(&workflow, 3, &live));
    assert_eq!(again["changed"], third["changed"]);
    assert_eq!(again["missing"], third["missing"]);
    // cyan.dev missing twice is gone; bolt.io is back as it was.
    set(vec![
        site("acme.com", "#1A73E8", "Roboto", "https://acme.com/logo-2.png"),
        site("bolt.io", "#12864A", "Lato", "https://bolt.io/l.svg"),
    ]);
    let fourth = drift(&go(&workflow, 4, &live));
    assert_eq!(fourth["gone"][0]["site"], "cyan.dev");
    assert_eq!(fourth["unchanged"], json!(["acme.com", "bolt.io"]));
    // A test run reads what is kept, keeps nothing, and says so.
    set(vec![site(
        "acme.com",
        "#000000",
        "Roboto",
        "https://acme.com/logo-2.png",
    )]);
    let test_run = DryRun {
        tables: Some(Arc::clone(tables) as Arc<dyn Tables>),
        ..DryRun::default()
    };
    let tried = go(&workflow, 5, &test_run);
    let said = tried.to_json().to_string();
    assert!(said.contains("a test run or a preview keeps nothing"), "{said}");
    let fifth = drift(&go(&workflow, 5, &live));
    assert_eq!(fifth["changed"][0]["changes"][0]["before"], "#1A73E8", "{fifth}");
}

#[test]
fn kept_with_the_workflow_s_state_each_run_is_told_what_changed_since_the_last() {
    let tables = Arc::new(MemoryTables::new());
    days("{ in: state, history: 5 }", &tables);
}

#[test]
fn kept_in_a_data_table_each_item_has_its_row() {
    let tables = Arc::new(MemoryTables::new());
    tables
        .create(
            "brand_snapshots",
            vec![
                Column {
                    name: "key".to_owned(),
                    kind: ColumnType::Text,
                },
                Column {
                    name: "snapshot".to_owned(),
                    kind: ColumnType::Json,
                },
            ],
        )
        .unwrap();
    days("{ table: brand_snapshots, history: 30 }", &tables);
    let rows = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(tables.read("brand_snapshots"))
        .unwrap()
        .shown();
    let keys: Vec<String> = rows
        .iter()
        .map(|r| Value::to_text(&record_field(r, "key")))
        .collect();
    assert_eq!(keys, ["acme.com", "bolt.io"], "cyan.dev's row is gone");
    let acme: Json = serde_json::from_str(&record_field(&rows[0], "snapshot").to_json()).unwrap();
    assert_eq!(acme["item"]["primary_colour"], "#000000");
    assert_eq!(acme["history"].as_array().unwrap().len(), 2);
    assert!(
        acme["item"].get("checked_at").is_none(),
        "an ignored field is not kept"
    );
}

fn record_field(row: &Value, name: &str) -> Value {
    match row {
        Value::Record(r) => r.get(name).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

#[test]
fn a_table_without_its_columns_or_not_made_is_refused_saying_what_it_needs() {
    let tables = Arc::new(MemoryTables::new());
    tables
        .create(
            "notes",
            vec![Column {
                name: "text".to_owned(),
                kind: ColumnType::Text,
            }],
        )
        .unwrap();
    let (address, answer) = page();
    *answer.lock().unwrap() = json!({ "sites": [site("acme.com", "#0B5FBF", "Inter", "")] });
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_tables(Arc::clone(&tables) as Arc<dyn Tables>);
    for (keep, said) in [
        (
            "{ table: notes }",
            "notes: a table with the columns key (text) and snapshot (JSON)",
        ),
        (
            "{ table: nowhere }",
            "nowhere: no such data table - make one with the columns key (text) and snapshot (JSON)",
        ),
    ] {
        let record = go(&workflow(&address, keep), 1, &live);
        let told = record.to_json().to_string();
        assert!(told.contains(said), "{keep}: {told}");
    }
}

#[test]
fn settings_that_do_not_go_together_are_refused() {
    let read = |compare: &str| {
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: drift\n    compare: {compare}\n"
        ))
        .err()
        .unwrap_or_else(|| panic!("read: {compare}"))
    };
    for (compare, said) in [
        (
            "{ a: x, b: y, against: last_time, on: id }",
            "b: not with against: last_time",
        ),
        (
            "{ a: x, b: y, on: id, keep: { in: state } }",
            "keep: only with against: last_time",
        ),
        (
            "{ a: x, b: y, on: id, gone_after: 2 }",
            "gone_after: only with against: last_time",
        ),
        ("{ a: x, against: yesterday, on: id }", "against: last_time"),
        (
            "{ a: x, against: last_time, on: { id: sku } }",
            "on: the fields that tell items apart",
        ),
        (
            "{ a: x, against: last_time, on: id, gone_after: 0 }",
            "gone_after: how many runs in a row",
        ),
        (
            "{ a: x, against: last_time, on: id, keep: { history: 500 } }",
            "keep.history: how many earlier versions",
        ),
        (
            "{ a: x, against: last_time, on: id, keep: { table: 9x } }",
            "keep.table:",
        ),
        (
            "{ a: x, against: last_time, on: id, keep: { where: s3 } }",
            "keep.where: not one of its settings",
        ),
        (
            "{ a: x, b: y, on: id, rules: { price: money } }",
            "rules.price.as: text, number",
        ),
        (
            "{ a: x, b: y, on: id, rules: { name: { as: text, within: 2 } } }",
            "within: only for as: number or as: colour",
        ),
        (
            "{ a: x, b: y, on: id, rules: { price: { as: number, within: -1% } } }",
            "within: how far apart two numbers",
        ),
        (
            "{ a: x, b: y, on: id, rules: { c: { as: colour, within: 101 } } }",
            "within: how far apart two colours",
        ),
        (
            "{ a: x, b: y, on: id, rules: { c: { as: set, case: false } } }",
            "case: only for as: text",
        ),
        (
            "{ a: x, b: y, on: id, ignore: ['a..b'] }",
            "ignore: \"a..b\" is not a field",
        ),
        ("{ a: x, on: id }", "b: a list of records"),
    ] {
        let refused = read(compare);
        assert!(refused.contains(said), "{compare}: {refused}");
    }
    // Two lists still read as before, with rules; last time with all its settings.
    for fine in [
        "{ a: x, b: y, on: id, rules: { price: { as: number, within: 1% }, name: { as: text, case: false } } }",
        "{ a: x, against: last_time, on: [site, page], failed: '{{ item.error != null }}', report_first: true, keep: { table: snaps, history: 0 }, gone_after: 3 }",
    ] {
        Workflow::parse(&format!(
            "name: t\nformat: 2\nsteps:\n  - name: drift\n    compare: {fine}\n"
        ))
        .unwrap_or_else(|e| panic!("{fine}: {e}"));
    }
}
