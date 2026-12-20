// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent step that goes wrong part of the way: what its record keeps of the turns and calls made before it failed,
//! a setting its model refuses, and a tool's refusal of what the model gave it. The model is a script of answers,
//! each with its HTTP status; no real model is asked.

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

/// Effects with a scripted model: each request to it answered by the next status and body given, in order.
#[derive(Default)]
struct Scripted {
    messages_api: bool,
    answers: Mutex<VecDeque<(u16, Json)>>,
    /// Every request the model was sent, its body.
    asked: Mutex<Vec<Json>>,
    /// Every other request: its address.
    called: Mutex<Vec<String>>,
}

impl Scripted {
    fn new(answers: Vec<(u16, Json)>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            ..Self::default()
        }
    }

    fn asked(&self) -> Vec<Json> {
        self.asked.lock().unwrap().clone()
    }

    fn called(&self) -> Vec<String> {
        self.called.lock().unwrap().clone()
    }
}

impl Effects for Scripted {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            if r.url.ends_with("/chat/completions") || r.url.ends_with("/messages") {
                let body: Json = r
                    .body
                    .as_ref()
                    .and_then(|(_, b)| serde_json::from_slice(b).ok())
                    .unwrap_or(Json::Null);
                self.asked.lock().unwrap().push(body);
                let (status, body) = self.answers.lock().unwrap().pop_front().unwrap_or((
                    500,
                    json!({ "error": { "message": "the script has no more answers" } }),
                ));
                return Ok(Value::from_json(
                    &json!({ "status": status, "headers": {}, "body": body }),
                ));
            }
            self.called.lock().unwrap().push(r.url.clone());
            // A service that answers with the headers a real one sends.
            if r.url.ends_with("/headers") {
                return Ok(Value::from_json(&json!({
                    "status": 201,
                    "headers": {
                        "date": "Tue, 08 Dec 2026 14:18:05 GMT", "server": "ops/1.2", "set-cookie": "session=abc123",
                        "cache-control": "no-store", "Location": "https://ops.example.com/jobs/7",
                    },
                    "body": { "status": "restarting" },
                })));
            }
            // The service knows no service by the text "NULL", as a CRM knows no lead by it.
            if r.url.ends_with("/NULL") {
                return Ok(Value::from_json(
                    &json!({ "status": 404, "headers": {}, "body": { "error": "no service with that name" } }),
                ));
            }
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "status": "restarted" } }),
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
            ("api_key".to_owned(), "sk-secret-key".to_owned()),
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
}

/// The model calls tools, in the standard shape.
fn calls(list: &[(&str, &str, Json)]) -> (u16, Json) {
    let calls: Vec<Json> = list
        .iter()
        .map(|(id, name, args)| json!({ "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } }))
        .collect();
    (
        200,
        json!({
            "model": "small-1",
            "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": "On it.", "tool_calls": calls } }],
            "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
        }),
    )
}

/// The model answers, in the standard shape.
fn says(text: &str) -> (u16, Json) {
    (
        200,
        json!({
            "model": "small-1",
            "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
            "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
        }),
    )
}

