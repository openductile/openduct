// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `invoice_check` step as a workflow writes it: the record a step before it read, the document's text, the
//! file's own hash for "the same PDF twice", and settings that cannot be. The rules themselves are tested beside
//! the code (`data/invoice_check_tests.rs`).

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use openduct_expr::Value;
use openduct_flow::{DryRun, Event, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

const CHECK: &str = r#"
name: Invoices
steps:
  - name: pdf
    convert: { format: base64, base64: "{{ value.pdf }}", name: invoice.pdf, type: application/pdf }
  - name: checked
    invoice_check:
      invoice: "{{ value.invoice }}"
      text: "{{ value.text }}"
      file: "{{ steps.pdf }}"
      own_companies: ["Nordwind Handel AG"]
      supplier_currencies: { "ACME Lager GmbH": EUR }
  - name: next
    set: { ok: "{{ steps.checked.ok }}", first: "{{ steps.checked.problems[0].rule }}", key: "{{ steps.checked.key }}" }
"#;

fn go(workflow: &str, input: Json) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&input),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, &DryRun::default()))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn invoice() -> Json {
    json!({ "supplier": "ACME Lager GmbH", "number": "00417", "date": "2026-04-03", "due": "2026-04-25", "currency": "€",
            "lines": [{ "description": "Kugellager 6204", "qty": 2, "rate": 625, "amount": 1250 }],
            "subtotal": 1250, "tax_lines": [{ "rate": 19, "base": 1250, "amount": 237.5 }], "total": 1487.5 })
}

const PAGE: &str = "ACME Lager GmbH\nRechnung 00417 vom 03.04.2026\n2 x 625,00  1.250,00\nNetto 1.250,00\nMwSt 19 % 237,50\nGesamt 1.487,50 EUR";

#[test]
fn a_workflow_checks_an_invoice_and_routes_on_what_it_finds() {
    let record = go(
        CHECK,
        json!({ "invoice": invoice(), "text": PAGE, "pdf": "JVBERi0x" }),
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let checked = result(&record, "checked");
    assert_eq!(checked["ok"], true, "{checked}");
    assert_eq!(checked["currency"], "EUR");
    assert_eq!(checked["style"], "1.234,56");
    assert_eq!(checked["key"], "acmelager|00417");
    assert_eq!(result(&record, "next")["ok"], true);
    // The same PDF twice has the same hash, however it was read the second time; another PDF has another.
    let hash = checked["file_hash"].as_str().unwrap().to_owned();
    assert_eq!(hash.len(), 64);
    let mut reread = invoice();
    reread["number"] = json!("417");
    let again = result(
        &go(
            CHECK,
            json!({ "invoice": reread, "text": PAGE, "pdf": "JVBERi0x" }),
        ),
        "checked",
    );
    assert_eq!(again["file_hash"], hash.as_str());
    assert_ne!(again["key"], checked["key"]);
    let other = result(
        &go(
            CHECK,
            json!({ "invoice": invoice(), "text": PAGE, "pdf": "JVBERi0y" }),
        ),
        "checked",
    );
    assert_ne!(other["file_hash"], hash.as_str());

    // The amounts read a thousand times too small, and the buyer taken for the supplier.
    let mut slipped = invoice();
    slipped["supplier"] = json!("Nordwind Handel AG");
    for pointer in [
        "/lines/0/rate",
        "/lines/0/amount",
        "/subtotal",
        "/tax_lines/0/base",
    ] {
        let n = slipped.pointer(pointer).unwrap().as_f64().unwrap();
        *slipped.pointer_mut(pointer).unwrap() = json!(n / 1000.0);
    }
    slipped["tax_lines"][0]["amount"] = json!(0.24);
    slipped["total"] = json!(1.49);
    let record = go(
        CHECK,
        json!({ "invoice": slipped, "text": PAGE, "pdf": "JVBERi0x" }),
    );
    let checked = result(&record, "checked");
    assert_eq!(checked["ok"], false);
    let rules: Vec<&str> = checked["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["rule"].as_str().unwrap())
        .collect();
    assert_eq!(
        rules,
        ["in_text", "in_text", "in_text", "in_text", "own_company"],
        "{checked}"
    );
    assert_eq!(result(&record, "next")["first"], "in_text");
}

#[test]
fn settings_that_cannot_be_are_refused_when_the_workflow_is_read() {
    for (settings, says) in [
        ("{ text: hi }", "invoice_check.invoice: the invoice's record"),
        (
            "{ invoice: '{{ value }}', rounding: up }",
            "rounding: per_line, per_total or either",
        ),
        (
            "{ invoice: '{{ value }}', tolerance: -1 }",
            "tolerance: how far a sum may be off",
        ),
        (
            "{ invoice: '{{ value }}', date_order: iso }",
            "date_order: day_first or month_first",
        ),
        (
            "{ invoice: '{{ value }}', strict: true }",
            "strict: not one of its settings",
        ),
    ] {
        let e = Workflow::parse(&format!(
            "name: x\nsteps:\n  - name: c\n    invoice_check: {settings}\n"
        ))
        .unwrap_err();
        assert!(e.contains(says), "{settings}: {e}");
    }
    let record = go(
        "name: x\nsteps:\n  - name: c\n    invoice_check: { invoice: '{{ value.invoice }}', file: '{{ value.invoice }}' }\n",
        json!({ "invoice": invoice() }),
    );
    match &record.outcome {
        Outcome::Failed { error, .. } => assert!(error.contains("file: a file of the run"), "{error}"),
        other => panic!("{other:?}"),
    }
}
