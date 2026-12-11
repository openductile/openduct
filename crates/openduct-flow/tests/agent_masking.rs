// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent whose model is sent placeholders for the personal data in its input, and calls a tool with one: written
//! as it was given, or another way as the whole argument, the tool is run with the value; made up, the tool is not
//! run with it as if it were a value. The model is a script of answers that keeps each request; no real model is asked.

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
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

const ADDRESS: &str = "mira.oakhurst@mail.example";

/// Effects with a scripted model, and a customer list that knows one address.
#[derive(Default)]
struct Scripted {
    messages_api: bool,
    unmasked: bool,
    answers: Mutex<VecDeque<Json>>,
    /// Every request the model was sent, as text.
    asked: Mutex<Vec<String>>,
    /// Every address the customer list was asked for.
    looked_up: Mutex<Vec<String>>,
}

impl Scripted {
    fn new(answers: Vec<Json>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            ..Self::default()
        }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn looked_up(&self) -> Vec<String> {
        self.looked_up.lock().unwrap().clone()
    }
}

impl Effects for Scripted {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let sent = r
                .body
                .as_ref()
                .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            if r.url.ends_with("/chat/completions") || r.url.ends_with("/messages") {
                self.asked.lock().unwrap().push(sent);
                let body = self.answers.lock().unwrap().pop_front().unwrap();
                return Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": body }),
                ));
            }
            let asked: Json = serde_json::from_str(&sent).unwrap();
            let email = asked["email"].as_str().unwrap_or_default().to_owned();
            let found = email == ADDRESS;
            self.looked_up.lock().unwrap().push(email);
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "found": found } }),
            ))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name != "model" {
            return Ok(Credential {
                kind: "test".to_owned(),
                fields: BTreeMap::new(),
            });
        }
        let mut fields: BTreeMap<String, String> = [
            ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
            ("model".to_owned(), "small-1".to_owned()),
        ]
        .into();
        if self.messages_api {
            fields.insert("api".to_owned(), "messages".to_owned());
        }
        Ok(Credential {
            kind: "ai".to_owned(),
            fields,
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }

    fn model_calls_masked(&self) -> bool {
        !self.unmasked
    }
}

/// The model looks a customer up by `email`, in the standard shape.
fn finds(email: &str) -> Json {
    let arguments = json!({ "email": email }).to_string();
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": [
            { "id": "c1", "type": "function", "function": { "name": "find_customer", "arguments": arguments } },
        ] } }],
        "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
    })
}

/// The model answers, in the standard shape.
fn says(text: &str) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
    })
}

fn go(effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(DESK).unwrap();
    let text = format!("Look up the customer with the e-mail address {ADDRESS}.");
    let event = Event {
        value: Value::from_json(&json!({ "text": text })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    let record = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects));
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    record
}

fn calls(record: &RunRecord) -> Vec<Json> {
    let result: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    result["calls"].as_array().unwrap().clone()
}

const DESK: &str = r#"
name: Desk
steps:
  - name: desk
    agent:
      credential: model
      instructions: You answer questions about customers, using the tools.
      input: "{{ value.text }}"
      tools:
        - name: find_customer
          description: Finds a customer by e-mail address.
          parameters:
            type: object
            properties: { email: { type: string } }
            required: [email]
          http:
            method: POST
            url: "https://crm.example.com/find"
            json: { email: "{{ args.email }}" }
"#;

#[test]
fn a_placeholder_written_as_it_was_given_reaches_the_tool_as_its_value() {
    let effects = Scripted::new(vec![finds("[email 1]"), says("Found [email 1].")]);
    let record = go(&effects);
    assert_eq!(effects.looked_up(), [ADDRESS]);
    for asked in effects.asked() {
        assert!(asked.contains("[email 1]") && !asked.contains(ADDRESS), "{asked}");
    }
    let calls = calls(&record);
    assert_eq!(calls[0]["arguments"]["email"], ADDRESS);
    assert_eq!(calls[0]["result"]["body"]["found"], true);
}

#[test]
fn a_placeholder_made_up_never_reaches_the_tool_and_the_model_is_told_to_call_again() {
    for (made_up, shape) in [("[email 7]", false), ("<email 7>", false), ("[email 7]", true)] {
        let first = if shape {
            json!({ "model": "small-1", "stop_reason": "tool_use",
                "content": [{ "type": "tool_use", "id": "t1", "name": "find_customer", "input": { "email": made_up } }],
                "usage": { "input_tokens": 40, "output_tokens": 10 } })
        } else {
            finds(made_up)
        };
        let then = if shape {
            json!({ "model": "small-1", "stop_reason": "end_turn",
                "content": [{ "type": "text", "text": "I could not look them up." }],
                "usage": { "input_tokens": 40, "output_tokens": 10 } })
        } else {
            says("I could not look them up.")
        };
        let effects = Scripted {
            messages_api: shape,
            ..Scripted::new(vec![first, then])
        };
        let record = go(&effects);
        assert!(
            effects.looked_up().is_empty(),
            "{made_up}: {:?}",
            effects.looked_up()
        );
        let calls = calls(&record);
        let error = calls[0]["error"].as_str().unwrap();
        assert!(
            error.starts_with("the tool was not run: the argument \"email\" holds")
                && error.contains("it stands for no value in this conversation"),
            "{error}"
        );
        // The model reads why, as the call's result; what it reads holds no value.
        let asked = effects.asked();
        assert!(asked[1].contains("the tool was not run"), "{}", asked[1]);
        assert!(!asked[1].contains(ADDRESS), "{}", asked[1]);
    }
}

#[test]
fn with_masking_off_what_the_model_writes_is_what_the_tool_is_given() {
    let effects = Scripted {
        unmasked: true,
        ..Scripted::new(vec![finds("email 1"), says("Nobody.")])
    };
    let record = go(&effects);
    assert_eq!(effects.looked_up(), ["email 1"]);
    assert!(effects.asked()[0].contains(ADDRESS));
    assert!(calls(&record)[0].get("error").is_none());
}

#[test]
fn a_placeholder_written_another_way_as_the_whole_argument_reaches_the_tool_as_its_value() {
    // As a local model wrote it: the words, without their brackets.
    for wrote in ["email 1", "<email 1>", "[EMAIL_1]"] {
        let effects = Scripted::new(vec![finds(wrote), says("Found.")]);
        let record = go(&effects);
        assert_eq!(effects.looked_up(), [ADDRESS], "{wrote}");
        let calls = calls(&record);
        assert!(calls[0].get("error").is_none(), "{wrote}: {}", calls[0]);
        assert_eq!(calls[0]["arguments"]["email"], ADDRESS);
        // The model was never sent the address: not in its input, not in what its tool was asked.
        let asked = effects.asked();
        assert!(asked.iter().all(|a| !a.contains(ADDRESS)), "{asked:?}");
        assert!(asked[1].contains("[email 1]"), "{}", asked[1]);
    }
    // A number that names no masked value is not one: the words are what the tool is asked for.
    let effects = Scripted::new(vec![finds("email 2"), says("Nobody.")]);
    go(&effects);
    assert_eq!(effects.looked_up(), ["email 2"]);
}
