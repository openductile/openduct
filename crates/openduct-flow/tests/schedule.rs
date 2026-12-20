// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A schedule's times run once, across a takeover: the two ways a time ran twice when the member reading the
//! schedule's partition was lost, each made to happen here on purpose. (studio_cluster proves the whole of it on three
//! nodes, but reaches these only when a machine is slow enough.) A schedule at set times (a cron expression), queued
//! by two nodes at once, runs each of its times once too, across a takeover. A schedule with a spread (give or take),
//! an interval's or set times', queued by two nodes at once, runs each time once, at the time both planned for it, in
//! order.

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

use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{ClientSecurity, Outgoing, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_expr::Value;
use openduct_flow::runner::{Topics, envelope, iso, prepare, serve};
use openduct_flow::{Credential, Effects, HttpRequest, Trigger, Workflow};
use openduct_storage::MemoryStore;
use serde_json::json;
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

const TICK: &str = "name: tick\ntrigger:\n  schedule:\n    every: 2s\nsteps:\n  - name: call\n    http:\n      method: POST\n      url: 'http://127.0.0.1:9/{{ trigger.slot }}'\n";
/// Every second, by a cron expression in a time zone: what each node of a cluster queues for itself.
const EVERY_SECOND: &str = "name: seconds\ntrigger:\n  schedule:\n    cron: '* * * * * *'\n    timezone: Europe/Berlin\nsteps:\n  - name: call\n    http:\n      method: POST\n      url: 'http://127.0.0.1:9/{{ trigger.slot }}'\n";

/// Every two seconds, give or take a second: each run on the dot or a second after it.
const SPREAD_EVERY: &str = "name: spread-every\ntrigger:\n  schedule:\n    every: 2s\n    spread: 1s\nsteps:\n  - name: call\n    http:\n      method: POST\n      url: 'http://127.0.0.1:9/{{ trigger.slot }}/{{ trigger.planned }}/{{ value.scheduled_at }}/{{ value.planned_at }}'\n";
/// Every two seconds on the clock of a time zone, give or take a second.
const SPREAD_CRON: &str = "name: spread-cron\ntrigger:\n  schedule:\n    cron: '*/2 * * * * *'\n    timezone: Asia/Kolkata\n    spread: 1s\nsteps:\n  - name: call\n    http:\n      method: POST\n      url: 'http://127.0.0.1:9/{{ trigger.slot }}/{{ trigger.planned }}/{{ value.scheduled_at }}/{{ value.planned_at }}'\n";

/// Each run's time, from the one step it has; and, when asked, where the group had committed the schedule's
/// partition while that run was going.
struct Calls {
    slots: Mutex<Vec<String>>,
    /// Each call's whole address, and when it was made (milliseconds since 1970).
    urls: Mutex<Vec<(String, i64)>>,
    watch: Option<(Arc<Shared>, String, String)>,
    committed_during: Mutex<Vec<(String, i64)>>,
}

fn now_ms() -> i64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    i64::try_from(since.as_millis()).unwrap()
}

impl Calls {
    fn new(watch: Option<(Arc<Shared>, String, String)>) -> Self {
        Self {
            slots: Mutex::new(Vec::new()),
            urls: Mutex::new(Vec::new()),
            watch,
            committed_during: Mutex::new(Vec::new()),
        }
    }

    fn ran(&self) -> Vec<String> {
        self.slots.lock().unwrap().clone()
    }

    /// The times run, in order of time: runs go several at once, so they finish in any order.
    fn ran_sorted(&self) -> Vec<String> {
        let mut ran = self.ran();
        ran.sort();
        ran
    }
}

