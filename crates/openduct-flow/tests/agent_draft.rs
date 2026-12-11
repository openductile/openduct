// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run of an agent made into a workflow of fixed steps: the agent run with a scripted model, its record made into a
//! draft, and the draft run - the same calls made, the trigger's value read where an argument was one, no model asked.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use openduct_expr::Value;
use openduct_flow::agent::draft::draft;
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Effects with a scripted model, and every other request kept.
#[derive(Default)]
struct Scripted {
    answers: Mutex<VecDeque<Json>>,
    /// Every request the model was sent.
    asked: Mutex<Vec<Json>>,
    /// Every other request: its method, address and body.
    called: Mutex<Vec<(String, String, Json)>>,
}

impl Scripted {
    fn new(answers: Vec<Json>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            ..Self::default()
        }
    }

    fn called(&self) -> Vec<(String, String, Json)> {
        self.called.lock().unwrap().clone()
    }
}

impl Effects for Scripted {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            if r.url.ends_with("/chat/completions") || r.url.ends_with("/messages") {
                self.asked.lock().unwrap().push(body);
                let next = self.answers.lock().unwrap().pop_front();
                let (status, body) = match next {
                    Some(a) => (200, a),
                    None => (
                        500,
                        json!({ "error": { "message": "the script has no more answers" } }),
                    ),
                };
                return Ok(Value::from_json(
                    &json!({ "status": status, "headers": {}, "body": body }),
                ));
            }
            self.called
                .lock()
                .unwrap()
                .push((r.method.clone(), r.url.clone(), body));
            Ok(Value::from_json(&json!({
                "status": 200, "headers": {}, "body": { "status": "shipped", "asked": r.url },
            })))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        let fields: BTreeMap<String, String> = if name == "model" {
            [
                ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                ("api_key".to_owned(), "sk-test".to_owned()),
                ("model".to_owned(), "small-1".to_owned()),
            ]
            .into()
        } else {
            BTreeMap::new()
        };
        Ok(Credential {
            kind: if name == "model" { "ai" } else { "test" }.to_owned(),
            fields,
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }

    fn workflow<'a>(&'a self, id: &'a str) -> Pending<'a> {
        Box::pin(async move {
            if id != "refunds" {
                return Err(format!("no workflow {id}"));
            }
            Ok(Value::from_json(&json!({
                "name": "Refunds",
                "steps": [{ "name": "refund", "set": { "refunded": "value.order", "amount": "value.amount * 1" } }],
            })))
        })
    }
}

/// The model calls tools.
fn calls(list: &[(&str, &str, Json)]) -> Json {
    let calls: Vec<Json> = list
        .iter()
        .map(|(id, name, args)| json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } }))
        .collect();
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": calls } }],
        "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
    })
}

fn says(text: &str) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
    })
}

fn go(workflow: &Workflow, input: &Json, effects: &dyn Effects) -> RunRecord {
    let event = Event {
        value: Value::from_json(input),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(workflow, &event, effects))
}

/// A run as its history keeps it whole.
fn kept(record: &RunRecord, input: &Json) -> Json {
    let mut kept = record.to_json();
    let fields = kept.as_object_mut().unwrap();
    fields.insert("run".to_owned(), json!("r-1"));
    fields.insert("event".to_owned(), input.clone());
    kept
}

fn shop() -> Json {
    json!({
        "name": "Shop helper",
        "steps": [
            {
                "name": "helper",
                "agent": {
                    "credential": "model",
                    "instructions": "You help the shop's customers.",
                    "input": "{{ value.text }}",
                    "tools": [
                        "think",
                        {
                            "name": "order_status",
                            "description": "The status of an order, by its id.",
                            "parameters": { "type": "object", "properties": { "id": { "type": "string" } }, "required": ["id"] },
                            "http": { "url": "https://shop.example.com/orders/{{ args.id }}" },
                        },
                        {
                            "name": "tell",
                            "description": "Writes to the customer.",
                            "parameters": {
                                "type": "object",
                                "properties": { "to": { "type": "string" }, "text": { "type": "string" }, "order": { "type": "string" } },
                                "required": ["to", "text", "order"],
                            },
                            "http": {
                                "method": "POST",
                                "url": "https://mail.example.com/send",
                                "json": { "to": "{{ args.to }}", "text": "Order {{ args.order }}: {{ args.text }}" },
                            },
                            "retry": { "attempts": 2, "wait": "1s" },
                        },
                        {
                            "name": "refund",
                            "description": "Refunds an order.",
                            "parameters": {
                                "type": "object",
                                "properties": { "order": { "type": "string" }, "amount": { "type": "number" } },
                                "required": ["order", "amount"],
                            },
                            "run_workflow": { "workflow": "refunds" },
                        },
                    ],
                },
            },
            { "name": "after", "set": { "said": "steps.helper.text" } },
        ],
    })
}

