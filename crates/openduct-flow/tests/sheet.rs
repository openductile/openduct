// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's handover sheet (`openduct_flow::sheet`), held against sheets kept beside the workflows they were
//! made from: an approval over a threshold, a webhook with a fallback, a scheduled sync with retries. To write the
//! kept sheets again after a change of wording, run with `OPENDUCT_WRITE_SHEETS=1` and read what changed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use openduct_flow::sheet::{self, CaseKnown, Known, Runs};
use openduct_flow::{DryRun, Workflow, yaml_to_json};

const SECTIONS: &[&str] = &[
    "## What it is for",
    "## What starts it",
    "## What it reads and sends",
    "## The cases it handles differently",
    "## When something fails",
    "## How it is tested",
    "## What it relies on",
    "## Who looks after it",
];

fn fixture(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sheet")
        .join(name)
}

fn read(name: &str) -> (Workflow, serde_json::Value) {
    let text = std::fs::read_to_string(fixture(&format!("{name}.yaml"))).unwrap();
    let definition = yaml_to_json(&text).unwrap();
    (Workflow::from_json(&definition, None).unwrap(), definition)
}

/// The sheet of `name` is the one kept beside it, and has every section in order.
fn kept(name: &str, known: &Known) -> String {
    let (workflow, definition) = read(name);
    let made = sheet::markdown(&workflow, &definition, known);
    let path = fixture(&format!("{name}.md"));
    if std::env::var_os("OPENDUCT_WRITE_SHEETS").is_some() {
        std::fs::write(&path, &made).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(made, expected, "{name}: the sheet differs from the one kept");
    let mut from = 0;
    for section in SECTIONS {
        let at = made[from..]
            .find(section)
            .unwrap_or_else(|| panic!("{name}: no {section} after the one before"));
        from += at;
    }
    // Made twice, it reads the same: nothing in it comes from the clock.
    assert_eq!(made, sheet::markdown(&workflow, &definition, known));
    made
}

#[test]
fn an_approval_over_a_threshold() {
    let made = kept("approval-over-a-threshold", &Known::default());
    assert!(made.contains("size: when the amount is over 500: ask (Slack: send), then decide"));
    assert!(
        made.contains("decide waits up to 3d for a person; after that the run goes on without an answer")
    );
    assert!(made.contains("email (looks personal)"));
    assert!(made.contains("Settings people edit (the step settings): threshold and channel"));
    // From a file alone, nothing is claimed of its runs.
    assert!(made.contains("Result: its runs were not read for this sheet."));
}

#[test]
fn a_webhook_with_a_fallback() {
    let made = kept("webhook-with-a-fallback", &Known::default());
    assert!(made.contains("with no sign-in: anyone who knows the address can start it"));
    assert!(made.contains("the run goes on only when the email is filled in"));
    assert!(made.contains(
        "crm: 4 tries, 10s apart at first and longer each time; if it still fails, the run goes on"
    ));
    assert!(made.contains("fallback: when the error from crm is filled in: mail_sales (sends an e-mail)"));
    assert!(made.contains("kind (big company): when the company contains \"Ltd\""));
    // A condition of a shape that is not read is shown as it was written.
    assert!(made.contains("kind (has a phone): when `CountRows(Split(value.phone, \"+\")) > 1`"));
    assert!(made.contains("kind (none of its cases): note_other (works out values)"));
}

#[test]
fn a_scheduled_sync_with_retries() {
    let made = kept("scheduled-sync-with-retries", &Known::default());
    assert!(made.contains("A schedule: every 15m"));
    assert!(made.contains(
        "orders: 5 tries, 1m apart at first and longer each time; if it still fails, the run fails"
    ));
    assert!(made.contains(
        "If a later step fails after reserve has run, it is undone by release (calls a web address)"
    ));
    assert!(made.contains("A run that takes longer than 10m is stopped and fails"));
    assert!(made.contains("Each failed run is also sent to the workflow tell-ops"));
    assert!(made.contains("llama-3 (credential local_model)"));
    assert!(made.contains("Other workflows: tell-ops"));
    assert!(made.contains("It has no kept cases"));
}

/// A branch no kept case takes is listed as untested; one a case takes is not.
#[tokio::test]
async fn a_branch_without_a_kept_case_is_listed_as_untested() {
    let (workflow, definition) = read("approval-over-a-threshold");
    let runs = openduct_flow::cases::run_all(
        &workflow,
        &workflow.runs.cases,
        &DryRun::default(),
        definition.get("sample"),
    )
    .await;
    let known = Known {
        cases: runs.iter().map(|run| CaseKnown::of(run, None)).collect(),
        ..Known::default()
    };
    let made = sheet::markdown(&workflow, &definition, &known);
    assert!(
        made.contains("- a-small-claim: passed when this sheet was made"),
        "{made}"
    );
    assert!(
        made.contains("Branches no kept case takes (untested):\n\n- size: then\n"),
        "{made}"
    );
    assert!(!made.contains("- size: else"), "{made}");
    // Without the cases' runs, nothing is said of the branches they take.
    let unknown = sheet::markdown(&workflow, &definition, &Known::default());
    assert!(unknown.contains("- a-small-claim: not tried for this sheet"));
    assert!(unknown.contains("which branches they take is not known"));
}

#[test]
fn a_goals_latest_result_shows_when_runs_exist_and_no_runs_yet_otherwise() {
    let (workflow, definition) = read("approval-over-a-threshold");
    let none = Known {
        runs: Some(Runs::default()),
        ..Known::default()
    };
    assert!(sheet::markdown(&workflow, &definition, &none).contains("- Result: no runs yet."));
    let some = Known {
        version: Some("version 14, saved 2026-12-12".to_owned()),
        runs: Some(Runs {
            count: 44,
            goal_latest: Some("1 claims answered - target at least 1: met".to_owned()),
            met: 41,
            missed: 3,
        }),
        owners: vec!["Ada Example".to_owned(), "Lin Example".to_owned()],
        alerts: Some("#ops".to_owned()),
        ..Known::default()
    };
    let made = sheet::markdown(&workflow, &definition, &some);
    assert!(made.contains("Made from version 14, saved 2026-12-12, by rules alone"));
    assert!(made.contains("- Latest result: 1 claims answered - target at least 1: met."));
    assert!(made.contains("- Of 44 run(s), 41 met the goal and 3 missed it."));
    assert!(made.contains("- Owners: Ada Example and Lin Example."));
    assert!(made.contains("- Alerts go to: #ops."));
}

#[test]
fn the_sheet_is_a_pdf_too() {
    let (workflow, definition) = read("scheduled-sync-with-retries");
    let pdf = sheet::pdf(&workflow, &definition, &Known::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    assert!(pdf.len() > 1_000);
}
