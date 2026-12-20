// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A kept run replayed through a version of its workflow, and kept as a case.

#![allow(clippy::unwrap_used)]

use serde_json::{Value as Json, json};

use super::replay::{What, case_of, replay};
use super::*;

/// An order: the customer looked up, each line priced in a loop, the total worked out, the customer told.
const ORDERS: &str = r#"
name: Orders
format: 2
goal: { what: Orders are charged in full, measure: "{{ steps.total.sum }}", target: at least 1 }
steps:
  - name: customer
    http: { url: "https://crm.example.com/api/customers/{{ value.customer }}" }
  - name: lines
    for_each:
      items: "{{ value.lines }}"
      steps:
        - name: price
          http: { url: "https://shop.example.com/api/prices/{{ item.sku }}" }
        - name: line
          set: { cost: "{{ steps.price.body.price * item.qty }}" }
  - name: total
    set: { sum: "{{ sum(map(steps.lines, l -> l.line.cost)) }}", name: "{{ steps.customer.body.name }}" }
  - name: told
    http: { method: POST, url: "https://mail.example.com/send", json: { to: "{{ steps.customer.body.email }}", text: "{{ steps.total.sum }}" } }
"#;

/// The run as its history kept it, whole.
fn kept() -> Json {
    json!({
        "run": "0-7", "status": "done", "error": null, "ms": 40,
        "event": { "customer": "c-9", "lines": [{ "sku": "TOTE", "qty": 2 }, { "sku": "MUG", "qty": 1 }], "note": "call 555-010-1234" },
        "trigger": { "trigger": "webhook", "at": "2026-12-01T10:00:00Z" },
        "goal": { "status": "met", "value": 31, "says": "31 - target at least 1: met" },
        "steps": [
            { "name": "customer", "kind": "http", "error": null, "result": { "status": 200, "headers": {}, "body": { "name": "Ada", "email": "ada@shop.example" } } },
            { "name": "price", "kind": "http", "error": null, "result": { "status": 200, "headers": {}, "body": { "price": 12 } } },
            { "name": "line", "kind": "set", "error": null, "result": { "cost": 24 } },
            { "name": "price", "kind": "http", "error": null, "result": { "status": 200, "headers": {}, "body": { "price": 7 } } },
            { "name": "line", "kind": "set", "error": null, "result": { "cost": 7 } },
            { "name": "lines", "kind": "for_each", "error": null, "result": [{ "price": { "status": 200, "headers": {}, "body": { "price": 12 } }, "line": { "cost": 24 } }, { "price": { "status": 200, "headers": {}, "body": { "price": 7 } }, "line": { "cost": 7 } }] },
            { "name": "total", "kind": "set", "error": null, "result": { "sum": 31, "name": "Ada" } },
            { "name": "told", "kind": "http", "error": null, "result": { "status": 202, "headers": {}, "body": { "queued": true } } },
        ],
    })
}

fn what(replayed: &replay::Replayed) -> Vec<(String, What)> {
    replayed.steps.iter().map(|s| (s.name.clone(), s.what)).collect()
}

#[tokio::test]
async fn the_same_version_does_the_same_with_the_kept_runs_record_and_nothing_is_sent() {
    let workflow = Workflow::parse(ORDERS).unwrap();
    let replayed = replay(&workflow, &kept(), &DryRun::default()).await.unwrap();
    assert!(replayed.same(), "{}", replayed.table());
    assert_eq!(
        what(&replayed),
        [
            ("customer", What::FromRecording),
            ("price", What::FromRecording),
            ("line", What::Same),
            ("price", What::FromRecording),
            ("line", What::Same),
            ("lines", What::Same),
            ("total", What::Same),
            ("told", What::FromRecording),
        ]
        .map(|(n, w)| (n.to_owned(), w))
    );
    // Each time the priced step ran, it gave what it gave then, in order - not a stand-in.
    assert_eq!(replayed.run["steps"][3]["result"]["body"]["price"], 7);
    assert_eq!(
        replayed.run["steps"][0]["note"],
        "the case's answer: this step was not run"
    );
    assert_eq!(
        replayed.table(),
        "step      replay               what differed\n\
         customer  from the kept run\n\
         price     from the kept run\n\
         line      same\n\
         price     from the kept run\n\
         line      same\n\
         lines     same\n\
         total     same\n\
         told      from the kept run\n\
         The run ended done then and now.\n\
         Goal then and now: 31 - target at least 1: met.\n\
         This version does the same with this record: 4 step(s) the same, 4 answered from the kept run, 0 different.\n"
    );
    assert_eq!(replayed.to_json()["stored"], replay::STORED);
}

