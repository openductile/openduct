// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use serde_json::json;

use super::*;

fn booking() -> Contract {
    read(
        Some(&json!({
            "input": {
                "lead_id": { "type": "string", "required": true },
                "service": { "required": true, "choices": ["consult", "repair", "install"] },
                "timezone": { "required": true, "format": "timezone" },
                "earliest": { "format": "datetime" },
            },
            "answer": { "reason": { "required": true } },
            "outcomes": {
                "booked": { "slot_start": { "format": "datetime", "required": true }, "assignee": { "required": true } },
                "no_slot": {},
            },
        })),
        None,
    )
    .unwrap()
    .unwrap()
}

#[test]
fn input_is_held_to_its_types_formats_choices_and_names() {
    let c = booking();
    let good = json!({ "lead_id": "L-7", "service": "repair", "timezone": "Europe/Berlin" });
    assert!(c.check_input(&good).is_ok());
    let problems = c
        .check_input(&json!({ "lead_id": 7, "service": "paint", "earliest": "tomorrow", "colour": "red" }))
        .unwrap_err();
    assert_eq!(
        problems,
        [
            "colour: not a field this workflow takes (lead_id, service, timezone, earliest)",
            "lead_id: a value of type string",
            r#"service: one of "consult", "repair", "install""#,
            "timezone: it is needed",
            "earliest: a date and time with its offset, as 2026-12-14T09:30:00+01:00",
        ]
    );
    assert_eq!(
        c.check_input(&json!({ "lead_id": "L", "service": "repair", "timezone": "Mars/Base" }))
            .unwrap_err(),
        ["timezone: a time zone by its name, as Europe/Berlin"]
    );
    assert_eq!(
        c.check_input(&json!([1])).unwrap_err(),
        ["the input is a record of named fields"]
    );
    // Not strict: fields it does not name go through, the ones it names are still checked.
    let loose = read(
        Some(&json!({ "input": { "a": "integer" }, "strict": false })),
        None,
    )
    .unwrap()
    .unwrap();
    assert!(loose.check_input(&json!({ "a": 1, "b": 2 })).is_ok());
    assert!(loose.check_input(&json!({ "a": "1" })).is_err());
    // No input stated: whatever it is given.
    let any = read(Some(&json!({ "answer": { "x": "string" } })), None)
        .unwrap()
        .unwrap();
    assert!(any.check_input(&json!({ "whatever": true })).is_ok());
}

#[test]
fn every_format_is_checked() {
    let cases = [
        (Format::DateTime, "2026-12-14T09:30:00+01:00", "2026-12-14 09:30"),
        (Format::Date, "2026-12-14", "2026-13-01"),
        (Format::TimeZone, "America/New_York", "EST5EDT+1"),
        (Format::Email, "sam@shop.example", "sam at shop"),
        (Format::Url, "https://shop.example/slots", "ftp://shop.example"),
        (
            Format::Uuid,
            "0b5fbf12-864a-4b11-a1a0-0123456789ab",
            "0b5fbf12864a",
        ),
    ];
    for (format, good, bad) in cases {
        assert!(format.holds(&json!(good)), "{format:?} {good}");
        assert!(!format.holds(&json!(bad)), "{format:?} {bad}");
        assert!(!format.holds(&json!(1)));
    }
}

