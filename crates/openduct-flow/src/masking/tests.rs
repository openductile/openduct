// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use std::sync::Mutex;
use std::time::Duration;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::*;
use crate::apps::Credential;
use crate::run::{Effects, HttpRequest};

// The keys below are made up, and written in two pieces: no line of the source has a key's shape, for secret
// scanners to stop on.

fn masked(text: &str) -> (String, Masker) {
    let mut masker = Masker::new();
    let out = masker.mask_text(text);
    (out, masker)
}

#[test]
fn personal_data_of_every_kind_is_masked_and_numbered_by_kind() {
    let (out, masker) = masked(
        "Ann ann.lee@mail.example, +1 (555) 010-0199, card 4111 1111 1111 1111, IBAN GB82 WEST 1234 5698 7654 32, \
         from 192.168.10.4; SSN 123-45-6789, CPF 529.982.247-25, Aadhaar 2341 2341 2346, DNI 12345678Z. \
         Bob bob@mail.example.",
    );
    assert_eq!(
        out,
        "Ann [email 1], [phone 1], card [card 1], IBAN [iban 1], from [ip 1]; SSN [national id 1], CPF \
         [national id 2], Aadhaar [national id 3], DNI [national id 4]. Bob [email 2]."
    );
    assert_eq!(
        masker.counts(),
        BTreeMap::from([
            ("card", 1),
            ("email", 2),
            ("iban", 1),
            ("ip", 1),
            ("national_id", 4),
            ("phone", 1)
        ])
    );
}

#[test]
fn what_fails_its_check_is_left_as_it_is() {
    // (Digits that fail as one kind may still be written as a phone number is: that is masked as one.)
    for (text, not) in [
        ("card 4111 1111 1111 1112", "[card"),
        ("IBAN GB82 WEST 1234 5698 7654 33", "[iban"),
        ("CPF 529.982.247-26", "[national id"),
        ("SSN 666-45-6789", "[national id"),
        ("DNI 12345678A", "[national id"),
        ("Aadhaar 2341 2341 2345", "[national id"),
        ("order 20261204001 for 1234567.89 on 2026-12-04", "["),
    ] {
        let out = masked(text).0;
        assert!(!out.contains(not), "{text} -> {out}");
    }
}

