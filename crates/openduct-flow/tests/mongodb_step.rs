// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `mongodb` step as a workflow runs it, against a stand-in that speaks MongoDB's wire protocol (OP_MSG) and
//! keeps one collection: documents found with a filter, a sort and a limit, inserted, updated, deleted and counted by
//! a pipeline; a value that tries to be an operator stopped before anything is sent; a preview that reads and does not
//! write; a test run that sends nothing. The stand-in is not a real server: what a real one does is MongoDB's own.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod stand_in;

use std::collections::BTreeMap;
use std::sync::Arc;

use bson::{Document, doc};
use openduct_expr::Value;
use openduct_flow::{
    Credential, DryRun, Effects, Event, Live, Outcome, Preview, RunRecord, Secrets, Workflow, run,
};
use serde_json::{Value as Json, json};
use stand_in::mongo;

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

fn live(port: u16) -> Live {
    let c = |kind: &str, url: String| Credential {
        kind: kind.to_owned(),
        fields: [("url".to_owned(), url)].into(),
    };
    let kept = Kept(
        [
            (
                "shop".to_owned(),
                c("mongodb", format!("mongodb://127.0.0.1:{port}")),
            ),
            (
                "cache".to_owned(),
                c("redis", "redis://127.0.0.1:6379".to_owned()),
            ),
        ]
        .into(),
    );
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(kept))
}

async fn go(workflow: &str, input: Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}\n{workflow}"));
    let event = Event {
        value: Value::parse_json(&input.to_string()).unwrap(),
        details: Value::Null,
    };
    run(&workflow, &event, effects).await
}

