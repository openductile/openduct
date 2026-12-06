// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Runs that wait, in an installation that keeps no record values (every test here runs so): a waiting run's record
//! and the answer given to it are written sealed, it waits at most 30 days, its history is an outline, and once it
//! has gone on its records leave the log - while a run still waiting is found again after a restart, and goes on with
//! an answer given before that.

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

use openduct_broker::client::{ClientSecurity, EARLIEST, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::keep_values::{self, KeepValues};
use openduct_flow::runner::{Topics, prepare, queue, serve};
use openduct_flow::waits::{Answered, KEEP_NOTHING_MOST, Seal, TOPIC, Waits, keep_sweeping};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

const CANARY: &str = "canary-waits-0001";

/// Seals by turning the bytes around and writing them in hexadecimal, bound to the record's key.
#[derive(Debug)]
struct Backwards;

impl Seal for Backwards {
    fn seal(&self, bound: &str, plain: &[u8]) -> Result<String, String> {
        Ok(format!(
            "{bound}|{}",
            plain.iter().rev().map(|b| format!("{b:02x}")).collect::<String>()
        ))
    }
    fn open(&self, bound: &str, sealed: &str) -> Option<Vec<u8>> {
        let (b, hex) = sealed.split_once('|')?;
        if b != bound {
            return None;
        }
        let mut out: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
            .collect::<Option<_>>()?;
        out.reverse();
        Some(out)
    }
}

struct Calls {
    made: Mutex<Vec<(String, String)>>,
    waits: Arc<Waits>,
}

impl Calls {
    fn to(&self, end: &str) -> Vec<String> {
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
                .map(|(_, b)| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default();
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

async fn sealed_waits(broker: &str) -> Arc<Waits> {
    let seal: Arc<dyn Seal> = Arc::new(Backwards);
    Arc::new(
        Waits::open_sealed(broker, "http://studio.test", Some(seal))
            .await
            .unwrap(),
    )
}

/// A node: its own memory of what waits (read from the log afresh), a runner of `workflow`, a sweeper.
async fn node(
    broker: &str,
    shared: &Arc<Shared>,
    workflow: &Arc<Workflow>,
) -> (Node, Arc<Waits>, Arc<Calls>) {
    let waits = sealed_waits(broker).await;
    let effects = Arc::new(Calls {
        made: Mutex::new(Vec::new()),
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
        effects,
    )
}

async fn ready(definition: &str) -> (Broker, String, Arc<Shared>, Arc<Workflow>) {
    keep_values::set(KeepValues::None);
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

/// Every record of `topic` (partition 0) the log still holds, as its key and value.
async fn records(shared: &Shared, topic: &str) -> Vec<(String, String)> {
    let mut client = shared.lend().await.unwrap();
    let start = client.list_offset(topic, 0, EARLIEST).await.unwrap();
    let fetched = client
        .fetch(topic, &[(0, start)], 0, 8 * 1024 * 1024)
        .await
        .unwrap();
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
                let text = |b: Option<bytes::Bytes>| {
                    b.map(|b| String::from_utf8_lossy(&b).into_owned())
                        .unwrap_or_default()
                };
                out.push((text(r.key), text(r.value)));
            }
        }
    }
    out
}

async fn history(shared: &Shared, workflow: &Workflow) -> Vec<Json> {
    records(shared, &Topics::of(&workflow.id).runs)
        .await
        .into_iter()
        .filter_map(|(_, v)| serde_json::from_str(&v).ok())
        .collect()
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

fn now_ms() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

const REFUND: &str = r#"
name: Refund
trigger: manual
steps:
  - name: order
    set: { id: "value.id", amount: "value.amount" }
  - name: ok
    approval: { title: "Refund {{ steps.order.amount }} on {{ steps.order.id }}?", comment: true, timeout: 90d }
  - name: after
    http: { method: POST, url: "http://127.0.0.1:9/after", json: { decision: "{{ steps.ok.decision }}", note: "{{ steps.ok.comment }}" } }
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_waiting_run_is_sealed_waits_at_most_30_days_and_leaves_the_log_once_it_went_on() {
    let (broker, addr, shared, workflow) = ready(REFUND).await;
    let (first, waits, _) = node(&addr, &shared, &workflow).await;
    let run = {
        let mut client = shared.lend().await.unwrap();
        queue(
            &mut client,
            &workflow.id,
            &json!({ "id": CANARY, "amount": 40 }),
            &json!({ "trigger": "manual" }),
        )
        .await
        .unwrap()
    };
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let waiting = waits.waiting(&workflow.id).await.unwrap().remove(0);
    assert_eq!(waiting.run, run);
    assert_eq!(
        waiting.title,
        format!("Refund 40 on {CANARY}?"),
        "opened for whoever answers"
    );
    // It asked for 90 days: it waits 30 at most.
    let most = now_ms() + i64::try_from(KEEP_NOTHING_MOST.as_millis()).unwrap();
    assert!(
        waiting.until <= most && waiting.until > most - 60_000,
        "{} vs {most}",
        waiting.until
    );
    // Sealed on the log; its history an outline.
    let kept = records(&shared, TOPIC).await;
    assert!(kept.iter().any(|(k, _)| k.starts_with("wait/")));
    assert!(kept.iter().all(|(_, v)| !v.contains(CANARY)), "{kept:?}");
    let outlines = history(&shared, &workflow).await;
    assert_eq!(outlines[0]["status"], "waiting");
    assert!(!outlines[0].to_string().contains(CANARY), "{}", outlines[0]);

    // Written again further on; the node starts again from the log alone, and still finds it.
    waits.compact_now().await.unwrap();
    first.stop().await;
    let (second, waits, effects) = node(&addr, &shared, &workflow).await;
    let found = waits.waiting(&workflow.id).await.unwrap();
    assert_eq!(found.len(), 1, "what waits is read from what was written again");
    assert_eq!(found[0].title, format!("Refund 40 on {CANARY}?"));
    let (_, form) = waits.open_wait(&waiting.token).await.unwrap().unwrap();
    assert!(form.unwrap().approval.unwrap().comment);
    let kept = records(&shared, TOPIC).await;
    assert!(
        kept.iter().all(|(k, _)| !k.starts_with("wait/")),
        "the first record is gone: {kept:?}"
    );
    assert!(kept.iter().all(|(_, v)| !v.contains(CANARY)));

    let yes = json!({ "approved": true, "decision": "approved", "comment": CANARY });
    assert_eq!(
        waits.answer(&waiting.token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the run to go on", || async {
        history(&shared, &workflow).await.len() == 2
    })
    .await;
    assert_eq!(effects.to("/after").len(), 1, "it went on with the answer");
    let done = history(&shared, &workflow).await.remove(1);
    assert_eq!(done["status"], "done");
    assert!(!done.to_string().contains(CANARY), "{done}");
    until("the wait to be done with", || async {
        waits.waiting(&workflow.id).await.unwrap().is_empty()
    })
    .await;

    // Gone from the log: nothing of the run, its answer or its token is left but that it is done.
    waits.compact_now().await.unwrap();
    let kept = records(&shared, TOPIC).await;
    assert!(
        kept.iter().all(|(k, _)| k == "key" || k.starts_with("done/")),
        "only the key and finished tokens: {kept:?}"
    );
    assert!(kept.iter().all(|(_, v)| !v.contains(CANARY)));
    assert_eq!(
        waits.answer(&waiting.token, "answer", &yes).await.unwrap(),
        Answered::Unknown
    );
    second.stop().await;
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_answer_given_while_no_runner_runs_survives_the_rewriting_and_a_restart() {
    let (broker, addr, shared, workflow) = ready(REFUND).await;
    let (first, waits, _) = node(&addr, &shared, &workflow).await;
    {
        let mut client = shared.lend().await.unwrap();
        queue(
            &mut client,
            &workflow.id,
            &json!({ "id": "B-2", "amount": 7 }),
            &json!({ "trigger": "manual" }),
        )
        .await
        .unwrap();
    }
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let token = waits.waiting(&workflow.id).await.unwrap().remove(0).token;
    first.stop().await;

    // Answered while nothing runs it; then written again, the answer with it.
    let alone = sealed_waits(&addr).await;
    let yes = json!({ "approved": true, "decision": "approved", "comment": "fine" });
    assert_eq!(
        alone.answer(&token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    alone.compact_now().await.unwrap();
    let kept = records(&shared, TOPIC).await;
    assert!(
        kept.iter().all(|(k, _)| !k.starts_with("claim/")),
        "the answer is in what was written again: {kept:?}"
    );

    let (second, waits, effects) = node(&addr, &shared, &workflow).await;
    assert_eq!(
        waits.answer(&token, "answer", &yes).await.unwrap(),
        Answered::Already("answer".to_owned()),
        "answered once, as before"
    );
    until("the run to go on", || async { effects.to("/after").len() == 1 }).await;
    let after: Json = serde_json::from_str(&effects.to("/after")[0]).unwrap();
    assert_eq!(after, json!({ "decision": "approved", "note": "fine" }));
    second.stop().await;
    broker.shutdown().await;
}
