// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow with several triggers, on a broker in memory: each run starts from the one trigger that fired and says
//! which (`trigger.name`) - two webhooks, a schedule and a topic on one workflow, branched on it into one shape; two
//! schedules whose times are claimed apart; a topic and a webhook sharing the workflow's runs at once; a failed run
//! of a trigger read apart run again as that trigger's still; and the one `trigger:` form as it always was.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{ClientSecurity, Outgoing, Shared, records};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{Topics, envelope, iso, named_json, prepare, queue, serve};
use openduct_flow::{Credential, Effects, Event, HttpRequest, Workflow, run};
use openduct_storage::MemoryStore;
use serde_json::{Value as Json, json};
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Four triggers, each giving its own shape; one shape after them, and a call that says which trigger and who.
const INTAKE: &str = r#"
format: 2
name: intake
triggers:
  - name: shop
    webhook: {}
  - name: desk
    webhook: {}
  - name: beat
    schedule: { every: 1h }
  - name: orders
    topic: { name: intake.orders, start: earliest }
steps:
  - name: sort
    switch:
      cases:
        - label: shop
          when: '{{ trigger.name = "shop" }}'
          steps:
            - name: from_shop
              set: { who: "{{ value.customer }}" }
        - label: desk
          when: '{{ trigger.name = "desk" }}'
          steps:
            - name: from_desk
              set: { who: "{{ value.requester.name }}" }
        - label: orders
          when: '{{ trigger.name = "orders" }}'
          steps:
            - name: from_orders
              set: { who: "{{ value.buyer }}" }
      default:
        - name: from_clock
          set: { who: '{{ "clock" }}' }
  - name: one
    merge:
      of: ["{{ steps.from_shop }}", "{{ steps.from_desk }}", "{{ steps.from_orders }}", "{{ steps.from_clock }}"]
      mode: choose
  - name: call
    http:
      method: POST
      url: 'http://127.0.0.1:9/{{ trigger.name }}/{{ steps.one.who }}'
"#;

/// Each run's call kept (its address after the host); calls to the addresses in `fail` fail once; and how many
/// calls were going at once, at most.
#[derive(Default)]
struct Calls {
    made: Mutex<Vec<String>>,
    fail: Mutex<HashSet<String>>,
    slow: Option<Duration>,
    going: AtomicUsize,
    most: AtomicUsize,
}

impl Calls {
    fn slow(by: Duration) -> Self {
        Self {
            slow: Some(by),
            ..Self::default()
        }
    }

    fn failing_once(path: &str) -> Self {
        let calls = Self::default();
        calls.fail.lock().unwrap().insert(path.to_owned());
        calls
    }

    fn ran(&self) -> Vec<String> {
        let mut ran = self.made.lock().unwrap().clone();
        ran.sort();
        ran
    }
}

impl Effects for Calls {
    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let path = request
                .url
                .strip_prefix("http://127.0.0.1:9/")
                .unwrap_or(&request.url)
                .to_owned();
            let now = self.going.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            if let Some(by) = self.slow {
                tokio::time::sleep(by).await;
            }
            self.going.fetch_sub(1, Ordering::SeqCst);
            self.made.lock().unwrap().push(path.clone());
            if self.fail.lock().unwrap().remove(&path) {
                return Err(format!("{path} is down"));
            }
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
}

/// A broker in memory, a client of it, the workflow `text` with its topics made, and the topic `other` made.
async fn ready(text: &str, other: Option<&str>) -> (Broker, Arc<Shared>, Arc<Workflow>, Topics) {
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
    let workflow = Arc::new(Workflow::parse(text).unwrap());
    let mut client = shared.lend().await.unwrap();
    prepare(&mut client, &workflow.id).await.unwrap();
    if let Some(other) = other {
        client.create_topic(other, 1, None).await.unwrap();
    }
    drop(client);
    let topics = Topics::of(&workflow.id);
    (broker, shared, workflow, topics)
}