#[tokio::test]
async fn a_changed_version_shows_what_it_would_have_done_differently_step_by_step() {
    // A new rule: ten per cent off; a new step that reaches outside; and the mail step gone.
    let changed = ORDERS
        .replace("steps.price.body.price * item.qty", "steps.price.body.price * item.qty * 0.9")
        .replace(
            "  - name: told\n    http: { method: POST, url: \"https://mail.example.com/send\", json: { to: \"{{ steps.customer.body.email }}\", text: \"{{ steps.total.sum }}\" } }\n",
            "  - name: ledger\n    http: { method: POST, url: \"https://books.example.com/entries\", json: { sum: \"{{ steps.total.sum }}\" } }\n  - name: checked\n    set: { over: \"{{ steps.total.sum > 30 }}\" }\n",
        );
    let workflow = Workflow::parse(&changed).unwrap();
    let replayed = replay(&workflow, &kept(), &DryRun::default()).await.unwrap();
    assert!(!replayed.same());
    let by_name = |name: &str| {
        replayed
            .steps
            .iter()
            .filter(|s| s.name == name)
            .collect::<Vec<_>>()
    };
    assert_eq!(by_name("line")[0].detail, ["line.cost: was 24, now 21.6"]);
    assert_eq!(by_name("total")[0].detail, ["total.sum: was 31, now 27.9"]);
    assert_eq!(by_name("ledger")[0].what, What::NotRecorded);
    assert_eq!(by_name("checked")[0].what, What::New);
    assert_eq!(by_name("told")[0].what, What::Gone);
    assert_eq!(
        replayed.goal,
        (
            Some("31 - target at least 1: met".to_owned()),
            Some("27.9 - target at least 1: met".to_owned())
        )
    );
    let table = replayed.table();
    assert!(
        table.contains("total     differs              total.sum: was 31, now 27.9"),
        "{table}"
    );
    assert!(
        table.contains("ledger    not in the kept run  ledger: answered with its test stand-in"),
        "{table}"
    );
    assert!(
        table.contains("Goal then: 31 - target at least 1: met. Now: 27.9 - target at least 1: met."),
        "{table}"
    );
    assert!(table.ends_with("This version does not do the same with this record: 0 step(s) the same, 3 answered from the kept run, 7 different.\n"), "{table}");
    // A version that asks for a price once more than the kept run did: the recording has no more, and it is said.
    let more = ORDERS.replace(
        "items: \"{{ value.lines }}\"",
        "items: \"{{ [value.lines[0], value.lines[1], value.lines[0]] }}\"",
    );
    let replayed = replay(&Workflow::parse(&more).unwrap(), &kept(), &DryRun::default())
        .await
        .unwrap();
    assert!(
        replayed
            .ended
            .1
            .starts_with("failed at price: the recording has no more answers for the step price"),
        "{:?}",
        replayed.ended
    );
    assert!(
        replayed
            .steps
            .iter()
            .any(|s| s.detail == ["price: it ran more often than in the kept run"])
    );
}

#[tokio::test]
async fn a_run_kept_without_its_values_cannot_be_replayed_or_kept_as_a_case() {
    let workflow = Workflow::parse(ORDERS).unwrap();
    for (run, why) in [
        (
            json!({ "status": "done", "kept": "nothing", "steps": [] }),
            "this installation keeps no record values",
        ),
        (
            json!({ "status": "done", "kept": "steps", "steps": [] }),
            "its workflow keeps only its runs' steps",
        ),
        (
            json!({ "status": "done", "hidden": true, "steps": [] }),
            "its workflow hides its runs' values",
        ),
        (
            json!({ "status": "done" }),
            "it is not a run as its history keeps it",
        ),
    ] {
        let said = format!(
            "this run was kept without its values ({why}): there is nothing to replay. A replay needs a run kept whole"
        );
        assert_eq!(
            replay(&workflow, &run, &DryRun::default()).await.unwrap_err(),
            said
        );
        assert_eq!(case_of(&workflow, &run, "one").unwrap_err(), said);
    }
}

