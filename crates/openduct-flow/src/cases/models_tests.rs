// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;

fn definition() -> Json {
    json!({ "name": "Sort", "format": 2, "sample": { "text": "where is order 2291" }, "steps": [
        { "name": "kind", "classify": { "credential": "model", "model": "first", "fallback": "backup", "text": "{{ value.text }}",
            "categories": [{ "name": "refund", "description": "money back", "steps": [
                { "name": "reply", "ai": { "credential": "model", "prompt": "{{ value.text }}" } },
            ] }, { "name": "delivery", "description": "a parcel" }] } },
        { "name": "each", "for_each": { "items": "{{ [1] }}", "steps": [
            { "name": "order", "extract": { "credential": "model", "text": "{{ value.text }}", "fields": [{ "name": "number", "type": "string", "description": "the order" }] } },
        ] } },
        { "name": "told", "http": { "method": "POST", "url": "https://chat.example.com/send", "credential": "chat", "json": { "model": "not a step" } } },
    ] })
}

#[test]
fn every_ai_step_asks_the_model_named_and_no_other_step_is_touched() {
    let swapped = with_model(&definition(), &Choice::read("small-1").unwrap());
    assert_eq!(swapped["steps"][0]["classify"]["model"], "small-1");
    assert!(
        swapped["steps"][0]["classify"].get("fallback").is_none(),
        "no other model answers for it"
    );
    assert_eq!(
        swapped["steps"][0]["classify"]["categories"][0]["steps"][0]["ai"]["model"],
        "small-1"
    );
    assert_eq!(
        swapped["steps"][1]["for_each"]["steps"][0]["extract"]["model"],
        "small-1"
    );
    assert_eq!(swapped["steps"][2], definition()["steps"][2]);
    assert_eq!(swapped["steps"][0]["classify"]["credential"], "model");
    // A model at another service: its credential too.
    let other = Choice::read(" large-1 @ other ").unwrap();
    assert_eq!(other.name(), "large-1@other");
    let swapped = with_model(&definition(), &other);
    assert_eq!(swapped["steps"][0]["classify"]["credential"], "other");
    assert_eq!(swapped["steps"][2]["http"]["credential"], "chat");
    assert!(Choice::read("").is_err() && Choice::read("a@").is_err());
    // It still reads as a workflow, and its AI steps are found with the credentials they name.
    let workflow = Workflow::from_json(&swapped, None).unwrap();
    let (steps, credentials) = ai_steps(&workflow);
    assert_eq!(steps.into_iter().collect::<Vec<_>>(), ["kind", "order", "reply"]);
    assert_eq!(credentials.into_iter().collect::<Vec<_>>(), ["other"]);
}

#[test]
fn a_check_that_could_send_more_than_the_models_requests_is_refused() {
    let base = DryRun::default();
    let cases = vec![Case::parse("one", "expect: finishes").unwrap()];
    let models = vec![Choice::read("small-1").unwrap()];
    let ask = |names: &[&str]| -> Option<(Arc<dyn Effects>, BTreeMap<String, Credential>)> {
        let credential = Credential {
            kind: "ai".to_owned(),
            fields: [("api_key".to_owned(), "sk-test-0123456789".to_owned())].into(),
        };
        Some((
            Arc::new(DryRun::default()),
            names
                .iter()
                .map(|n| ((*n).to_owned(), credential.clone()))
                .collect(),
        ))
    };
    let definition = definition();
    let swap = |definition: &Json, ask| {
        Swap {
            definition,
            cases: &cases,
            models: &models,
            base: &base,
            ask,
        }
        .check()
    };
    assert!(swap(&definition, None).is_ok());
    assert!(swap(&definition, ask(&["model"])).is_ok());
    assert_eq!(
        swap(&definition, ask(&["other"])).unwrap_err(),
        "small-1: no credential given for model, which its AI steps use"
    );
    // The team's chat signed in with the model's credential: its request could go out with the models'.
    let mut shared = definition.clone();
    shared["steps"][2]["http"]["credential"] = json!("model");
    assert!(
        swap(&shared, ask(&["model"]))
            .unwrap_err()
            .starts_with("the credential model is used by a step that asks no model too")
    );
    let none = json!({ "name": "Plain", "steps": [{ "name": "a", "set": { "n": "1" } }] });
    assert!(
        swap(&none, None)
            .unwrap_err()
            .contains("no step that asks a model")
    );
}

