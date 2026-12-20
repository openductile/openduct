// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! CatchErr's tries later, end to end on a broker in memory and a service at a local address: a record whose step
//! was answered 503 is tried again on its schedule - by one node of two, from the step it failed at, with the first
//! run's key - and leaves CatchErr once the service is back; one answered 401 goes straight to a person; and a restart
//! between two tries loses nothing.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kafka_protocol::records::{Record, RecordBatchDecoder};
use openduct_broker::client::{ClientSecurity, Shared, records};
use openduct_broker::{Broker, BrokerConfig};
use openduct_flow::catcherr::{HELD, REVIEW, holding};
use openduct_flow::runner::{Topics, prepare, queue, serve};
use openduct_flow::{Effects, Live, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

/// A service at a local address: `/busy/<id>` answers 503 as many times as its id begins with ("2-..." twice), then
/// 200; `/refused/<id>` answers 401. Each call is kept: its path and its idempotency key.
type Calls = Arc<Mutex<Vec<(String, Option<String>)>>>;

fn service() -> (String, Calls) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let calls: Calls = Arc::default();
    let kept = Arc::clone(&calls);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap_or(0);
            let path = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
            let (mut key, mut length) = (None, 0usize);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                    break;
                }
                let (name, value) = line.split_once(':').unwrap_or_default();
                match name.trim().to_ascii_lowercase().as_str() {
                    "idempotency-key" => key = Some(value.trim().to_owned()),
                    "content-length" => length = value.trim().parse().unwrap_or(0),
                    _ => {}
                }
            }
            let mut body = vec![0; length];
            let _ = reader.read_exact(&mut body);
            let status = {
                let mut calls = kept.lock().unwrap();
                calls.push((path.clone(), key));
                let before = calls.iter().filter(|(p, _)| *p == path).count() - 1;
                let id = path.rsplit('/').next().unwrap_or_default();
                let fails: usize = id.split('-').next().unwrap_or_default().parse().unwrap_or(0);
                match path.split('/').nth(1) {
                    Some("refused") => "401 Unauthorized",
                    _ if before < fails => "503 Service Unavailable",
                    _ => "200 OK",
                }
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
            );
        }
    });
    (address, calls)
}

fn called(calls: &Calls, path: &str) -> Vec<Option<String>> {
    calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(p, _)| p == path)
        .map(|(_, k)| k.clone())
        .collect()
}

async fn ready(address: &str, first: &str) -> (Broker, Arc<Shared>, Arc<Workflow>) {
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
    let workflow = Arc::new(
        Workflow::parse(&format!(
            r#"
name: orders to the crm
format: 2
trigger: {{ webhook: {{}} }}
catcherr: {{ run_again: {{ times: 3, first: {first}, most: {first} }} }}
steps:
  - name: note
    set: {{ seen: "{{{{ value.id }}}}" }}
  - name: add
    http: {{ method: POST, url: "{address}/{{{{ value.path }}}}/{{{{ value.id }}}}", json: {{ id: "{{{{ value.id }}}}" }} }}
"#
        ))
        .unwrap_or_else(|e| panic!("{e}")),
    );
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();
    (broker, shared, workflow)
}

/// A node running the workflow, with live effects that may call this machine: stopped when its sender is.
fn node(broker: &Broker, shared: &Arc<Shared>, workflow: &Arc<Workflow>) -> watch::Sender<bool> {
    let live = Live::new(&broker.local_addr().to_string(), true).unwrap();
    let (stop, stopped) = watch::channel(false);
    tokio::spawn(serve(
        Arc::clone(workflow),
        Arc::clone(shared),
        Arc::new(live) as Arc<dyn Effects>,
        stopped,
    ));
    stop
}

async fn deliver(shared: &Shared, workflow: &Workflow, path: &str, id: &str) {
    let mut client = shared.lend().await.unwrap();
    queue(
        &mut client,
        &workflow.id,
        &json!({ "path": path, "id": id }),
        &json!({ "trigger": "webhook" }),
    )
    .await
    .unwrap();
}

/// CatchErr's records, as they were written.
async fn catcherr(shared: &Shared, workflow: &Workflow) -> Vec<Record> {
    let topic = Topics::of(&workflow.id).failed;
    let mut client = shared.lend().await.unwrap();
    let fetched = client.fetch(&topic, &[(0, 0)], 0, 8 * 1024 * 1024).await.unwrap();
    let mut out = Vec::new();
    for answer in fetched {
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            out.extend(set.records);
        }
    }
    out
}

