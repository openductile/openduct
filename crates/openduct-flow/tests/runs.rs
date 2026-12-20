// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a workflow says of its runs, on a broker in memory: its failed runs sent to one workflow that handles the
//! failures of many, a run's own data kept with it, and a history that keeps only steps and only the newest runs.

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

use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{ClientSecurity, EARLIEST, LATEST, Shared, records};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{Topics, prepare, queue, serve};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Effects that reach nothing: these workflows need none.
struct Nothing;

impl Effects for Nothing {
    fn http<'a>(&'a self, _: HttpRequest) -> Pending<'a> {
        Box::pin(async { Err("no calls here".to_owned()) })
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

/// Every run a workflow's history holds, oldest first; and where its log starts.
async fn history(shared: &Shared, id: &str) -> (Vec<Json>, i64) {
    let topic = Topics::of(id).runs;
    let mut client = shared.lend().await.unwrap();
    let start = client.list_offset(&topic, 0, EARLIEST).await.unwrap();
    let end = client.list_offset(&topic, 0, LATEST).await.unwrap();
    let mut out = Vec::new();
    let mut next = start;
    while next < end {
        let fetched = client
            .fetch(&topic, &[(0, next)], 0, 4 * 1024 * 1024)
            .await
            .unwrap();
        let mut batches = fetched.into_iter().next().unwrap().batches;
        let before = next;
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            for r in set.records {
                if r.offset >= next && !r.control {
                    next = r.offset + 1;
                    out.push(serde_json::from_slice(r.value.as_deref().unwrap_or_default()).unwrap());
                }
            }
        }
        if next == before {
            break;
        }
    }
    (out, start)
}

async fn until_runs(shared: &Shared, id: &str, n: usize) -> Vec<Json> {
    tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let (runs, _) = history(shared, id).await;
            if runs.len() >= n {
                return runs;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {n} runs of {id}"))
}

fn running(
    workflow: &Arc<Workflow>,
    shared: &Arc<Shared>,
    stop: &watch::Receiver<bool>,
) -> tokio::task::JoinHandle<Result<(), String>> {
    tokio::spawn(serve(
        Arc::clone(workflow),
        Arc::clone(shared),
        Arc::new(Nothing) as Arc<dyn Effects>,
        stop.clone(),
    ))
}

const ORDERS: &str = "name: Orders\nid: orders\non_failure: alerts\ntrigger: webhook\nsteps:\n\
                      \x20 - name: label\n    run_data: { order: \"{{ value.id }}\" }\n\
                      \x20 - name: reserve\n    stop: { error: \"no stock for {{ value.id }}\" }\n";

const ALERTS: &str = "name: Alerts\nid: alerts\ntrigger: failed\nsteps:\n\
                      \x20 - name: said\n    set: { from: \"{{ trigger.name }}\", step: \"{{ trigger.step }}\", \
                      why: \"{{ trigger.error }}\", order: \"{{ value.id }}\", hops: \"{{ trigger.hops }}\" }\n";

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn failed_runs_go_to_one_workflow_and_a_history_keeps_what_its_workflow_says() {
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
    let (stop, stopping) = watch::channel(false);
    let orders = Arc::new(Workflow::parse(ORDERS).unwrap());
    let alerts = Arc::new(Workflow::parse(ALERTS).unwrap());
    let tasks = [
        running(&orders, &shared, &stopping),
        running(&alerts, &shared, &stopping),
    ];

    // An order that fails: its run keeps its own data, and the workflow handling failures gets its record, the step
    // it failed at and why.
    {
        let mut client = shared.lend().await.unwrap();
        prepare(&mut client, "orders").await.unwrap();
        queue(
            &mut client,
            "orders",
            &json!({ "id": "A-1" }),
            &json!({ "trigger": "webhook" }),
        )
        .await
        .unwrap();
    }
    let failed = until_runs(&shared, "orders", 1).await;
    assert_eq!(failed[0]["status"], "failed");
    assert_eq!(failed[0]["data"], json!({ "order": "A-1" }));
    let handled = until_runs(&shared, "alerts", 1).await;
    assert_eq!(handled[0]["status"], "done", "{}", handled[0]);
    assert_eq!(
        handled[0]["steps"][0]["result"],
        json!({ "from": "Orders", "step": "reserve", "why": "no stock for A-1", "order": "A-1", "hops": 1 })
    );
    assert_eq!(handled[0]["trigger"]["workflow"], "orders");

    // A history that keeps only the steps of successful runs, and only the newest ten (cut back every 64).
    let quiet = Arc::new(
        Workflow::parse(
            "name: Quiet\nid: quiet\ntrigger: webhook\nkeep_runs: { successful: steps, most: 10 }\nsteps:\n\
             \x20 - name: reply\n    respond: { body: { ok: true } }\n\
             \x20 - name: seen\n    set: { email: \"{{ value.email }}\" }\n",
        )
        .unwrap(),
    );
    let quiet_task = running(&quiet, &shared, &stopping);
    {
        let mut client = shared.lend().await.unwrap();
        prepare(&mut client, "quiet").await.unwrap();
        for n in 0..70 {
            queue(
                &mut client,
                "quiet",
                &json!({ "email": format!("p{n}@x.example") }),
                &json!({ "trigger": "webhook" }),
            )
            .await
            .unwrap();
        }
    }
    let kept = tokio::time::timeout(Duration::from_secs(60), async {
        loop {
            let (runs, start) = history(&shared, "quiet").await;
            if start > 0 && runs.len() <= 10 + 64 {
                return (runs, start);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the oldest runs taken away");
    let (runs, start) = kept;
    assert!(start >= 55, "{start}");
    let last = runs.last().unwrap();
    assert_eq!(last["kept"], "steps");
    assert_eq!(last["status"], "done");
    assert_eq!(last["event"], Json::Null);
    assert!(!last.to_string().contains("x.example"), "{last}");
    // The answer its caller was given is kept: the caller's wait reads it.
    assert_eq!(last["steps"][0]["result"]["body"], json!({ "ok": true }));

    stop.send(true).unwrap();
    for t in tasks.into_iter().chain([quiet_task]) {
        t.await.unwrap().unwrap();
    }
    broker.shutdown().await;
}

#[test]
fn every_example_on_the_runs_page_is_read_as_it_is_written() {
    let page =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/studio/runs.md")).unwrap();
    let mut blocks = 0;
    for block in page.split("```yaml\n").skip(1) {
        // A block in a list item is indented as the item is: read as written there.
        let written = block.split("```").next().unwrap();
        let indent = written.len() - written.trim_start_matches(' ').len();
        let yaml: String = written
            .lines()
            .map(|l| format!("{}\n", l.get(indent..).unwrap_or_default()))
            .collect();
        let first = yaml.lines().find(|l| !l.starts_with('#')).unwrap_or_default();
        let workflow = if first.starts_with("name:") || first.starts_with("format:") {
            yaml.clone()
        } else if first.starts_with("- ") {
            let indented: String = yaml.lines().map(|l| format!("  {l}\n")).collect();
            format!("format: 2\nname: From the page\nsteps:\n{indented}")
        } else {
            format!("name: From the page\n{yaml}steps:\n  - set: {{ a: 1 }}\n")
        };
        Workflow::parse(&workflow).unwrap_or_else(|e| panic!("{e}\n{workflow}"));
        blocks += 1;
    }
    assert_eq!(blocks, 9, "every example on the page was read");
}
