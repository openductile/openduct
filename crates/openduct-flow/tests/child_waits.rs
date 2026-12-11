// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow run by another that waits for a person, on a broker in memory: the run that ran it waits too, its
//! approval listed and answered as any; the answer takes the inner workflow on, then the outer one, their earlier
//! steps not run again; a wait two workflows deep the same; an answer that never comes fails both, as set.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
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

/// Every HTTP call a run made (its address's end and body), the workspace's other workflows, and where waits are kept.
struct Calls {
    made: Mutex<Vec<(String, String)>>,
    workflows: BTreeMap<String, Json>,
    waits: Arc<Waits>,
}

impl Calls {
    fn to(&self, end: &str) -> Vec<Json> {
        self.made
            .lock()
            .unwrap()
            .iter()
            .filter(|(url, _)| url.ends_with(end))
            .map(|(_, body)| serde_json::from_str(body).unwrap_or(Json::Null))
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
    fn workflow<'a>(&'a self, id: &'a str) -> Pending<'a> {
        Box::pin(async move {
            self.workflows
                .get(id)
                .map(Value::from_json)
                .ok_or_else(|| format!("no workflow {id}"))
        })
    }
}

const ASK: &str = r#"
name: ask
trigger: manual
steps:
  - name: ok
    approval: { title: "Refund {{ value.amount }}?", timeout: 2d }
  - name: said
    set: { decision: "steps.ok.decision" }
"#;

const ASK_SOON: &str = r#"
name: ask
trigger: manual
steps:
  - name: ok
    approval: { title: "Refund {{ value.amount }}?", timeout: 1s }
"#;

const MIDDLE: &str = r#"
name: middle
trigger: manual
steps:
  - name: note
    http: { method: POST, url: "http://127.0.0.1:9/middle", json: { n: 1 } }
  - name: deeper
    run_workflow: { workflow: ask }
"#;

const ORDERS: &str = r#"
name: Orders
trigger: manual
steps:
  - name: pre
    http: { method: POST, url: "http://127.0.0.1:9/pre", json: { id: "{{ value.id }}" } }
  - name: refund
    run_workflow: { workflow: INNER }
  - name: after
    http: { method: POST, url: "http://127.0.0.1:9/after", json: { result: "{{ steps.refund.result }}" } }
"#;

fn definition(yaml: &str) -> Json {
    openduct_flow::yaml_to_json(yaml).unwrap()
}

struct Node {
    stop: watch::Sender<bool>,
    runner: tokio::task::JoinHandle<Result<(), String>>,
    sweeper: tokio::task::JoinHandle<()>,
}

async fn ready(
    inner: &str,
    others: &[(&str, &str)],
) -> (Broker, Arc<Shared>, Arc<Workflow>, Node, Arc<Waits>, Arc<Calls>) {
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
    let workflow = Arc::new(Workflow::parse(&ORDERS.replace("INNER", inner)).unwrap());
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();
    let waits = Arc::new(Waits::open(&addr, "http://studio.test").await.unwrap());
    let effects = Arc::new(Calls {
        made: Mutex::default(),
        workflows: others
            .iter()
            .map(|(id, yaml)| ((*id).to_owned(), definition(yaml)))
            .collect(),
        waits: Arc::clone(&waits),
    });
    let (stop, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&effects) as Arc<dyn Effects>,
        stopped.clone(),
    ));
    let sweeper = tokio::spawn(keep_sweeping(Arc::clone(&waits), stopped));
    let node = Node {
        stop,
        runner,
        sweeper,
    };
    (broker, shared, workflow, node, waits, effects)
}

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

async fn start(shared: &Shared, workflow: &Workflow) -> String {
    let mut client = shared.lend().await.unwrap();
    queue(
        &mut client,
        &workflow.id,
        &json!({ "id": "A-7", "amount": 40 }),
        &json!({ "trigger": "manual" }),
    )
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_run_that_ran_a_workflow_waits_while_it_waits_and_goes_on_with_its_answer() {
    let (broker, shared, workflow, node, waits, effects) = ready("ask", &[("ask", ASK)]).await;
    let run = start(&shared, &workflow).await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    // Listed as any approval of the workflow's own runs: the step that ran the other workflow, its question.
    let waiting = waits.waiting(&workflow.id).await.unwrap().remove(0);
    assert_eq!(
        (waiting.run.as_str(), waiting.step.as_str(), waiting.kind.as_str()),
        (run.as_str(), "refund", "approval")
    );
    assert_eq!(waiting.title, "Refund 40?");
    let kept = history(&shared, &workflow).await;
    assert_eq!(kept[0]["status"], "waiting");
    let yes = json!({ "approved": true, "decision": "approved", "comment": "" });
    assert_eq!(
        waits.answer(&waiting.token, "answer", &yes).await.unwrap(),
        Answered::Taken
    );
    until("the run to go on", || async {
        history(&shared, &workflow)
            .await
            .iter()
            .any(|r| r["status"] == "done")
    })
    .await;
    let done = history(&shared, &workflow).await.pop().unwrap();
    assert_eq!(done["run"], run);
    assert_eq!(
        done["steps"][1]["result"]["steps"]["said"]["decision"], "approved",
        "{done}"
    );
    assert_eq!(
        effects.to("/pre").len(),
        1,
        "what ran before the wait is not run again"
    );
    assert_eq!(
        effects.to("/after"),
        [json!({ "result": { "decision": "approved" } })]
    );
    node.stop.send(true).unwrap();
    node.runner.await.unwrap().unwrap();
    node.sweeper.abort();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_wait_two_workflows_deep_is_answered_the_same() {
    let (broker, shared, workflow, node, waits, effects) =
        ready("middle", &[("middle", MIDDLE), ("ask", ASK)]).await;
    start(&shared, &workflow).await;
    until("the run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    let waiting = waits.waiting(&workflow.id).await.unwrap().remove(0);
    assert_eq!(
        (waiting.step.as_str(), waiting.title.as_str()),
        ("refund", "Refund 40?")
    );
    let no = json!({ "approved": false, "decision": "rejected", "comment": "" });
    waits.answer(&waiting.token, "answer", &no).await.unwrap();
    until("the run to go on", || async {
        history(&shared, &workflow)
            .await
            .iter()
            .any(|r| r["status"] == "done")
    })
    .await;
    let done = history(&shared, &workflow).await.pop().unwrap();
    assert_eq!(
        done["steps"][1]["result"]["steps"]["deeper"]["steps"]["said"]["decision"], "rejected",
        "{done}"
    );
    assert_eq!(
        effects.to("/middle").len(),
        1,
        "the middle workflow's step before the wait ran once"
    );
    node.stop.send(true).unwrap();
    node.runner.await.unwrap().unwrap();
    node.sweeper.abort();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn no_answer_in_time_fails_the_inner_workflow_and_the_step_that_ran_it() {
    let (broker, shared, workflow, node, _waits, effects) = ready("ask", &[("ask", ASK_SOON)]).await;
    start(&shared, &workflow).await;
    until("the run to fail", || async {
        history(&shared, &workflow)
            .await
            .iter()
            .any(|r| r["status"] == "failed")
    })
    .await;
    let failed = history(&shared, &workflow).await.pop().unwrap();
    assert!(
        failed["error"]
            .as_str()
            .unwrap()
            .contains("ask failed at ok: no answer came within 1s"),
        "{failed}"
    );
    assert!(effects.to("/after").is_empty());
    node.stop.send(true).unwrap();
    node.runner.await.unwrap().unwrap();
    node.sweeper.abort();
    broker.shutdown().await;
}