impl Effects for Calls {
    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            self.urls.lock().unwrap().push((request.url.clone(), now_ms()));
            let slot = request.url.rsplit('/').next().unwrap_or_default().to_owned();
            if let Some((shared, group, topic)) = &self.watch {
                let mut client = shared.lend().await.map_err(|e| e.to_string())?;
                let committed = client
                    .committed(group, topic, &[0])
                    .await
                    .map_err(|e| e.to_string())?;
                let at = committed.iter().find(|(p, _)| *p == 0).map_or(-1, |(_, o)| *o);
                self.committed_during.lock().unwrap().push((slot.clone(), at));
            }
            self.slots.lock().unwrap().push(slot);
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

/// A broker in memory, a client of it, and the tick workflow's topics made.
async fn ready() -> (Broker, Arc<Shared>, Arc<Workflow>, Topics) {
    ready_with(TICK).await
}

/// A broker in memory, a client of it, and the topics of the workflow `text` made.
async fn ready_with(text: &str) -> (Broker, Arc<Shared>, Arc<Workflow>, Topics) {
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
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();
    let topics = Topics::of(&workflow.id);
    (broker, shared, workflow, topics)
}

/// A tick for `slot`, as a node queues it to the schedule's partition; its offset.
async fn tick(shared: &Shared, topics: &Topics, slot: i64) -> i64 {
    let at = iso(slot);
    let message = Outgoing {
        key: Some(format!("schedule/{slot}").into_bytes().into()),
        value: Some(
            envelope(
                &json!({ "scheduled_at": at }),
                &json!({ "trigger": "schedule", "at": at, "slot": slot }),
            )
            .into(),
        ),
        headers: Vec::new(),
    };
    shared.produce(&topics.input, 0, vec![message]).await.unwrap()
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_scheduled_time_is_claimed_before_it_runs() {
    let (broker, shared, workflow, topics) = ready().await;
    let offset = tick(&shared, &topics, 1_000).await;
    let calls = Arc::new(Calls::new(Some((
        Arc::clone(&shared),
        topics.group.clone(),
        topics.input.clone(),
    ))));
    let (stop, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&calls) as Arc<dyn Effects>,
        stopped,
    ));
    until("the time to run", || calls.ran() == ["1000"]).await;
    // While it ran, the group's place was already past it: a member taking the partition over now never runs it.
    let during = calls.committed_during.lock().unwrap().clone();
    assert_eq!(during.len(), 1);
    assert!(
        during[0].1 > offset,
        "committed {} while the time at offset {offset} ran",
        during[0].1
    );
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_time_run_again_by_hand_runs_though_later_times_have_run() {
    let (broker, shared, workflow, topics) = ready().await;
    let calls = Arc::new(Calls::new(None));
    tick(&shared, &topics, 10_000).await;
    tick(&shared, &topics, 12_000).await;
    let (stop, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&calls) as Arc<dyn Effects>,
        stopped,
    ));
    until("the two times", || calls.ran_sorted() == ["10000", "12000"]).await;
    // Run again, as the history does with a run set aside: the record as it came, with no key, to the first
    // partition - a run like any other, not a time to claim, which 12 already run would have turned away.
    let at = iso(10_000);
    let again = Outgoing {
        key: None,
        value: Some(
            envelope(
                &json!({ "scheduled_at": at }),
                &json!({ "trigger": "schedule", "at": at, "slot": 10_000 }),
            )
            .into(),
        ),
        headers: Vec::new(),
    };
    shared.produce(&topics.input, 0, vec![again]).await.unwrap();
    until("the time run again", || calls.ran().len() >= 3).await;
    assert_eq!(calls.ran_sorted(), ["10000", "10000", "12000"]);
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_member_taking_the_schedule_over_does_not_run_a_time_again() {
    let (broker, shared, workflow, topics) = ready().await;
    let calls = Arc::new(Calls::new(None));

    // The first member runs 10 and 12. A node queued 10 late, after 12: the record just before where the group's
    // place ends up names 10, not the 12 already run.
    tick(&shared, &topics, 10_000).await;
    tick(&shared, &topics, 12_000).await;
    tick(&shared, &topics, 10_000).await;
    let (stop, stopped) = watch::channel(false);
    let first = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&calls) as Arc<dyn Effects>,
        stopped,
    ));
    until("the first member's two times", || {
        calls.ran_sorted() == ["10000", "12000"]
    })
    .await;
    stop.send(true).unwrap();
    first.await.unwrap().unwrap();

    // Another node queues 12 late, then 14 comes. The member taking over runs 14 - and not 12 again.
    tick(&shared, &topics, 12_000).await;
    tick(&shared, &topics, 14_000).await;
    let (stop, stopped) = watch::channel(false);
    let second = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&calls) as Arc<dyn Effects>,
        stopped,
    ));
    until("the next time, after the takeover", || calls.ran().len() >= 3).await;
    // Room for a repeat to show itself, had there been one.
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(calls.ran_sorted(), ["10000", "12000", "14000"]);
    stop.send(true).unwrap();
    second.await.unwrap().unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn set_times_queued_by_two_nodes_run_once_each_across_a_takeover() {
    let (broker, shared, workflow, _) = ready_with(EVERY_SECOND).await;
    let Trigger::Calendar(calendar) = &workflow.triggers[0].trigger else {
        panic!("not set times: {:?}", workflow.triggers[0].trigger);
    };
    // Two nodes, each queueing every time the schedule names.
    let (stop_nodes, nodes_stopped) = watch::channel(false);
    let nodes: Vec<_> = (0..2)
        .map(|_| {
            tokio::spawn(openduct_flow::calendar::schedule(
                workflow.id.clone(),
                None,
                calendar.clone(),
                Arc::clone(&shared),
                nodes_stopped.clone(),
            ))
        })
        .collect();
    let calls = Arc::new(Calls::new(None));
    let (stop, stopped) = watch::channel(false);
    let first = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&calls) as Arc<dyn Effects>,
        stopped,
    ));
    until("three times run", || calls.ran().len() >= 3).await;
    stop.send(true).unwrap();
    first.await.unwrap().unwrap();

    // The member reading the schedule is gone; another takes it over while both nodes go on queueing.
    let before = calls.ran().len();
    let (stop, stopped) = watch::channel(false);
    let second = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&calls) as Arc<dyn Effects>,
        stopped,
    ));
    until("three more times, after the takeover", || {
        calls.ran().len() >= before + 3
    })
    .await;
    stop_nodes.send(true).unwrap();
    for node in nodes {
        node.await.unwrap();
    }
    // Room for a repeat to show itself, had there been one.
    tokio::time::sleep(Duration::from_secs(2)).await;
    stop.send(true).unwrap();
    second.await.unwrap().unwrap();
    broker.shutdown().await;

    let ran = calls.ran_sorted();
    let mut once = ran.clone();
    once.dedup();
    assert_eq!(once, ran, "a time ran twice");
    for slot in &ran {
        let at: i64 = slot.parse().unwrap();
        assert_eq!(at % 1000, 0, "{slot} is not a whole second");
        assert_eq!(
            calendar.next_after(at - 1000),
            Some(at),
            "{slot} is not a time it names"
        );
    }
}