#[test]
fn an_answer_without_its_fields_or_blank_fails_and_each_outcome_has_its_own() {
    let c = booking();
    let booked = json!({ "outcome": "booked", "slot_start": "2026-12-15T10:00:00+01:00", "assignee": "Sam", "reason": "first free" });
    assert!(c.check_answer(&booked).is_ok());
    let no_slot = json!({ "outcome": "no_slot", "reason": "fully booked this week" });
    assert!(c.check_answer(&no_slot).is_ok());
    // An empty answer that would have passed as success.
    assert_eq!(
        c.check_answer(&json!({ "outcome": "booked", "assignee": "Sam", "reason": "x" }))
            .unwrap_err(),
        "answer missing `slot_start`"
    );
    assert_eq!(
        c.check_answer(&json!({ "outcome": "booked", "slot_start": "2026-12-15T10:00:00Z", "assignee": " ", "reason": "x" }))
            .unwrap_err(),
        "answer missing `assignee`: it is blank"
    );
    assert_eq!(
        c.check_answer(
            &json!({ "outcome": "booked", "slot_start": "soon", "assignee": "Sam", "reason": "x" })
        )
        .unwrap_err(),
        "answer `slot_start`: a date and time with its offset, as 2026-12-14T09:30:00+01:00"
    );
    assert_eq!(
        c.check_answer(&json!({ "slot_start": "2026-12-15T10:00:00Z" }))
            .unwrap_err(),
        r#"answer missing `outcome`: one of "booked", "no_slot""#
    );
    assert_eq!(
        c.check_answer(&json!({ "outcome": "maybe", "reason": "x" }))
            .unwrap_err(),
        r#"answer `outcome`: "maybe" is not one of "booked", "no_slot""#
    );
    assert_eq!(
        c.check_answer(&Json::Null).unwrap_err(),
        "the answer is empty, not a record of the fields the contract names"
    );
    // Its schema says the same.
    let schema = c.answer_schema();
    assert_eq!(
        schema["oneOf"][0]["properties"]["outcome"],
        json!({ "const": "booked" })
    );
    assert_eq!(
        schema["oneOf"][0]["required"],
        json!(["outcome", "reason", "slot_start", "assignee"])
    );
    assert_eq!(schema["oneOf"][1]["required"], json!(["outcome", "reason"]));
    assert_eq!(
        schema["oneOf"][0]["properties"]["slot_start"]["format"],
        "date-time"
    );
}

#[test]
fn a_tool_takes_the_contracts_input_and_the_input_is_said_once() {
    let mut tool = Tool::read(&json!({ "description": "Book a slot" }), "Book").unwrap();
    let c = read(
        Some(&json!({ "input": { "lead_id": { "required": true } } })),
        Some(&mut tool),
    )
    .unwrap()
    .unwrap();
    assert_eq!(tool.inputs, c.input.unwrap());
    assert_eq!(tool.check(&json!({})).unwrap_err(), "lead_id: it is needed");
    let mut own = Tool::read(
        &json!({ "description": "Book", "input": { "a": "string" } }),
        "Book",
    )
    .unwrap();
    let twice = read(Some(&json!({ "input": { "b": "string" } })), Some(&mut own)).unwrap_err();
    assert!(twice.starts_with("tool.input:"), "{twice}");
    // A tool with its own input and a contract of the answer only keeps its own.
    assert!(read(Some(&json!({ "answer": { "x": "string" } })), Some(&mut own)).is_ok());
    assert_eq!(own.inputs[0].name, "a");
}

#[test]
fn a_contract_that_does_not_read_is_refused_saying_where() {
    let refused = |v: Json| read(Some(&v), None).unwrap_err();
    assert!(refused(json!({ "inputs": {} })).starts_with("contract.inputs: not a setting"));
    assert!(
        refused(json!({ "input": { "a": { "format": "phone" } } })).starts_with("contract.input.a: format:")
    );
    assert!(refused(json!({ "input": { "a": { "type": "integer", "format": "date" } } })).contains("text"));
    assert!(refused(json!({ "outcomes": [] })).starts_with("contract.outcomes:"));
    assert!(refused(json!({ "outcomes": { "1x": {} } })).starts_with("contract.outcomes.1x:"));
    assert!(refused(json!({ "strict": "yes" })).starts_with("contract.strict:"));
    assert!(refused(json!("x")).starts_with("contract:"));
    assert!(read(None, None).unwrap().is_none());
}