fn result(record: &RunRecord, step: &str) -> Json {
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn failed(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

fn orders() -> Vec<Document> {
    vec![
        doc! { "_id": 1, "number": "A-1", "status": "open", "total": 120 },
        doc! { "_id": 2, "number": "A-2", "status": "open", "total": 40 },
        doc! { "_id": 3, "number": "A-3", "status": "paid", "total": 300 },
        doc! { "_id": 4, "number": "A-4", "status": "open", "total": 250 },
    ]
}

const FLOW: &str = r#"format: 2
name: orders
steps:
  - name: big
    mongodb:
      credential: shop
      collection: shop.orders
      action: find
      filter: { status: open, total: { $gt: "{{ value.min }}" } }
      sort: { total: -1 }
      projection: { _id: 0, number: 1, total: 1 }
      limit: 10
  - name: top
    mongodb: { credential: shop, collection: shop.orders, action: find, filter: { status: open }, sort: { total: -1 }, limit: 1 }
  - name: add
    mongodb:
      credential: shop
      collection: shop.orders
      action: insert
      document: { number: "{{ value.number }}", status: open, total: "{{ value.total }}" }
  - name: pay
    mongodb:
      credential: shop
      collection: shop.orders
      action: update
      filter: { number: "{{ value.number }}" }
      update: { $set: { status: paid } }
  - name: open_left
    mongodb:
      credential: shop
      collection: shop.orders
      action: aggregate
      pipeline: [{ $match: { status: open } }, { $count: open }]
  - name: drop_small
    mongodb:
      credential: shop
      collection: shop.orders
      action: delete
      filter: { status: open }
      many: true
"#;

#[tokio::test]
async fn find_insert_update_count_and_delete() {
    let (port, held) = mongo::start(orders());
    let record = go(
        FLOW,
        json!({ "min": 100, "number": "A-5", "total": 75 }),
        &live(port),
    )
    .await;
    assert_eq!(
        result(&record, "big"),
        json!({ "count": 2, "more": false, "documents": [
            { "_id": 4, "number": "A-4", "status": "open", "total": 250 },
            { "_id": 1, "number": "A-1", "status": "open", "total": 120 },
        ] })
    );
    let top = result(&record, "top");
    assert_eq!(
        (top["count"].clone(), top["more"].clone()),
        (json!(1), json!(true))
    );
    assert_eq!(top["documents"][0]["number"], "A-4");
    let add = result(&record, "add");
    assert_eq!(add["inserted"], 1);
    assert_eq!(
        add["ids"].as_array().unwrap()[0].as_str().unwrap().len(),
        24,
        "an object id, as text"
    );
    assert_eq!(
        result(&record, "pay"),
        json!({ "matched": 1, "modified": 1, "upserted": null })
    );
    assert_eq!(
        result(&record, "open_left"),
        json!({ "count": 1, "more": false, "documents": [{ "open": 3 }] })
    );
    assert_eq!(result(&record, "drop_small"), json!({ "deleted": 3 }));
    let held = held.lock().unwrap();
    let left: Vec<&str> = held.docs.iter().map(|d| d.get_str("number").unwrap()).collect();
    assert_eq!(left, ["A-3", "A-5"]);
    assert_eq!(held.docs[1].get_str("status").unwrap(), "paid");
}

#[tokio::test]
async fn a_value_that_is_an_operator_is_stopped_before_it_is_sent() {
    let (port, held) = mongo::start(orders());
    let flow = "format: 2\nname: forget\nsteps:\n  - name: forget\n    mongodb: { credential: shop, collection: shop.orders, action: delete, filter: { number: \"{{ value.number }}\" } }\n";
    let record = go(flow, json!({ "number": { "$ne": "nothing" } }), &live(port)).await;
    assert!(
        failed(&record).contains("operators are written in the step"),
        "{}",
        failed(&record)
    );
    assert!(
        held.lock().unwrap().asked.is_empty(),
        "nothing reached the server"
    );
    assert_eq!(held.lock().unwrap().docs.len(), 4);
}

#[tokio::test]
async fn a_credential_of_another_kind_is_refused() {
    let (port, _) = mongo::start(Vec::new());
    let flow = "name: wrong\nsteps:\n  - name: q\n    mongodb: { credential: cache, collection: shop.orders, action: find }\n";
    let why = failed(&go(flow, json!({}), &live(port)).await);
    assert!(
        why.contains("cache is a redis credential: a mongodb step takes a mongodb one"),
        "{why}"
    );
    let unknown = "name: wrong\nsteps:\n  - name: q\n    mongodb: { credential: shop, collection: orders, action: find }\n";
    let why = Workflow::parse(unknown).unwrap_err();
    assert!(
        why.contains("mongodb.collection: database.collection, as shop.orders"),
        "{why}"
    );
}

#[tokio::test]
async fn a_preview_reads_and_writes_nothing_and_a_test_run_sends_nothing() {
    let (port, held) = mongo::start(orders());
    let preview = Preview::new(Arc::new(live(port)));
    let shown = go(
        FLOW,
        json!({ "min": 100, "number": "A-5", "total": 75 }),
        &preview,
    )
    .await;
    assert_eq!(result(&shown, "big")["count"], 2, "read for real");
    assert_eq!(result(&shown, "open_left")["documents"][0]["open"], 3);
    let add = result(&shown, "add");
    assert_eq!(add["test"], "not written");
    assert_eq!(add["command"]["documents"][0]["number"], "A-5");
    assert_eq!(result(&shown, "pay")["test"], "not written");
    assert_eq!(result(&shown, "drop_small")["test"], "not written");
    {
        let held = held.lock().unwrap();
        assert_eq!(held.docs.len(), 4);
        assert!(
            !held
                .asked
                .iter()
                .any(|c| matches!(c.as_str(), "insert" | "update" | "delete")),
            "{:?}",
            held.asked
        );
    }

    let before = held.lock().unwrap().asked.len();
    let tested = go(
        FLOW,
        json!({ "min": 100, "number": "A-5", "total": 75 }),
        &DryRun::default(),
    )
    .await;
    let big = result(&tested, "big");
    assert_eq!(big["test"], "not sent");
    assert_eq!(
        big["command"]["filter"],
        json!({ "status": "open", "total": { "$gt": 100 } })
    );
    assert_eq!(
        held.lock().unwrap().asked.len(),
        before,
        "a test run reaches no server"
    );
}
