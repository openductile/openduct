// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use super::*;
use serde_json::json;

fn messages_credential() -> Credential {
    Credential {
        kind: "ai".to_owned(),
        fields: [
            ("base_url", "https://api.example.com/v1"),
            ("api", "messages"),
            ("model", "small-1"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect(),
    }
}

fn fields_of(pairs: &[(&str, Json)]) -> BTreeMap<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Value::from_json(v)))
        .collect()
}

fn body_of(request: HttpRequest) -> Json {
    serde_json::from_slice(&request.body.unwrap().1).unwrap()
}

#[test]
fn a_messages_service_is_asked_for_no_thinking_unless_the_step_says_otherwise() {
    let credential = messages_credential();
    let plain = body_of(chat_request(&credential, &fields_of(&[("prompt", json!("Hi"))])).unwrap());
    assert_eq!(plain["thinking"], json!({ "type": "disabled" }));
    let on = fields_of(&[("prompt", json!("Hi")), ("thinking", json!(true))]);
    assert!(
        body_of(chat_request(&credential, &on).unwrap())
            .get("thinking")
            .is_none()
    );
    let named = fields_of(&[("prompt", json!("Hi")), ("thinking", json!("between_tools"))]);
    assert_eq!(
        body_of(chat_request(&credential, &named).unwrap())["thinking"],
        json!({ "type": "between_tools" })
    );
    // Words that are not a mode's name are not sent on.
    let odd = fields_of(&[("prompt", json!("Hi")), ("thinking", json!("{\"type\": 1}"))]);
    assert!(
        body_of(chat_request(&credential, &odd).unwrap())
            .get("thinking")
            .is_none()
    );
    // The standard's shape has no such setting: nothing is added to it.
    let mut standard = messages_credential();
    standard
        .fields
        .insert("api".to_owned(), "chat_completions".to_owned());
    let sent = body_of(chat_request(&standard, &fields_of(&[("prompt", json!("Hi"))])).unwrap());
    assert!(sent.get("thinking").is_none());
}

fn standard_credential(more: &[(&str, &str)]) -> Credential {
    let mut credential = messages_credential();
    credential
        .fields
        .insert("api".to_owned(), "chat_completions".to_owned());
    for (name, value) in more {
        credential.fields.insert((*name).to_owned(), (*value).to_owned());
    }
    credential
}

#[test]
fn a_chat_completions_service_is_asked_for_no_thinking_the_way_its_credential_says() {
    let plain = fields_of(&[("prompt", json!("Hi"))]);
    let sent = |credential: &Credential, fields: &BTreeMap<String, Value>| {
        body_of(chat_request(credential, fields).unwrap())
    };
    // The built-in choice for a model on this machine: said as its service takes it, with nothing set.
    let ollama = standard_credential(&[("provider", "ollama")]);
    assert_eq!(sent(&ollama, &plain)["reasoning_effort"], "none");
    // A step that lets its model think, and a service that refused the word, are sent none.
    for thinking in [json!(true), json!("default")] {
        let on = fields_of(&[("prompt", json!("Hi")), ("thinking", thinking)]);
        assert!(sent(&ollama, &on).get("reasoning_effort").is_none());
    }
    // Each way a credential may name.
    for (way, field, said) in [
        ("reasoning_effort", "reasoning_effort", json!("none")),
        ("reasoning", "reasoning", json!({ "effort": "none" })),
        (
            "enable_thinking",
            "chat_template_kwargs",
            json!({ "enable_thinking": false }),
        ),
        ("thinking", "thinking", json!({ "type": "disabled" })),
        ("think", "think", json!(false)),
    ] {
        let body = sent(&standard_credential(&[("no_thinking", way)]), &plain);
        assert_eq!(body[field], said, "{way}");
    }
    // `none` says nothing, for the built-in choice too; a way that is not one is said when the step runs.
    let quiet = sent(
        &standard_credential(&[("provider", "ollama"), ("no_thinking", "none")]),
        &plain,
    );
    assert!(quiet.get("reasoning_effort").is_none());
    let odd = chat_request(&standard_credential(&[("no_thinking", "quietly")]), &plain).unwrap_err();
    assert_eq!(
        odd,
        "the credential's no_thinking: reasoning_effort, reasoning, enable_thinking, thinking, think or none"
    );
    // Any other service of this shape is sent nothing unless its credential says how: as before.
    assert_eq!(
        sent(&standard_credential(&[("provider", "openai")]), &plain),
        sent(&standard_credential(&[]), &plain)
    );
    // The messages shape has its own word, whatever the credential says of the other.
    let mut both = messages_credential();
    both.fields.insert("provider".to_owned(), "ollama".to_owned());
    both.fields
        .insert("no_thinking".to_owned(), "reasoning_effort".to_owned());
    let body = sent(&both, &plain);
    assert_eq!(body["thinking"], json!({ "type": "disabled" }));
    assert!(body.get("reasoning_effort").is_none());
}

