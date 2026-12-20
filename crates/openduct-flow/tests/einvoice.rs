// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The e-invoice step in a run: an invoice read from XML text and its fields used by the steps after, the documents
//! it carries made files of the run, a strict step failing on a problem, a file with no e-invoice said plainly.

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

const FACTUR_X: &str = include_str!("fixtures/einvoices/factur-x.xml");
const PEPPOL: &str = include_str!("fixtures/einvoices/peppol-invoice.xml");

fn go(workflow: &str, value: Json) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&value),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, &DryRun::default()))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record
        .steps
        .iter()
        .rev()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("no step {step}"));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

#[test]
fn an_invoice_is_read_and_its_attached_documents_are_files_of_the_run() {
    let workflow = "name: e-invoice\nformat: 2\nsteps:\n\
         - name: invoice\n  read_einvoice: { file: '{{ value.xml }}' }\n\
         - name: packing\n  extract_file: { file: '{{ First(steps.invoice.invoice.documents).file }}' }\n\
         - name: summary\n  set:\n    supplier: '{{ steps.invoice.invoice.seller.name }}'\n    \
           due: '{{ steps.invoice.invoice.totals.due }}'\n    lines: '{{ CountRows(steps.invoice.invoice.lines) }}'\n";
    let record = go(workflow, json!({ "xml": FACTUR_X }));
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let invoice = result(&record, "invoice");
    assert_eq!(invoice["found"], true);
    assert_eq!(invoice["valid"], true, "{}", invoice["problems"]);
    let document = &invoice["invoice"]["documents"][0];
    assert_eq!(document["file"]["name"], "packing-list.csv");
    assert_eq!(document["file"]["type"], "text/csv");
    assert_eq!(result(&record, "packing")["count"], 3);
    let summary = result(&record, "summary");
    assert_eq!(summary["supplier"], "Atelier Exemple SARL");
    assert_eq!(summary["due"], 268.24);
    assert_eq!(summary["lines"], 3);
}

#[test]
fn documents_are_left_as_they_are_when_asked() {
    let workflow = "name: e-invoice\nformat: 2\nsteps:\n\
         - name: invoice\n  read_einvoice: { file: '{{ value.xml }}', attachments: false }\n";
    let record = go(workflow, json!({ "xml": FACTUR_X }));
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        result(&record, "invoice")["invoice"]["documents"][0]["file"],
        Json::Null
    );
}

#[test]
fn a_strict_step_fails_on_a_problem_and_on_a_file_with_no_e_invoice() {
    let workflow = "name: e-invoice\nformat: 2\nsteps:\n\
         - name: invoice\n  read_einvoice: { file: '{{ value.xml }}', strict: true }\n";
    let wrong = PEPPOL.replacen(
        "<cbc:PayableAmount currencyID=\"EUR\">181.29",
        "<cbc:PayableAmount currencyID=\"EUR\">18.13",
        1,
    );
    let record = go(workflow, json!({ "xml": wrong }));
    match &record.outcome {
        Outcome::Failed { at, error } => {
            assert_eq!(at, "invoice");
            assert!(error.contains("BR-CO-16"), "{error}");
        }
        other => panic!("{other:?}"),
    }
    let record = go(workflow, json!({ "xml": "<Order xmlns=\"urn:example:order\"/>" }));
    assert!(
        matches!(&record.outcome, Outcome::Failed { error, .. } if error.contains("not an e-invoice")),
        "{:?}",
        record.outcome
    );
    let record = go(workflow, json!({ "xml": PEPPOL }));
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
}

#[test]
fn not_strict_a_problem_is_reported_and_the_run_goes_on() {
    let workflow = "name: e-invoice\nformat: 2\nsteps:\n\
         - name: invoice\n  read_einvoice: '{{ value.xml }}'\n\
         - name: said\n  set: { first: '{{ First(steps.invoice.problems).rule }}' }\n";
    let wrong = PEPPOL.replacen(
        "<cbc:DocumentCurrencyCode>EUR",
        "<cbc:DocumentCurrencyCode>EUX",
        1,
    );
    let record = go(workflow, json!({ "xml": wrong }));
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(result(&record, "invoice")["valid"], false);
    assert_eq!(result(&record, "said")["first"], "BR-CL-03");
    let record = go(
        workflow,
        json!({ "xml": "<!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/passwd\">]><x>&e;</x>" }),
    );
    assert!(
        matches!(&record.outcome, Outcome::Failed { error, .. } if error.contains("refused")),
        "{:?}",
        record.outcome
    );
}

#[test]
fn settings_a_workflow_gets_wrong_are_said() {
    for (body, said) in [
        ("{ strict: true }", "read_einvoice.file"),
        (
            "{ file: value.xml, strictly: true }",
            "not a setting of read_einvoice",
        ),
        ("{ file: value.xml, strict: yes please }", "true or false"),
    ] {
        let workflow = format!("name: e-invoice\nsteps:\n- name: invoice\n  read_einvoice: {body}\n");
        let e = Workflow::parse(&workflow).map(|_| ()).unwrap_err();
        assert!(e.contains(said), "{body}: {e}");
    }
}