#[test]
fn only_a_request_built_with_a_models_credential_goes_out() {
    let credential = Credential {
        kind: "ai".to_owned(),
        fields: [
            ("api_key".to_owned(), "sk-test-0123456789".to_owned()),
            ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
        ]
        .into(),
    };
    let asking = Asking::new(
        DryRun::default(),
        Arc::new(DryRun::default()),
        [("model".to_owned(), credential)].into(),
    );
    let request = |read: bool, key: &str| HttpRequest {
        read,
        method: "POST".to_owned(),
        url: "https://models.example.com/v1/chat/completions".to_owned(),
        headers: vec![("authorization".to_owned(), format!("Bearer {key}"))],
        query: Vec::new(),
        body: None,
        timeout: std::time::Duration::from_secs(1),
    };
    assert!(asking.for_a_model(&request(true, "sk-test-0123456789")));
    // The same address with another step's key, or the base address alone, is not a model's request.
    assert!(!asking.for_a_model(&request(true, "another-steps-key")));
    assert_eq!(
        asking.credential("model").unwrap().fields["api_key"],
        "sk-test-0123456789"
    );
    assert_eq!(
        asking.credential("chat").unwrap().kind,
        "test",
        "any other credential stands in"
    );
}

#[test]
fn a_models_numbers_are_added_up_over_its_cases_and_said_plainly() {
    let measure = Measure {
        value: Decimal::from(5),
        of: Some(Decimal::from(6)),
        met: 2,
        measured: 3,
    };
    assert_eq!(measure.says(), "5 of 6 (83.3%), goal met in 2 of 3");
    assert_eq!(grouped(1_204_880), "1,204,880");
    assert_eq!(grouped(96), "96");
    let run = json!({ "ms": 1500, "steps": [
        { "name": "a", "result": { "usage": { "prompt_tokens": 1200, "completion_tokens": 40 } } },
        { "name": "b", "result": { "usage": { "input_tokens": 300, "output_tokens": 10 } } },
        { "name": "c", "result": { "text": "no usage" } },
    ] });
    assert_eq!(tokens(&run), (Some(1500), Some(50)));
    assert_eq!(tokens(&json!({ "steps": [] })), (None, None));
    let one = CaseRun {
        name: "one".to_owned(),
        passed: true,
        differed: Vec::new(),
        run,
        goal: None,
    };
    let results = [
        result("small-1", vec![one.clone()]),
        result("other-9@second", vec![one]),
    ];
    let shown = table(&results[..1], None);
    assert_eq!(
        shown,
        "model    cases passed  measure  tokens in  tokens out  time\nsmall-1  1 of 1        -        1,500      50          1.5 s\n"
    );
    // With a price list given: what the tokens cost, for a model the list has a price for.
    let prices = crate::prices::PriceList::read(
        &json!({ "currency": "USD", "prices": [{ "model": "small-1", "input": 2, "output": 10, "set": "2026-12-06" }] }),
        "2026-12-06",
        None,
    )
    .unwrap();
    let shown = table(&results, Some(&prices));
    let lines: Vec<&str> = shown.lines().collect();
    assert!(lines[0].ends_with("time   cost"), "{shown}");
    assert!(
        lines[1].ends_with("1.5 s  about 0.35 cents (prices set 2026-12-06)"),
        "{shown}"
    );
    assert!(lines[2].ends_with("1.5 s  no price"), "{shown}");
}