#[test]
fn an_agent_s_run_becomes_steps_that_make_its_calls_again_asking_no_model() {
    let definition = shop();
    let workflow = Workflow::from_json(&definition, None).unwrap();
    let input = json!({ "order": "A-1", "text": "Where is my order A-1? Refund it, please." });
    let agent = Scripted::new(vec![
        calls(&[
            ("c1", "order_status", json!({ "id": "A-1" })),
            ("c2", "notepad", json!({ "note": "Look it up, then write." })),
        ]),
        calls(&[
            (
                "c3",
                "tell",
                json!({ "to": "jane@example.com", "text": "it has shipped", "order": "A-1" }),
            ),
            ("c4", "cancel", json!({ "order": "A-1" })),
            ("c5", "refund", json!({ "order": "A-1", "amount": 5 })),
        ]),
        says("A-1 has shipped, and I refunded 5."),
    ]);
    let record = go(&workflow, &input, &agent);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let kept = kept(&record, &input);

    let made = draft(&workflow, &definition, &kept, None).unwrap();
    let d = &made.definition;
    let names: Vec<&str> = d["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["order_status", "tell", "refund"],
        "each call that ended well, its tool's own step, in order"
    );
    assert_eq!(made.calls, 3);
    // An argument that was the trigger's value reads it; any other is the value it was, masked when personal.
    assert_eq!(
        d["steps"][0]["http"]["url"],
        "https://shop.example.com/orders/{{ value.order }}"
    );
    let tell = &d["steps"][1]["http"];
    assert_eq!(tell["method"], "POST");
    assert_eq!(tell["json"]["text"], "Order {{ value.order }}: it has shipped");
    assert!(
        !d.to_string().contains("jane@example.com"),
        "an address the model gave is not kept in the draft: {d}"
    );
    assert_eq!(made.masked.get("email"), Some(&1));
    assert_eq!(d["steps"][1]["retry"], json!({ "attempts": 2, "wait": "1s" }));
    assert_eq!(
        d["steps"][2]["run_workflow"]["input"],
        r#"{"order": value.order, "amount": 5}"#
    );
    // What was left out, and why.
    assert_eq!(made.left_out.len(), 2, "{:?}", made.left_out);
    assert!(
        made.left_out[0].starts_with("notepad, turn 1: a note"),
        "{:?}",
        made.left_out
    );
    assert!(
        made.left_out[1].starts_with("cancel, turn 2: it failed"),
        "{:?}",
        made.left_out
    );
    assert!(
        made.from_trigger
            .iter()
            .any(|l| l == "order_status.id is the trigger's value.order"),
        "{:?}",
        made.from_trigger
    );
    // It says what it is: one run repeated, no model, a person checks it.
    let description = d["description"].as_str().unwrap();
    assert!(
        description.contains("Made from run r-1 of Shop helper"),
        "{description}"
    );
    assert!(description.contains("It asks no model"), "{description}");
    assert!(description.contains("a person checks each step"), "{description}");
    assert_eq!(d["name"], "Shop helper - one run, fixed");

    // The draft run on another trigger: the same calls, for that trigger's order, and no model asked.
    let fixed = Workflow::from_json(d, None).unwrap();
    let again = Scripted::new(Vec::new());
    let other = json!({ "order": "B-2", "text": "And B-2?" });
    let ran = go(&fixed, &other, &again);
    assert_eq!(ran.outcome, Outcome::Done, "{:?}", ran.outcome);
    assert!(again.asked.lock().unwrap().is_empty(), "the draft asks no model");
    let called = again.called();
    assert_eq!(called.len(), 2, "{called:?}");
    assert_eq!(
        (called[0].0.as_str(), called[0].1.as_str()),
        ("GET", "https://shop.example.com/orders/B-2")
    );
    assert_eq!(called[1].1, "https://mail.example.com/send");
    assert_eq!(called[1].2["text"], "Order B-2: it has shipped");
    let refund = ran.steps.iter().find(|s| s.name == "refund").unwrap();
    let refunded = refund.result.to_json();
    assert!(
        refunded.contains("B-2") && refunded.contains('5'),
        "the workflow run with the trigger's order and the amount the model gave: {refunded}"
    );

    // On the run's own trigger the same requests go out as the agent's calls made, but for what was masked.
    let same = Scripted::new(Vec::new());
    go(&fixed, &input, &same);
    let before: Vec<(String, String)> = agent.called().into_iter().map(|(m, u, _)| (m, u)).collect();
    let after: Vec<(String, String)> = same.called().into_iter().map(|(m, u, _)| (m, u)).collect();
    assert_eq!(before, after);
}

#[test]
fn a_run_that_did_not_end_well_or_an_agent_that_asks_a_model_makes_no_draft() {
    let mut definition = shop();
    let workflow = Workflow::from_json(&definition, None).unwrap();
    let input = json!({ "order": "A-1", "text": "Where is A-1?" });
    let failing = Scripted::new(vec![calls(&[("c1", "order_status", json!({ "id": "A-1" }))])]);
    let record = go(&workflow, &input, &failing);
    assert!(matches!(record.outcome, Outcome::Failed { .. }));
    let e = draft(&workflow, &definition, &kept(&record, &input), None).unwrap_err();
    assert!(e.starts_with("this run is failed"), "{e}");

    // A tool that is another agent asks a model: a draft of it would too.
    definition["steps"][0]["agent"]["tools"][1] = json!({
        "name": "order_status",
        "description": "Asks the orders agent.",
        "agent": { "credential": "model", "instructions": "You know the orders." },
    });
    let workflow = Workflow::from_json(&definition, None).unwrap();
    let agent = Scripted::new(vec![
        calls(&[("c1", "order_status", json!({ "input": "A-1?" }))]),
        says("Asked."),
        says("It is on its way."),
    ]);
    let record = go(&workflow, &input, &agent);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let e = draft(&workflow, &definition, &kept(&record, &input), None).unwrap_err();
    assert!(e.contains("which asks a model"), "{e}");
}
