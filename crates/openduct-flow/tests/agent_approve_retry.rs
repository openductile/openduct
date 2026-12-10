// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's tools that a person approves first (`approve`), and a tool tried again when it fails for a moment
//! (`retry`): a scripted model, a shop's service that is busy for its first calls, and people who answer as each test
//! says. No real model is asked.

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
use std::time::Duration;

use openduct_expr::Value;
use openduct_flow::approval::Ask;
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A scripted model, a shop whose first `busy` calls answer 503, and the people asked to approve.
#[derive(Default)]
struct Shop {
    answers: Mutex<VecDeque<Json>>,
    /// Every request the model was sent, its body.
    asked: Mutex<Vec<Json>>,
    /// Every call of the shop: its address.
    called: Mutex<Vec<String>>,
    busy: Mutex<u32>,
    /// What each person asked answers, in order: none left, nobody can be asked.
    yes: Mutex<VecDeque<bool>>,
    /// How long a person takes to answer.
    slow: Option<Duration>,
    approvals: Mutex<Vec<Ask>>,
}

impl Shop {
    fn new(answers: Vec<Json>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            ..Self::default()
        }
    }

    /// What the model was told of each tool call, in order.
    fn told(&self) -> Vec<String> {
        self.asked
            .lock()
            .unwrap()
            .last()
            .map(|body| {
                body["messages"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|m| m["role"] == "tool")
                    .map(|m| m["content"].as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Effects for Shop {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            if r.url.ends_with("/chat/completions") {
                let body: Json = serde_json::from_slice(&r.body.as_ref().unwrap().1).unwrap();
                self.asked.lock().unwrap().push(body);
                let next = self
                    .answers
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("the script has an answer");
                return Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": next }),
                ));
            }
            self.called.lock().unwrap().push(r.url.clone());
            let mut busy = self.busy.lock().unwrap();
            if *busy > 0 {
                *busy -= 1;
                return Ok(Value::from_json(
                    &json!({ "status": 503, "headers": {}, "body": { "error": "busy, try again" } }),
                ));
            }
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "refunded": true } }),
            ))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        assert_eq!(name, "model");
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: BTreeMap::from([
                ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                ("api_key".to_owned(), "stand-in-key".to_owned()),
                ("model".to_owned(), "small-1".to_owned()),
            ]),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }

    fn approve<'a>(&'a self, ask: Ask) -> Pending<'a> {
        Box::pin(async move {
            self.approvals.lock().unwrap().push(ask);
            if let Some(slow) = self.slow {
                tokio::time::sleep(slow).await;
            }
            match self.yes.lock().unwrap().pop_front() {
                Some(yes) => Ok(Value::Bool(yes)),
                None => Err("nobody can be asked here".to_owned()),
            }
        })
    }
}

/// The model calls a tool, in the standard shape.
fn calls(name: &str, args: &Json) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": [
            { "id": "c1", "type": "function", "function": { "name": name, "arguments": args.to_string() } }
        ] } }],
        "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
    })
}

/// The model answers.
fn says(text: &str) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
    })
}

/// A shop's helper whose `refund` tool has the settings given (`retry`, say) and whose agent has the ones given
/// (`approve`, `timeout`).
fn helper(tool: &str, agent: &str) -> String {
    format!(
        r#"
name: Refunds
steps:
  - name: helper
    agent:
      credential: model
      input: "{{{{ value.text }}}}"
      tools:
        - name: refund
          description: Refunds an order.
          parameters:
            type: object
            properties: {{ order: {{ type: string }} }}
            required: [order]
          http: {{ url: "https://shop.example.com/refunds/{{{{ args.order }}}}", method: POST }}
{tool}        - name: status
          description: An order's status.
          http: {{ url: "https://shop.example.com/status" }}
{agent}"#
    )
}

fn go(yaml: &str, shop: &Shop) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "text": "Refund A-1, please." })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, shop))
}

fn calls_of(record: &RunRecord) -> Json {
    let step = record.steps.iter().find(|s| s.name == "helper").unwrap();
    serde_json::from_str::<Json>(&step.result.to_json()).unwrap()["calls"].clone()
}

fn refund_then_answer() -> Shop {
    Shop::new(vec![
        calls("refund", &json!({ "order": "A-1" })),
        says("Refunded."),
    ])
}