/// A schedule with a spread, queued by two nodes at once: each time runs once, at the time both planned for it - its
/// own, worked out from the workflow's id and the time - and no earlier, in order; its run is given both times.
async fn spread_runs_once_each_as_planned(text: &str) {
    let (broker, shared, workflow, _) = ready_with(text).await;
    let (stop_nodes, nodes_stopped) = watch::channel(false);
    let nodes: Vec<_> = (0..2)
        .map(|_| {
            let (id, shared, stopped) = (workflow.id.clone(), Arc::clone(&shared), nodes_stopped.clone());
            match &workflow.triggers[0].trigger {
                Trigger::Every(interval) => tokio::spawn(openduct_flow::calendar::every(
                    id, None, *interval, shared, stopped,
                )),
                Trigger::Calendar(calendar) => tokio::spawn(openduct_flow::calendar::schedule(
                    id,
                    None,
                    calendar.clone(),
                    shared,
                    stopped,
                )),
                other => panic!("not a schedule: {other:?}"),
            }
        })
        .collect();
    let calls = Arc::new(Calls::new(None));
    let (stop, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&calls) as Arc<dyn Effects>,
        stopped,
    ));
    until("four times run", || calls.ran().len() >= 4).await;
    stop_nodes.send(true).unwrap();
    for node in nodes {
        node.await.unwrap();
    }
    // Room for a repeat to show itself, had there been one.
    tokio::time::sleep(Duration::from_secs(2)).await;
    stop.send(true).unwrap();
    runner.await.unwrap().unwrap();
    let keys = schedule_keys(&shared, &Topics::of(&workflow.id).input).await;
    broker.shutdown().await;

    let spread = openduct_flow::calendar::spread(&workflow.triggers[0].trigger);
    assert_eq!(spread, Duration::from_secs(1));
    let urls = calls.urls.lock().unwrap().clone();
    let mut slots = Vec::new();
    for (url, called) in &urls {
        let path = url.replace("%3A", ":");
        let parts: Vec<&str> = path
            .trim_start_matches("http://127.0.0.1:9/")
            .split('/')
            .collect();
        let [slot, planned, scheduled_at, planned_at] = parts[..] else {
            panic!("{url}");
        };
        let (slot, planned): (i64, i64) = (slot.parse().unwrap(), planned.parse().unwrap());
        assert_eq!(
            planned,
            slot + openduct_flow::calendar::offset(&workflow.id, slot, spread),
            "{url}"
        );
        assert!((slot..=slot + 1_000).contains(&planned), "{url}");
        assert_eq!(scheduled_at, iso(slot), "{url}");
        assert_eq!(planned_at, iso(planned), "{url}");
        assert!(
            *called >= planned,
            "{url} ran at {called}, before its planned time"
        );
        slots.push(slot);
    }
    // Each time once. (Runs go several at once, so they may start in any order once queued.)
    slots.sort_unstable();
    let mut once = slots.clone();
    once.dedup();
    assert_eq!(once, slots, "a time ran twice");
    assert!(slots.len() >= 4);
    // In order: each time first queued - by whichever node came first - after the time before it.
    let mut queued: Vec<i64> = Vec::new();
    for key in keys {
        let slot: i64 = key.strip_prefix("schedule/").unwrap().parse().unwrap();
        if !queued.contains(&slot) {
            queued.push(slot);
        }
    }
    let mut sorted = queued.clone();
    sorted.sort_unstable();
    assert_eq!(queued, sorted, "times queued out of order");
    assert!(slots.iter().all(|s| queued.contains(s)));
}

/// The keys of the records in the schedule's partition, in the order they were queued.
async fn schedule_keys(shared: &Shared, topic: &str) -> Vec<String> {
    let mut client = shared.lend().await.unwrap();
    let fetched = client.fetch(topic, &[(0, 0)], 0, 8 * 1024 * 1024).await.unwrap();
    let mut keys = Vec::new();
    for answer in fetched {
        let mut batches = answer.batches;
        while !batches.is_empty() {
            let Ok(set) = RecordBatchDecoder::decode_with_custom_compression(
                &mut batches,
                Some(openduct_broker::client::records::decompress),
            ) else {
                break;
            };
            keys.extend(
                set.records
                    .iter()
                    .filter_map(|r| r.key.as_ref().map(|k| String::from_utf8_lossy(k).into_owned())),
            );
        }
    }
    keys
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_interval_with_a_spread_runs_each_time_once_as_planned() {
    spread_runs_once_each_as_planned(SPREAD_EVERY).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn set_times_with_a_spread_run_each_time_once_as_planned() {
    spread_runs_once_each_as_planned(SPREAD_CRON).await;
}
