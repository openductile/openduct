// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::model::Workflow;
use crate::run::{DryRun, Event, Outcome, run};

fn workflow(goal: &str, tally: &str) -> Workflow {
    Workflow::parse(&format!(
        "name: Month end\nid: month-end\nformat: 2\ngoal:\n{goal}\nsteps:\n  - name: tally\n    set: {tally}\n"
    ))
    .unwrap()
}

async fn measured(goal: &str, tally: &str) -> Json {
    let event = Event {
        value: Value::from_json(&json!({ "customer": "a@x.example" })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    let record = run(&workflow(goal, tally), &event, &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done);
    record.to_json()["goal"].clone()
}

const SHARE: &str = "  what: Every invoice of the month is paid in full\n  measure: \"{{ steps.tally.paid }}\"\n  of: \"{{ steps.tally.invoices }}\"\n  target: at least 95%\n  unit: invoices paid in full";

#[tokio::test]
async fn a_run_that_ends_well_says_whether_its_goal_was_met() {
    let goal = measured(SHARE, "{ paid: 412, invoices: 415 }").await;
    assert_eq!(goal["status"], "met");
    assert_eq!(
        goal["says"],
        "412 of 415 invoices paid in full (99.3%) - target at least 95%: met"
    );
    assert_eq!(goal["value"], 412);
    assert_eq!(goal["of"], 415);
    assert_eq!(goal["share"], 99.28);
    assert_eq!(goal["target"], "at least 95%");
    assert_eq!(goal["unit"], "invoices paid in full");
    assert_eq!(goal["what"], "Every invoice of the month is paid in full");

    let goal = measured(SHARE, "{ paid: 380, invoices: 415 }").await;
    assert_eq!(goal["status"], "missed");
    assert_eq!(
        goal["says"],
        "380 of 415 invoices paid in full (91.6%) - target at least 95%: missed"
    );
}

#[tokio::test]
async fn a_single_number_is_held_to_a_plain_target() {
    let one = "  what: Few tickets wait overnight\n  measure: \"{{ steps.tally.waiting }}\"\n  target: at most 3\n  unit: tickets waiting";
    let goal = measured(one, "{ waiting: 2 }").await;
    assert_eq!(goal["says"], "2 tickets waiting - target at most 3: met");
    assert!(goal.get("of").is_none() && goal.get("share").is_none());
    let goal = measured(one, "{ waiting: 7 }").await;
    assert_eq!(goal["says"], "7 tickets waiting - target at most 3: missed");
    let exactly =
        "  what: Nothing is left unmatched\n  measure: \"{{ steps.tally.waiting }}\"\n  target: exactly 0";
    assert_eq!(
        measured(exactly, "{ waiting: 0 }").await["says"],
        "0 - target exactly 0: met"
    );
    // `of` with a plain target: the count is held to it, the share is said beside it.
    let count = "  what: Enough invoices matched\n  measure: \"{{ steps.tally.paid }}\"\n  of: \"{{ steps.tally.invoices }}\"\n  target: at least 400";
    assert_eq!(
        measured(count, "{ paid: 412, invoices: 415 }").await["says"],
        "412 of 415 (99.3%) - target at least 400: met"
    );
}

#[tokio::test]
async fn a_share_is_never_rounded_into_another_story() {
    let goal = measured(SHARE, "{ paid: 9496, invoices: 10000 }").await;
    assert_eq!(goal["status"], "missed");
    assert_eq!(
        goal["says"],
        "9496 of 10000 invoices paid in full (94.96%) - target at least 95%: missed"
    );
}

#[tokio::test]
async fn what_cannot_be_measured_is_said_without_a_value_of_the_runs() {
    for (tally, why) in [
        (
            "{ paid: \"'many'\", invoices: 415 }",
            "the measure is text, not a number",
        ),
        ("{ invoices: 415 }", "the measure is empty"),
        ("{ paid: 3, invoices: 0 }", "there was nothing to count (of is 0)"),
        (
            "{ paid: 3, invoices: \"[1]\" }",
            "of is a list, not a number (count it)",
        ),
    ] {
        let goal = measured(SHARE, tally).await;
        assert_eq!(goal["status"], "not_measured", "{tally}");
        assert_eq!(goal["why"], why, "{tally}");
        assert_eq!(goal["says"], format!("not measured: {why}"));
        assert_eq!(goal["value"], Json::Null);
    }
    // Text that is a number counts: a step that gives "412" is measured.
    assert_eq!(
        measured(SHARE, "{ paid: \"'412'\", invoices: \"'415'\" }").await["status"],
        "met"
    );
}

#[tokio::test]
async fn a_run_that_does_not_end_well_is_not_measured_and_no_goal_changes_nothing() {
    let failing = Workflow::parse(
        "name: A\nformat: 2\ngoal: { what: All done, measure: \"{{ steps.a.n }}\", target: at least 1 }\nsteps:\n  - name: a\n    stop: { error: no }\n",
    )
    .unwrap();
    let event = Event {
        value: Value::Null,
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    let record = run(&failing, &event, &DryRun::default()).await;
    assert!(matches!(record.outcome, Outcome::Failed { .. }));
    assert!(record.goal.is_none() && record.to_json().get("goal").is_none());
    let plain = Workflow::parse("name: A\nsteps:\n  - name: a\n    set: { n: 1 }\n").unwrap();
    assert!(plain.runs.goal.is_none());
    let record = run(&plain, &event, &DryRun::default()).await;
    assert!(record.to_json().get("goal").is_none());
}

#[test]
fn a_goal_reads_and_says_what_is_wrong_in_plain_words() {
    let read = |goal: Json| {
        Workflow::from_json(
            &json!({ "name": "Month end", "format": 2, "goal": goal, "steps": [{ "name": "tally", "set": { "paid": 1 } }] }),
            None,
        )
    };
    let ok = read(
        json!({ "what": "All paid", "measure": "{{ steps.tally.paid }}", "of": "{{ steps.tally.paid }}",
        "target": "At Least 95 %", "unit": "invoices", "on_missed": "tell-finance" }),
    )
    .unwrap();
    let goal = ok.runs.goal.unwrap();
    assert_eq!(goal.target.words(), "at least 95%");
    assert_eq!(goal.on_missed.as_deref(), Some("tell-finance"));
    assert_eq!(goal.describe(), "All paid - target at least 95% invoices");
    // A bare number is "at least".
    let bare = read(json!({ "what": "Some", "measure": "{{ steps.tally.paid }}", "target": 3 })).unwrap();
    assert_eq!(bare.runs.goal.unwrap().target.words(), "at least 3");
    for (wrong, said) in [
        (json!("all paid"), "goal: what the workflow is for"),
        (
            json!({ "measure": "{{ 1 }}", "target": "at least 1" }),
            "goal.what: what each run should achieve",
        ),
        (
            json!({ "what": "A", "target": "at least 1" }),
            "goal.measure: the number each run is measured by",
        ),
        (
            json!({ "what": "A", "measure": "412", "target": "at least 1" }),
            "goal.measure: the number each run is measured by, as a formula",
        ),
        (
            json!({ "what": "A", "measure": "{{ steps.tally.paid +* 2 }}", "target": "at least 1" }),
            "goal.measure:",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}" }),
            "goal.target: the number the measure is held to",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}", "target": "over 9" }),
            "write at least, at most or exactly",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}", "target": "at least lots" }),
            "is not a target",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}", "target": "at least 95%" }),
            "a % is a share of a total - add of:",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}", "of": "{{ 2 }}", "target": "at least 120%" }),
            "between 0% and 100%",
        ),
        (
            json!({ "what": "A {{ value.name }}", "measure": "{{ 1 }}", "target": "at least 1" }),
            "in plain words (no formula)",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}", "target": "at least 1", "on_missed": "month-end" }),
            "another workflow, not this one",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}", "target": "at least 1", "on_missed": "a b" }),
            "is not a workflow's id",
        ),
        (
            json!({ "what": "A", "measure": "{{ 1 }}", "target": "at least 1", "when": "x" }),
            "goal.when: not a setting of a goal",
        ),
    ] {
        let e = read(wrong.clone()).unwrap_err();
        assert!(e.contains(said), "{wrong}: {e}");
    }
}

