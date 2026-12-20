// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `device_connect` trigger on a broker in memory and a NATS server on this machine: devices' events run once
//! each, though two nodes listen (one NATS queue group), and only the devices and events the trigger names.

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

use openduct_broker::client::{ClientSecurity, Shared};
use openduct_broker::{Broker, BrokerConfig};
use openduct_connect::FakeNats;
use openduct_expr::Value;
use openduct_flow::devices::Reach;
use openduct_flow::runner::{prepare, serve};
use openduct_flow::{Credential, Effects, HttpRequest, Trigger, Workflow};
use openduct_storage::MemoryStore;
use serde_json::json;
use tokio::sync::watch;

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A node's effects: the NATS server it reaches, and each run's call kept (the last part of its address).
struct Node {
    port: u16,
    calls: Mutex<Vec<String>>,
}

impl Node {
    fn new(port: u16) -> Arc<Self> {
        Arc::new(Self {
            port,
            calls: Mutex::new(Vec::new()),
        })
    }

    fn ran(&self) -> Vec<String> {
        let mut ran = self.calls.lock().unwrap().clone();
        ran.sort();
        ran
    }
}

impl Effects for Node {
    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let last = request.url.rsplit('/').next().unwrap_or_default().to_owned();
            self.calls.lock().unwrap().push(last);
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": {} }),
            ))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        let url = format!("nats://127.0.0.1:{}", self.port);
        match name {
            "lab-nats" => Ok(Credential {
                kind: "nats".to_owned(),
                fields: [("url", url.as_str()), ("tenant", "lab")]
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            }),
            _ => Err(format!("no credential {name} here")),
        }
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }

    fn devices(&self) -> Reach {
        Reach::Live {
            private_network: true,
        }
    }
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

async fn until(what: &str, done: impl Fn() -> bool) {
    tokio::time::timeout(Duration::from_secs(30), async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
}

const ALARMS: &str = "name: alarms\ntrigger:\n  device_connect:\n    credential: lab-nats\n    devices: [incubator-*]\n    \
    events: [temperature_alarm]\nsteps:\n  - name: call\n    http:\n      method: POST\n      \
    url: 'http://127.0.0.1:9/{{ trigger.device }}_{{ value.celsius }}'\n";

fn alarm(celsius: f64) -> serde_json::Value {
    json!({ "jsonrpc": "2.0", "method": "temperature_alarm", "params": { "celsius": celsius } })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn devices_events_run_once_each_though_two_nodes_listen() {
    let nats = FakeNats::start(None).await;
    let (_broker, shared) = broker().await;
    let workflow = Arc::new(Workflow::parse(ALARMS).unwrap());
    let Trigger::Devices(events) = &workflow.triggers[0].trigger else {
        panic!("not a device_connect trigger");
    };
    prepare(&mut shared.lend().await.unwrap(), &workflow.id)
        .await
        .unwrap();
    let ran = Node::new(nats.port);
    let (stop_runner, stopped) = watch::channel(false);
    let runner = tokio::spawn(serve(
        Arc::clone(&workflow),
        Arc::clone(&shared),
        Arc::clone(&ran) as Arc<dyn Effects>,
        stopped,
    ));
    let listen = || {
        let (stop, stopped) = watch::channel(false);
        let task = tokio::spawn(openduct_flow::devices::listen(
            workflow.id.clone(),
            None,
            (**events).clone(),
            Arc::clone(&shared),
            Node::new(nats.port) as Arc<dyn Effects>,
            stopped,
        ));
        (stop, task)
    };
    let (stop_a, task_a) = listen();
    let (stop_b, task_b) = listen();
    // Sent until one is heard: then both nodes listen, given a moment.
    for _ in 0..100 {
        nats.send(
            "device-connect.lab.incubator-1.event.temperature_alarm",
            &alarm(1.0),
        );
        if !ran.ran().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    until("the first event to run", || !ran.ran().is_empty()).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let before = ran.ran().len();
    nats.send(
        "device-connect.lab.incubator-2.event.temperature_alarm",
        &alarm(41.5),
    );
    nats.send(
        "device-connect.lab.incubator-2.event.door_opened",
        &json!({ "params": {} }),
    );
    nats.send(
        "device-connect.lab.freezer-1.event.temperature_alarm",
        &alarm(-10.0),
    );
    nats.send(
        "device-connect.lab.incubator-3.event.temperature_alarm",
        &alarm(39.0),
    );
    until("the two alarms to run", || ran.ran().len() >= before + 2).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let after: Vec<String> = ran
        .ran()
        .into_iter()
        .filter(|c| !c.starts_with("incubator-1_"))
        .collect();
    assert_eq!(
        after,
        ["incubator-2_41.5", "incubator-3_39"],
        "each alarm once though two nodes listen; the door and the freezer are not listened to"
    );
    // One node goes: the other hears the next.
    stop_a.send(true).unwrap();
    task_a.await.unwrap();
    nats.send(
        "device-connect.lab.incubator-4.event.temperature_alarm",
        &alarm(40.0),
    );
    until("the alarm after a node went to run", || {
        ran.ran().contains(&"incubator-4_40".to_owned())
    })
    .await;
    stop_b.send(true).unwrap();
    task_b.await.unwrap();
    stop_runner.send(true).unwrap();
    runner.await.unwrap().unwrap();
}
