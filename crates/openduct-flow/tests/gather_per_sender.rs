// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A sender's events lined up by who sent them, on a broker in memory, as the studio writes a webhook's deliveries: a
//! burst of one sender's messages runs once with all of them while another sender's runs apart; a sender's runs keep
//! their order while two senders go at once; a restart in the middle of a window loses nothing and runs it once, and
//! a runner that reads the records again from the start runs none of them twice; and a sender's run that waits for a
//! person holds the sender, what they send meanwhile running after it, gathered.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{ClientSecurity, Shared, records};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{PARTITIONS, Topics, prepare, queue, serve};
use openduct_flow::waits::{Answered, Waits, keep_sweeping};
use openduct_flow::{Credential, Effects, HttpRequest, Workflow};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Every call a run made (its path and body); how many were going at once, at most; and where waits are kept.
struct Calls {
    made: Mutex<Vec<(String, Json)>>,
    slow: Option<Duration>,
    going: AtomicUsize,
    most: AtomicUsize,
    waits: Option<Arc<Waits>>,
}

impl Calls {
    fn new(slow: Option<Duration>, waits: Option<Arc<Waits>>) -> Self {
        Self {
            made: Mutex::new(Vec::new()),
            slow,
            going: AtomicUsize::new(0),
            most: AtomicUsize::new(0),
            waits,
        }
    }

    fn to(&self, path: &str) -> Vec<Json> {
        self.made
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, b)| b.clone())
            .collect()
    }

    fn paths(&self) -> Vec<String> {
        self.made
            .lock()
            .unwrap()
            .iter()
            .map(|(p, b)| format!("{p} {}", b["n"]))
            .collect()
    }
}

impl Effects for Calls {
    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let now = self.going.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            if let Some(by) = self.slow {
                tokio::time::sleep(by).await;
            }
            self.going.fetch_sub(1, Ordering::SeqCst);
            let path = request
                .url
                .strip_prefix("http://127.0.0.1:9")
                .unwrap_or(&request.url)
                .to_owned();
            let body = request
                .body
                .and_then(|(_, b)| serde_json::from_slice(&b).ok())
                .unwrap_or(Json::Null);
            self.made.lock().unwrap().push((path, body));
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
        self.waits.clone()
    }
}

/// A broker in memory and a client of it, with the workflow `text`'s topics made.
async fn ready(text: &str) -> (Broker, String, Arc<Shared>, Arc<Workflow>) {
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
    let workflow = Arc::new(Workflow::parse(text).unwrap());
    let mut client = shared.lend().await.unwrap();
    prepare(&mut client, &workflow.id).await.unwrap();
    drop(client);
    (broker, addr, shared, workflow)
}

/// A runner of `workflow` making its calls to `calls`: stopped with the sender.
fn node(shared: &Arc<Shared>, workflow: &Arc<Workflow>, calls: &Arc<Calls>) -> watch::Sender<bool> {
    let (stop, stopped) = watch::channel(false);
    tokio::spawn(serve(
        Arc::clone(workflow),
        Arc::clone(shared),
        Arc::clone(calls) as Arc<dyn Effects>,
        stopped,
    ));
    stop
}

/// A webhook's delivery, as the studio writes it: its sender worked out by its trigger. Where it went.
async fn deliver(shared: &Shared, workflow: &Workflow, value: Json) -> String {
    let details = workflow.triggers[0].keyed(&value, json!({ "trigger": "webhook" }));
    let mut client = shared.lend().await.unwrap();
    queue(&mut client, &workflow.id, &value, &details).await.unwrap()
}

/// The workflow's history: the runs that ended.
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
    out.into_iter()
        .filter(|r: &Json| r["status"] != "waiting")
        .collect()
}