#[tokio::test]
async fn a_kept_run_becomes_a_case_masked_as_a_request_to_a_model_is_and_the_case_passes() {
    let workflow = Workflow::parse(ORDERS).unwrap();
    let case = case_of(&workflow, &kept(), "ada-two-lines").unwrap();
    assert_eq!(case["name"], "ada-two-lines");
    assert_eq!(case["expect"], json!({ "ends": "done", "goal": "met" }));
    // The outside steps' results, each time they ran, in order; the steps that only compute are not in it.
    assert_eq!(case["recorded"]["price"].as_array().map(Vec::len), Some(2));
    assert!(case["recorded"].get("total").is_none() && case["recorded"].get("line").is_none());
    // Masked: the address and the phone number are placeholders, in the input and in the results.
    let text = case.to_string();
    assert!(
        !text.contains("ada@shop.example") && !text.contains("555-010-1234"),
        "{text}"
    );
    assert_ne!(
        case["recorded"]["customer"][0]["body"]["email"],
        "ada@shop.example"
    );
    assert_eq!(
        case["recorded"]["customer"][0]["body"]["name"], "Ada",
        "what has no such shape is as it was"
    );
    assert_eq!(case["input"]["lines"][0]["sku"], "TOTE");
    // It reads as a case and passes on the version it came from; a changed rule fails it only if it changes how
    // the run ends or its goal.
    let read = Case::read(None, &case).unwrap();
    let ran = run_case(&workflow, &read, &DryRun::default(), None).await;
    assert!(ran.passed, "{:?}", ran.differed);
    assert_eq!(result_of(&ran.run, "total").unwrap()["sum"], 31);
    let broken = Workflow::parse(&ORDERS.replace("steps.price.body.price * item.qty", "0")).unwrap();
    let ran = run_case(&broken, &read, &DryRun::default(), None).await;
    assert_eq!(
        ran.differed,
        ["expected the goal met, it was 0 - target at least 1: missed"]
    );
    // A run still waiting is not a case yet; a name must be one.
    let mut waiting = kept();
    waiting["status"] = json!("waiting");
    assert!(
        case_of(&workflow, &waiting, "one")
            .unwrap_err()
            .contains("once it has ended")
    );
    assert!(
        case_of(&workflow, &kept(), "a b")
            .unwrap_err()
            .contains("a case's name")
    );
    // A step that failed in the kept run fails in the case, in the same words.
    let mut failed = kept();
    failed["status"] = json!("failed");
    failed["steps"] = json!([{ "name": "customer", "kind": "http", "error": "answered 503", "result": { "error": "answered 503" } }]);
    failed.as_object_mut().unwrap().remove("goal");
    let case = case_of(&workflow, &failed, "crm-down").unwrap();
    assert_eq!(case["fails"], json!({ "customer": "answered 503" }));
    assert_eq!(case["expect"], json!({ "ends": "failed" }));
    let ran = run_case(
        &workflow,
        &Case::read(None, &case).unwrap(),
        &DryRun::default(),
        None,
    )
    .await;
    assert!(ran.passed, "{:?}", ran.differed);
    // A step whose request may have arrived fails in the case as that, its status kept.
    failed["steps"] = json!([{ "name": "customer", "kind": "http", "error": "answered 504",
        "error_kind": "may_have_arrived", "error_status": 504, "may_send_twice": true,
        "result": { "error": "answered 504", "error_kind": "may_have_arrived", "error_status": 504, "may_send_twice": true } }]);
    let case = case_of(&workflow, &failed, "crm-lost").unwrap();
    assert_eq!(
        case["fails"],
        json!({ "customer": { "error": "answered 504", "kind": "may_have_arrived", "status": 504 } })
    );
    let ran = run_case(
        &workflow,
        &Case::read(None, &case).unwrap(),
        &DryRun::default(),
        None,
    )
    .await;
    assert!(ran.passed, "{:?}", ran.differed);
    assert_eq!(ran.run["steps"][0]["error_kind"], "may_have_arrived");
}
