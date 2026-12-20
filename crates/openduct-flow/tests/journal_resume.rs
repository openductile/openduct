// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Which journal a run cut short goes on from, as a runner reads it: one written whole is taken; one with a gap, or
//! with two attempts writing over each other, is not - the run starts from its first step. And a run whose agent ran
//! a workflow as its tool goes on past the agent, not asking the model again. On a broker in memory.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use openduct_broker::client::{ClientSecurity, Outgoing, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{PREFIX, prepare, queue, serve};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A node's effects: each call kept (its path, and its key); a call to a path ending in `hangs` never answers - the
/// node is lost while it waits. A model answers from a script.
struct Node {
    calls: Mutex<Vec<(String, Option<String>)>>,
    hangs: &'static str,
    model: Mutex<VecDeque<Json>>,
    asked: Mutex<usize>,
}

impl Node {
    fn new(hangs: &'static str, model: Vec<Json>) -> Self {
        Self {
            calls: Mutex::default(),
            hangs,
            model: Mutex::new(model.into()),
            asked: Mutex::new(0),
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
            if request.url.ends_with("/chat/completions") {
                *self.asked.lock().unwrap() += 1;
                let answer = self.model.lock().unwrap().pop_front();
                let (status, body) =
                    answer.map_or((500, json!({ "error": { "message": "no more" } })), |a| (200, a));
                return Ok(Value::from_json(
                    &json!({ "status": status, "headers": {}, "body": body }),
                ));
            }
            let path = request.url.trim_start_matches("http://127.0.0.1:9/").to_owned();
            let key = request
                .headers
                .iter()
                .find(|(n, _)| n == "Idempotency-Key")
                .map(|(_, v)| v.clone());
            self.calls.lock().unwrap().push((path.clone(), key));
            if path.ends_with(self.hangs) {
                std::future::pending::<()>().await;
            }
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "from": path } }),
            ))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name != "model" {
            return Err(format!("no credential {name} here"));
        }
        let fields: BTreeMap<String, String> = [
            ("base_url", "https://models.example.com/v1"),
            ("api_key", "sk-test"),
            ("model", "small-1"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        Ok(Credential {
            kind: "ai".to_owned(),
            fields,
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }

    fn workflow<'a>(&'a self, id: &'a str) -> Pending<'a> {
        Box::pin(async move {
            if id != "refunds" {
                return Err(format!("no workflow {id}"));
            }
            Ok(Value::from_json(&json!({
                "name": "Refunds",
                "steps": [{ "name": "refund", "http": { "method": "POST", "url": "http://127.0.0.1:9/refund" } }],
            })))
        })
    }
}

async fn until(what: &str, within: Duration, done: impl Fn() -> bool) {
    tokio::time::timeout(within, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

async fn broker() -> (Broker, Arc<Shared>) {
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
    (broker, shared)
}

const ORDER: &str = "name: order\ntrigger:\n  webhook: {}\nsteps:\n\
                     \x20 - name: charge\n    http: { method: POST, url: 'http://127.0.0.1:9/{{ value.id }}/charge' }\n\
                     \x20 - name: ship\n    http: { method: POST, url: 'http://127.0.0.1:9/{{ value.id }}/ship' }\n\
                     \x20 - name: tell\n    http: { method: POST, url: 'http://127.0.0.1:9/{{ value.id }}/tell' }\n";

/// A batch of a run's journal as a runner writes it: an attempt's steps, from where its journal stood.
fn batch(attempt: &str, from: usize, steps: &[(&str, &str)]) -> Json {
    let steps: Vec<Json> = steps
        .iter()
        .map(|(name, id)| {
            json!({ "name": name, "kind": "http", "attempts": 1, "ms": 3, "error": null, "place": "",
                    "result": { "status": 200, "headers": {}, "body": { "from": format!("{id}/{name}") } } })
        })
        .collect();
    json!({ "attempt": attempt, "from": from, "steps": steps, "drop": [], "drop_given": [] })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_journal_with_a_gap_or_two_attempts_writing_over_each_other_is_not_used() {
    let (broker, shared) = broker().await;
    let workflow = Arc::new(Workflow::parse(ORDER).unwrap());
    let mut client = shared.lend().await.unwrap();
    prepare(&mut client, &workflow.id).await.unwrap();
    let journal = format!("{PREFIX}{}.steps", workflow.id);
    client.create_topic(&journal, 4, None).await.unwrap();
    // Three runs cut short, each with the journal it left.
    let journals = [
        ("whole", vec![batch("a", 0, &[("charge", "whole")])]),
        // Its first batch taken away, or lost.
        ("gap", vec![batch("a", 1, &[("ship", "gap")])]),
        // A node thought lost still writing after another took the run up.
        (
            "both",
            vec![
                batch("a", 0, &[("charge", "both")]),
                batch("b", 1, &[("ship", "both")]),
                batch("a", 2, &[("tell", "both")]),
            ],
        ),
    ];
    for (id, batches) in &journals {
        let run = queue(
            &mut client,
            &workflow.id,
            &json!({ "id": id }),
            &json!({ "trigger": "webhook" }),
        )
        .await
        .unwrap();
        let partition: i32 = run.split_once('-').unwrap().0.parse().unwrap();
        for b in batches {
            let message = Outgoing {
                key: Some(Bytes::from(run.clone().into_bytes())),
                value: Some(Bytes::from(b.to_string().into_bytes())),
                headers: Vec::new(),
            };
            client.produce(&journal, partition, &[message], 0).await.unwrap();
        }
    }
    drop(client);

    let node = Arc::new(Node::new("none", Vec::new()));
    let (stop, stopped) = watch::channel(false);
    let running = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&node) as Arc<dyn Effects>,
        stopped,
    ));
    until("the three runs' calls", Duration::from_secs(30), || {
        node.called().len() >= 8
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut called = node.called();
    called.sort();
    assert_eq!(
        called,
        [
            "both/charge",
            "both/ship",
            "both/tell",
            "gap/charge",
            "gap/ship",
            "gap/tell",
            "whole/ship",
            "whole/tell",
        ],
        "only the whole journal is taken: its charge is not made again"
    );
    stop.send(true).unwrap();
    running.await.unwrap().unwrap();
    broker.shutdown().await;
}

/// The model calls a tool.
fn calls(id: &str, name: &str, args: &Json) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null,
            "tool_calls": [{ "id": id, "type": "function", "function": { "name": name, "arguments": args.to_string() } }] } }],
        "usage": { "prompt_tokens": 4, "completion_tokens": 2 },
    })
}