async fn until<F: Future<Output = bool>>(what: &str, mut done: impl FnMut() -> F) {
    tokio::time::timeout(Duration::from_secs(40), async {
        while !done().await {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

const CHAT: &str = r#"
name: Chat
trigger: { webhook: { key: "{{ value.from }}", gather: { wait: 2s, most: 20s } } }
steps:
  - name: answer
    http:
      method: POST
      url: http://127.0.0.1:9/answer
      json: { from: "{{ value.from }}", words: "{{ value.gathered_text }}", n: "{{ size(value.gathered) }}" }
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sender_s_burst_runs_once_with_all_its_messages_and_another_sender_s_apart() {
    let (broker, _, shared, workflow) = ready(CHAT).await;
    let calls = Arc::new(Calls::new(None, None));
    let stop = node(&shared, &workflow, &calls);
    let mut places = Vec::new();
    for (from, text) in [
        ("A", "hi"),
        ("B", "hello"),
        ("A", "the sink"),
        ("A", "is leaking"),
        ("B", "anyone?"),
    ] {
        places.push((
            from,
            deliver(&shared, &workflow, json!({ "from": from, "text": text })).await,
        ));
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    // One sender's events in one place, under its key.
    let partition = |from: &str| -> Vec<String> {
        places
            .iter()
            .filter(|(f, _)| *f == from)
            .map(|(_, at)| at.split('-').next().unwrap().to_owned())
            .collect()
    };
    assert!(partition("A").windows(2).all(|p| p[0] == p[1]), "{places:?}");
    until("both senders' runs", || async { calls.to("/answer").len() == 2 }).await;
    let mut answers = calls.to("/answer");
    answers.sort_by_key(|a| a["from"].to_string());
    assert_eq!(
        answers[0],
        json!({ "from": "A", "words": "hi\nthe sink\nis leaking", "n": 3 })
    );
    assert_eq!(
        answers[1],
        json!({ "from": "B", "words": "hello\nanyone?", "n": 2 })
    );
    // Later than the wait: a run of its own.
    deliver(&shared, &workflow, json!({ "from": "A", "text": "thanks" })).await;
    until("the next run", || async { calls.to("/answer").len() == 3 }).await;
    assert_eq!(
        calls.to("/answer")[2],
        json!({ "from": "A", "words": "thanks", "n": 1 })
    );
    let runs = history(&shared, &workflow).await;
    let a = runs
        .iter()
        .find(|r| r["event"]["gathered"].as_array().is_some_and(|g| g.len() == 3))
        .unwrap();
    assert_eq!(a["trigger"]["key"], "A", "{a}");
    assert_eq!(a["trigger"]["gathered"].as_array().unwrap().len(), 3, "{a}");
    stop.send(true).unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_sender_s_runs_keep_their_order_while_two_senders_go_at_once() {
    let text = r#"
name: Ordered
trigger: { webhook: { key: "{{ value.from }}" } }
steps:
  - name: answer
    http: { method: POST, url: http://127.0.0.1:9/answer, json: { from: "{{ value.from }}", n: "{{ value.n }}" } }
"#;
    let (broker, _, shared, workflow) = ready(text).await;
    let calls = Arc::new(Calls::new(Some(Duration::from_millis(300)), None));
    for (from, n) in [("A", 1), ("B", 1), ("A", 2), ("B", 2), ("A", 3), ("B", 3)] {
        deliver(&shared, &workflow, json!({ "from": from, "n": n })).await;
    }
    let stop = node(&shared, &workflow, &calls);
    until("every run", || async { calls.to("/answer").len() == 6 }).await;
    let order = |from: &str| -> Vec<String> {
        calls
            .to("/answer")
            .iter()
            .filter(|a| a["from"] == from)
            .map(|a| a["n"].to_string())
            .collect()
    };
    assert_eq!(order("A"), ["1", "2", "3"], "{:?}", calls.paths());
    assert_eq!(order("B"), ["1", "2", "3"]);
    assert!(calls.most.load(Ordering::SeqCst) >= 2, "two senders at once");
    stop.send(true).unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_restart_in_the_middle_of_a_window_loses_nothing_and_no_message_runs_twice() {
    let text = CHAT.replace("wait: 2s", "wait: 3s");
    let (broker, _, shared, workflow) = ready(&text).await;
    let calls = Arc::new(Calls::new(None, None));
    let stop = node(&shared, &workflow, &calls);
    deliver(&shared, &workflow, json!({ "from": "A", "text": "one" })).await;
    deliver(&shared, &workflow, json!({ "from": "A", "text": "two" })).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    // Stopped while the window is open: nothing ran.
    stop.send(true).unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    assert!(calls.to("/answer").is_empty());
    deliver(&shared, &workflow, json!({ "from": "A", "text": "three" })).await;
    let stop = node(&shared, &workflow, &calls);
    until("the window's run", || async { calls.to("/answer").len() == 1 }).await;
    assert_eq!(
        calls.to("/answer")[0],
        json!({ "from": "A", "words": "one\ntwo\nthree", "n": 3 })
    );
    until("its run kept", || async {
        history(&shared, &workflow).await.len() == 1
    })
    .await;
    stop.send(true).unwrap();
    tokio::time::sleep(Duration::from_millis(700)).await;
    // Read again from the start, as a runner killed before its commit would: the history names every record the
    // run took, so none runs again.
    let topics = Topics::of(&workflow.id);
    let mut client = shared.lend().await.unwrap();
    let start: Vec<(i32, i64)> = (0..PARTITIONS).map(|p| (p, 0)).collect();
    client.commit(&topics.group, &topics.input, &start).await.unwrap();
    drop(client);
    let stop = node(&shared, &workflow, &calls);
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(calls.to("/answer").len(), 1, "{:?}", calls.paths());
    stop.send(true).unwrap();
    broker.shutdown().await;
}

const DESK: &str = r#"
name: Desk
trigger: { webhook: { key: "{{ value.from }}", gather: { wait: 1s }, one_at_a_time: true } }
steps:
  - name: start
    http: { method: POST, url: http://127.0.0.1:9/start, json: { from: "{{ value.from }}", n: "{{ value.n }}", count: "{{ size(value.gathered) }}" } }
  - name: ok
    approval: { title: "For {{ value.from }}?", timeout: 2d }
  - name: done
    http: { method: POST, url: http://127.0.0.1:9/done, json: { from: "{{ value.from }}", n: "{{ value.n }}" } }
"#;

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_sender_s_run_that_waits_holds_the_sender_and_what_they_send_runs_after_it_gathered() {
    let (broker, addr, shared, workflow) = ready(DESK).await;
    let waits = Arc::new(Waits::open(&addr, "http://studio.test").await.unwrap());
    let calls = Arc::new(Calls::new(None, Some(Arc::clone(&waits))));
    let stop = node(&shared, &workflow, &calls);
    let (_sweep, swept) = watch::channel(false);
    tokio::spawn(keep_sweeping(Arc::clone(&waits), swept));
    deliver(&shared, &workflow, json!({ "from": "A", "n": 1 })).await;
    until("A's first run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 1
    })
    .await;
    // While it waits: A's next two messages are held back; B's runs.
    deliver(&shared, &workflow, json!({ "from": "A", "n": 2 })).await;
    deliver(&shared, &workflow, json!({ "from": "A", "n": 3 })).await;
    deliver(&shared, &workflow, json!({ "from": "B", "n": 1 })).await;
    until("B's run to wait too", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 2
    })
    .await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(
        calls.paths(),
        ["/start 1", "/start 1"],
        "A's later messages wait: {:?}",
        calls.paths()
    );
    assert_eq!(calls.to("/start")[1]["from"], "B");
    // A's run goes on; then what A sent meanwhile runs, gathered.
    let mine = waits
        .waiting(&workflow.id)
        .await
        .unwrap()
        .into_iter()
        .find(|w| w.title == "For A?")
        .unwrap();
    let yes = json!({ "approved": true, "decision": "approved", "comment": "" });
    assert_eq!(
        waits.answer(&mine.token, "lead", &yes).await.unwrap(),
        Answered::Taken
    );
    until("A's held messages to run", || async {
        calls.to("/start").len() == 3
    })
    .await;
    let paths = calls.paths();
    assert_eq!(paths[2], "/done 1", "A's first run ends first: {paths:?}");
    let held = &calls.to("/start")[2];
    assert_eq!(
        (held["from"].as_str(), held["n"].as_i64(), held["count"].as_i64()),
        (Some("A"), Some(3), Some(2))
    );
    // A's gathered run waits in its turn, holding A again: nothing more of A's runs.
    until("A's second run to wait", || async {
        waits.waiting(&workflow.id).await.unwrap().len() == 2
    })
    .await;
    stop.send(true).unwrap();
    broker.shutdown().await;
}
