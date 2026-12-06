// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a tool was asked and what it answered is masked whatever its fields are called, in every shape of request
//! the engine speaks: the chat completions shape (arguments as JSON text, and as an object for the servers that
//! write them so), the messages shape (`tool_use` and `tool_result` blocks), the responses shape (a computer step's
//! turns), and a shape that names a call `functionCall`. A field called `id`, `name`, `data`, `type`, `detail`,
//! `format` or `parameters` is the request's own only where the shape puts it.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value as Json, json};

use super::*;
use crate::agent::ToolSpec;
use crate::agent::wire::{Asked, request};
use crate::apps::Credential;

const MAIL: &str = "ann@mail.example";

/// A key made up for the tests, in two pieces: no line of the source has a key's shape.
fn key() -> String {
    ["sk_live_", "4111111111111111111111"].concat()
}

/// What a tool may be asked or may answer, under every name the request's own fields have.
fn given() -> Json {
    json!({
        "id": MAIL, "name": MAIL, "data": key(), "type": MAIL, "detail": MAIL, "format": MAIL,
        "parameters": { "to": MAIL }, "schema": { "owner": MAIL }, "model": MAIL, "role": MAIL,
        "voice": MAIL, "thinking": MAIL, "file_id": key(), "input": { "id": MAIL },
        "rows": [{ "id": MAIL, "data": { "name": MAIL, "type": key() } }],
    })
}

fn mask(mut body: Json) -> String {
    let mut masker = Masker::new();
    masker.mask_json(&mut body);
    body.to_string()
}

fn clean(shape: &str, sent: &str) {
    assert!(!sent.contains(MAIL), "{shape}: an address left as it was: {sent}");
    assert!(!sent.contains(&key()), "{shape}: a key left as it was: {sent}");
    assert!(
        sent.contains("[email 1]") && sent.contains("[secret 1]"),
        "{shape}: {sent}"
    );
}

#[test]
fn chat_completions_a_call_s_arguments_and_a_tool_s_result_are_masked_under_any_name() {
    // Arguments as JSON text (the standard), and as an object (servers that write them so).
    let text = mask(json!({ "model": "m", "messages": [
        { "role": "assistant", "content": null, "tool_calls": [
            { "id": "call_1", "type": "function", "function": { "name": "find", "arguments": given().to_string() } },
        ] },
        { "role": "tool", "tool_call_id": "call_1", "content": given().to_string() },
    ] }));
    clean("chat completions, arguments as text", &text);
    let object = mask(json!({ "model": "m", "messages": [
        { "role": "assistant", "content": "", "tool_calls": [
            { "id": "call_1", "type": "function", "function": { "name": "find", "arguments": given() } },
        ] },
        { "role": "tool", "tool_call_id": "call_1", "name": "find", "content": given().to_string() },
    ] }));
    clean("chat completions, arguments as an object", &object);
    // The request's own names are as they were.
    let sent: Json = serde_json::from_str(&object).unwrap();
    assert_eq!(sent["messages"][0]["tool_calls"][0]["id"], "call_1");
    assert_eq!(sent["messages"][0]["tool_calls"][0]["function"]["name"], "find");
    assert_eq!(sent["messages"][1]["tool_call_id"], "call_1");
}

#[test]
fn messages_a_tool_use_s_input_and_a_tool_result_s_content_are_masked_under_any_name() {
    let sent = mask(json!({ "model": "m", "messages": [
        { "role": "assistant", "content": [
            { "type": "tool_use", "id": "toolu_1", "name": "find", "input": given() },
        ] },
        { "role": "user", "content": [
            { "type": "tool_result", "tool_use_id": "toolu_1", "content": [
                { "type": "text", "text": given().to_string() },
            ] },
            { "type": "tool_result", "tool_use_id": "toolu_2", "content": given().to_string() },
        ] },
    ] }));
    clean("messages", &sent);
    let sent: Json = serde_json::from_str(&sent).unwrap();
    let block = &sent["messages"][0]["content"][0];
    assert_eq!(block["id"], "toolu_1");
    assert_eq!(block["name"], "find");
    assert_eq!(block["input"]["id"], "[email 1]");
    assert_eq!(block["input"]["data"], "[secret 1]");
    assert_eq!(block["input"]["rows"][0]["data"]["name"], "[email 1]");
    assert_eq!(sent["messages"][1]["content"][0]["tool_use_id"], "toolu_1");
}

#[test]
fn messages_a_document_given_as_text_is_masked_and_one_given_as_bytes_is_not_read() {
    let bytes = "QUJD".repeat(100);
    let sent = mask(json!({ "model": "m", "messages": [{ "role": "user", "content": [
        { "type": "document", "title": "notes", "source": { "type": "text", "media_type": "text/plain",
          "data": format!("Write to {MAIL} with {}", key()) } },
        { "type": "document", "source": { "type": "base64", "media_type": "application/pdf", "data": bytes } },
        { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "QUJDRA==" } },
    ] }] }));
    assert!(!sent.contains(MAIL) && !sent.contains(&key()), "{sent}");
    let sent: Json = serde_json::from_str(&sent).unwrap();
    let blocks = &sent["messages"][0]["content"];
    assert_eq!(blocks[0]["source"]["data"], "Write to [email 1] with [secret 1]");
    assert_eq!(blocks[1]["source"]["data"], bytes);
    assert_eq!(blocks[2]["source"]["data"], "QUJDRA==");
}

