// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A call's key and hash, what is kept of an answer, and two nodes - two key logs on one broker - taking one key at
//! the same moment: one call holds it.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::sync::Arc;

use openduct_broker::client::{ClientSecurity, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::MemoryStore;

use super::*;

fn call(content_type: &str, raw: &str) -> Call {
    Call {
        method: hyper::Method::POST,
        path: "/hooks/abc".to_owned(),
        query: String::new(),
        peer: std::net::IpAddr::from([127, 0, 0, 1]),
        cookie: None,
        csrf: None,
        workspace: None,
        body: serde_json::from_str(raw).unwrap_or(Value::Null),
        raw: Bytes::from(raw.to_owned()),
        content_type: content_type.to_owned(),
        headers: Vec::new(),
        host: "localhost".to_owned(),
        proxy: None,
    }
}

fn setting(yaml: &str) -> Idempotency {
    let w = openduct_flow::Workflow::parse(&format!(
        "name: Pay\ntrigger:\n  webhook:\n    idempotency: {yaml}\nsteps:\n  - set: {{ a: '1' }}\n"
    ))
    .unwrap();
    match w.triggers.into_iter().next().map(|t| t.trigger) {
        Some(openduct_flow::Trigger::Webhook {
            idempotency: Some(i), ..
        }) => i,
        _ => unreachable!(),
    }
}

#[test]
fn a_key_comes_from_a_header_or_the_body_and_a_blank_one_is_none() {
    let by_header = setting("{ key: '{{ trigger.headers[\"idempotency-key\"] }}' }");
    let with = (json!({}), json!({ "headers": { "idempotency-key": " k-1 " } }));
    assert_eq!(key_of(&by_header, &with.0, &with.1), Ok(Some("k-1".to_owned())));
    let none = (json!({}), json!({ "headers": {} }));
    assert_eq!(key_of(&by_header, &none.0, &none.1), Ok(None));
    let by_id = setting("{ key: '{{ value.id }}' }");
    assert_eq!(
        key_of(&by_id, &json!({ "id": "evt_1" }), &json!({})),
        Ok(Some("evt_1".to_owned()))
    );
    assert_eq!(
        key_of(&by_id, &json!({ "id": 42 }), &json!({})),
        Ok(Some("42".to_owned()))
    );
    // A body with no id, or not a record at all: no key.
    assert_eq!(key_of(&by_id, &json!("text"), &json!({})), Ok(None));
    let long = "k".repeat(openduct_flow::MAX_KEY_CHARS + 1);
    assert!(
        key_of(&by_id, &json!({ "id": long }), &json!({}))
            .unwrap_err()
            .contains("longer than 255")
    );
}

#[test]
fn a_call_s_hash_tells_another_body_path_or_query_but_not_its_spacing_or_boundary() {
    let details = json!({ "path": "/", "query": {} });
    let json_call = |raw: &str| {
        let c = call("application/json", raw);
        call_hash(&c, &c.body.clone(), &details)
    };
    assert_eq!(json_call(r#"{"a":1}"#), json_call(r#"{ "a": 1 }"#));
    assert_ne!(json_call(r#"{"a":1}"#), json_call(r#"{"a":2}"#));
    let c = call("application/json", r#"{"a":1}"#);
    assert_ne!(
        call_hash(&c, &c.body, &details),
        call_hash(&c, &c.body, &json!({ "path": "/other", "query": {} }))
    );
    assert_ne!(
        call_hash(&c, &c.body, &details),
        call_hash(&c, &c.body, &json!({ "path": "/", "query": { "a": "1" } }))
    );
    let form = |boundary: &str, value: &str| {
        let raw = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\n{value}\r\n--{boundary}--\r\n"
        );
        let c = call(&format!("multipart/form-data; boundary={boundary}"), &raw);
        call_hash(&c, &Value::Null, &details)
    };
    assert_eq!(form("XyZ1", "1"), form("AbC22", "1"));
    assert_ne!(form("XyZ1", "1"), form("XyZ1", "2"));
    let text = |raw: &str| call_hash(&call("text/plain", raw), &Value::Null, &details);
    assert_ne!(text("a b"), text("a  b"));
    assert_ne!(key_hash("", "k"), key_hash("orders", "k"));
}

#[test]
fn a_key_from_the_body_names_the_event_and_its_calls_are_not_compared() {
    assert!(compares_calls(&setting(
        "{ key: '{{ trigger.headers[\"idempotency-key\"] }}' }"
    )));
    assert!(!compares_calls(&setting("{ key: '{{ value.id }}' }")));
    assert!(!compares_calls(&setting(
        "{ key: '{{ value.type }}-{{ trigger.headers[\"x-id\"] }}' }"
    )));
}

#[test]
fn what_is_kept_of_an_answer_is_the_answer_or_where_to_find_it() {
    assert_eq!(
        to_keep(None, "0-1", Some(false)),
        (
            json!({ "run": "0-1", "accepted": { "accepted": true, "run": "0-1" } }),
            false
        )
    );
    assert_eq!(
        to_keep(Some(&json!({ "status": "failed" })), "0-1", None),
        (json!({ "run": "0-1", "failed": true }), true)
    );
    let ended = |result: Value| json!({ "status": "done", "steps": [{ "kind": "respond", "error": null, "result": result }] });
    let given = json!({ "status": 201, "headers": { "x-a": "1" }, "body": { "ok": true } });
    assert_eq!(
        to_keep(Some(&ended(given.clone())), "0-1", None),
        (json!({ "run": "0-1", "given": given }), false)
    );
    let big = json!({ "status": 200, "body": "x".repeat(MAX_KEPT_ANSWER) });
    assert_eq!(
        to_keep(Some(&ended(big)), "0-1", None),
        (json!({ "run": "0-1", "in_history": true }), false)
    );
    assert_eq!(without(b"--a--b--", b"--"), b"ab".to_vec());
}

async fn broker() -> (Broker, Arc<Shared>, Arc<Shared>) {
    let broker = Broker::start(
        BrokerConfig::new("127.0.0.1:0".parse().unwrap()),
        Arc::new(MemoryStore::new()),
    )
    .await
    .unwrap();
    let addr = broker.local_addr().to_string();
    let shared = || {
        Arc::new(Shared::new(
            &addr,
            Duration::from_secs(5),
            &ClientSecurity::default(),
        ))
    };
    (broker, shared(), shared())
}

fn claim(key: u8, call: u8) -> Claim {
    Claim {
        key: [key; 32],
        call: [call; 32],
        keep: Duration::from_secs(3600),
        due_in: Duration::from_secs(30),
        replaces: None,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_nodes_taking_one_key_at_once_give_it_to_one_call() {
    let (_broker, a_shared, b_shared) = broker().await;
    let (a, b) = (Arc::new(Keys::default()), Arc::new(Keys::default()));
    for round in 0..5u8 {
        let mut calls = Vec::new();
        for n in 0..8 {
            let (keys, shared) = if n % 2 == 0 {
                (Arc::clone(&a), Arc::clone(&a_shared))
            } else {
                (Arc::clone(&b), Arc::clone(&b_shared))
            };
            calls.push(tokio::spawn(async move {
                keys.take(&shared, "w1", &claim(round, 7)).await.unwrap()
            }));
        }
        let mut mine = Vec::new();
        let mut held = Vec::new();
        for call in calls {
            match call.await.unwrap() {
                Seen::Mine(e) => mine.push(e),
                Seen::Held(e) => held.push(e),
                Seen::Full => panic!("full"),
            }
        }
        assert_eq!(mine.len(), 1, "round {round}: one call holds the key");
        assert!(
            held.iter().all(|e| e.by == mine[0].by),
            "every other call sees who holds it"
        );
    }
    // Both nodes see every key, and its run and answer once said.
    let first = match a.take(&a_shared, "w1", &claim(0, 7)).await.unwrap() {
        Seen::Held(e) => e,
        other => panic!("{other:?}"),
    };
    a.started(&a_shared, "w1", &[0; 32], &first.by, "2-5")
        .await
        .unwrap();
    a.answered(
        &a_shared,
        "w1",
        &[0; 32],
        &first.by,
        json!({ "run": "2-5", "given": { "status": 201 } }),
        false,
    )
    .await
    .unwrap();
    let seen = b.take(&b_shared, "w1", &claim(0, 9)).await.unwrap();
    let Seen::Held(entry) = seen else {
        panic!("{seen:?}")
    };
    assert_eq!(entry.run.as_deref(), Some("2-5"));
    assert_ne!(entry.call, [9; 32], "another call with the key is told apart");
    let (offset, failed) = entry.answered.unwrap();
    assert!(!failed);
    assert_eq!(
        b.answer(&b_shared, "w1", offset).await.unwrap()["given"]["status"],
        201
    );
    assert_eq!(a.held(&a_shared, "w1").await, 5);
    assert_eq!(b.held(&b_shared, "w2").await, 0, "a workflow with no keys");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_run_is_run_again_by_one_repeat_and_keys_of_another_workflow_are_its_own() {
    let (_broker, a_shared, b_shared) = broker().await;
    let (a, b) = (Arc::new(Keys::default()), Arc::new(Keys::default()));
    let Seen::Mine(first) = a.take(&a_shared, "w1", &claim(1, 7)).await.unwrap() else {
        panic!("first")
    };
    // Another workflow's same key is its own.
    assert!(matches!(
        b.take(&b_shared, "w2", &claim(1, 7)).await.unwrap(),
        Seen::Mine(_)
    ));
    a.answered(
        &a_shared,
        "w1",
        &[1; 32],
        &first.by,
        json!({ "run": "0-1", "failed": true }),
        true,
    )
    .await
    .unwrap();
    let again = Claim {
        replaces: Some(first.by.clone()),
        ..claim(1, 7)
    };
    let mut calls = Vec::new();
    for n in 0..6 {
        let (keys, shared, again) = if n % 2 == 0 {
            (Arc::clone(&a), Arc::clone(&a_shared), again.clone())
        } else {
            (Arc::clone(&b), Arc::clone(&b_shared), again.clone())
        };
        calls.push(tokio::spawn(async move {
            keys.take(&shared, "w1", &again).await.unwrap()
        }));
    }
    let mut mine = 0;
    for call in calls {
        if matches!(call.await.unwrap(), Seen::Mine(_)) {
            mine += 1;
        }
    }
    assert_eq!(mine, 1, "one repeat runs the failed run again");
}