fn go(yaml: &str, input: Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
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
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

const OPS: &str = r#"
name: Ops helper
steps:
  - name: helper
    agent:
      credential: model
      instructions: You keep the services running.
      input: "{{ value.text }}"
      tools:
        - name: restart
          description: Restarts a service, by its name.
          parameters:
            type: object
            properties: { service: { type: string } }
            required: [service]
          http:
            method: POST
            url: "https://ops.example.com/restart/{{ args.service }}"
  - name: after
    set: { failed: "has(steps.helper.error)" }
"#;

#[test]
fn a_failed_agent_keeps_the_turns_and_calls_made_before_it_failed() {
    // The tool ran - it restarted a service - and then the model stopped with nothing.
    let nothing = (
        200,
        json!({
            "model": "small-1",
            "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null } }],
            "usage": { "prompt_tokens": 70, "completion_tokens": 0 },
        }),
    );
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "billing" }))]),
        nothing,
    ]);
    let record = go(OPS, json!({ "text": "billing is down" }), &effects);
    match &record.outcome {
        Outcome::Failed { at, error } => {
            assert_eq!(at, "helper");
            assert_eq!(error, "the model gave no answer (it stopped: tool_calls)");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(effects.called(), ["https://ops.example.com/restart/billing"]);
    let r = result(&record, "helper");
    assert_eq!(r["error"], "the model gave no answer (it stopped: tool_calls)");
    assert_eq!(r["calls"].as_array().unwrap().len(), 1, "{r}");
    assert_eq!(
        (
            &r["calls"][0]["tool"],
            &r["calls"][0]["arguments"],
            &r["calls"][0]["turn"]
        ),
        (&json!("restart"), &json!({ "service": "billing" }), &json!(1))
    );
    assert_eq!(r["calls"][0]["result"]["body"]["status"], "restarted");
    assert_eq!(r["turns"].as_array().unwrap().len(), 1);
    assert_eq!(r["turns"][0]["tool_calls"], json!(["restart"]));
    let roles: Vec<&str> = r["transcript"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["role"].as_str().unwrap())
        .collect();
    assert_eq!(roles, ["system", "user", "assistant", "tool"]);
    assert_eq!(
        r["usage"],
        json!({ "prompt_tokens": 40, "completion_tokens": 10, "total_tokens": 50 })
    );
    assert_eq!(
        (&r["metrics"]["turns"], &r["metrics"]["tool_calls"]),
        (&json!(1), &json!(1))
    );
    assert!(r.get("text").is_none(), "it has no answer: {r}");
}

#[test]
fn a_failed_agent_s_record_is_read_by_the_steps_after_it_when_the_run_goes_on() {
    let workflow = OPS.replace("  - name: helper\n", "  - name: helper\n    on_error: continue\n");
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "billing" }))]),
        (
            529,
            json!({ "error": { "message": "the service is overloaded" } }),
        ),
    ]);
    let record = go(&workflow, json!({ "text": "billing is down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "helper");
    assert_eq!(r["error"], "the model answered 529: the service is overloaded");
    assert_eq!(r["calls"][0]["tool"], "restart");
    assert_eq!(result(&record, "after")["failed"], true);
}

#[test]
fn an_agent_stopped_by_a_limit_keeps_what_it_did_and_one_that_never_asked_keeps_its_error_alone() {
    // Its turns ran out: both turns and both calls are in the record.
    let workflow = OPS.replace("      tools:\n", "      max_turns: 2\n      tools:\n");
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "a" }))]),
        calls(&[("c2", "restart", json!({ "service": "b" }))]),
        calls(&[("c3", "restart", json!({ "service": "c" }))]),
    ]);
    let record = go(&workflow, json!({ "text": "go" }), &effects);
    let r = result(&record, "helper");
    assert_eq!(r["error"], "the agent did not finish in 2 turns (max_turns)");
    assert_eq!(
        (
            r["turns"].as_array().unwrap().len(),
            r["calls"].as_array().unwrap().len()
        ),
        (2, 2)
    );
    assert_eq!(r["usage"]["total_tokens"], 100);
    // It failed before its model was asked: there is nothing to keep but why - and that no request was the cause, as
    // every failed step says (`error_kind`).
    let record = go(OPS, json!({ "text": "" }), &Scripted::new(vec![says("never")]));
    assert_eq!(
        result(&record, "helper"),
        json!({ "error": "input: the agent's goal is empty in this run", "error_kind": "failed" })
    );
    // The first request was refused: the record says so, with no turns made.
    let effects = Scripted::new(vec![(401, json!({ "error": { "message": "bad key" } }))]);
    let record = go(OPS, json!({ "text": "go" }), &effects);
    let r = result(&record, "helper");
    assert_eq!(r["error"], "the model answered 401: bad key");
    assert_eq!((&r["turns"], &r["calls"]), (&json!([]), &json!([])));
    assert_eq!(r["usage"]["total_tokens"], 0);
}

