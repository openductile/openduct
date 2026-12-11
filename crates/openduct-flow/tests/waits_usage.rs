// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a run that waited says it used, on a broker in memory: a model is asked before an approval and again after
//! it, and the run's history - one record when it stops to wait, one when it ends - holds the model calls, the tokens
//! and the bytes of the whole run, what the part before the wait had used already, and what each step's calls had
//! masked. The model is a stand-in that answers every request the same; no real model is asked.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use openduct_broker::client::{ClientSecurity, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{Topics, prepare, queue, serve};
use openduct_flow::waits::{Answered, Waits, keep_sweeping};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A model that answers every request with the same words and the same tokens, and where the run's waits are kept.
struct Model {
    waits: Arc<Waits>,
}

impl Effects for Model {
    fn http<'a>(&'a self, _: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            Ok(Value::from_json(&json!({ "status": 200, "headers": {}, "body": {
                "model": "small-1",
                "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": "Refund it." } }],
                "usage": { "prompt_tokens": 40, "completion_tokens": 10 },
            } })))
        })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }
    fn credential(&self, _: &str) -> Result<Credential, String> {
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: [
                ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                ("api_key".to_owned(), "k".to_owned()),
                ("model".to_owned(), "small-1".to_owned()),
            ]
            .into(),
        })
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }
    fn waits(&self) -> Option<Arc<Waits>> {
        Some(Arc::clone(&self.waits))
    }
}

struct Node {
    stop: watch::Sender<bool>,
    runner: tokio::task::JoinHandle<Result<(), String>>,
    sweeper: tokio::task::JoinHandle<()>,
}

impl Node {
    async fn stop(self) {
        self.stop.send(true).unwrap();
        self.runner.await.unwrap().unwrap();
        self.sweeper.abort();
    }
}

/// A node: its own memory of what waits (read from the log afresh), a runner of `workflow`, a sweeper.
async fn node(broker: &str, shared: &Arc<Shared>, workflow: &Arc<Workflow>) -> (Node, Arc<Waits>) {
    let waits = Arc::new(Waits::open(broker, "http://studio.test").await.unwrap());
    let effects = Arc::new(Model {
        waits: Arc::clone(&waits),
    });
    let (stop, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(workflow),
        Arc::clone(shared),
        Arc::clone(&effects) as Arc<dyn Effects>,
        stopped.clone(),
    ));
    let sweeper = tokio::spawn(keep_sweeping(Arc::clone(&waits), stopped));
    (
        Node {
            stop,
            runner,
            sweeper,
        },
        waits,
    )
}

async fn ready(definition: &str) -> (Broker, String, Arc<Shared>, Arc<Workflow>) {
    let broker = Broker::start(
        BrokerConfig::new("127.0.0.1:0".parse().unwrap()),
        Arc::new(MemoryStore::new()),
    )
    .await
    .unwrap();
    let addr = broker.local_addr().to_string();
    let shared = Arc::new(Shared::new(
        &addr,
        Duration::from_secs(10),
        &ClientSecurity::default(),
    ));
    let workflow = Arc::new(Workflow::parse(definition).unwrap());
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();
    (broker, addr, shared, workflow)
}

async fn start_run(shared: &Shared, workflow: &Workflow, value: Json) -> String {
    let mut client = shared.lend().await.unwrap();
    queue(&mut client, &workflow.id, &value, &json!({ "trigger": "manual" }))
        .await
        .unwrap()
}

/// The workflow's history, oldest first.
async fn history(shared: &Shared, workflow: &Workflow) -> Vec<Json> {
    let topic = Topics::of(&workflow.id).runs;
    let mut client = shared.lend().await.unwrap();
    let fetched = client.fetch(&topic, &[(0, 0)], 0, 8 * 1024 * 1024).await.unwrap();
    let mut out = Vec::new();
    for answer in fetched {
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) = kafka_protocol::records::RecordBatchDecoder::decode_with_custom_compression(
                &mut batches,
                Some(openduct_broker::client::records::decompress),
            ) else {
                break;
            };
            for r in set.records {
                if let Some(v) = r.value {
                    out.push(serde_json::from_slice(&v).unwrap());
                }
            }
        }
    }
    out
}

async fn until<F: Future<Output = bool>>(what: &str, mut done: impl FnMut() -> F) {
    tokio::time::timeout(Duration::from_secs(40), async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

const REFUND: &str = r#"
name: Refund desk
trigger: manual
steps:
  - name: propose
    ai: { credential: model, prompt: "A refund for {{ value.email }}, and a copy to {{ value.copy }}?" }
  - name: ok
    approval: { title: "Refund?", timeout: 2d }
  - name: word
    ai: { credential: model, prompt: "Write to {{ value.email }}: {{ steps.ok.decision }}." }
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_that_waited_says_what_the_whole_run_used_and_keeps_what_its_steps_masked() {
    let (broker, addr, shared, workflow) = ready(REFUND).await;
    let (node, waits) = node(&addr, &shared, &workflow).await;
    let input = json!({ "email": "mira@mail.example", "copy": "desk@mail.example" });
    let run = start_run(&shared, &workflow, input).await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let waiting = waits.waiting(&workflow.id).await.unwrap().remove(0);
    let stopped = history(&shared, &workflow).await.remove(0);
    assert_eq!(stopped["status"], "waiting");
    let before = stopped["usage"].clone();
    assert_eq!(
        (
            &before["ai_calls"],
            &before["ai_tokens_in"],
            &before["ai_tokens_out"]
        ),
        (&json!(1), &json!(40), &json!(10))
    );
    assert!(
        stopped.get("usage_before").is_none(),
        "nothing came before: {stopped}"
    );
    assert_eq!(stopped["steps"][0]["masked"], json!({ "email": 2 }));

    let yes = json!({ "approved": true, "decision": "approved", "comment": "" });
    assert_eq!(
        waits.answer(&waiting.token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the run to go on", || async {
        history(&shared, &workflow).await.len() == 2
    })
    .await;
    let done = history(&shared, &workflow).await.remove(1);
    assert_eq!(
        (&done["status"], &done["run"]),
        (&json!("done"), &json!(run)),
        "{done}"
    );
    // The whole run: the call before the wait and the call after it.
    let used = &done["usage"];
    assert_eq!(
        (&used["ai_calls"], &used["ai_tokens_in"], &used["ai_tokens_out"]),
        (&json!(2), &json!(80), &json!(20)),
        "{used}"
    );
    let n = |of: &Json, name: &str| of[name].as_u64().unwrap();
    assert!(
        n(used, "bytes_in") > n(&before, "bytes_in"),
        "{used} after {before}"
    );
    // What the part before the wait had used, as its own record said: counted already.
    assert_eq!(done["usage_before"], before);
    // Each step's own record: the first as it was before the wait, the last made after it.
    assert_eq!(done["steps"][0]["masked"], json!({ "email": 2 }), "{done}");
    assert!(done["steps"][1].get("masked").is_none());
    assert_eq!(done["steps"][2]["masked"], json!({ "email": 1 }));
    assert_eq!(done["steps"][0]["result"]["usage"]["prompt_tokens"], 40);
    node.stop().await;
    broker.shutdown().await;
}
