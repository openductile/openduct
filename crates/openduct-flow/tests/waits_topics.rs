// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Runs that wait in a workflow started by a topic, or by another workflow's failures, on a broker in memory: refused
//! unless the trigger says `may_wait`; with it, a run stops at an approval, the next message with the same key runs
//! while it waits - the order is held only up to a wait - and the answer, read from the workflow's own topic, takes
//! the first run on once. Anything else on that topic is not run.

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

use bytes::Bytes;

use openduct_broker::client::{ClientSecurity, Outgoing, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{Topics, envelope, prepare, queue, serve};
use openduct_flow::waits::{Answered, Waits, keep_sweeping};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Every HTTP call a run made (its address and body), and where its waits are kept.
struct Calls {
    made: Mutex<Vec<(String, Json)>>,
    waits: Arc<Waits>,
}

impl Calls {
    fn to(&self, end: &str) -> Vec<Json> {
        self.made
            .lock()
            .unwrap()
            .iter()
            .filter(|(url, _)| url.ends_with(end))
            .map(|(_, body)| body.clone())
            .collect()
    }
}

impl Effects for Calls {
    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body = request
                .body
                .and_then(|(_, b)| serde_json::from_slice(&b).ok())
                .unwrap_or(Json::Null);
            self.made.lock().unwrap().push((request.url, body));
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": {} }),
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
    fn waits(&self) -> Option<Arc<Waits>> {
        Some(Arc::clone(&self.waits))
    }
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
    let mut client = shared.lend().await.unwrap();
    prepare(&mut client, &workflow.id).await.unwrap();
    prepare(&mut client, "orders").await.unwrap(); // the workflow whose failures start one of them
    match client.create_topic("refunds", 1, None).await {
        Ok(()) | Err(openduct_broker::client::ClientError::Refused { code: 36, .. }) => {}
        Err(e) => panic!("{e}"),
    }
    (broker, addr, shared, workflow)
}

/// A runner of `workflow` with its own memory of what waits, and a sweeper: stopped with the sender.
async fn node(
    addr: &str,
    shared: &Arc<Shared>,
    workflow: &Arc<Workflow>,
) -> (watch::Sender<bool>, Arc<Waits>, Arc<Calls>) {
    let waits = Arc::new(Waits::open(addr, "http://studio.test").await.unwrap());
    let effects = Arc::new(Calls {
        made: Mutex::new(Vec::new()),
        waits: Arc::clone(&waits),
    });
    let (stop, stopped) = watch::channel(false);
    tokio::spawn(serve(
        Arc::clone(workflow),
        Arc::clone(shared),
        Arc::clone(&effects) as Arc<dyn Effects>,
        stopped.clone(),
    ));
    tokio::spawn(keep_sweeping(Arc::clone(&waits), stopped));
    (stop, waits, effects)
}

/// A message on `topic`, with its key.
async fn send(shared: &Shared, topic: &str, key: &str, value: Vec<u8>, headers: Vec<(String, Bytes)>) {
    let mut client = shared.lend().await.unwrap();
    let message = Outgoing {
        key: Some(Bytes::from(key.as_bytes().to_vec())),
        value: Some(Bytes::from(value)),
        headers,
    };
    client.produce(topic, 0, &[message], 0).await.unwrap();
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

const REFUNDS: &str = r#"
name: Big refunds
trigger: { topic: { name: refunds, start: earliest, may_wait: true } }
steps:
  - name: big
    if:
      when: "value.amount > 100"
      then:
        - name: ok
          approval: { title: "Refund {{ value.amount }} on {{ value.order }}?", timeout: 2d }
  - name: refund
    http: { method: POST, url: "http://127.0.0.1:9/refund", json: { order: "{{ value.order }}", amount: "{{ value.amount }}" } }
"#;

#[test]
fn a_workflow_started_by_a_topic_or_by_failures_waits_only_when_its_trigger_says_so() {
    let without = REFUNDS.replace(", may_wait: true", "");
    let e = Workflow::parse(&without).unwrap_err();
    assert!(
        e.contains("steps.ok: a run of a workflow started by a topic"),
        "{e}"
    );
    assert!(e.contains("may_wait: true"), "{e}");
    let failed = "name: f\ntrigger: { failed: { workflow: orders } }\nsteps:\n  - name: ask\n    approval: { title: Again? }\n";
    let e = Workflow::parse(failed).unwrap_err();
    assert!(e.contains("(failed: { ..., may_wait: true })"), "{e}");
    let failed = failed.replace("workflow: orders", "workflow: orders, may_wait: true");
    Workflow::parse(&failed).unwrap();
    let e = Workflow::parse("name: f\ntrigger: { topic: { name: t, may_wait: yes please } }\nsteps: []\n")
        .unwrap_err();
    assert!(e.contains("topic.may_wait: true, to let its runs wait"), "{e}");
    // A workflow other workflows' on_failure names waits already.
    let e = Workflow::parse("name: f\ntrigger: { failed: { may_wait: true } }\nsteps: []\n").unwrap_err();
    assert!(e.contains("failed.may_wait: for failed.workflow"), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_started_by_a_topic_waits_and_the_next_message_with_its_key_does_not_wait_for_it() {
    let (broker, addr, shared, workflow) = ready(REFUNDS).await;
    let (stop, waits, effects) = node(&addr, &shared, &workflow).await;
    let message = |order: &str, amount: u32| {
        json!({ "order": order, "amount": amount })
            .to_string()
            .into_bytes()
    };
    send(&shared, "refunds", "customer-7", message("A-1", 400), Vec::new()).await;
    send(&shared, "refunds", "customer-7", message("A-2", 20), Vec::new()).await;
    until("the first run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    // The order holds up to a wait: the next message with the same key runs while the first waits.
    until("the second run to end", || async {
        effects.to("/refund").len() == 1
    })
    .await;
    assert_eq!(effects.to("/refund"), [json!({ "order": "A-2", "amount": 20 })]);
    let waiting = waits.waiting(&workflow.id).await.unwrap().remove(0);
    assert_eq!(waiting.title, "Refund 400 on A-1?");
    // Anything else on the workflow's own topic is not its to run: only answers are read there.
    let mut client = shared.lend().await.unwrap();
    queue(
        &mut client,
        &workflow.id,
        &json!({ "order": "X-9", "amount": 1 }),
        &json!({ "trigger": "manual" }),
    )
    .await
    .unwrap();
    drop(client);
    let yes = json!({ "approved": true, "decision": "approved", "comment": "" });
    assert_eq!(
        waits.answer(&waiting.token, "lead", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the first run to go on", || async {
        effects.to("/refund").len() == 2
    })
    .await;
    assert_eq!(effects.to("/refund")[1], json!({ "order": "A-1", "amount": 400 }));
    until("both runs in the history", || async {
        history(&shared, &workflow)
            .await
            .iter()
            .filter(|r| r["status"] == "done")
            .count()
            == 2
    })
    .await;
    let done = history(&shared, &workflow).await;
    let first = done
        .iter()
        .rfind(|r| r["status"] == "done" && r["event"]["order"] == "A-1")
        .unwrap();
    let ok = first["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "ok")
        .unwrap();
    assert_eq!(ok["result"]["approved"], true, "{first}");
    // Room for a run of the message queued by hand to show itself, had there been one.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(effects.to("/refund").len(), 2);
    stop.send(true).unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_run_started_by_another_workflow_s_failure_waits_for_a_person_and_goes_on() {
    let definition = r#"
name: Failed orders
trigger: { failed: { workflow: orders, may_wait: true } }
steps:
  - name: real
    if:
      when: "value.order != 'warm'"
      then:
        - name: again
          approval: { title: "Send {{ value.order }} again? It failed: {{ trigger.error }}" }
        - name: send
          http: { method: POST, url: "http://127.0.0.1:9/send", json: { order: "{{ value.order }}", again: "{{ steps.again.approved }}" } }
"#;
    let (broker, addr, shared, workflow) = ready(definition).await;
    let (stop, waits, effects) = node(&addr, &shared, &workflow).await;
    let failure = |order: &str| {
        let headers = vec![
            (
                "openduct-error".to_owned(),
                Bytes::from_static(b"send: the service is down"),
            ),
            ("openduct-run".to_owned(), Bytes::from_static(b"0-3")),
        ];
        (
            envelope(&json!({ "order": order }), &json!({ "trigger": "webhook" })),
            headers,
        )
    };
    // It reads what fails from when it has started: failures that need no one, until one has run.
    until("the runner to read what fails", || async {
        let (value, headers) = failure("warm");
        send(&shared, &Topics::of("orders").failed, "0-1", value, headers).await;
        history(&shared, &workflow)
            .await
            .iter()
            .any(|r| r["status"] == "done")
    })
    .await;
    let (value, headers) = failure("B-5");
    send(&shared, &Topics::of("orders").failed, "0-3", value, headers).await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let waiting = waits.waiting(&workflow.id).await.unwrap().remove(0);
    assert_eq!(
        waiting.title,
        "Send B-5 again? It failed: send: the service is down"
    );
    let yes = json!({ "approved": true, "decision": "approved", "comment": "" });
    assert_eq!(
        waits.answer(&waiting.token, "lead", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the run to go on", || async { effects.to("/send").len() == 1 }).await;
    assert_eq!(effects.to("/send"), [json!({ "order": "B-5", "again": true })]);
    stop.send(true).unwrap();
    broker.shutdown().await;
}