#[test]
fn a_chat_completions_service_that_refuses_the_word_is_asked_again_without_it() {
    let refusal = |message: &str| {
        Value::from_json(&json!({ "status": 400, "body": { "error": { "message": message } } }))
    };
    for said in [
        "Unrecognized request argument supplied: reasoning_effort",
        "Extra inputs are not permitted: chat_template_kwargs",
        "Unknown parameter: 'reasoning'.",
    ] {
        assert_eq!(
            refused_thinking(&refusal(said)).as_deref(),
            Some("default"),
            "{said}"
        );
    }
    let credential = standard_credential(&[("provider", "ollama")]);
    let mut fields = fields_of(&[("prompt", json!("Hi"))]);
    let first = refusal("Unrecognized request argument supplied: reasoning_effort");
    assert_eq!(refused(&first, &mut fields, &[]), vec!["thinking"]);
    assert!(
        body_of(chat_request(&credential, &fields).unwrap())
            .get("reasoning_effort")
            .is_none()
    );
    // A refusal that only speaks of reasoning is not one of the setting.
    assert_eq!(
        refused_thinking(&refusal("the reasoning tokens exceed the model's limit")),
        None
    );
}

#[test]
fn a_service_that_wants_no_thinking_said_another_way_is_asked_again_its_way() {
    let refusal = |message: &str| {
        Value::from_json(&json!({ "status": 400, "body": { "error": { "message": message } } }))
    };
    let named = refusal(
        "To turn thinking off on this model, send \"thinking\": {\"type\": \"between_tools\"} instead of {\"type\": \"disabled\"}.",
    );
    assert_eq!(refused_thinking(&named).as_deref(), Some("between_tools"));
    let mut fields = fields_of(&[("prompt", json!("Hi")), ("temperature", json!(0.2))]);
    assert_eq!(refused(&named, &mut fields, &[]), vec!["thinking"]);
    assert_eq!(text(&fields, "thinking"), "between_tools");
    assert!(
        fields.contains_key("temperature"),
        "a setting it did not refuse is kept"
    );
    // It names nothing else: the service's own default, and no thinking setting is sent again.
    let bare = refusal("thinking: Extra inputs are not permitted");
    assert_eq!(refused_thinking(&bare).as_deref(), Some("default"));
    let mut fields = fields_of(&[("prompt", json!("Hi"))]);
    refused(&bare, &mut fields, &[]);
    assert!(
        body_of(chat_request(&messages_credential(), &fields).unwrap())
            .get("thinking")
            .is_none()
    );
    // Another refusal, and an answer that is not one, change nothing about thinking.
    assert_eq!(
        refused_thinking(&refusal("temperature is deprecated for this model")),
        None
    );
    let fine = Value::from_json(
        &json!({ "status": 200, "body": { "content": [{ "type": "text", "text": "thinking about it" }] } }),
    );
    assert_eq!(refused_thinking(&fine), None);
    let mut fields = fields_of(&[("prompt", json!("Hi")), ("temperature", json!(0.2))]);
    let deprecated = refusal("`temperature` is deprecated for this model.");
    assert_eq!(refused(&deprecated, &mut fields, &[]), vec!["temperature"]);
    assert!(!fields.contains_key("temperature") && !fields.contains_key("thinking"));
}

