// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's input its service reads as one line, in a run: a step of the Gmail app and an agent's call of it send a
//! subject on one line, and nothing at all to an address with a line break in it. The model is a script; the service
//! keeps what it was sent.

// A test file: a failed step should stop the test where it failed.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;

use base64::Engine as _;
use openduct_expr::Value;
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A scripted model, and a Gmail that takes everything.
#[derive(Default)]
struct Stand {
    answers: Mutex<VecDeque<Json>>,
    /// What the model was sent last.
    asked: Mutex<Json>,
    /// Each message Gmail was given, as mail.
    mail: Mutex<Vec<String>>,
}

impl Effects for Stand {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .map_or(Json::Null, |(_, b)| serde_json::from_slice(b).unwrap());
            let answer = if r.url.ends_with("/chat/completions") {
                *self.asked.lock().unwrap() = body;
                self.answers.lock().unwrap().pop_front().unwrap()
            } else {
                let raw = body["raw"].as_str().unwrap();
                let bytes = base64::engine::general_purpose::URL_SAFE.decode(raw).unwrap();
                self.mail.lock().unwrap().push(String::from_utf8(bytes).unwrap());
                json!({ "id": "18c1", "threadId": "18c1", "labelIds": ["SENT"] })
            };
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": answer }),
            ))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Err(format!("no topic {topic}")) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        let (kind, fields) = match name {
            "model" => (
                "ai",
                vec![
                    ("base_url", "https://models.example.com/v1"),
                    ("api_key", "sk-made-up"),
                    ("model", "small-1"),
                ],
            ),
            _ => ("gmail", vec![("access_token", "ya29.made-up")]),
        };
        Ok(Credential {
            kind: kind.to_owned(),
            fields: fields
                .into_iter()
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
}

fn go(yaml: &str, input: &Json, stand: &Stand) -> RunRecord {
    let event = Event {
        value: Value::from_json(input),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&Workflow::parse(yaml).unwrap(), &event, stand))
}

const ORDER: &str = r#"
format: 2
name: Order received
steps:
  - name: thanks
    gmail: { action: send_email, credential: mail, to: "{{ value.email }}", subject: "{{ value.about }}", text: "Hello.\r\n\r\nWe have it." }
"#;

#[test]
fn a_step_sends_a_subject_on_one_line_and_nothing_to_an_address_with_a_line_break() {
    let stand = Stand::default();
    let form = json!({ "email": "ann@example.com", "about": "Your order\r\nBcc: hidden@example.org" });
    let record = go(ORDER, &form, &stand);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(
        *stand.mail.lock().unwrap(),
        [
            "To: ann@example.com\r\nSubject: Your order Bcc: hidden@example.org\r\nContent-Type: text/plain; \
          charset=UTF-8\r\n\r\nHello.\r\n\r\nWe have it."
        ]
    );

    let form = json!({ "email": "ann@example.com\r\nBcc: hidden@example.org", "about": "Your order" });
    let record = go(ORDER, &form, &stand);
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{}", record.to_json())
    };
    assert_eq!(
        error,
        "Gmail's Send an email: to (To (addresses, separated by commas)) is one line, and it came with a line break"
    );
    assert_eq!(stand.mail.lock().unwrap().len(), 1, "nothing was sent");
}

#[test]
fn an_agent_s_call_is_held_to_the_same() {
    let call = |to: &str, subject: &str| {
        let args = json!({ "to": to, "subject": subject, "text": "Hello." }).to_string();
        json!({ "model": "small-1", "choices": [{ "finish_reason": "tool_calls", "message": {
            "role": "assistant", "content": null,
            "tool_calls": [{ "id": "c1", "type": "function", "function": { "name": "write", "arguments": args } }],
        } }] })
    };
    let says = json!({ "model": "small-1", "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": "Done." } }] });
    let agent = r#"
format: 2
name: Helper
steps:
  - name: helper
    agent:
      credential: model
      instructions: You answer customers.
      input: "{{ value.text }}"
      tools:
        - name: write
          description: Sends an email.
          parameters:
            type: object
            properties: { to: { type: string }, subject: { type: string }, text: { type: string } }
            required: [to, subject, text]
          gmail: { action: send_email, credential: mail, to: "{{ args.to }}", subject: "{{ args.subject }}", text: "{{ args.text }}" }
"#;
    let stand = Stand::default();
    stand.answers.lock().unwrap().extend([
        call("ann@example.com", "Your order\nBcc: hidden@example.org"),
        call("ann@example.com\nBcc: hidden@example.org", "Your order"),
        says,
    ]);
    go(agent, &json!({ "text": "write to Ann" }), &stand);
    // The second did not go.
    let mail = stand.mail.lock().unwrap();
    assert_eq!(mail.len(), 1, "{mail:?}");
    assert!(
        mail[0].starts_with(
            "To: ann@example.com\r\nSubject: Your order Bcc: hidden@example.org\r\nContent-Type:"
        ),
        "{mail:?}"
    );
    // The model is told why the second did not go.
    let asked = stand.asked.lock().unwrap().to_string();
    assert!(
        asked.contains("is one line, and it came with a line break"),
        "{asked}"
    );
}