#[test]
fn a_tool_busy_for_a_moment_is_tried_again_and_the_model_reads_only_its_answer() {
    let shop = refund_then_answer();
    *shop.busy.lock().unwrap() = 1;
    let record = go(&helper("          retry: { attempts: 2, wait: 1s }\n", ""), &shop);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(shop.called.lock().unwrap().len(), 2, "tried twice");
    let told = shop.told();
    assert_eq!(told.len(), 1);
    assert!(told[0].contains("refunded"), "{told:?}");
    assert!(
        !told[0].contains("error"),
        "the model never read the failure: {told:?}"
    );
}

#[test]
fn a_tool_without_retry_tells_the_model_at_once_and_one_out_of_tries_says_how_often() {
    let shop = refund_then_answer();
    *shop.busy.lock().unwrap() = 1;
    assert_eq!(go(&helper("", ""), &shop).outcome, Outcome::Done);
    assert_eq!(shop.called.lock().unwrap().len(), 1);
    assert!(shop.told()[0].contains("503"), "{:?}", shop.told());

    let shop = refund_then_answer();
    *shop.busy.lock().unwrap() = 5;
    assert_eq!(
        go(&helper("          retry: { attempts: 2, wait: 1s }\n", ""), &shop).outcome,
        Outcome::Done
    );
    assert_eq!(shop.called.lock().unwrap().len(), 2);
    assert!(shop.told()[0].contains("(tried 2 times)"), "{:?}", shop.told());
}

#[test]
fn a_call_of_a_tool_approve_names_runs_once_a_person_says_yes() {
    let shop = refund_then_answer();
    shop.yes.lock().unwrap().push_back(true);
    let record = go(&helper("", "      approve: [refund]\n"), &shop);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        *shop.called.lock().unwrap(),
        ["https://shop.example.com/refunds/A-1"]
    );
    let asked = shop.approvals.lock().unwrap();
    assert_eq!(asked.len(), 1);
    let ask = &asked[0];
    assert_eq!(
        (ask.tool.as_str(), ask.kind.as_str(), ask.place.as_str()),
        ("refund", "http", "the web")
    );
    assert_eq!(ask.what, r#"refund({"order":"A-1"})"#);
    assert_eq!(calls_of(&record)[0]["approval"]["approved"], true);
}

#[test]
fn a_call_a_person_refuses_or_nobody_can_answer_is_not_run_and_the_model_is_told() {
    let shop = refund_then_answer();
    shop.yes.lock().unwrap().push_back(false);
    let record = go(&helper("", "      approve: [refund]\n"), &shop);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert!(shop.called.lock().unwrap().is_empty(), "not run");
    assert!(
        shop.told()[0].contains("a person refused this call"),
        "{:?}",
        shop.told()
    );
    let call = &calls_of(&record)[0];
    assert_eq!(call["approval"]["approved"], false);
    assert!(call["error"].as_str().unwrap().contains("refused"));

    // A test run, a preview: nobody to ask.
    let shop = refund_then_answer();
    assert_eq!(
        go(&helper("", "      approve: [refund]\n"), &shop).outcome,
        Outcome::Done
    );
    assert!(shop.called.lock().unwrap().is_empty(), "not run");
    assert!(
        shop.told()[0].contains("this call needs a person's approval first: nobody can be asked here"),
        "{:?}",
        shop.told()
    );
}

#[test]
fn a_tool_approve_does_not_name_runs_unasked() {
    let shop = Shop::new(vec![calls("status", &json!({})), says("It shipped.")]);
    let record = go(&helper("", "      approve: [refund]\n"), &shop);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert!(shop.approvals.lock().unwrap().is_empty());
    assert_eq!(*shop.called.lock().unwrap(), ["https://shop.example.com/status"]);
    assert!(calls_of(&record)[0].get("approval").is_none());
}

#[test]
fn the_time_a_person_takes_is_not_the_agents() {
    let mut shop = refund_then_answer();
    shop.slow = Some(Duration::from_millis(1_500));
    shop.yes.lock().unwrap().push_back(true);
    let record = go(&helper("", "      approve: [refund]\n      timeout: 1s\n"), &shop);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(shop.called.lock().unwrap().len(), 1, "run once approved");
    assert!(calls_of(&record)[0]["approval"]["waited_ms"].as_u64().unwrap() >= 1_500);
}