#[test]
fn a_step_tried_again_keeps_what_its_last_try_did() {
    let workflow = OPS.replace(
        "  - name: helper\n",
        "  - name: helper\n    retry: { attempts: 2, wait: 1ms }\n",
    );
    let down = || (503, json!({ "error": { "message": "down" } }));
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "a" }))]),
        down(),
        down(),
    ]);
    let record = go(&workflow, json!({ "text": "go" }), &effects);
    let failed = record.steps.iter().find(|s| s.name == "helper").unwrap();
    assert_eq!(failed.attempts, 2);
    let r = result(&record, "helper");
    assert_eq!(r["error"], "the model answered 503: down");
    assert_eq!(r["calls"], json!([]), "the last try made no call: {r}");
}

/// What the model was told of tool call `id`, in the request after it.
fn told_of(asked: &Json, id: &str) -> String {
    let message = asked["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool" && m["tool_call_id"] == id)
        .unwrap_or_else(|| panic!("no result of {id} in {asked}"));
    message["content"].as_str().unwrap().to_owned()
}

#[test]
fn a_tool_s_refusal_of_an_argument_goes_back_to_the_model_which_may_call_again() {
    // The model writes the text "NULL" where a name belongs, and the service refuses it: the refusal is that call's
    // result, the model is asked again with it, calls again with the name, and the step ends well.
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "NULL" }))]),
        calls(&[("c2", "restart", json!({ "service": "billing" }))]),
        says("billing is running again."),
    ]);
    let record = go(OPS, json!({ "text": "billing is down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        effects.called(),
        [
            "https://ops.example.com/restart/NULL",
            "https://ops.example.com/restart/billing"
        ]
    );
    let asked = effects.asked();
    assert_eq!(asked.len(), 3);
    let told = told_of(&asked[1], "c1");
    assert!(
        told.contains("404") && told.contains("no service with that name"),
        "{told}"
    );
    let r = result(&record, "helper");
    assert!(r["calls"][0]["error"].as_str().unwrap().contains("404"), "{r}");
    assert!(r["calls"][1].get("error").is_none(), "{r}");
    assert_eq!(r["text"], "billing is running again.");

    // A model that does not call again answers with what it has: the step still ends well, its record holding the
    // refused call - as the local model's lead lookups by "NULL" did.
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "NULL" }))]),
        says("It could not be restarted."),
    ]);
    let record = go(OPS, json!({ "text": "billing is down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "helper");
    assert_eq!(r["calls"].as_array().unwrap().len(), 1);
    assert!(told_of(&effects.asked()[1], "c1").contains("no service with that name"));

    // A tool that takes the service's answer whatever its status gives the refusal as its result, not as an error:
    // it reaches the model the same way.
    let workflow = OPS.replace(
        "            method: POST\n",
        "            method: POST\n            fail_on_status: false\n",
    );
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "NULL" }))]),
        calls(&[("c2", "restart", json!({ "service": "billing" }))]),
        says("billing is running again."),
    ]);
    let record = go(&workflow, json!({ "text": "billing is down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "helper");
    assert!(r["calls"][0].get("error").is_none(), "{r}");
    assert_eq!(r["calls"][0]["result"]["status"], 404);
    assert!(told_of(&effects.asked()[1], "c1").contains("no service with that name"));
    assert_eq!(effects.called().len(), 2);
}

/// The model calls a tool, in the `messages` shape, with the `usage` its service reports.
fn uses(id: &str, name: &str, input: Json, usage: Json) -> (u16, Json) {
    (
        200,
        json!({
            "model": "small-1", "stop_reason": "tool_use",
            "content": [{ "type": "tool_use", "id": id, "name": name, "input": input }],
            "usage": usage,
        }),
    )
}

#[test]
fn the_token_limit_counts_what_a_service_read_from_its_cache() {
    // A service that keeps the conversation's start in its cache: a few tokens read afresh each turn, the rest from
    // the cache. The step's limit is on all of them.
    let turn = |id: &str| {
        uses(
            id,
            "restart",
            json!({ "service": "billing" }),
            json!({ "input_tokens": 6, "cache_read_input_tokens": 300, "output_tokens": 24 }),
        )
    };
    let workflow = OPS.replace("      tools:\n", "      max_total_tokens: 400\n      tools:\n");
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![turn("t1"), turn("t2"), turn("t3")])
    };
    let record = go(&workflow, json!({ "text": "billing is down" }), &effects);
    match &record.outcome {
        Outcome::Failed { error, .. } => assert_eq!(
            error,
            "the agent used 660 tokens, its most is 400 (max_total_tokens)"
        ),
        other => panic!("{other:?}"),
    }
    let r = result(&record, "helper");
    assert_eq!(r["turns"][0]["prompt_tokens"], 306);
    assert_eq!(
        r["usage"],
        json!({ "prompt_tokens": 612, "completion_tokens": 48, "total_tokens": 660, "cache_read_tokens": 600 })
    );
    // Under the limit with the cached part counted, the step ends well, and says what it used.
    let workflow = OPS.replace("      tools:\n", "      max_total_tokens: 1000\n      tools:\n");
    let done = (
        200,
        json!({
            "model": "small-1", "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "Restarted." }],
            "usage": { "input_tokens": 9, "cache_read_input_tokens": 320, "cache_creation_input_tokens": 1, "output_tokens": 5 },
        }),
    );
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![turn("t1"), done])
    };
    let record = go(&workflow, json!({ "text": "billing is down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        result(&record, "helper")["usage"],
        json!({ "prompt_tokens": 636, "completion_tokens": 29, "total_tokens": 665, "cache_read_tokens": 620, "cache_write_tokens": 1 })
    );
}

/// A service's refusal of a request, as the `messages` shape gives one.
fn refuses(message: &str) -> (u16, Json) {
    (
        400,
        json!({ "type": "error", "error": { "type": "invalid_request_error", "message": message } }),
    )
}

/// The model answers, in the `messages` shape.
fn answers(text: &str) -> (u16, Json) {
    (
        200,
        json!({
            "model": "small-1", "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": text }],
            "usage": { "input_tokens": 40, "output_tokens": 10 },
        }),
    )
}

