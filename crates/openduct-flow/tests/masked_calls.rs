// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's model calls, masked: an `ai` step's and a classify step's model are sent placeholders, the `ai` step's
//! result has the values back, each step's record counts what its call masked - and nothing logged on the way holds a
//! value. The only test of its file: what
//! it listens to is logged from places other tests would reach first, with no one listening, and so silence for it.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A model that answers in turn - or, with nothing to say, with what it was sent - and keeps each request.
#[derive(Default)]
struct Echo {
    answers: Mutex<VecDeque<Option<String>>>,
    sent: Mutex<Vec<Json>>,
}

impl Effects for Echo {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = serde_json::from_slice(&r.body.unwrap().1).unwrap();
            let echoed = body["messages"]
                .as_array()
                .and_then(|m| m.last())
                .map(|m| m["content"].clone())
                .unwrap_or_default();
            let said = match self.answers.lock().unwrap().pop_front().flatten() {
                Some(answer) => Json::String(answer),
                None => echoed,
            };
            self.sent.lock().unwrap().push(body);
            Ok(Value::from_json(&json!({ "status": 200, "headers": {}, "body": {
                "model": "small-1",
                "choices": [{ "index": 0, "message": { "role": "assistant", "content": said }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 9, "completion_tokens": 3 },
            } })))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Ok(Value::Null) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name != "model" {
            return Err(format!("no credential {name}"));
        }
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: [
                ("base_url", "https://model.example.com/v1"),
                ("model", "small-1"),
                ("api_key", "sk-made-up"),
            ]
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect::<BTreeMap<_, _>>(),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
}

/// Everything logged while it listens, as text.
#[derive(Clone, Default)]
struct Heard(Arc<Mutex<String>>);

struct Fields<'a>(&'a Mutex<String>);

impl tracing::field::Visit for Fields<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn fmt::Debug) {
        if let Ok(mut heard) = self.0.lock() {
            heard.push_str(&format!("{field}={value:?} "));
        }
    }
}

impl tracing::Subscriber for Heard {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        span.record(&mut Fields(&self.0));
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Fields(&self.0));
    }
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        event.record(&mut Fields(&self.0));
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

const STEPS: &str = r#"
name: Reply
steps:
  - name: reply
    ai: { credential: model, prompt: "{{ value.text }}" }
  - name: sort
    classify:
      credential: model
      text: "{{ value.text }}"
      categories:
        - name: billing
          description: Payments, invoices, refunds
          steps:
            - name: to_billing
              set: { said: "{{ value.text }}" }
"#;

const TEXT: &str =
    "Mail ann.lee@mail.example (card 4111 1111 1111 1111) the key sk_live_4111111111111111111111.";

#[test]
fn a_step_s_model_is_sent_placeholders_its_result_has_the_values_and_nothing_logged_holds_one() {
    let workflow = Workflow::parse(STEPS).unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "text": TEXT })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    let model = Echo {
        answers: Mutex::new(VecDeque::from([
            None,
            Some(r#"{"category": "billing"}"#.to_owned()),
        ])),
        ..Echo::default()
    };
    let heard = Heard::default();
    let record = tracing::subscriber::with_default(heard.clone(), || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(run(&workflow, &event, &model))
    });
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let names: Vec<&str> = record.steps.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["reply", "sort", "to_billing"]);
    let sent = model.sent.lock().unwrap();
    assert_eq!(sent.len(), 2, "the ai step's call, then the classify step's");
    for asked in sent.iter() {
        let asked = asked["messages"].to_string();
        assert!(
            asked.contains("Mail [email 1] (card [card 1]) the key [secret 1]."),
            "{asked}"
        );
        for value in ["ann.lee@mail.example", "4111", "sk_live"] {
            assert!(!asked.contains(value), "{value} sent: {asked}");
        }
    }
    let result: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(result["text"], TEXT, "the values are back in its result");
    let counted = BTreeMap::from([("card", 1), ("email", 1), ("secret", 1)]);
    assert_eq!(record.steps[0].masked, counted, "the ai step's call");
    assert_eq!(record.steps[1].masked, counted, "the classify step's call");
    assert!(record.steps[2].masked.is_empty(), "a step that asks no model");
    let said: Json = serde_json::from_str(&record.steps[2].result.to_json()).unwrap();
    assert_eq!(said["said"], TEXT, "the steps after see the values");
    let heard = heard.0.lock().unwrap().clone();
    assert!(heard.contains("masked"), "the counts are logged: {heard}");
    for value in ["ann.lee@mail.example", "4111", "sk_live"] {
        assert!(!heard.contains(value), "{value} logged: {heard}");
    }
}