#[test]
fn responses_a_call_s_arguments_and_its_output_are_masked_under_any_name() {
    let picture = format!("data:image/png;base64,{}", "QUJD".repeat(100));
    let sent = mask(
        json!({ "model": "m", "instructions": format!("Ask {MAIL}"), "input": [
        { "type": "message", "role": "user", "content": [{ "type": "input_text", "text": key() }] },
        { "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "find", "arguments": given().to_string() },
        { "type": "function_call_output", "call_id": "call_1", "output": given().to_string() },
        { "type": "function_call_output", "call_id": "call_2", "output": given() },
        { "type": "computer_call_output", "call_id": "call_3",
          "output": { "type": "computer_screenshot", "image_url": picture, "detail": "original" } },
    ] }),
    );
    clean("responses", &sent);
    let sent: Json = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent["input"][1]["call_id"], "call_1");
    assert_eq!(sent["input"][1]["name"], "find");
    assert_eq!(sent["input"][3]["output"]["id"], "[email 1]");
    assert_eq!(
        sent["input"][4]["output"]["image_url"], picture,
        "a picture is not read"
    );
    assert_eq!(sent["input"][4]["output"]["detail"], "original");
}

#[test]
fn a_shape_that_names_its_calls_function_call_is_masked_under_any_name() {
    let sent = mask(json!({ "contents": [
        { "role": "model", "parts": [{ "functionCall": { "name": "find", "args": given() } }] },
        { "role": "user", "parts": [{ "functionResponse": { "name": "find", "response": given() } }] },
    ] }));
    clean("functionCall", &sent);
    let sent: Json = serde_json::from_str(&sent).unwrap();
    assert_eq!(sent["contents"][0]["parts"][0]["functionCall"]["name"], "find");
    assert_eq!(
        sent["contents"][0]["parts"][0]["functionCall"]["args"]["id"],
        "[email 1]"
    );
}

#[test]
fn a_field_s_name_that_is_someone_s_data_is_masked_where_a_tool_was_asked() {
    let sent = mask(json!({ "messages": [{ "role": "assistant", "content": [
        { "type": "tool_use", "id": "t1", "name": "count", "input": { MAIL: 2, "by": { key(): true } } },
    ] }] }));
    assert!(!sent.contains(MAIL) && !sent.contains(&key()), "{sent}");
    assert!(sent.contains("\"[email 1]\":2"), "{sent}");
}

#[test]
fn the_request_s_own_names_are_left_where_the_shape_puts_them() {
    // What was not masked before is not masked now: a model's name, a tool's name and its schema, an id, a
    // setting - each where the request's shape has it.
    let mut body = json!({
        "model": "model-ann@mail.example", "voice": "ann@mail.example", "response_format": { "type": "json_schema",
            "json_schema": { "name": "ann@mail.example", "schema": { "enum": ["ann@mail.example"] } } },
        "tools": [
            { "type": "function", "function": { "name": "mail_ann@mail.example",
              "parameters": { "properties": { "to": { "pattern": "ann@mail.example" } } } } },
            { "name": "find", "input_schema": { "properties": { "id": { "default": "ann@mail.example" } } } },
        ],
        "messages": [{ "role": "user", "name": "ann@mail.example", "content": "hello" }],
    });
    let before = body.clone();
    let mut masker = Masker::new();
    masker.mask_json(&mut body);
    assert_eq!(body, before);
    assert!(masker.is_empty());
}

fn credential(api: Option<&str>) -> Credential {
    let mut fields: BTreeMap<String, String> = [
        ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
        ("api_key".to_owned(), "k".to_owned()),
        ("model".to_owned(), "m-1".to_owned()),
    ]
    .into();
    if let Some(api) = api {
        fields.insert("api".to_owned(), api.to_owned());
    }
    Credential {
        kind: "ai".to_owned(),
        fields,
    }
}

/// An agent's next turn, as it is sent: the call it made before and the tool's answer go again, masked, in the
/// standard shape and in the messages shape.
#[test]
fn an_agent_s_earlier_tool_call_goes_masked_on_the_next_turn_in_both_shapes() {
    let conversation = vec![
        json!({ "role": "system", "content": "You help." }),
        json!({ "role": "user", "content": "Find the customer." }),
        json!({ "role": "assistant", "content": null, "tool_calls": [
            { "id": "c1", "type": "function", "function": { "name": "find", "arguments": given().to_string() } },
        ] }),
        json!({ "role": "tool", "tool_call_id": "c1", "content": given().to_string() }),
    ];
    let tools = vec![ToolSpec {
        name: "find".to_owned(),
        description: "Finds a customer".to_owned(),
        parameters: json!({ "type": "object", "properties": { "id": { "type": "string" } } }),
    }];
    for api in [None, Some("messages")] {
        let credential = credential(api);
        let asked = request(&Asked {
            credential: &credential,
            model: "",
            max_tokens: 300,
            temperature: None,
            thinking: None,
            conversation: &conversation,
            tools: &tools,
            answer_now: false,
            json: false,
            timeout: Duration::from_secs(60),
        })
        .unwrap();
        let body: Json = serde_json::from_slice(&asked.body.unwrap().1).unwrap();
        clean(api.unwrap_or("chat completions"), &mask(body));
    }
}