#[test]
fn a_model_that_refuses_temperature_is_asked_again_without_it_once_and_the_record_says_so() {
    let workflow = OPS.replace("      tools:\n", "      temperature: 0\n      tools:\n");
    let restart = || {
        uses(
            "t1",
            "restart",
            json!({ "service": "billing" }),
            json!({ "input_tokens": 40, "output_tokens": 10 }),
        )
    };
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![
            refuses("`temperature` is deprecated for this model."),
            restart(),
            answers("Restarted."),
        ])
    };
    let record = go(&workflow, json!({ "text": "billing is down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let asked = effects.asked();
    assert_eq!(
        asked.len(),
        3,
        "asked again once, and not refused again in the next turn"
    );
    assert_eq!(asked[0]["temperature"], 0.0);
    assert!(asked[1].get("temperature").is_none(), "{}", asked[1]);
    assert!(
        asked[2].get("temperature").is_none(),
        "kept out of the turns after"
    );
    assert_eq!(
        asked[0]["messages"], asked[1]["messages"],
        "the same request, without it"
    );
    let r = result(&record, "helper");
    assert_eq!(r["metrics"]["ignored_settings"], json!(["temperature"]), "{r}");
    assert_eq!(r["text"], "Restarted.");
    // A step that sets none, or whose model takes it, says nothing of it.
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![answers("Fine.")])
    };
    let record = go(&workflow, json!({ "text": "billing is down" }), &effects);
    assert!(
        result(&record, "helper")["metrics"]
            .get("ignored_settings")
            .is_none()
    );
    assert_eq!(effects.asked()[0]["temperature"], 0.0);
}