#[test]
fn each_kind_of_refusal_is_put_right_once_and_only_a_setting_the_request_holds() {
    let refusal = |message: &str| {
        Value::from_json(&json!({ "status": 400, "body": { "error": { "message": message } } }))
    };
    let deprecated = refusal("`temperature` is deprecated for this model.");
    let thinking = refusal("thinking: Extra inputs are not permitted");
    // A service that refuses both, one answer at a time: the way thinking is said, then the setting.
    let mut fields = fields_of(&[("prompt", json!("Hi")), ("temperature", json!(0))]);
    let first = refused(&thinking, &mut fields, &[]);
    assert_eq!(first, vec!["thinking"]);
    assert_eq!(refused(&deprecated, &mut fields, &first), vec!["temperature"]);
    assert!(!fields.contains_key("temperature"));
    // The other way round.
    let mut fields = fields_of(&[("prompt", json!("Hi")), ("temperature", json!(0))]);
    let first = refused(&deprecated, &mut fields, &[]);
    assert_eq!(refused(&thinking, &mut fields, &first), vec!["thinking"]);
    // The same kind refused again is the step's answer: nothing more is changed.
    assert!(refused(&deprecated, &mut fields, &["temperature"]).is_empty());
    assert!(refused(&thinking, &mut fields, &["temperature", "thinking"]).is_empty());
    let mut fields = fields_of(&[("prompt", json!("Hi")), ("top_p", json!(0.9))]);
    assert!(refused(&refusal("top_p is not supported"), &mut fields, &["temperature"]).is_empty());
    assert!(fields.contains_key("top_p"));
    // A setting the request never held is not one to leave out.
    let mut fields = fields_of(&[("prompt", json!("Hi"))]);
    assert!(refused(&deprecated, &mut fields, &[]).is_empty());
}

#[test]
fn an_answer_cut_off_before_any_text_is_an_error_that_says_what_to_raise() {
    let credential = messages_credential();
    let fields = fields_of(&[("prompt", json!("Hi")), ("max_tokens", json!(800))]);
    let empty = json!({
        "model": "small-1", "stop_reason": "max_tokens",
        "content": [{ "type": "thinking", "thinking": "" }],
        "usage": { "input_tokens": 236, "output_tokens": 800 }
    });
    let e = chat_answer(&credential, &fields, &empty, 10).unwrap_err();
    assert_eq!(
        e,
        "the model reached max_tokens (800) before it wrote any of its answer: raise max_tokens"
    );
    // Cut off after some text: the text is given, and its finish_reason says it was cut.
    let cut = json!({
        "model": "small-1", "stop_reason": "max_tokens",
        "content": [{ "type": "thinking", "thinking": "" }, { "type": "text", "text": "Hi Sam, thanks" }],
        "usage": { "input_tokens": 100, "output_tokens": 400 }
    });
    let answer = as_json(&chat_answer(&credential, &fields, &cut, 10).unwrap());
    assert_eq!(answer["text"], "Hi Sam, thanks");
    assert_eq!(answer["finish_reason"], "length");
}

#[test]
fn the_tokens_a_messages_service_read_from_its_cache_are_tokens_in() {
    let credential = messages_credential();
    let fields = fields_of(&[("prompt", json!("Hi"))]);
    let answer = |usage: Json| {
        let body = json!({ "model": "small-1", "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "Hello" }], "usage": usage });
        as_json(&chat_answer(&credential, &fields, &body, 10).unwrap())["usage"].clone()
    };
    // `input_tokens` is what was read afresh: what came from the cache, and what was written to it, are beside it.
    assert_eq!(
        answer(
            json!({ "input_tokens": 6, "cache_read_input_tokens": 90, "cache_creation_input_tokens": 4, "output_tokens": 24 })
        ),
        json!({ "prompt_tokens": 100, "completion_tokens": 24, "total_tokens": 124, "cache_read_tokens": 90, "cache_write_tokens": 4 })
    );
    // A service that reports no cache, or a null for it, is read as before; one that reports no tokens has none.
    assert_eq!(
        answer(json!({ "input_tokens": 100, "cache_read_input_tokens": null, "output_tokens": 24 }))["prompt_tokens"],
        100
    );
    assert_eq!(
        answer(json!({ "output_tokens": 24 }))["prompt_tokens"],
        Json::Null
    );
    // The standard shape's `prompt_tokens` holds its cached part already: nothing is added to it.
    let mut standard = messages_credential();
    standard
        .fields
        .insert("api".to_owned(), "chat_completions".to_owned());
    let body = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "Hello" } }],
        "usage": { "prompt_tokens": 100, "completion_tokens": 24, "prompt_tokens_details": { "cached_tokens": 90 } } });
    let usage = as_json(&chat_answer(&standard, &fields, &body, 10).unwrap())["usage"].clone();
    assert_eq!(usage["prompt_tokens"], 100);
    // What it read from its cache is said beside it; it says nothing of a write.
    assert_eq!(usage["cache_read_tokens"], 90);
    assert!(usage.get("cache_write_tokens").is_none(), "{usage}");
    let named_so = json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "Hello" } }],
        "usage": { "prompt_tokens": 100, "completion_tokens": 24, "prompt_cache_hit_tokens": 64 } });
    assert_eq!(
        as_json(&chat_answer(&standard, &fields, &named_so, 10).unwrap())["usage"]["cache_read_tokens"],
        64
    );
}