/// The workflow's history: each run's id and how it ended.
async fn history(shared: &Shared, workflow: &Workflow) -> Vec<Json> {
    let topic = Topics::of(&workflow.id).runs;
    let mut client = shared.lend().await.unwrap();
    let fetched = client.fetch(&topic, &[(0, 0)], 0, 8 * 1024 * 1024).await.unwrap();
    let mut out = Vec::new();
    for answer in fetched {
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            out.extend(
                set.records
                    .into_iter()
                    .filter_map(|r| serde_json::from_slice(&r.value?).ok()),
            );
        }
    }
    out
}

async fn until<F: Future<Output = bool>>(what: &str, mut done: impl FnMut() -> F) {
    tokio::time::timeout(Duration::from_secs(60), async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_busy_service_s_record_is_tried_again_by_one_node_with_its_key_and_a_refused_one_goes_to_a_person()
{
    let (address, calls) = service();
    let (broker, shared, workflow) = ready(&address, "1s").await;
    // Two nodes: the one that reads the schedule's partition keeps the tries.
    let stops = [
        node(&broker, &shared, &workflow),
        node(&broker, &shared, &workflow),
    ];
    deliver(&shared, &workflow, "busy", "2-A1").await;
    deliver(&shared, &workflow, "refused", "0-B1").await;
    // 503, 503, then 200: the third call, made by the second try, is the last.
    until("the second try to go through", || async {
        called(&calls, "/busy/2-A1").len() >= 3
    })
    .await;
    until("CatchErr to hold only the refused record", || async {
        holding(&catcherr(&shared, &workflow).await, true).len() == 1
    })
    .await;
    // Nothing more comes: a try runs once though two nodes run the workflow, and the refused record is not tried.
    tokio::time::sleep(Duration::from_secs(7)).await;
    let busy = called(&calls, "/busy/2-A1");
    assert_eq!(busy.len(), 3, "{busy:?}");
    assert!(busy[0].is_some(), "a POST carries a key");
    assert!(
        busy.iter().all(|k| *k == busy[0]),
        "every try carries the first run's key: {busy:?}"
    );
    assert_eq!(called(&calls, "/refused/0-B1").len(), 1);
    // What CatchErr holds: the refused record, for a person, with why.
    let records = catcherr(&shared, &workflow).await;
    let left = holding(&records, true);
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].state, left[0].tries), (REVIEW, 0));
    assert!(left[0].why.as_deref().unwrap().contains("credential"), "{left:?}");
    // The busy record was set aside twice - after the first run and the first try - and marked tried each time.
    let marks: Vec<String> = records
        .iter()
        .filter_map(|r| r.key.as_ref())
        .map(|k| String::from_utf8_lossy(k).into_owned())
        .filter(|k| k.starts_with("done/"))
        .collect();
    assert_eq!(marks.len(), 2, "{marks:?}");
    // The history: the first run and its two tries - each kept under its own record's place, as Run again is, each
    // try saying which it is and of which record; the last one done.
    let runs = history(&shared, &workflow).await;
    let busy_runs: Vec<&Json> = runs.iter().filter(|r| r["event"]["id"] == "2-A1").collect();
    let said: Vec<(&Json, &Json)> = busy_runs
        .iter()
        .map(|r| (&r["status"], &r["trigger"]["catcherr"]["tries"]))
        .collect();
    assert_eq!(
        said,
        [
            (&json!("failed"), &Json::Null),
            (&json!("failed"), &json!(1)),
            (&json!("done"), &json!(2))
        ]
    );
    for stop in stops {
        stop.send(true).unwrap();
    }
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restart_between_two_tries_loses_nothing() {
    let (address, calls) = service();
    let (broker, shared, workflow) = ready(&address, "4s").await;
    let first = node(&broker, &shared, &workflow);
    deliver(&shared, &workflow, "busy", "1-C1").await;
    until("the record to be set aside, held", || async {
        holding(&catcherr(&shared, &workflow).await, true)
            .first()
            .is_some_and(|h| h.state == HELD && h.next.is_some())
    })
    .await;
    // The node stops before the try is due; another takes the workflow up.
    first.send(true).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let second = node(&broker, &shared, &workflow);
    until("the try to go through", || async {
        called(&calls, "/busy/1-C1").len() >= 2
    })
    .await;
    until("CatchErr to hold nothing", || async {
        holding(&catcherr(&shared, &workflow).await, true).is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(called(&calls, "/busy/1-C1").len(), 2);
    second.send(true).unwrap();
    broker.shutdown().await;
}