/// A delivery to the trigger `name` (none: the workflow's one), as the studio queues it.
async fn deliver(shared: &Shared, id: &str, name: Option<&str>, value: Json) -> String {
    let mut client = shared.lend().await.unwrap();
    queue(
        &mut client,
        id,
        &value,
        &named_json(json!({ "trigger": "webhook" }), name),
    )
    .await
    .unwrap()
}

/// The time `slot` of the schedule called `name`, as a node queues it to the schedule's partition.
async fn tick(shared: &Shared, topics: &Topics, name: &str, slot: i64) {
    let at = iso(slot);
    let message = Outgoing {
        key: Some(format!("schedule/{name}/{slot}").into_bytes().into()),
        value: Some(
            envelope(
                &json!({ "scheduled_at": at }),
                &named_json(
                    json!({ "trigger": "schedule", "at": at, "slot": slot }),
                    Some(name),
                ),
            )
            .into(),
        ),
        headers: Vec::new(),
    };
    shared.produce(&topics.input, 0, vec![message]).await.unwrap();
}

/// A record written to `topic` by somebody else.
async fn publish(shared: &Shared, topic: &str, value: &Json) {
    let message = Outgoing {
        key: None,
        value: Some(Bytes::from(value.to_string().into_bytes())),
        headers: Vec::new(),
    };
    shared.produce(topic, 0, vec![message]).await.unwrap();
}

/// What partition 0 of `topic` holds: each record's value and headers.
async fn read(shared: &Shared, topic: &str) -> Vec<(Option<Bytes>, Vec<(String, Option<Bytes>)>)> {
    let mut client = shared.lend().await.unwrap();
    let fetched = client.fetch(topic, &[(0, 0)], 0, 4 * 1024 * 1024).await.unwrap();
    let mut found = Vec::new();
    for answer in fetched.into_iter().filter(|f| f.partition == 0) {
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            for record in set.records {
                let headers = record
                    .headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.clone()))
                    .collect();
                found.push((record.value, headers));
            }
        }
    }
    found
}

/// The runs the workflow's history holds.
async fn history(shared: &Shared, topics: &Topics) -> Vec<Json> {
    read(shared, &topics.runs)
        .await
        .into_iter()
        .filter_map(|(value, _)| serde_json::from_slice(&value?).ok())
        .collect()
}