#[test]
fn secrets_of_every_shape_are_masked() {
    let cases = [
        ("key sk_live_4111111111111111111111 here", "key [secret 1] here"),
        (concat!("AKIA", "ABCDEFGHIJKLMNOP"), "[secret 1]"),
        (
            concat!("token ghp_", "0123456789abcdefghijklmnopqrstuvwxyz"),
            "token [secret 1]",
        ),
        (
            "jwt eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.c2lnbmF0dXJlLXZhbHVl",
            "jwt [secret 1]",
        ),
        (
            "Authorization: Bearer abcdef0123456789xyz",
            "Authorization: Bearer [secret 1]",
        ),
        (
            "Authorization: Basic dXNlcjpwYXNz",
            "Authorization: Basic [secret 1]",
        ),
        (
            "db at postgres://app:s3cret-Pw@db.example:5432/app",
            "db at postgres://app:[secret 1]@db.example:5432/app",
        ),
        (
            "see https://files.example/x?sig=AbC123xyz&size=2",
            "see https://files.example/x?sig=[secret 1]&size=2",
        ),
        ("password: hunter22", "password: [secret 1]"),
        (r#"{"api_key": "Zk81-q0xP"}"#, r#"{"api_key": "[secret 1]"}"#),
        (
            concat!(
                "-----BEGIN RSA PRIVATE",
                " KEY-----\nMIIB\n-----END RSA PRIVATE KEY-----"
            ),
            "[secret 1]",
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(masked(text).0, expected, "{text}");
    }
    // Words are not credentials.
    for text in [
        "Basic authentication is off",
        "Bearer tokens expire",
        "password: required",
    ] {
        assert_eq!(masked(text).0, text);
    }
}

#[test]
fn the_same_value_has_the_same_placeholder_and_a_placeholder_already_there_is_never_reused() {
    let mut masker = Masker::new();
    let mut body = json!({ "messages": [
        { "role": "user", "content": "Is [email 1] the same as ann@mail.example?" },
        { "role": "assistant", "content": "Mail ann@mail.example or bo@mail.example." },
    ] });
    masker.mask_json(&mut body);
    assert_eq!(
        body["messages"][0]["content"],
        "Is [email 1] the same as [email 2]?"
    );
    assert_eq!(body["messages"][1]["content"], "Mail [email 2] or [email 3].");
    // [email 1] was the person's own text: the model's [email 1] stays [email 1].
    assert_eq!(
        masker.restore_text("[email 1], [email 2], [email 3]"),
        "[email 1], ann@mail.example, bo@mail.example"
    );
}

#[test]
fn an_answer_has_its_placeholders_put_back_reordered_repeated_or_made_up() {
    let (_, masker) = masked("ann@mail.example and +44 20 7946 0958");
    assert_eq!(
        masker.restore_text(
            "Call [PHONE 1], then mail [email 1] - [Email 1] again; [email 2] and [card 1] I made up."
        ),
        "Call +44 20 7946 0958, then mail ann@mail.example - ann@mail.example again; [email 2] and [card 1] I made up."
    );
}

#[test]
fn a_tool_call_s_arguments_are_put_back_and_stay_json() {
    let (_, masker) = masked(concat!(
        "ann@mail.example\n-----BEGIN PRIVATE",
        " KEY-----\nMIIB\"x\n-----END PRIVATE KEY-----"
    ));
    let mut answer = json!({ "choices": [{ "message": { "tool_calls": [{ "function": {
        "name": "send",
        "arguments": "{\"to\":\"[email 1]\",\"key\":\"[secret 1]\"}",
    } }] } }] });
    masker.restore_json(&mut answer);
    let arguments: Json = serde_json::from_str(
        answer["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(arguments["to"], "ann@mail.example");
    assert_eq!(
        arguments["key"],
        concat!(
            "-----BEGIN PRIVATE",
            " KEY-----\nMIIB\"x\n-----END PRIVATE KEY-----"
        )
    );
    // The other shape's tool call: its input is JSON already.
    let mut answer =
        json!({ "content": [{ "type": "tool_use", "name": "send", "input": { "to": "[email 1]" } }] });
    masker.restore_json(&mut answer);
    assert_eq!(answer["content"][0]["input"]["to"], "ann@mail.example");
}

#[test]
fn names_settings_schemas_and_files_are_not_masked() {
    let picture = format!("data:image/png;base64,{}", "QUJD".repeat(100));
    let audio = "MTkyLjE2OC4xLjE=".repeat(40);
    let mut body = json!({
        "model": "model-ann@mail.example",
        "tools": [{ "type": "function", "function": {
            "name": "mail_ann@mail.example", "description": "Mails ann@mail.example",
            "parameters": { "type": "object", "properties": { "to": { "pattern": "ann@mail.example" } } },
        } }],
        "messages": [{ "role": "user", "content": [
            { "type": "text", "text": "From 10.0.0.12" },
            { "type": "image_url", "image_url": { "url": picture } },
            { "type": "input_audio", "input_audio": { "data": audio, "format": "wav" } },
        ] }],
    });
    let before = body.clone();
    let mut masker = Masker::new();
    masker.mask_json(&mut body);
    assert_eq!(body["model"], before["model"]);
    assert_eq!(
        body["tools"][0]["function"]["name"],
        before["tools"][0]["function"]["name"]
    );
    assert_eq!(body["tools"][0]["function"]["description"], "Mails [email 1]");
    assert_eq!(
        body["tools"][0]["function"]["parameters"],
        before["tools"][0]["function"]["parameters"]
    );
    assert_eq!(body["messages"][0]["content"][0]["text"], "From [ip 1]");
    assert_eq!(
        body["messages"][0]["content"][1],
        before["messages"][0]["content"][1]
    );
    assert_eq!(
        body["messages"][0]["content"][2],
        before["messages"][0]["content"][2]
    );
}

#[test]
fn a_streamed_answer_is_put_back_across_its_pieces() {
    let (_, masker) = masked("ann@mail.example");
    let mut restoring = masker.restoring();
    let mut shown = String::new();
    for piece in ["Mail [em", "ail 1", "] now [", "not one] or [", "email 1"] {
        shown.push_str(&restoring.push(piece));
    }
    assert_eq!(shown, "Mail ann@mail.example now [not one] or ");
    shown.push_str(&restoring.push("]."));
    shown.push_str(&restoring.finish());
    assert_eq!(shown, "Mail ann@mail.example now [not one] or ann@mail.example.");
}

#[test]
fn what_a_masker_says_of_itself_is_counts_never_values() {
    let (_, masker) = masked("ann@mail.example, sk_live_4111111111111111111111");
    let said = format!("{masker:?}");
    assert!(said.contains("email") && said.contains("secret"), "{said}");
    assert!(!said.contains("ann@") && !said.contains("sk_live"), "{said}");
}

/// A model that answers with what it was sent, and keeps each request.
#[derive(Default)]
struct Echo {
    sent: Mutex<Vec<Json>>,
    unmasked: bool,
}

impl Effects for Echo {
    fn http<'a>(&'a self, request: HttpRequest) -> crate::agent::Pending<'a> {
        Box::pin(async move {
            let body: Json = serde_json::from_slice(&request.body.unwrap().1).unwrap();
            self.sent.lock().unwrap().push(body.clone());
            let said = body["messages"][0]["content"].clone();
            Ok(Value::from_json(&json!({
                "status": 200, "headers": {},
                "body": { "choices": [{ "message": { "content": said } }] },
            })))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> crate::agent::Pending<'a> {
        Box::pin(async { Ok(Value::Null) })
    }

    fn credential(&self, _: &str) -> Result<Credential, String> {
        Err("none".to_owned())
    }

    fn file<'a>(&'a self, _: &'a str) -> crate::agent::Pending<'a> {
        Box::pin(async { Ok(Value::Null) })
    }

    fn model_calls_masked(&self) -> bool {
        !self.unmasked
    }
}

fn request(text: &str) -> HttpRequest {
    HttpRequest {
        read: true,
        method: "POST".to_owned(),
        url: "https://models.example/v1/chat/completions".to_owned(),
        headers: vec![(
            "authorization".to_owned(),
            "Bearer sk-not-a-real-key-0123456789".to_owned(),
        )],
        query: Vec::new(),
        body: Some((
            "application/json".to_owned(),
            json!({ "model": "m", "messages": [{ "role": "user", "content": text }] })
                .to_string()
                .into_bytes(),
        )),
        timeout: Duration::from_secs(5),
    }
}

fn answered(answer: &Value) -> Json {
    serde_json::from_str::<Json>(&answer.to_json()).unwrap()["body"]["choices"][0]["message"]["content"]
        .clone()
}

#[tokio::test]
async fn a_model_is_sent_placeholders_by_default_and_its_answer_is_put_back() {
    let model = Echo::default();
    let tally = Tally::default();
    let text = "Mail ann@mail.example the key sk_live_4111111111111111111111";
    let answer = counted(&tally, send(&model, request(text))).await.unwrap();
    let sent = model.sent.lock().unwrap()[0]["messages"][0]["content"].clone();
    assert_eq!(sent, "Mail [email 1] the key [secret 1]");
    assert_eq!(answered(&answer), text);
    assert_eq!(tally.counts(), BTreeMap::from([("email", 1), ("secret", 1)]));
    // The request's own key, in its headers, is the service's: it goes as it is.
    let (masked_request, _) = super::masked(&model, request(text));
    assert!(masked_request.headers[0].1.starts_with("Bearer sk-not"));
}

#[tokio::test]
async fn an_installation_that_turns_masking_off_sends_the_text_as_it_is() {
    let model = Echo {
        unmasked: true,
        ..Echo::default()
    };
    let tally = Tally::default();
    let text = "Mail ann@mail.example";
    let answer = counted(&tally, send(&model, request(text))).await.unwrap();
    assert_eq!(model.sent.lock().unwrap()[0]["messages"][0]["content"], text);
    assert_eq!(answered(&answer), text);
    assert!(tally.counts().is_empty());
}

#[test]
fn every_effects_masks_unless_told_not_to() {
    assert!(crate::DryRun::default().model_calls_masked());
    let live = crate::Live::new("127.0.0.1:9", false).unwrap();
    assert!(live.model_calls_masked());
    assert!(!live.with_model_calls_masked(false).model_calls_masked());
}
