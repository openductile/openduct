// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's files given to a model (Ask AI, the AI steps, an agent) in each service's own form, and fallback models
//! asked when the first fails for its own reasons - against stand-in model services that answer from a script. No
//! real model is asked; every value is made up.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use openduct_expr::Value;
use openduct_flow::{Credential, DryRun, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Model services on made-up hosts, each answering from its own script; a host with `down` set cannot be reached.
#[derive(Default)]
struct Models {
    answers: Mutex<HashMap<String, VecDeque<(u64, Json)>>>,
    /// Every request: its host and body.
    asked: Mutex<Vec<(String, Json)>>,
    down: Vec<&'static str>,
}

fn host_of(url: &str) -> String {
    url.split("://")
        .nth(1)
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_owned()
}

impl Models {
    fn new(script: &[(&str, u64, Json)]) -> Self {
        let mut answers: HashMap<String, VecDeque<(u64, Json)>> = HashMap::new();
        for (host, status, body) in script {
            answers
                .entry((*host).to_owned())
                .or_default()
                .push_back((*status, body.clone()));
        }
        Self {
            answers: Mutex::new(answers),
            ..Self::default()
        }
    }

    fn asked(&self) -> Vec<(String, Json)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Effects for Models {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let host = host_of(&r.url);
            if self.down.contains(&host.as_str()) {
                return Err(format!("{host} did not answer"));
            }
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            self.asked.lock().unwrap().push((host.clone(), body));
            let next = self
                .answers
                .lock()
                .unwrap()
                .get_mut(&host)
                .and_then(VecDeque::pop_front);
            let (status, body) = next.unwrap_or((
                500,
                json!({ "error": { "message": "the script has no more answers" } }),
            ));
            Ok(Value::from_json(
                &json!({ "status": status, "headers": {}, "body": body }),
            ))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        let fields: &[(&str, &str)] = match name {
            "openai" => &[
                ("provider", "openai"),
                ("base_url", "https://api.openai.com/v1"),
                ("model", "big-1"),
            ],
            "claude" => &[
                ("provider", "anthropic"),
                ("base_url", "https://api.anthropic.com/v1"),
                ("api", "messages"),
                ("model", "big-2"),
            ],
            "backup" => &[
                ("base_url", "https://backup.example.com/v1"),
                ("model", "small-1"),
            ],
            "groq" => &[
                ("base_url", "https://api.groq.com/openai/v1"),
                ("model", "fast-1"),
            ],
            "hook" => {
                return Ok(Credential {
                    kind: "bearer".to_owned(),
                    fields: BTreeMap::new(),
                });
            }
            other => return Err(format!("no credential {other}")),
        };
        let mut fields: BTreeMap<String, String> = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        fields.insert("api_key".to_owned(), "sk-made-up".to_owned());
        Ok(Credential {
            kind: "ai".to_owned(),
            fields,
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
}

fn says(text: &str) -> Json {
    json!({
        "model": "m",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 5 },
    })
}

fn says_messages(text: &str) -> Json {
    json!({
        "model": "big-2", "stop_reason": "end_turn",
        "content": [{ "type": "text", "text": text }],
        "usage": { "input_tokens": 30, "output_tokens": 5 },
    })
}

fn calls(id: &str, name: &str, args: &Json) -> Json {
    json!({
        "model": "m",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": [
            { "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } },
        ] } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 5 },
    })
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

/// A workflow whose first step makes a file of the given type from Base64 (`AQID`: three bytes).
fn with_file(name: &str, media_type: &str, step: &str) -> String {
    format!(
        "name: Files to a model\nsteps:\n  - name: file\n    convert: {{ format: base64, base64: '\"AQID\"', name: {name}, type: \"{media_type}\" }}\n{step}"
    )
}

#[test]
fn ask_ai_gives_the_model_a_picture_in_its_service_s_own_form() {
    let models = Models::new(&[("api.openai.com", 200, says("A red chair."))]);
    let yaml = with_file(
        "chair.png",
        "image/png",
        "  - name: look\n    ai: { credential: openai, prompt: What is in the picture?, files: '{{ steps.file }}' }\n",
    );
    let record = go(&yaml, json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let (host, body) = &models.asked()[0];
    assert_eq!(host, "api.openai.com");
    let content = &body["messages"][0]["content"];
    assert_eq!(
        content[0],
        json!({ "type": "text", "text": "What is in the picture?" })
    );
    assert_eq!(content[1]["image_url"]["url"], "data:image/png;base64,AQID");
    let r = result(&record, "look");
    assert_eq!(r["text"], "A red chair.");
    assert_eq!(
        r["files"],
        json!([{ "name": "chair.png", "type": "image/png", "size": 3 }])
    );
}

#[test]
fn a_pdf_goes_whole_to_a_service_that_reads_pdfs_and_audio_is_refused_where_it_is_not_taken() {
    let models = Models::new(&[("api.anthropic.com", 200, says_messages("Total: 12.50"))]);
    let yaml = with_file(
        "invoice.pdf",
        "application/pdf",
        "  - name: read\n    ai: { credential: claude, prompt: The total?, files: ['{{ steps.file }}'] }\n",
    );
    let record = go(&yaml, json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let block = &models.asked()[0].1["messages"][0]["content"][1];
    assert_eq!(block["type"], "document");
    assert_eq!(
        block["source"],
        json!({ "type": "base64", "media_type": "application/pdf", "data": "AQID" })
    );

    let models = Models::new(&[]);
    let yaml = with_file(
        "call.mp3",
        "audio/mpeg",
        "  - name: hear\n    ai: { credential: claude, prompt: Summarise the call, files: '{{ steps.file }}' }\n",
    );
    let record = go(&yaml, json!({}), &models);
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{:?}", record.outcome)
    };
    assert!(
        error.contains("call.mp3 is audio") && error.contains("Transcribe audio"),
        "{error}"
    );
    assert!(models.asked().is_empty(), "nothing is sent");
}

#[test]
fn extract_reads_fields_from_a_picture_with_no_text() {
    let models = Models::new(&[(
        "api.openai.com",
        200,
        says(r#"{"total": 12.5, "shop": "Corner Shop"}"#),
    )]);
    let yaml = with_file(
        "receipt.jpg",
        "image/jpeg",
        "  - name: receipt\n    extract:\n      credential: openai\n      files: '{{ steps.file }}'\n      fields: [{ name: total, type: number }, shop]\n",
    );
    let record = go(&yaml, json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "receipt");
    assert_eq!(r["json"], json!({ "total": 12.5, "shop": "Corner Shop" }));
    assert_eq!(r["files"][0]["name"], "receipt.jpg");
    let messages = &models.asked()[0].1["messages"];
    let user = messages
        .as_array()
        .unwrap()
        .iter()
        .rev()
        .find(|m| m["role"] == "user")
        .unwrap();
    assert_eq!(user["content"][1]["type"], "image_url");
    // Summarise takes text: a file is read first.
    let e = Workflow::parse(
        "name: x\nsteps:\n  - name: s\n    summarise: { credential: openai, text: hi, files: '{{ value.f }}' }\n",
    )
    .unwrap_err();
    assert!(e.contains("summarise works on text"), "{e}");
}

const AGENT: &str = "  - name: helper\n    agent:\n      credential: openai\n      input: Is this item in stock?\n      files: '{{ steps.file }}'\n      tools:\n        - name: stock\n          description: Stock of an item by its name.\n          parameters: { type: object, properties: { item: { type: string } }, required: [item] }\n          javascript: \"return { left: 3 }\"\n";

#[test]
fn an_agent_is_given_the_run_s_files_with_its_input_on_every_turn() {
    let models = Models::new(&[
        (
            "api.openai.com",
            200,
            calls("c1", "stock", &json!({ "item": "red chair" })),
        ),
        ("api.openai.com", 200, says("Yes, 3 are left.")),
    ]);
    let record = go(&with_file("item.webp", "image/webp", AGENT), json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let asked = models.asked();
    assert_eq!(asked.len(), 2);
    for (_, body) in &asked {
        // After the system message an agent with tools has.
        let messages = body["messages"].as_array().unwrap();
        let user = messages.iter().find(|m| m["role"] == "user").unwrap();
        assert_eq!(user["content"][0]["text"], "Is this item in stock?");
        assert_eq!(
            user["content"][1]["image_url"]["url"],
            "data:image/webp;base64,AQID"
        );
        assert!(user.get("files").is_none(), "the mark is not sent: {user}");
    }
    let r = result(&record, "helper");
    let said = r["transcript"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "user")
        .unwrap();
    assert_eq!(said["files"][0]["name"], "item.webp");
    // The messages shape: the input's text block, then the picture's, in one user turn.
    let models = Models::new(&[("api.anthropic.com", 200, says_messages("Yes."))]);
    let yaml = with_file(
        "item.webp",
        "image/webp",
        &AGENT.replace("credential: openai", "credential: claude"),
    );
    let record = go(&yaml, json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let turn = &models.asked()[0].1["messages"][0];
    assert_eq!(
        turn["content"][0],
        json!({ "type": "text", "text": "Is this item in stock?" })
    );
    assert_eq!(turn["content"][1]["type"], "image");
}

#[test]
fn a_fallback_answers_when_the_first_model_is_busy_but_not_when_the_request_is_wrong() {
    let models = Models::new(&[
        (
            "api.openai.com",
            429,
            json!({ "error": { "message": "rate limited" } }),
        ),
        ("backup.example.com", 200, says("From the backup.")),
    ]);
    let yaml = "name: f\nsteps:\n  - name: ask\n    ai: { credential: openai, prompt: Hi, fallback: { credential: backup, model: tiny-1 } }\n";
    let record = go(yaml, json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "ask");
    assert_eq!(r["text"], "From the backup.");
    assert_eq!(
        r["metrics"]["fallback"],
        json!({ "credential": "backup", "model": "tiny-1", "because": "it answered 429: rate limited" })
    );
    assert_eq!(models.asked()[1].1["model"], "tiny-1");

    let models = Models::new(&[
        (
            "api.openai.com",
            400,
            json!({ "error": { "message": "bad request" } }),
        ),
        ("backup.example.com", 200, says("never asked")),
    ]);
    let record = go(yaml, json!({}), &models);
    assert!(
        matches!(record.outcome, Outcome::Failed { .. }),
        "{:?}",
        record.outcome
    );
    assert_eq!(
        models.asked().len(),
        1,
        "a wrong request is not another model's to answer"
    );
    // Read when the workflow is read.
    let e = Workflow::parse(
        "name: f\nsteps:\n  - name: a\n    ai: { credential: x, prompt: Hi, fallback: [a, b, c, d] }\n",
    )
    .unwrap_err();
    assert!(e.contains("at most 3 fallback models"), "{e}");
}

#[test]
fn an_unreachable_model_hands_an_ai_step_and_an_agent_to_its_fallback_for_the_turns_after() {
    let models = Models {
        down: vec!["api.groq.com"],
        ..Models::new(&[(
            "backup.example.com",
            200,
            json!({ "model": "small-1", "choices": [{ "finish_reason": "stop", "message": { "content": "{\"category\": \"refund\"}" } }] }),
        )])
    };
    let yaml = "name: f\nsteps:\n  - name: sort\n    classify: { credential: groq, text: Money back please, categories: [refund, question], fallback: backup }\n";
    let record = go(yaml, json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "sort");
    assert_eq!(r["category"], "refund");
    assert!(
        r["metrics"]["fallback"]["because"]
            .as_str()
            .unwrap()
            .contains("could not be reached")
    );

    let models = Models::new(&[
        (
            "api.openai.com",
            503,
            json!({ "error": { "message": "overloaded" } }),
        ),
        (
            "backup.example.com",
            200,
            calls("c1", "stock", &json!({ "item": "chair" })),
        ),
        ("backup.example.com", 200, says("3 left.")),
    ]);
    let yaml = with_file(
        "item.png",
        "image/png",
        &AGENT.replace("      files:", "      fallback: [backup]\n      files:"),
    );
    let record = go(&yaml, json!({}), &models);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let hosts: Vec<String> = models.asked().into_iter().map(|(h, _)| h).collect();
    assert_eq!(
        hosts,
        ["api.openai.com", "backup.example.com", "backup.example.com"]
    );
    let r = result(&record, "helper");
    assert_eq!(r["text"], "3 left.");
    assert_eq!(r["fallback"][0]["to"]["credential"], "backup");
    assert_eq!(r["fallback"][0]["because"], "it answered 503: overloaded");
}

#[test]
fn a_test_run_shows_the_files_by_their_size_not_their_bytes() {
    let picture = "A".repeat(4_000);
    let yaml = format!(
        "name: t\nsteps:\n  - name: file\n    convert: {{ format: base64, base64: '\"{picture}\"', name: big.png, type: image/png }}\n  - name: look\n    ai: {{ credential: openai, prompt: What is it?, files: '{{{{ steps.file }}}}' }}\n"
    );
    let effects = DryRun {
        credentials: [(
            "openai".to_owned(),
            Credential {
                kind: "ai".to_owned(),
                fields: [
                    ("base_url".to_owned(), "https://api.openai.com/v1".to_owned()),
                    ("model".to_owned(), "big-1".to_owned()),
                ]
                .into(),
            },
        )]
        .into(),
        ..DryRun::default()
    };
    let record = go(&yaml, json!({}), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record, "look");
    let url = &r["request"]["body"]["content"]["messages"][0]["content"][1]["image_url"]["url"];
    assert_eq!(url, "(4000 characters of Base64)", "{r}");
}
