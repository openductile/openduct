// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A runner killed in the middle of a run: whoever takes the workflow up runs it again from the step that was going -
//! the steps that had ended taken from the run's journal, not sent again - and the step that was going sends the
//! same key as before. On a broker in memory.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openduct_broker::client::{ClientSecurity, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{prepare, queue, serve};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::json;
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A node's effects: each call kept (the last part of its address, and its key); a call to `hangs` never answers -
/// the node is lost while it waits.
struct Node {
    calls: Mutex<Vec<(String, Option<String>)>>,
    hangs: &'static str,
}

impl Node {
    fn new(hangs: &'static str) -> Self {
        Self {
            calls: Mutex::default(),
            hangs,
        }
    }

    fn called(&self) -> Vec<String> {
        self.calls.lock().unwrap().iter().map(|c| c.0.clone()).collect()
    }

    fn key_of(&self, call: &str) -> Option<String> {
        let calls = self.calls.lock().unwrap();
        calls.iter().find(|c| c.0 == call).and_then(|c| c.1.clone())
    }
}

impl Effects for Node {
    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let last = request.url.rsplit('/').next().unwrap_or_default().to_owned();
            let key = request
                .headers
                .iter()
                .find(|(n, _)| n == "Idempotency-Key")
                .map(|(_, v)| v.clone());
            self.calls.lock().unwrap().push((last.clone(), key));
            if last == self.hangs {
                std::future::pending::<()>().await;
            }
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "from": last } }),
            ))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        Err(format!("no credential {name} here"))
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }
}

const ORDER: &str = "name: order\ntrigger:\n  webhook: {}\nsteps:\n\
                     \x20 - name: charge\n    http: { method: POST, url: 'http://127.0.0.1:9/charge' }\n\
                     \x20 - name: total\n    set: { paid: \"steps.charge.body.from\" }\n\
                     \x20 - name: ship\n    http: { method: POST, url: 'http://127.0.0.1:9/ship' }\n\
                     \x20 - name: tell\n    http: { method: POST, url: 'http://127.0.0.1:9/tell' }\n";

async fn until(what: &str, within: Duration, done: impl Fn() -> bool) {
    tokio::time::timeout(within, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_cut_short_goes_on_from_the_step_that_was_going() {
    let broker = Broker::start(
        BrokerConfig::new("127.0.0.1:0".parse().unwrap()),
        Arc::new(MemoryStore::new()),
    )
    .await
    .unwrap();
    let shared = Arc::new(Shared::new(
        &broker.local_addr().to_string(),
        Duration::from_secs(10),
        &ClientSecurity::default(),
    ));
    let workflow = Arc::new(Workflow::parse(ORDER).unwrap());
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();

    // The first node charges, works out the total, and is lost while it ships.
    let one = Arc::new(Node::new("ship"));
    let (_stop_one, stopped) = watch::channel(false);
    let first = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&one) as Arc<dyn Effects>,
        stopped,
    ));
    queue(
        &mut shared.lend().await.unwrap(),
        &workflow.id,
        &json!({ "id": "o1" }),
        &json!({ "trigger": "webhook" }),
    )
    .await
    .unwrap();
    until("the first node to ship", Duration::from_secs(20), || {
        one.called().len() == 2
    })
    .await;
    first.abort();
    let _ = first.await;
    assert_eq!(one.called(), ["charge", "ship"]);

    // Another takes the workflow up: it ships and tells - it does not charge again.
    let two = Arc::new(Node::new("none"));
    let (stop_two, stopped) = watch::channel(false);
    let second = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&two) as Arc<dyn Effects>,
        stopped,
    ));
    // It waits for the lost member's session to end before the partitions are its own.
    until("the second node's calls", Duration::from_secs(90), || {
        two.called().len() >= 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        two.called(),
        ["ship", "tell"],
        "the charge was taken from the journal"
    );
    let key = two.key_of("ship");
    assert!(key.is_some(), "a POST carries a key");
    assert_eq!(
        key,
        one.key_of("ship"),
        "the step that was going sends the same key again"
    );
    assert_ne!(two.key_of("tell"), key, "each step its own");
    stop_two.send(true).unwrap();
    second.await.unwrap().unwrap();
    broker.shutdown().await;
}
