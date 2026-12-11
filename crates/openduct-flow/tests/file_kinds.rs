// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! More kinds of file, in workflows: rows made into ODS and XLS spreadsheets and read back, events into a calendar,
//! text into an RTF document; Word and RTF documents another program wrote read as it shows them; and what cannot be
//! written said before a run.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use base64::Engine as _;
use openduct_expr::Value;
use openduct_flow::{DryRun, Event, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

/// Made by a word processor from a made-up order.
const DOCX: &[u8] = include_bytes!("fixtures/order.docx");
const RTF: &[u8] = include_bytes!("fixtures/order.rtf");

fn go(workflow: &str, value: Json) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&value),
        details: Value::Null,
    };
    let record = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, &DryRun::default()));
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    record
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

#[test]
fn rows_made_into_spreadsheets_and_a_calendar_read_back_as_they_were() {
    let workflow = r#"
name: files
format: 2
steps:
  - name: ods
    convert: { format: ods, rows: "{{ value.orders }}", sheet: Orders }
  - name: xls
    convert: { format: xls, rows: "{{ value.orders }}", name: orders.xls }
  - name: calendar
    convert: { format: ics, rows: "{{ value.visits }}", name: visits.ics }
  - name: letter
    convert: { format: rtf, text: "{{ \"Dear \" & value.name & \",\n\nyour order {A-1} ships.\" }}" }
  - name: ods_rows
    extract_file: { file: "{{ steps.ods }}" }
  - name: xls_rows
    extract_file: { file: "{{ steps.xls }}" }
  - name: visits
    extract_file: { file: "{{ steps.calendar }}" }
  - name: letter_text
    extract_file: { file: "{{ steps.letter }}" }
"#;
    let orders = json!([
        { "id": "A-1", "total": 37.5, "paid": true, "note": "Grüße, 東京" },
        { "id": "A-2", "total": 1999.99, "paid": false, "note": "two\nlines" },
    ]);
    let visits = json!([
        { "summary": "Fit the kitchen", "start": "2026-12-08T09:00:00", "end": "2026-12-08T12:00:00",
          "timezone": "Europe/Berlin", "location": "12 Example Street", "attendees": ["ada@example.com"] },
        { "summary": "Closed", "start": "2026-12-24" },
    ]);
    let record = go(
        workflow,
        json!({ "orders": orders, "visits": visits, "name": "Ada" }),
    );
    let ods = result(&record, "ods");
    assert_eq!(ods["type"], "application/vnd.oasis.opendocument.spreadsheet");
    assert_eq!(ods["name"], "ods.ods");
    assert_eq!(result(&record, "xls")["type"], "application/vnd.ms-excel");
    for step in ["ods_rows", "xls_rows"] {
        let read = result(&record, step);
        assert_eq!(read["rows"], orders, "{step}: {read}");
        // The columns in the order the rows' fields arrived in.
        assert_eq!(read["columns"], json!(["id", "total", "paid", "note"]));
    }
    assert_eq!(result(&record, "ods_rows")["sheet"], "Orders");
    assert_eq!(result(&record, "calendar")["type"], "text/calendar");
    let read = result(&record, "visits");
    assert_eq!(read["count"], 2);
    assert_eq!(read["events"][0]["summary"], "Fit the kitchen");
    assert_eq!(read["events"][0]["start"], "2026-12-08T08:00:00Z");
    assert_eq!(read["events"][0]["end"], "2026-12-08T11:00:00Z");
    assert_eq!(read["events"][0]["attendees"][0]["email"], "ada@example.com");
    assert_eq!(read["events"][1]["all_day"], true);
    assert_eq!(read["events"][1]["end"], "2026-12-25");
    assert_eq!(result(&record, "letter")["type"], "application/rtf");
    assert_eq!(
        result(&record, "letter_text")["text"],
        "Dear Ada,\n\nyour order {A-1} ships."
    );
}

#[test]
fn word_and_rtf_documents_another_program_wrote_read_as_it_shows_them() {
    let workflow = r#"
name: documents
format: 2
steps:
  - name: word
    convert: { format: base64, base64: "{{ value.docx }}", name: order.docx }
  - name: rich
    convert: { format: base64, base64: "{{ value.rtf }}", name: order.rtf }
  - name: word_text
    extract_file: { file: "{{ steps.word }}" }
  - name: rich_text
    extract_file: { file: "{{ steps.rich }}", format: rtf }
"#;
    let encode = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
    let record = go(workflow, json!({ "docx": encode(DOCX), "rtf": encode(RTF) }));
    let word = result(&record, "word_text");
    let text = word["text"].as_str().unwrap();
    for part in [
        "Order A-1042\n",
        "Your order of 3 mugs (€12.50 each) ships on Friday — “soon”.\nQuestions: help@shop.example\n",
        // This program writes a table's cells as paragraphs of their own.
        "Item\nQty\nPrice\nMug\n3\n12.50\nTea, green\n1\n4.20\n",
        "\t•\tGrüße aus Köln, 東京",
        "Total: 41.70",
    ] {
        assert!(text.contains(part), "{part:?} in {text:?}");
    }
    let rich = result(&record, "rich_text")["text"].as_str().unwrap().to_owned();
    for part in [
        "Order A-1042\n",
        "Your order of 3 mugs (€12.50 each) ships on Friday — “soon”.\nQuestions: help@shop.example",
        "Item\tQty\tPrice\nMug\t3\t12.50\nTea, green\t1\t4.20",
        "Grüße aus Köln, 東京",
        "Total: 41.70",
    ] {
        assert!(rich.contains(part), "{part:?} in {rich:?}");
    }
    assert!(!rich.contains("Times"), "fonts are not text: {rich:?}");
}