#[test]
fn a_refusal_is_asked_again_only_once_and_only_when_it_is_of_the_setting() {
    let workflow = OPS.replace("      tools:\n", "      temperature: 0\n      tools:\n");
    // Refused again without it: the step fails with what the service said, having asked twice.
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![
            refuses("`temperature` is deprecated for this model."),
            refuses("`temperature` is deprecated for this model."),
            answers("never"),
        ])
    };
    let record = go(&workflow, json!({ "text": "go" }), &effects);
    let r = result(&record, "helper");
    assert_eq!(
        r["error"],
        "the model answered 400: `temperature` is deprecated for this model."
    );
    assert_eq!(effects.asked().len(), 2);
    assert_eq!(
        r["metrics"]["ignored_settings"],
        json!(["temperature"]),
        "what was dropped is said: {r}"
    );
    // Another refusal - of the request, not of the setting - is not asked again.
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![
            refuses("messages: at least one message is required"),
            answers("never"),
        ])
    };
    let record = go(&workflow, json!({ "text": "go" }), &effects);
    assert_eq!(effects.asked().len(), 1);
    assert_eq!(effects.asked()[0]["temperature"], 0.0);
    assert!(
        result(&record, "helper")["metrics"]
            .get("ignored_settings")
            .is_none()
    );
    // A refusal that names the setting where the step sets none changes nothing either.
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![
            refuses("`temperature` is deprecated for this model."),
            answers("never"),
        ])
    };
    let record = go(OPS, json!({ "text": "go" }), &effects);
    assert_eq!(effects.asked().len(), 1);
    assert!(
        result(&record, "helper")["metrics"]
            .get("ignored_settings")
            .is_none()
    );
    // In the standard shape, as its services say it.
    let effects = Scripted::new(vec![
        (
            400,
            json!({ "error": { "message": "Unsupported parameter: 'temperature' is not supported with this model.", "type": "invalid_request_error", "param": "temperature" } }),
        ),
        says("Fine."),
    ]);
    let record = go(&workflow, json!({ "text": "go" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert!(effects.asked()[1].get("temperature").is_none());
    assert_eq!(
        result(&record, "helper")["metrics"]["ignored_settings"],
        json!(["temperature"])
    );
}

#[test]
fn a_service_that_refuses_two_settings_one_after_the_other_is_asked_again_for_each() {
    // As a hosted service did: first the way "no thinking" is said, then - to the request put right - temperature.
    let workflow = OPS.replace("      tools:\n", "      temperature: 0\n      tools:\n");
    let thinking = "thinking.type: Input should be 'adaptive'. Send \"thinking\": {\"type\": \"adaptive\"}.";
    let temperature = "`temperature` is deprecated for this model.";
    for order in [[thinking, temperature], [temperature, thinking]] {
        let effects = Scripted {
            messages_api: true,
            ..Scripted::new(vec![
                refuses(order[0]),
                refuses(order[1]),
                answers("Fine."),
                answers("unused"),
            ])
        };
        let record = go(&workflow, json!({ "text": "go" }), &effects);
        assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
        let asked = effects.asked();
        assert_eq!(asked.len(), 3, "asked again once for each refusal");
        assert_eq!(asked[0]["thinking"], json!({ "type": "disabled" }));
        assert_eq!(asked[0]["temperature"], 0.0);
        assert_eq!(asked[2]["thinking"], json!({ "type": "adaptive" }));
        assert!(asked[2].get("temperature").is_none());
        let mut ignored: Vec<String> =
            serde_json::from_value(result(&record, "helper")["metrics"]["ignored_settings"].clone()).unwrap();
        ignored.sort();
        assert_eq!(ignored, ["temperature", "thinking"]);
    }
    // A third refusal is the step's failure: three requests, and no more.
    let effects = Scripted {
        messages_api: true,
        ..Scripted::new(vec![
            refuses(thinking),
            refuses(temperature),
            refuses(temperature),
            answers("never"),
        ])
    };
    let record = go(&workflow, json!({ "text": "go" }), &effects);
    assert_eq!(effects.asked().len(), 3);
    assert_eq!(
        result(&record, "helper")["error"],
        "the model answered 400: `temperature` is deprecated for this model."
    );
}

#[test]
fn the_same_call_asked_for_twice_in_one_turn_is_made_once_and_the_model_is_told() {
    // One answer asks to restart billing twice, with the same arguments, and search once: billing is restarted once.
    let effects = Scripted::new(vec![
        calls(&[
            ("c1", "restart", json!({ "service": "billing" })),
            ("c2", "restart", json!({ "service": "billing" })),
            ("c3", "restart", json!({ "service": "search" })),
        ]),
        says("billing and search are running again."),
    ]);
    let record = go(OPS, json!({ "text": "billing and search are down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(
        effects.called(),
        [
            "https://ops.example.com/restart/billing",
            "https://ops.example.com/restart/search"
        ]
    );
    let told = told_of(&effects.asked()[1], "c2");
    assert!(
        told.contains("not made") && told.contains("earlier in this turn"),
        "{told}"
    );
    let r = result(&record, "helper");
    assert_eq!(r["calls"].as_array().unwrap().len(), 3, "{r}");
    assert!(
        r["calls"][1]["error"].as_str().unwrap().contains("not made"),
        "{r}"
    );
    assert!(r["calls"][2].get("error").is_none(), "{r}");

    // Asked for again in a later turn, it is made again: the model has read what the first did.
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "billing" }))]),
        calls(&[("c2", "restart", json!({ "service": "billing" }))]),
        says("billing is running again."),
    ]);
    let record = go(OPS, json!({ "text": "billing is down" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(effects.called().len(), 2);
}

#[test]
fn a_refusal_of_instructions_that_name_the_notepad_says_so() {
    let refused = || {
        (
            200,
            json!({
                "model": "small-1",
                "choices": [{ "finish_reason": "content_filter", "message": { "role": "assistant", "content": "" } }],
                "usage": { "prompt_tokens": 40, "completion_tokens": 0 },
            }),
        )
    };
    let error_of = |record: &RunRecord| match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("{other:?}"),
    };
    let with_notepad = OPS.replace("      tools:\n", "      tools:\n        - think\n");
    // Instructions that say how to use the notepad: the error names it as the likely cause.
    let workflow = with_notepad.replace(
        "You keep the services running.",
        "You keep the services running. Weigh each service on the notepad before you restart it.",
    );
    let effects = Scripted::new(vec![refused()]);
    let error = error_of(&go(&workflow, json!({ "text": "billing is down" }), &effects));
    assert!(
        error.starts_with("the model gave no answer (it stopped: content_filter)"),
        "{error}"
    );
    assert!(
        error.contains("mention the agent's notepad") && error.contains("without mentioning it"),
        "{error}"
    );
    // The notepad offered and not mentioned, or not offered: the refusal is said as it was.
    for workflow in [
        with_notepad.as_str(),
        &OPS.replace("You keep", "Use the notepad. You keep"),
    ] {
        let effects = Scripted::new(vec![refused()]);
        let error = error_of(&go(workflow, json!({ "text": "billing is down" }), &effects));
        assert_eq!(error, "the model gave no answer (it stopped: content_filter)");
    }
}

#[test]
fn an_http_tool_gives_the_model_its_status_body_and_only_the_headers_that_say_where_to_go() {
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "headers" }))]),
        says("It is restarting."),
    ]);
    let record = go(OPS, json!({ "text": "restart it" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let told = told_of(&effects.asked()[1], "c1");
    assert!(
        told.contains("201") && told.contains("restarting") && told.contains("/jobs/7"),
        "{told}"
    );
    for kept_out in ["date", "Tue, 08 Dec", "server", "session=abc123", "no-store"] {
        assert!(!told.contains(kept_out), "{kept_out}: {told}");
    }
    // A service whose headers are none of those: no headers at all.
    let effects = Scripted::new(vec![
        calls(&[("c1", "restart", json!({ "service": "billing" }))]),
        says("Done."),
    ]);
    go(OPS, json!({ "text": "restart billing" }), &effects);
    assert!(!told_of(&effects.asked()[1], "c1").contains("headers"));
}