fn says(text: &str) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 4, "completion_tokens": 2 },
    })
}

const HELPER: &str = r#"
name: helper
trigger:
  webhook: {}
steps:
  - name: helper
    agent:
      credential: model
      instructions: You refund orders.
      input: "{{ value.text }}"
      tools:
        - name: refund
          description: Refunds an order.
          parameters:
            type: object
            properties: { order: { type: string } }
            required: [order]
          run_workflow: { workflow: refunds }
  - name: after
    http: { method: POST, url: 'http://127.0.0.1:9/after' }
  - name: last
    http: { method: POST, url: 'http://127.0.0.1:9/last' }
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_whose_agent_ran_a_workflow_as_its_tool_goes_on_past_the_agent() {
    let (broker, shared) = broker().await;
    let workflow = Arc::new(Workflow::parse(HELPER).unwrap());
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();

    // The first node's agent refunds, through the other workflow, and answers; the node is lost at the step after.
    let one = Arc::new(Node::new(
        "after",
        vec![
            calls("c1", "refund", &json!({ "order": "A-1" })),
            says("Refunded A-1."),
        ],
    ));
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
        &json!({ "text": "Refund A-1" }),
        &json!({ "trigger": "webhook" }),
    )
    .await
    .unwrap();
    until(
        "the first node's step after the agent",
        Duration::from_secs(20),
        || one.called().contains(&"after".to_owned()),
    )
    .await;
    first.abort();
    let _ = first.await;
    assert_eq!(one.called(), ["refund", "after"]);

    // Another takes it up: the agent is taken from the journal - the model is not asked, nothing is refunded again.
    let two = Arc::new(Node::new("none", Vec::new()));
    let (stop_two, stopped) = watch::channel(false);
    let second = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&two) as Arc<dyn Effects>,
        stopped,
    ));
    until("the second node's calls", Duration::from_secs(90), || {
        two.called().len() >= 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(two.called(), ["after", "last"]);
    assert_eq!(*two.asked.lock().unwrap(), 0, "the model is not asked again");
    assert_eq!(
        two.key_of("after"),
        one.key_of("after"),
        "the step going sends the same key"
    );
    stop_two.send(true).unwrap();
    second.await.unwrap().unwrap();
    broker.shutdown().await;
}