#[test]
fn a_step_naming_no_model_asks_its_credential_s() {
    let credential = |fields: &[(&str, &str)], kind: &str| Credential {
        kind: kind.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };
    let step = |model: Option<&str>| {
        let mut f: BTreeMap<String, Value> = BTreeMap::new();
        f.insert("prompt".to_owned(), Value::from_json(&serde_json::json!("Hi")));
        if let Some(m) = model {
            f.insert("model".to_owned(), Value::from_json(&serde_json::json!(m)));
        }
        f
    };
    let model_sent = |r: HttpRequest| -> String {
        let body: Json = serde_json::from_slice(&r.body.unwrap().1).unwrap();
        body["model"].as_str().unwrap().to_owned()
    };
    let kept = credential(
        &[("base_url", "https://api.example.com/v1"), ("model", "small-1")],
        "ai",
    );
    assert_eq!(
        model_sent(chat_request(&kept, &step(Some("large-2"))).unwrap()),
        "large-2"
    );
    assert_eq!(model_sent(chat_request(&kept, &step(None)).unwrap()), "small-1");
    let bare = credential(&[("base_url", "https://api.example.com/v1")], "ai");
    let e = chat_request(&bare, &step(None)).unwrap_err();
    assert!(e.contains("credential's model"), "{e}");
    // A test run without the credential yet: it says what would be asked, rather than failing.
    let stand_in = credential(&[], "test");
    assert_eq!(
        model_sent(chat_request(&stand_in, &step(None)).unwrap()),
        "the credential's model"
    );
}

#[test]
fn a_models_listing_reads_as_ids_and_names_whichever_shape_it_comes_in() {
    let answer =
        |status: u64, body: Json| Value::from_json(&json!({ "status": status, "headers": {}, "body": body }));
    let standard = answer(
        200,
        json!({ "data": [{ "id": "b-model" }, { "id": "a-model", "display_name": "Model A" }] }),
    );
    assert_eq!(
        models_in(&standard).unwrap(),
        vec![
            ("a-model".to_owned(), Some("Model A".to_owned())),
            ("b-model".to_owned(), None)
        ]
    );
    let other = answer(200, json!({ "models": [{ "name": "c-model" }] }));
    assert_eq!(models_in(&other).unwrap()[0].0, "c-model");
    let refused = answer(401, json!({ "error": { "message": "bad key" } }));
    assert!(models_in(&refused).unwrap_err().contains("401 bad key"));
    let request = models_request(&Credential {
        kind: "ai".to_owned(),
        fields: [
            ("base_url".to_owned(), "https://models.example.com/v1/".to_owned()),
            ("api_key".to_owned(), "k".to_owned()),
        ]
        .into(),
    })
    .unwrap();
    assert_eq!(
        (request.method.as_str(), request.url.as_str()),
        ("GET", "https://models.example.com/v1/models")
    );
    assert!(
        request.read
            && request
                .headers
                .contains(&("authorization".to_owned(), "Bearer k".to_owned()))
    );
}

#[test]
fn an_embedding_is_asked_for_at_the_length_the_step_says() {
    let credential = Credential {
        kind: "ai".to_owned(),
        fields: [
            ("base_url", "https://api.example.com/v1"),
            ("api", "chat_completions"),
            ("embedding_model", "text-embedding-3-small"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect(),
    };
    let plain = body_of(embed_request(&credential, &fields_of(&[("input", json!("a note"))])).unwrap());
    assert_eq!(
        plain,
        json!({ "model": "text-embedding-3-small", "input": "a note" })
    );
    // A number, or a formula's text giving one.
    for given in [json!(512), json!("512"), json!(" 512 ")] {
        let asked = fields_of(&[("input", json!("a note")), ("dimensions", given)]);
        assert_eq!(
            body_of(embed_request(&credential, &asked).unwrap())["dimensions"],
            json!(512)
        );
    }
    let blank = fields_of(&[("input", json!("a note")), ("dimensions", json!(""))]);
    assert!(
        body_of(embed_request(&credential, &blank).unwrap())
            .get("dimensions")
            .is_none()
    );
    for wrong in [json!(0), json!(5000), json!("half"), json!(1.5)] {
        let asked = fields_of(&[("input", json!("a note")), ("dimensions", wrong.clone())]);
        let e = embed_request(&credential, &asked).unwrap_err();
        assert!(
            e.contains("dimensions: a whole number from 1 to 4096"),
            "{wrong}: {e}"
        );
    }
}