#[test]
fn a_caller_that_would_break_is_named_with_its_step() {
    let c = booking();
    let caller = json!({
        "name": "Lead intake",
        "format": 2,
        "steps": [
            { "name": "book", "run_workflow": { "workflow": "booking-rules",
                "input": r#"{{ { lead_id: value.id, service: "paint", tz: "Europe/Berlin" } }}"# } },
            { "if": { "when": "{{ true }}", "then": [
                { "name": "rebook", "run_workflow": { "workflow": "Booking rules", "input": "{{ value }}" } },
                { "name": "other", "run_workflow": { "workflow": "pricing", "input": "{{ {} }}" } },
                { "name": "again", "run_workflow": { "workflow": "booking-rules" } },
            ] } },
        ],
    });
    assert_eq!(
        callers::calls(&caller),
        [
            ("book".to_owned(), "booking-rules".to_owned()),
            ("rebook".to_owned(), "Booking rules".to_owned()),
            ("other".to_owned(), "pricing".to_owned()),
            ("again".to_owned(), "booking-rules".to_owned())
        ]
    );
    assert_eq!(
        callers::problems(&caller, &["booking-rules", "Booking rules"], &c),
        [
            r#"book: `service` is "paint": one of "consult", "repair", "install""#,
            "book: it does not give `timezone`",
            "book: `tz` is not a field it takes",
        ]
    );
    // The same record as an expression of the older kind, in a file without format 2; a value it works out is
    // checked when it runs.
    let older = json!({ "steps": [{ "name": "book", "run_workflow": { "workflow": "booking-rules",
        "input": "{'lead_id': value.id, 'service': 'repair', 'timezone': 'Mars/Base', 'earliest': value.at}" } }] });
    assert_eq!(
        callers::problems(&older, &["booking-rules"], &c),
        [r#"book: `timezone` is "Mars/Base": a time zone by its name, as Europe/Berlin"#]
    );
}

#[tokio::test]
async fn a_run_that_ends_without_its_answer_fails_at_its_last_step_and_a_declared_outcome_passes() {
    let ran = |set: &str| {
        let yaml = format!(
            "name: Rules\ntrigger: manual\ncontract:\n  outcomes:\n    booked: {{ slot: {{ required: true }} }}\n    \
             no_slot: {{ reason: {{ required: true }} }}\nsteps:\n  - name: pick\n    set: {set}\n"
        );
        let workflow = crate::Workflow::parse(&yaml).unwrap();
        async move {
            let event = crate::run::Event {
                value: openduct_expr::Value::Null,
                details: openduct_expr::Value::Null,
            };
            crate::run(&workflow, &event, &crate::run::DryRun::default())
                .await
                .outcome
        }
    };
    // Found no slot, yet would have answered as if it booked one: it fails, and goes to CatchErr.
    assert_eq!(
        ran(r#"{ outcome: "'booked'", slot: "''" }"#).await,
        crate::run::Outcome::Failed {
            at: "pick".to_owned(),
            error: "answer missing `slot`: it is blank".to_owned()
        }
    );
    assert_eq!(
        ran(r#"{ outcome: "'no_slot'", reason: "'fully booked'" }"#).await,
        crate::run::Outcome::Done
    );
}

#[test]
fn the_shared_workflows_page_s_examples_read_as_written() {
    let page = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/studio/shared-workflows.md"
    ))
    .unwrap();
    let mut read = 0;
    for block in page.split("```yaml\n").skip(1) {
        let yaml = block.split("```").next().unwrap();
        // A file's outline, its steps left out.
        if yaml.contains("- ...") {
            continue;
        }
        // Steps alone: in a workflow of their own.
        let text = if yaml.starts_with("- ") {
            let steps: String = yaml.lines().map(|l| format!("  {l}\n")).collect();
            format!("format: 2\nname: Lead intake\ntrigger: manual\nsteps:\n{steps}")
        } else {
            yaml.to_owned()
        };
        let workflow = crate::Workflow::parse(&text).unwrap_or_else(|e| panic!("{e}\n{yaml}"));
        if let Some(contract) = &workflow.contract {
            assert!(
                contract
                    .check_input(
                        &json!({ "lead_id": "L-7", "service": "repair", "timezone": "Europe/Berlin" })
                    )
                    .is_ok()
            );
        }
        read += 1;
    }
    assert_eq!(read, 4, "the page's examples");
}
