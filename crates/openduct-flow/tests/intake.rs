// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The intake step run as workflows run it: one run for each message, the record kept between runs in a data table,
//! a stand-in model reading the messages. What the model is sent (the message and the fields - never the key, the
//! record or anything said before; personal data masked), two runs of one conversation at once, a test run (no model,
//! nothing kept), the model wording the reply, a kept case that plays a whole conversation on recorded answers, and
//! the studio's preview of one. No real model is asked.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Mutex;

use openduct_expr::Value;
use openduct_flow::cases::Case;
use openduct_flow::tables::{Access, Column, ColumnType, MemoryTables, Tables};
use openduct_flow::{Credential, DryRun, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;
type Answer = Box<dyn Fn(&str, &str) -> Json + Send + Sync>;

/// A workspace with a stand-in model - each request answered by `answer`, given the system text and the message -
/// and the data tables records are kept in. Every request is kept, as sent.
struct Workspace {
    answer: Answer,
    sent: Mutex<Vec<Json>>,
    tables: MemoryTables,
    /// How long the model takes to answer.
    slow: std::time::Duration,
}

impl Workspace {
    fn new(answer: impl Fn(&str, &str) -> Json + Send + Sync + 'static) -> Self {
        let tables = MemoryTables::new();
        let columns = [
            ("key", ColumnType::Text),
            ("turns", ColumnType::Json),
            ("forget_at", ColumnType::DateTime),
        ]
        .into_iter()
        .map(|(name, kind)| Column {
            name: name.to_owned(),
            kind,
        })
        .collect();
        tables.create("intake", columns).unwrap();
        Self {
            answer: Box::new(answer),
            sent: Mutex::new(Vec::new()),
            tables,
            slow: std::time::Duration::ZERO,
        }
    }

    fn sent(&self) -> Vec<Json> {
        self.sent.lock().unwrap().clone()
    }

    /// The record kept for `key` of the workflow `intake`, step `report`.
    fn kept(&self, key: &str) -> Json {
        let data = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(self.tables.read("intake"))
            .unwrap();
        let wanted = format!("w.test.intake/report/{key}");
        let row = data
            .rows
            .values()
            .find(|r| r.values.get("key").map(openduct_flow::as_text) == Some(wanted.clone()))
            .unwrap_or_else(|| panic!("nothing kept under {wanted}"));
        serde_json::from_str(&row.values["turns"].to_json()).unwrap()
    }
}

impl Effects for Workspace {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            assert!(r.url.ends_with("/chat/completions"), "{}", r.url);
            let body: Json = serde_json::from_slice(&r.body.unwrap().1).unwrap();
            self.sent.lock().unwrap().push(body.clone());
            let system = body["messages"][0]["content"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            let message = body["messages"][1]["content"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if !self.slow.is_zero() {
                tokio::time::sleep(self.slow).await;
            }
            let said = (self.answer)(&system, &message);
            let text = match said {
                Json::String(t) => t,
                other => other.to_string(),
            };
            Ok(Value::from_json(&json!({ "status": 200, "body": {
                "model": "stand-in-1",
                "choices": [{ "message": { "content": text }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 40, "completion_tokens": 9 },
            } })))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, _: &str) -> Result<Credential, String> {
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: [
                ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                ("api_key".to_owned(), "key-SECRET".to_owned()),
                ("model".to_owned(), "stand-in-1".to_owned()),
            ]
            .into(),
        })
    }

    fn file<'a>(&'a self, _: &'a str) -> Pending<'a> {
        Box::pin(async { Err("no files".to_owned()) })
    }

    fn tables(&self) -> Access<'_> {
        Access::Write(&self.tables)
    }

    fn memory_prefix(&self) -> String {
        "w.test.".to_owned()
    }
}