#[test]
fn a_missed_goal_is_sent_on_as_a_failure_is_with_its_numbers() {
    let w = workflow(&format!("{SHARE}\n  on_missed: tell-finance"), "{ paid: 1 }");
    assert_eq!(
        w.runs.goal.as_ref().unwrap().on_missed.as_deref(),
        Some("tell-finance")
    );
    assert_eq!(w.runs.on_failure, None, "a missed goal is not a failure");
}

#[test]
fn an_outline_keeps_the_numbers_and_drops_the_formulas_own_words() {
    use crate::runs::outline::{Why, outline};
    let run = json!({
        "run": "0-7", "status": "done", "ms": 5, "event": { "email": "a@x.example" }, "trigger": { "trigger": "webhook" },
        "steps": [{ "name": "tally", "kind": "set", "result": { "paid": 412, "name": "a@x.example" }, "error": null }],
        "goal": { "status": "not_measured", "what": "All paid", "value": null, "target": "at least 95%",
                  "says": "not measured: the measure could not be worked out",
                  "why": "the measure could not be worked out", "error": "the measure: no field a@x.example" },
    });
    for why in [Why::NothingKept, Why::NotKept, Why::Hidden] {
        let o = outline(&run, why, false);
        assert_eq!(o["goal"]["status"], "not_measured");
        assert_eq!(o["goal"]["why"], "the measure could not be worked out");
        assert!(o["goal"].get("error").is_none());
        assert!(!o.to_string().contains("a@x.example"), "{why:?}: {o}");
    }
    let met = json!({ "run": "0-8", "status": "done", "steps": [], "trigger": {},
        "goal": { "status": "met", "value": 412, "of": 415, "share": 99.28, "says": "412 of 415 (99.3%) - target at least 95%: met" } });
    assert_eq!(outline(&met, Why::NothingKept, false)["goal"], met["goal"]);
}