#[test]
fn a_pdf_written_from_text_or_rows_reads_back_as_it_was_written() {
    let workflow = r##"
name: files
format: 2
steps:
  - name: invoice
    convert:
      format: pdf
      name: "{{ \"invoice-\" & value.id & \".pdf\" }}"
      text: "{{ \"# Invoice \" & value.id & \"\n\nFor **\" & value.name & \"**\n\n| Item | Price |\n|---|---:|\n| Boxes | € 20.00 |\n\nTotal: € 20.00\" }}"
  - name: list
    convert: { format: pdf, rows: "{{ value.orders }}" }
  - name: invoice_text
    extract_file: { file: "{{ steps.invoice }}" }
  - name: list_text
    extract_file: { file: "{{ steps.list }}" }
"##;
    let orders = json!([
        { "id": "A-1", "total": 37.5, "note": "Grüße" },
        { "id": "A-2", "total": 1999.99, "note": "two" },
    ]);
    let record = go(
        workflow,
        json!({ "id": "A-7", "name": "Café Rouge", "orders": orders }),
    );
    let invoice = result(&record, "invoice");
    assert_eq!(invoice["type"], "application/pdf");
    assert_eq!(invoice["name"], "invoice-A-7.pdf");
    let text = result(&record, "invoice_text")["text"]
        .as_str()
        .unwrap()
        .to_owned();
    for wanted in [
        "Invoice A-7",
        "For Café Rouge",
        "Item",
        "Price",
        "Boxes",
        "€ 20.00",
        "Total: € 20.00",
    ] {
        assert!(text.contains(wanted), "{wanted:?} not in {text:?}");
    }
    assert_eq!(result(&record, "list")["name"], "list.pdf");
    let text = result(&record, "list_text")["text"].as_str().unwrap().to_owned();
    for wanted in ["id", "total", "note", "A-1", "37.5", "Grüße", "A-2", "1999.99"] {
        assert!(text.contains(wanted), "{wanted:?} not in {text:?}");
    }
}

#[test]
fn what_cannot_be_written_or_read_is_said_before_a_run() {
    let wrong = |text: &str| Workflow::parse(text).unwrap_err();
    let docx = wrong("name: x\nsteps:\n  - convert: { format: docx, text: x }\n");
    assert!(
        docx.contains("csv, json, xlsx, xls, ods, text, html, pdf, rtf, ics or base64 - not \"docx\""),
        "{docx}"
    );
    assert!(wrong("name: x\nsteps:\n  - convert: { format: ics, text: x }\n").contains("is made of rows"));
    assert!(
        wrong("name: x\nsteps:\n  - convert: { format: rtf, rows: value.r }\n").contains("is made of text")
    );
    assert!(
        wrong("name: x\nsteps:\n  - convert: { format: pdf, data: value.r }\n")
            .contains("a pdf file is made of text or rows")
    );
    assert!(
        wrong("name: x\nsteps:\n  - extract_file: { file: value.f, format: doc }\n")
            .contains("auto, csv, json, xlsx, xls, ods, text, html, pdf, docx, rtf, ics or base64")
    );
    // A calendar's event without a start fails its step, saying which.
    let workflow = Workflow::parse(
        "name: x\nformat: 2\nsteps:\n  - name: cal\n    convert: { format: ics, rows: \"{{ value.e }}\" }\n",
    )
    .unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "e": [{ "start": "2026-12-04" }, { "summary": "when?" }] })),
        details: Value::Null,
    };
    let record = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, &DryRun::default()));
    assert!(
        record.to_json()["error"]
            .as_str()
            .unwrap()
            .contains("rows[1].start: when the event starts"),
        "{}",
        record.to_json()
    );
}

#[test]
fn every_example_on_the_files_page_is_a_workflow_s_steps() {
    let page =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/studio/files.md")).unwrap();
    let mut blocks = 0;
    for block in page.split("```yaml\n").skip(1) {
        let yaml = block.split("```").next().unwrap();
        let indented: String = yaml.lines().map(|l| format!("  {l}\n")).collect();
        let workflow = format!("format: 2\nname: From the page\nsteps:\n{indented}");
        Workflow::parse(&workflow).unwrap_or_else(|e| panic!("{e}\n{workflow}"));
        blocks += 1;
    }
    assert!(blocks >= 2, "{blocks}");
}
