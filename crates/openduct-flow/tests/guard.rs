// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Guards, as a step and as an agent's: personal data masked before a model reads it, words, patterns, links and
//! JSON refused without one, topics judged by a stand-in model on the masked text, a refused input never sent. No
//! real model is asked; every value is made up.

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
use openduct_flow::{Credential, DryRun, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A model answering in turn, keeping what it was sent.
#[derive(Default)]
struct Model {
    answers: Mutex<VecDeque<String>>,
    asked: Mutex<Vec<Json>>,
}

impl Model {
    fn new(answers: &[&str]) -> Self {
        Self {
            answers: Mutex::new(answers.iter().map(|a| (*a).to_owned()).collect()),
            ..Self::default()
        }
    }

    /// Everything the model was sent, as one text.
    fn heard(&self) -> String {
        self.asked.lock().unwrap().iter().map(Json::to_string).collect()
    }
}

impl Effects for Model {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = serde_json::from_slice(&r.body.unwrap().1).unwrap();
            self.asked.lock().unwrap().push(body);
            let said = self
                .answers
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| "(no more)".to_owned());
            Ok(Value::from_json(&json!({ "status": 200, "headers": {}, "body": {
                "model": "small-1",
                "choices": [{ "index": 0, "message": { "role": "assistant", "content": said }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 9, "completion_tokens": 3 },
            } })))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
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

fn go(yaml: &str, input: Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap_or_else(|e| panic!("{e}\n{yaml}"));
    let event = Event {
        value: Value::from_json(&input),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn guard(settings: &str) -> String {
    format!(
        "name: Guarded\nsteps:\n  - name: checked\n    guard:\n      text: \"{{{{ value.text }}}}\"\n{settings}"
    )
}

const MESSAGE: &str = "I am ann.lee@mail.example, card 4111 1111 1111 1111. See https://deals.example/x and https://shop.example/help.";

#[test]
fn a_guard_masks_personal_data_and_refuses_what_it_is_told_to_without_a_model() {
    let r = result(
        &go(
            &guard("      mask: personal\n"),
            json!({ "text": MESSAGE }),
            &DryRun::default(),
        ),
        "checked",
    );
    assert_eq!(
        r["text"],
        "I am [email], card [card]. See https://deals.example/x and https://shop.example/help."
    );
    assert_eq!(
        (r["passed"].clone(), r["masked"].clone()),
        (json!(true), json!(2))
    );
    assert_eq!(
        r["found"][0],
        json!({ "kind": "email", "start": 5, "end": 25 }),
        "where, never what"
    );
    assert!(
        !r.to_string().contains("ann.lee"),
        "the value is in no record: {r}"
    );

    let settings = "      mask: [email]\n      refuse:\n        found: [card]\n        words: [Card]\n        patterns: ['deals\\.']\n        links: { allow: [shop.example] }\n";
    let r = result(
        &go(&guard(settings), json!({ "text": MESSAGE }), &DryRun::default()),
        "checked",
    );
    assert_eq!(r["passed"], false);
    let why: Vec<&str> = r["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["why"].as_str().unwrap())
        .collect();
    assert_eq!(
        why,
        [
            "1 card found",
            "it says card",
            "it matches pattern 1",
            "it links to deals.example"
        ]
    );
    assert!(
        r["text"].as_str().unwrap().contains("4111"),
        "found, refused, but not masked: card is not in mask"
    );

    // JSON: the text must be JSON, of the shape asked.
    let settings = "      refuse:\n        json: { schema: { type: object, required: [id] } }\n";
    let ok = result(
        &go(
            &guard(settings),
            json!({ "text": "{\"id\": 7}" }),
            &DryRun::default(),
        ),
        "checked",
    );
    assert_eq!(ok["passed"], true);
    let wrong = result(
        &go(
            &guard(settings),
            json!({ "text": "{\"name\": 7}" }),
            &DryRun::default(),
        ),
        "checked",
    );
    assert_eq!(wrong["refused"][0]["check"], "json");
    let not = result(
        &go(&guard(settings), json!({ "text": "hello" }), &DryRun::default()),
        "checked",
    );
    assert!(
        not["refused"][0]["why"]
            .as_str()
            .unwrap()
            .starts_with("it is not JSON")
    );

    // stop: a refused text fails the step, saying why.
    let record = go(
        &guard("      refuse: { words: [refund] }\n      stop: true\n"),
        json!({ "text": "A refund now!" }),
        &DryRun::default(),
    );
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{:?}", record.outcome)
    };
    assert!(error.contains("the text was refused: it says refund"), "{error}");
}

#[test]
fn topics_are_judged_by_a_model_on_the_masked_text_and_only_when_nothing_else_refused() {
    let settings = "      mask: personal\n      refuse:\n        topics: [politics, medical advice]\n        words: [password]\n      credential: model\n";
    let model = Model::new(&[r#"{"categories": ["politics"]}"#]);
    let r = result(
        &go(
            &guard(settings),
            json!({ "text": "Vote for me, ann.lee@mail.example" }),
            &model,
        ),
        "checked",
    );
    assert_eq!(
        r["refused"],
        json!([{ "check": "topics", "why": "it is about politics" }])
    );
    let heard = model.heard();
    assert!(
        heard.contains("[email]") && !heard.contains("ann.lee"),
        "the model read the masked text: {heard}"
    );
    // Refused by a word first: the model is not asked.
    let model = Model::new(&[]);
    let r = result(
        &go(&guard(settings), json!({ "text": "my password is x" }), &model),
        "checked",
    );
    assert_eq!(r["refused"][0]["check"], "words");
    assert!(model.asked.lock().unwrap().is_empty());
    // Nothing refused: passed.
    let model = Model::new(&[r#"{"categories": ["other"]}"#]);
    assert_eq!(
        result(
            &go(&guard(settings), json!({ "text": "Open on Sunday?" }), &model),
            "checked"
        )["passed"],
        true
    );
    // A test run asks no model, and says so.
    let r = result(
        &go(
            &guard(settings),
            json!({ "text": "Open on Sunday?" }),
            &DryRun::default(),
        ),
        "checked",
    );
    assert!(r.get("test").is_some(), "{r}");
}

fn agent(guard: &str) -> String {
    format!(
        "name: Helper\nsteps:\n  - name: helper\n    agent:\n      credential: model\n      instructions: Answer briefly.\n      input: \"{{{{ value.text }}}}\"\n      guard:\n{guard}"
    )
}

#[test]
fn an_agent_s_guard_masks_its_input_refuses_without_the_model_and_masks_its_answer() {
    let settings = "        mask: personal\n        refuse: { words: [wire transfer] }\n        refusal: Please ask the shop's staff.\n";
    let model = Model::new(&["Your card 4111 1111 1111 1111 is on file."]);
    let r = result(
        &go(
            &agent(settings),
            json!({ "text": "Is ann.lee@mail.example on file?" }),
            &model,
        ),
        "helper",
    );
    let heard = model.heard();
    assert!(
        heard.contains("Is [email] on file?") && !heard.contains("ann.lee"),
        "{heard}"
    );
    assert_eq!(r["text"], "Your card [card] is on file.");
    assert_eq!(r["guard"]["input"]["masked"], 1);
    assert_eq!(r["guard"]["answer"]["masked"], 1);
    // Refused: the model is not asked, and the refusal answers.
    let model = Model::new(&[]);
    let r = result(
        &go(
            &agent(settings),
            json!({ "text": "Send a wire transfer now" }),
            &model,
        ),
        "helper",
    );
    assert_eq!(
        (r["text"].clone(), r["refused"].clone()),
        (json!("Please ask the shop's staff."), json!(true))
    );
    assert!(model.asked.lock().unwrap().is_empty(), "never sent");
    // An answer refused is replaced by the refusal.
    let settings = "        refuse: { links: true }\n";
    let model = Model::new(&["See https://other.example/deal"]);
    let r = result(
        &go(&agent(settings), json!({ "text": "Any deals?" }), &model),
        "helper",
    );
    assert_eq!(r["text"], "I can't help with that.");
    assert_eq!(r["guard"]["answer"]["refused"][0]["check"], "links");
}

#[test]
fn a_guard_s_settings_are_checked_when_the_workflow_is_read() {
    let read = |yaml: String| Workflow::parse(&yaml).map(|_| ()).unwrap_err();
    assert!(read(guard("      mask: names\n")).contains("guard.mask: personal, all, or a list"));
    assert!(read(guard("      colour: red\n")).contains("guard.colour: not a setting of a guard"));
    assert!(read(guard("      refuse: { colours: [red] }\n")).contains("refuse.colours: not a check"));
    assert!(read(guard("      refuse: { patterns: ['(unclosed'] }\n")).contains("refuse.patterns[0]"));
    assert!(
        read(guard("      refuse: { topics: [politics] }\n")).contains("guard.credential: the AI credential")
    );
    assert!(read(guard("      stop: true\n")).contains("nothing to do"));
    assert!(read(guard("      refuse: { json: { schema: { type: 7 } } }\n")).contains("refuse.json.schema"));
    assert!(
        read(agent("        stop: true\n        mask: all\n"))
            .contains("guard.stop: not a setting of a guard")
    );
    // An agent's topics are judged by its own model unless its guard names another.
    assert!(Workflow::parse(&agent("        refuse: { topics: [politics] }\n")).is_ok());
}