const REPORTS: &str = r#"
format: 2
name: Maintenance reports
trigger: webhook
steps:
  - name: report
    intake:
      key: '{{ value.from }}'
      message: '{{ value.text }}'
      choice: '{{ value.button_id }}'
      credential: model
      fields:
        - { name: unit, ask: "Which flat or unit is it?" }
        - { name: issue_type, ask: "What kind of problem is it?", choices: [Plumbing, Electrical, Heating, Appliance, Other] }
        - { name: description, ask: "Please describe the problem." }
        - { name: urgency, ask: "How urgent is it?", choices: [Emergency, Soon, Can wait] }
      expires: 2d
  - name: ticket
    where: '{{ steps.report.stage = "done" }}'
  - name: made
    set: { unit: '{{ steps.report.record.unit }}' }
"#;

fn workflow(text: &str) -> Workflow {
    let mut w = Workflow::parse(text).unwrap_or_else(|e| panic!("{e}"));
    w.id = "intake".to_owned();
    w
}

fn block_on<T>(f: impl std::future::Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

fn message(from: &str, text: &str, button: &str) -> Event {
    Event {
        value: Value::from_json(&json!({ "from": from, "text": text, "button_id": button })),
        details: Value::from_json(&json!({ "trigger": "webhook" })),
    }
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record
        .steps
        .iter()
        .rev()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("no step {step}: {:?}", record.outcome));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

/// The stand-in model's reading of the messages these tests send.
fn reading(_: &str, message: &str) -> Json {
    let found = match message {
        m if m.starts_with("Hi, the sink in flat 12") => {
            json!({ "unit": "12", "issue_type": "plumbing", "description": "the sink is leaking", "urgency": null })
        }
        m if m.contains("flat 14") => json!({ "unit": "14" }),
        m if m.starts_with("Flat 7") => json!({ "unit": "7" }),
        m if m.starts_with("The heating") => {
            json!({ "issue_type": "Heating", "description": "The heating is off" })
        }
        _ => json!({}),
    };
    Json::String(found.to_string())
}

#[test]
fn a_conversation_over_several_runs_is_kept_between_them_and_ends_in_a_ticket() {
    let w = workflow(REPORTS);
    let shop = Workspace::new(reading);
    let from = "447700900123";
    let first = block_on(run(
        &w,
        &message(
            from,
            "Hi, the sink in flat 12 is leaking. Call me on +44 7700 900456",
            "",
        ),
        &shop,
    ));
    assert!(
        matches!(first.outcome, Outcome::Skipped { .. }),
        "{:?}",
        first.outcome
    );
    let report = result(&first, "report");
    assert_eq!(report["stage"], "asking");
    assert_eq!(report["asked"], "urgency");
    assert_eq!(report["reply"], "How urgent is it?");
    assert_eq!(
        report["reply_with_choices"],
        "How urgent is it? (Emergency, Soon, Can wait)"
    );
    assert_eq!(
        report["buttons"][2],
        json!({ "id": "Can wait", "title": "Can wait" })
    );
    assert_eq!(
        report["record"],
        json!({ "unit": "12", "issue_type": "Plumbing", "description": "the sink is leaking", "urgency": null })
    );
    assert_eq!(report["missing"], json!(["urgency"]));
    assert_eq!(report["read"], "model");
    assert_eq!(report["model"], "stand-in-1");
    assert_eq!(report["kept"], true);
    assert_eq!(report["new"], true);

    // What the model was given: the message (its phone number masked) and the fields - never the sender's key.
    let sent = shop.sent();
    assert_eq!(sent.len(), 1);
    let request = sent[0].to_string();
    assert!(!request.contains(from), "the key went to the model: {request}");
    assert!(
        !request.contains("900456"),
        "a phone number went to the model unmasked: {request}"
    );
    assert!(request.contains("issue_type (one of: Plumbing, Electrical, Heating, Appliance, Other"));
    assert!(request.contains("Nothing has been asked yet"));

    // The tap that answers the last question asks no model; with every field filled, the summary.
    let second = block_on(run(&w, &message(from, "", "Soon"), &shop));
    let report = result(&second, "report");
    assert_eq!(report["stage"], "confirm");
    assert_eq!(
        report["summary"],
        "Unit: 12\nIssue type: Plumbing\nDescription: the sink is leaking\nUrgency: Soon"
    );
    assert_eq!(shop.sent().len(), 1, "a tap is read without a model");

    // A correction: the model is given this message alone - not the record, not the earlier message.
    let third = block_on(run(&w, &message(from, "sorry, it is flat 14", ""), &shop));
    assert_eq!(result(&third, "report")["record"]["unit"], "14");
    let request = shop.sent()[1].to_string();
    assert!(
        !request.contains("sink is leaking") && !request.contains("Plumbing\\\""),
        "{request}"
    );
    assert!(request.contains("asked to confirm it"));

    let done = block_on(run(&w, &message(from, "yes", ""), &shop));
    assert_eq!(done.outcome, Outcome::Done, "{:?}", done.outcome);
    assert_eq!(result(&done, "report")["stage"], "done");
    assert_eq!(result(&done, "made")["unit"], "14");

    // The record, kept under the workspace, the workflow, the step and the key, holds every turn.
    let kept = shop.kept(from);
    assert_eq!(kept["stage"], "done");
    let history = kept["history"].as_array().unwrap();
    assert_eq!(history.len(), 4);
    assert_eq!(history[0]["read"], "model");
    assert_eq!(history[1]["choice"], "Soon");
    assert_eq!(history[2]["found"], json!({ "unit": "14" }));
    // Another sender's conversation is apart.
    let other = block_on(run(&w, &message("447700900999", "Flat 7", ""), &shop));
    assert_eq!(result(&other, "report")["record"]["unit"], "7");
    assert_eq!(shop.kept(from)["fields"]["unit"], "14");
}

#[test]
fn two_runs_of_one_conversation_at_once_go_one_after_the_other_and_lose_nothing() {
    let w = workflow(REPORTS);
    let mut shop = Workspace::new(reading);
    shop.slow = std::time::Duration::from_millis(150);
    let from = "447700900321";
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let (unit, heating) = (
        message(from, "Flat 7", ""),
        message(from, "The heating is off", ""),
    );
    let (a, b) = runtime.block_on(async { tokio::join!(run(&w, &unit, &shop), run(&w, &heating, &shop)) });
    for one in [&a, &b] {
        assert!(
            !matches!(one.outcome, Outcome::Failed { .. }),
            "{:?}",
            one.outcome
        );
    }
    let kept = shop.kept(from);
    assert_eq!(kept["fields"]["unit"], "7", "{kept}");
    assert_eq!(kept["fields"]["issue_type"], "Heating", "{kept}");
    assert_eq!(kept["turn"], 2, "each run read what the other kept");
}

#[test]
fn a_test_run_asks_no_model_and_keeps_nothing() {
    let w = workflow(REPORTS);
    let test = DryRun::default();
    let record = block_on(run(&w, &message("447700900123", "Hello", ""), &test));
    let report = result(&record, "report");
    assert_eq!(report["stage"], "asking");
    assert_eq!(report["reply"], "Which flat or unit is it?");
    assert_eq!(report["read"], "rules");
    assert_eq!(report["kept"], false);
    assert_eq!(
        report["test"],
        "no model is asked in a test run: the message was read as the answer to the field asked; the record is not kept"
    );
}

#[test]
fn the_model_words_the_reply_in_the_persons_language_and_never_sees_a_value() {
    let w = workflow(&REPORTS.replace(
        "      expires: 2d",
        "      expires: 2d\n      word_with_model: true",
    ));
    let shop = Workspace::new(|system, message| {
        if system.starts_with("Put each of these texts") {
            assert!(!system.contains("12"), "a value was given to be worded: {system}");
            return json!(["¿Qué tan urgente es?"]);
        }
        reading(system, message)
    });
    let record = block_on(run(
        &w,
        &message("34600000001", "Hi, the sink in flat 12 is leaking", ""),
        &shop,
    ));
    let report = result(&record, "report");
    assert_eq!(report["reply"], "¿Qué tan urgente es?");
    assert_eq!(report["worded"]["model"], "stand-in-1");
    assert_eq!(
        report["buttons"][0]["id"], "Emergency",
        "the choices stay as written"
    );
    assert_eq!(shop.sent().len(), 2);
}

#[test]
fn a_kept_case_plays_a_whole_conversation_on_recorded_answers() {
    let w = workflow(REPORTS);
    let case = Case::parse(
        "a-leak-reported",
        r#"
conversation:
  - { from: "447700900123", text: "Hi, the sink in flat 12 is leaking" }
  - { from: "447700900123", button_id: Soon }
  - { from: "447700900123", text: "it is flat 14" }
  - { from: "447700900123", text: "yes" }
turns:
  report:
    - says: { unit: "12", issue_type: Plumbing, description: the sink is leaking }
    - says: { unit: "14" }
expect:
  steps:
    report: { stage: done, record: { unit: "14", urgency: Soon } }
    made: { unit: "14" }
"#,
    )
    .unwrap();
    let ran = block_on(openduct_flow::cases::run_case(
        &w,
        &case,
        &DryRun::default(),
        None,
    ));
    assert!(ran.passed, "{:?}", ran.differed);

    // One answer short: the run that needs it fails, and the case says which message.
    let short = Case::parse(
        "short",
        r#"
conversation:
  - { from: "1", text: "Hi, the sink in flat 12 is leaking" }
  - { from: "1", text: "it is flat 14" }
turns:
  report:
    - says: { unit: "12" }
"#,
    )
    .unwrap();
    let ran = block_on(openduct_flow::cases::run_case(
        &w,
        &short,
        &DryRun::default(),
        None,
    ));
    assert!(!ran.passed);
    assert!(
        ran.differed[0].contains("the recording has no answer for the second message read"),
        "{:?}",
        ran.differed
    );
    assert!(
        Case::parse("both", "input: {}\nconversation: [{}]")
            .unwrap_err()
            .contains("input or conversation")
    );
}

#[test]
fn a_conversation_is_played_through_a_steps_settings_with_nothing_kept() {
    let settings = json!({
        "key": "{{ value.from }}",
        "message": "{{ value.text }}",
        "fields": [
            { "name": "unit", "ask": "Which flat or unit is it?" },
            { "name": "urgency", "ask": "How urgent is it?", "choices": ["Emergency", "Soon"] },
        ],
    });
    let messages = [
        json!({ "message": "Hello" }),
        json!({ "message": "Flat 3" }),
        json!({ "choice": "Soon" }),
        json!({ "message": "yes" }),
    ];
    let shop = Workspace::new(reading);
    let turns = block_on(openduct_flow::intake::play(
        &settings,
        Some(&json!(2)),
        &messages,
        &shop,
        false,
    ))
    .unwrap();
    let said: Vec<(&str, &str)> = turns
        .iter()
        .map(|t| (t["stage"].as_str().unwrap(), t["reply"].as_str().unwrap()))
        .collect();
    assert_eq!(
        said,
        [
            ("asking", "Which flat or unit is it?"),
            ("asking", "How urgent is it?"),
            (
                "confirm",
                "Please check:\nUnit: Flat 3\nUrgency: Soon\n\nIs this right? Reply yes, or say what to change."
            ),
            ("done", "Thank you, that is everything."),
        ]
    );
    assert!(shop.sent().is_empty(), "played without a model");
    let rows = block_on(shop.tables.read("intake")).unwrap();
    assert!(rows.rows.is_empty(), "nothing kept");
    let e = block_on(openduct_flow::intake::play(
        &settings,
        None,
        &[json!({})],
        &shop,
        false,
    ))
    .unwrap_err();
    assert!(e.contains("messages[0]: a message, a choice or a file"), "{e}");
}

#[test]
fn the_pages_workflow_parses_and_its_case_plays_the_conversation_it_shows() {
    let page = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/studio/intake.md"
    ))
    .unwrap();
    let blocks: Vec<&str> = page
        .split("```yaml\n")
        .skip(1)
        .map(|b| b.split("```").next().unwrap())
        .collect();
    assert_eq!(blocks.len(), 2, "the workflow and its case");
    let w = workflow(blocks[0]);
    let case = Case::parse("the-page", blocks[1]).unwrap();
    let ran = block_on(openduct_flow::cases::run_case(
        &w,
        &case,
        &DryRun::default(),
        None,
    ));
    assert!(ran.passed, "{:?}", ran.differed);
}