async fn until(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

/// Waits until the history holds `count` runs, and gives them.
async fn runs_kept(shared: &Shared, topics: &Topics, count: usize) -> Vec<Json> {
    for _ in 0..300 {
        let runs = history(shared, topics).await;
        if runs.len() >= count {
            return runs;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the history never held {count} runs");
}

/// Runs `workflow` with `calls` until the stop sent on the answer.
fn running(
    workflow: &Arc<Workflow>,
    shared: &Arc<Shared>,
    calls: &Arc<Calls>,
) -> (watch::Sender<bool>, tokio::task::JoinHandle<Result<(), String>>) {
    let (stop, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(workflow),
        Arc::clone(shared),
        Arc::clone(calls) as Arc<dyn Effects>,
        stopped,
    ));
    (stop, runner)
}

#[test]
fn a_run_reads_the_name_of_the_trigger_that_started_it_and_branches_on_it() {
    let workflow = Workflow::parse(INTAKE).unwrap();
    let calls = Calls::default();
    let go = |value: Json, details: Json| {
        let event = Event {
            value: Value::from_json(&value),
            details: Value::from_json(&details),
        };
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(run(&workflow, &event, &calls))
    };
    go(
        json!({ "requester": { "name": "Bo" } }),
        json!({ "trigger": "webhook", "name": "desk" }),
    );
    go(
        json!({ "scheduled_at": "2026-12-13T09:00:00Z" }),
        json!({ "trigger": "schedule", "name": "beat" }),
    );
    assert_eq!(calls.ran(), ["beat/clock", "desk/Bo"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_webhooks_a_schedule_and_a_topic_on_one_workflow_each_start_their_own_runs() {
    let (broker, shared, workflow, topics) = ready(INTAKE, Some("intake.orders")).await;
    let calls = Arc::new(Calls::default());
    let (stop, runner) = running(&workflow, &shared, &calls);
    deliver(&shared, &workflow.id, Some("shop"), json!({ "customer": "Ann" })).await;
    deliver(
        &shared,
        &workflow.id,
        Some("desk"),
        json!({ "requester": { "name": "Bo" } }),
    )
    .await;
    publish(&shared, "intake.orders", &json!({ "buyer": "Cy" })).await;
    tick(&shared, &topics, "beat", 3_600_000).await;
    until("a run of each trigger", || calls.ran().len() >= 4).await;
    assert_eq!(calls.ran(), ["beat/clock", "desk/Bo", "orders/Cy", "shop/Ann"]);

    // The history says which trigger started each run; a run of the topic, read apart, has an id of its own.
    let runs = runs_kept(&shared, &topics, 4).await;
    let mut said: Vec<(String, String)> = runs
        .iter()
        .map(|r| {
            (
                r["trigger"]["name"].as_str().unwrap().to_owned(),
                r["trigger"]["trigger"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    said.sort();
    assert_eq!(
        said,
        [
            ("beat".to_owned(), "schedule".to_owned()),
            ("desk".to_owned(), "webhook".to_owned()),
            ("orders".to_owned(), "topic".to_owned()),
            ("shop".to_owned(), "webhook".to_owned()),
        ]
    );
    let of_orders = runs.iter().find(|r| r["trigger"]["name"] == "orders").unwrap();
    assert_eq!(of_orders["run"], "orders.0-0");
    assert_eq!(of_orders["trigger"]["topic"], "intake.orders");
    for run in &runs {
        assert_eq!(run["status"], "done", "{run}");
    }
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_schedules_claim_their_own_times_and_neither_runs_one_twice() {
    const TWO: &str = "name: two clocks\ntriggers:\n  - name: hourly\n    schedule: { every: 1h }\n  - name: daily\n    \
                       schedule: { every: 1d }\nsteps:\n  - name: call\n    http:\n      method: POST\n      \
                       url: 'http://127.0.0.1:9/{{ trigger.name }}/{{ trigger.slot }}'\n";
    let (broker, shared, workflow, topics) = ready(TWO, None).await;
    // Each node queues each time: the hourly one's 2 after the daily one's 1 came, and each time twice.
    tick(&shared, &topics, "daily", 1_000).await;
    tick(&shared, &topics, "hourly", 2_000).await;
    tick(&shared, &topics, "daily", 1_000).await;
    tick(&shared, &topics, "hourly", 1_000).await;
    tick(&shared, &topics, "hourly", 2_000).await;
    let calls = Arc::new(Calls::default());
    let (stop, runner) = running(&workflow, &shared, &calls);
    until("each schedule's time", || calls.ran().len() >= 2).await;
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();

    // Another member takes over: the times the first ran are not run again, the next of each is.
    tick(&shared, &topics, "hourly", 2_000).await;
    tick(&shared, &topics, "daily", 1_000).await;
    tick(&shared, &topics, "daily", 5_000).await;
    tick(&shared, &topics, "hourly", 3_000).await;
    let (stop, runner) = running(&workflow, &shared, &calls);
    until("the next time of each", || calls.ran().len() >= 4).await;
    // Room for a repeat to show itself, had there been one.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(
        calls.ran(),
        ["daily/1000", "daily/5000", "hourly/2000", "hourly/3000"]
    );
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_topic_and_a_webhook_share_the_workflow_s_runs_at_once() {
    const ONE_AT_A_TIME: &str = "name: one at a time\nruns_at_once: 1\ntriggers:\n  - name: hook\n    webhook: {}\n  \
                                 - name: feed\n    topic: { name: shared.feed, start: earliest }\nsteps:\n  - name: call\n    \
                                 http:\n      method: POST\n      url: 'http://127.0.0.1:9/{{ trigger.name }}/{{ value.n }}'\n";
    let (broker, shared, workflow, topics) = ready(ONE_AT_A_TIME, Some("shared.feed")).await;
    for n in 0..3 {
        deliver(&shared, &workflow.id, Some("hook"), json!({ "n": n })).await;
        publish(&shared, "shared.feed", &json!({ "n": n })).await;
    }
    let calls = Arc::new(Calls::slow(Duration::from_millis(150)));
    let (stop, runner) = running(&workflow, &shared, &calls);
    until("all six runs", || calls.ran().len() >= 6).await;
    assert_eq!(
        calls.ran(),
        ["feed/0", "feed/1", "feed/2", "hook/0", "hook/1", "hook/2"]
    );
    assert_eq!(
        calls.most.load(Ordering::SeqCst),
        1,
        "one run at a time, whichever trigger started it"
    );
    runs_kept(&shared, &topics, 6).await;
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_run_of_a_topic_trigger_run_again_is_still_that_trigger_s() {
    const AGAIN: &str = "name: again\ntriggers:\n  - name: hook\n    webhook: {}\n  - name: feed\n    \
                         topic: { name: again.feed, start: earliest }\nsteps:\n  - name: call\n    http:\n      \
                         method: POST\n      url: 'http://127.0.0.1:9/{{ trigger.name }}/{{ value.n }}'\n";
    let (broker, shared, workflow, topics) = ready(AGAIN, Some("again.feed")).await;
    let calls = Arc::new(Calls::failing_once("feed/1"));
    let (stop, runner) = running(&workflow, &shared, &calls);
    publish(&shared, "again.feed", &json!({ "n": 1 })).await;
    until("the failing run", || !calls.ran().is_empty()).await;

    // Set aside with what started it - its value, and its details naming its trigger.
    let mut aside = Vec::new();
    for _ in 0..300 {
        aside = read(&shared, &topics.failed).await;
        if !aside.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(aside.len(), 1, "the failed run set aside");
    let (value, headers) = aside.remove(0);
    let kept: Json = serde_json::from_slice(value.as_ref().unwrap()).unwrap();
    assert_eq!(kept["value"], json!({ "n": 1 }));
    assert_eq!(kept["details"]["name"], "feed");
    assert_eq!(kept["details"]["topic"], "again.feed");
    let run = headers
        .iter()
        .find(|(k, _)| k == "openduct-run")
        .and_then(|(_, v)| v.clone())
        .unwrap();
    assert_eq!(&run[..], b"feed.0-0");

    // Run again, as the studio does: into the workflow's own topic, with the first run's id.
    let message = Outgoing {
        key: None,
        value,
        headers: vec![(openduct_flow::journal::AGAIN.to_owned(), run)],
    };
    shared.produce(&topics.input, 1, vec![message]).await.unwrap();
    until("the run again", || calls.ran().len() >= 2).await;
    assert_eq!(calls.ran(), ["feed/1", "feed/1"]);
    let runs = runs_kept(&shared, &topics, 2).await;
    let again = runs.iter().find(|r| r["status"] == "done").unwrap();
    assert_eq!(again["run"], "1-0", "run from the workflow's own topic");
    assert_eq!(again["trigger"]["name"], "feed", "and still the topic trigger's");
    assert_eq!(again["trigger"]["trigger"], "topic");
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_trigger_alone_runs_as_it_always_did() {
    const ALONE: &str = "name: alone\ntrigger:\n  webhook: {}\nsteps:\n  - name: call\n    http:\n      method: POST\n      \
                         url: 'http://127.0.0.1:9/{{ trigger.trigger }}/{{ value.n }}'\n";
    let (broker, shared, workflow, topics) = ready(ALONE, None).await;
    assert!(!workflow.several());
    let calls = Arc::new(Calls::default());
    let (stop, runner) = running(&workflow, &shared, &calls);
    let id = deliver(&shared, &workflow.id, None, json!({ "n": 7 })).await;
    until("its run", || !calls.ran().is_empty()).await;
    assert_eq!(calls.ran(), ["webhook/7"]);
    let runs = runs_kept(&shared, &topics, 1).await;
    assert_eq!(runs[0]["run"], json!(id), "<partition>-<offset>, as always");
    assert_eq!(
        runs[0]["trigger"],
        json!({ "trigger": "webhook" }),
        "nothing added to what started it"
    );
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    broker.shutdown().await;
}
