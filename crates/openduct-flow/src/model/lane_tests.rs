// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `key`, `gather` and `one_at_a_time` read beside a trigger's own settings: what is taken, what is refused and why,
//! a sender's key worked out (written, or a messaging app's own), and an event's words.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::time::Duration;

use openduct_expr::Value;
use serde_json::json;

use crate::model::Workflow;

fn read(trigger: &str) -> Result<Workflow, String> {
    Workflow::parse(&format!("name: w\ntrigger: {trigger}\nsteps: []\n"))
}

fn refused(trigger: &str) -> String {
    read(trigger).unwrap_err()
}

#[test]
fn the_settings_are_read_beside_a_webhook_s_and_an_app_s_own() {
    let w = read("{ webhook: { token: t, key: '{{ value.from }}', gather: { wait: 2s, most: 1m, max_events: 5 }, one_at_a_time: true } }")
        .unwrap();
    let lane = &w.triggers[0].lane;
    assert_eq!(lane.key.as_ref().unwrap().source(), "{{ value.from }}");
    let g = lane.gather.as_ref().unwrap();
    assert_eq!(
        (g.wait, g.most, g.max_events),
        (Duration::from_secs(2), Duration::from_secs(60), 5)
    );
    assert!(lane.one_at_a_time);
    // The webhook's own settings are still its own.
    assert!(
        matches!(&w.triggers[0].trigger, crate::model::Trigger::Webhook { token: Some(t), .. } if t == "t")
    );
    let g = read("{ webhook: { key: '{{ value.from }}', gather: true } }")
        .unwrap()
        .triggers[0]
        .lane
        .gather
        .clone()
        .unwrap();
    assert_eq!(
        (g.wait, g.most, g.max_events),
        (Duration::from_secs(4), Duration::from_secs(30), 20)
    );
    // A messaging app knows its sender: gathering needs no key written.
    let w = read("{ whatsapp: { when: new_message, credential: shop, gather: true, one_at_a_time: true } }")
        .unwrap();
    assert!(w.triggers[0].lane.key.is_none() && w.triggers[0].lane.one_at_a_time);
    // Several triggers: each its own.
    let w = Workflow::parse(
        "name: w\ntriggers:\n  - name: chat\n    webhook: { key: '{{ value.chat }}', gather: true }\n  - name: plain\n    webhook: {}\nsteps: []\n",
    )
    .unwrap();
    assert!(w.triggers[0].lane.gather.is_some() && w.triggers[1].lane == crate::model::Lane::default());
    // A table's own key (its key column) stays its own.
    let rows =
        read("{ postgres: { credential: db, table: products, cursor: updated_at, key: id, every: 1m } }")
            .unwrap();
    assert!(rows.triggers[0].lane.key.is_none());
}

#[test]
fn what_cannot_work_is_refused_saying_why() {
    for (trigger, said) in [
        (
            "{ schedule: { every: 1h, gather: true } }",
            "schedule.gather: only a webhook's or an app's events",
        ),
        (
            "{ schedule: { every: 1h, key: '{{ value.x }}' } }",
            "schedule.key: not a setting of schedule",
        ),
        (
            "{ webhook: { key: from } }",
            "webhook.key: who sent an event, as a formula",
        ),
        (
            "{ webhook: { gather: true } }",
            "webhook.gather: needs who sent each event",
        ),
        (
            "{ webhook: { one_at_a_time: true } }",
            "webhook.one_at_a_time: needs who sent each event",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', one_at_a_time: yes } }",
            "webhook.one_at_a_time: true or false",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', gather: 5 } }",
            "webhook.gather: { wait: 4s",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', gather: { wait: 2m } } }",
            "webhook.gather.wait: a time, as 4s or 1m: 1s to 60s",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', gather: { wait: 20s, most: 10s } } }",
            "webhook.gather.most: at least its wait",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', gather: { max_events: 1 } } }",
            "webhook.gather.max_events: 2 to 100",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', gather: { every: 1s } } }",
            "webhook.gather.every: not a setting",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', gather: { text: body } } }",
            "webhook.gather.text: an event's text",
        ),
        (
            "{ webhook: { key: '{{ value.a }}', gather: true, idempotency: { key: '{{ value.id }}' } } }",
            "a gathered call has no run of its own",
        ),
    ] {
        let e = refused(trigger);
        assert!(e.contains(said), "{trigger}: {e}");
    }
    // A run that answers its caller is not gathered: each call waits for its own answer.
    let e = Workflow::parse(
        "name: w\ntrigger: { webhook: { key: '{{ value.a }}', gather: true } }\nsteps:\n  - name: answer\n    respond: { body: ok }\n",
    )
    .unwrap_err();
    assert!(e.contains("webhook.gather: a run that answers its caller"), "{e}");
}

