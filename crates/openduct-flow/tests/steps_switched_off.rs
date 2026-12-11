// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0
//! A step switched off (`off: true`): kept and checked as any step, passed by in a run as a branch not taken is -
//! with what it holds - and back the moment it is switched on.
// A test file: a failed step should stop the test where it failed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use openduct_expr::Value;
use openduct_flow::{DryRun, Event, Workflow, run};

fn ran(text: &str) -> openduct_flow::RunRecord {
    let workflow = Workflow::parse(text).unwrap();
    let event = Event {
        value: Value::parse_json(r#"{"total": 120}"#).unwrap(),
        details: Value::parse_json(r#"{"trigger": "webhook"}"#).unwrap(),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, &DryRun::default()))
}

fn names(record: &openduct_flow::RunRecord) -> Vec<&str> {
    record.steps.iter().map(|s| s.name.as_str()).collect()
}

const ORDER: &str = r#"
name: An order
trigger: { webhook: { token: s3cret } }
steps:
  - name: first
    set: { a: "{{ 1 }}" }
  - name: middle
    off: true
    set: { b: "{{ 2 }}" }
  - name: branch
    off: OFF_BRANCH
    if:
      when: "{{ total > 100 }}"
      then:
        - name: inside
          set: { c: "{{ 3 }}" }
  - name: last
    set: { b: "{{ Coalesce(steps.middle.b, 0) }}" }
"#;

#[test]
fn a_step_switched_off_is_passed_by_and_the_steps_after_it_run() {
    let record = ran(&ORDER.replace("OFF_BRANCH", "true"));
    assert!(
        matches!(record.outcome, openduct_flow::Outcome::Done),
        "{:?}",
        record.outcome
    );
    assert_eq!(names(&record), ["first", "last"]);
    let last = record.steps.iter().find(|s| s.name == "last").unwrap();
    assert_eq!(last.result.to_json(), r#"{"b":0}"#);
}

#[test]
fn switched_on_again_it_runs_with_what_it_holds() {
    let record = ran(&ORDER
        .replace("OFF_BRANCH", "false")
        .replace("    off: true\n", ""));
    assert_eq!(names(&record), ["first", "middle", "branch", "inside", "last"]);
}

#[test]
fn off_is_true_or_false_and_a_step_switched_off_is_still_checked() {
    let wrong = Workflow::parse(&ORDER.replace("OFF_BRANCH", "\"yes\"")).unwrap_err();
    assert!(wrong.contains(".off: true or false"), "{wrong}");
    let unknown = ORDER
        .replace("OFF_BRANCH", "true")
        .replace("set: { b: \"{{ 2 }}\" }", "set: {}");
    assert!(
        Workflow::parse(&unknown).is_err(),
        "a step switched off is checked as any step"
    );
}