#[test]
fn a_sender_s_key_is_worked_out_from_the_event() {
    let w = read("{ webhook: { key: '{{ value.customer.id }}' } }").unwrap();
    let named = &w.triggers[0];
    let details = json!({ "trigger": "webhook" });
    assert_eq!(
        named
            .key_of(&json!({ "customer": { "id": 42 } }), &details)
            .as_deref(),
        Some("42")
    );
    assert_eq!(
        named.key_of(&json!({ "customer": {} }), &details),
        None,
        "nothing: no key"
    );
    let keyed = named.keyed(&json!({ "customer": { "id": "c-7" } }), details.clone());
    assert_eq!(keyed, json!({ "trigger": "webhook", "key": "c-7" }));
    assert_eq!(
        named.keyed(&json!({}), details.clone()),
        details,
        "none: left as it was"
    );
    // A long key is kept as its digest.
    let long = "x".repeat(500);
    let key = named
        .key_of(&json!({ "customer": { "id": long } }), &details)
        .unwrap();
    assert!(key.starts_with("sha256:") && key.len() < 80, "{key}");
    // A trigger that says none has none; a messaging app's own sender otherwise.
    let plain = read("{ webhook: {} }").unwrap();
    assert_eq!(plain.triggers[0].key_of(&json!({ "from": "x" }), &details), None);
    let wa = read("{ whatsapp: { when: new_message, credential: shop } }").unwrap();
    let message = json!({ "from": "4915112345678", "message": { "text": { "body": "the sink" } } });
    assert_eq!(
        wa.triggers[0].key_of(&message, &details).as_deref(),
        Some("4915112345678")
    );
    let text = wa.triggers[0].text_of(&Value::from_json(&message), &Value::Null);
    assert_eq!(text.as_deref(), Some("the sink"));
    let photo = json!({ "from": "4915112345678", "message": { "image": { "id": "m" } } });
    assert_eq!(
        wa.triggers[0].text_of(&Value::from_json(&photo), &Value::Null),
        None
    );
}

#[test]
fn an_event_s_words_are_its_own_or_what_gather_text_says() {
    let plain = read("{ webhook: { key: '{{ value.a }}', gather: true } }").unwrap();
    let words = |v: serde_json::Value| plain.triggers[0].text_of(&Value::from_json(&v), &Value::Null);
    assert_eq!(words(json!("just text")).as_deref(), Some("just text"));
    assert_eq!(words(json!({ "body": "a body" })).as_deref(), Some("a body"));
    assert_eq!(
        words(json!({ "message": "a message", "text": "a text" })).as_deref(),
        Some("a text")
    );
    assert_eq!(words(json!({ "message": { "nested": true } })), None);
    assert_eq!(words(json!({ "text": "  " })), None, "blank: none");
    let said =
        read("{ webhook: { key: '{{ value.a }}', gather: { text: '{{ value.note.line }}' } } }").unwrap();
    let v = Value::from_json(&json!({ "note": { "line": "from the note" }, "text": "not this" }));
    assert_eq!(
        said.triggers[0].text_of(&v, &Value::Null).as_deref(),
        Some("from the note")
    );
}
