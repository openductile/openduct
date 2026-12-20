// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use openduct_pipeline::{Connector, Setting};
use serde_json::{Map, Value as Json, json};

use super::*;
use crate::nats::fake::FakeNats;
use crate::settings::{Limits, Secrets};

fn text(t: &str) -> Setting {
    Setting::Text(t.to_owned())
}

fn connector(side: &str, settings: Vec<(&str, Setting)>) -> Connector {
    Connector {
        language: "cel".to_owned(),
        kind: "device_connect".into(),
        path: format!("{side}.device_connect"),
        settings: settings.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
    }
}

/// Limits that resolve secrets (none here) and reach 127.0.0.1.
fn limits() -> Limits {
    Limits::new(Secrets::resolve(BTreeMap::new(), true), true)
}

fn record(key: Option<&str>, value: &str, offset: i64) -> SinkRecord {
    SinkRecord {
        key: key.map(str::to_owned),
        value: value.as_bytes().to_vec(),
        headers: Vec::new(),
        partition: 0,
        offset,
    }
}

/// A device on the fake server: answers `move_to` with where it went, refuses anything else as Device Connect's
/// runtime does, and publishes the events it is given.
async fn device(server: &FakeNats, id: &'static str) -> (Client, tokio::task::JoinHandle<()>) {
    let options = nats::Options {
        host: "127.0.0.1".to_owned(),
        port: server.port,
        tls: None,
        auth: Arc::new(Auth::None),
        name: "device".to_owned(),
        wait: Duration::from_secs(5),
    };
    let answering = Client::connect(&options).await.unwrap();
    let mut calls = answering
        .subscribe(&format!("device-connect.lab.{id}.cmd"))
        .await
        .unwrap();
    answering.flush(Duration::from_secs(5)).await.unwrap();
    let task = tokio::spawn(async move {
        while let Some(call) = calls.recv().await {
            let request: Json = serde_json::from_slice(&call.payload).unwrap();
            let answer = match request["method"].as_str() {
                Some("move_to") => {
                    json!({"jsonrpc": "2.0", "id": request["id"], "result": {"at": request["params"]["x"]}})
                }
                Some("slow") => continue,
                Some(other) => json!({"jsonrpc": "2.0", "id": request["id"],
                    "error": {"code": -32601, "message": format!("Unknown method: {other}")}}),
                None => continue,
            };
            answering
                .publish(call.reply.as_deref().unwrap(), answer.to_string().as_bytes())
                .await
                .unwrap();
        }
    });
    (Client::connect(&options).await.unwrap(), task)
}

fn sink(port: u16, extra: Vec<(&str, Setting)>) -> DeviceConnectSink {
    let mut settings = vec![
        ("url", text(&format!("nats://127.0.0.1:{port}"))),
        ("tenant", text("lab")),
    ];
    settings.extend(extra);
    DeviceConnectSink::build(&connector("to", settings), limits()).unwrap()
}

#[tokio::test]
async fn a_sink_calls_the_function_and_sends_what_fails_to_on_error() {
    let server = FakeNats::start(None).await;
    let (_device, _task) = device(&server, "arm-1").await;
    let mut s = sink(
        server.port,
        vec![
            ("device", text("arm-1")),
            ("function", text("move_to")),
            ("timeout", text("1s")),
        ],
    );
    let through = BTreeMap::from([(0, 3)]);
    let out = s
        .send(
            vec![
                record(None, r#"{"x":0.3}"#, 1),
                record(None, "[1]", 2),
                record(None, r#"{"x":0.1}"#, 3),
            ],
            through.clone(),
        )
        .await
        .unwrap();
    assert_eq!(out.durable, through);
    assert_eq!(out.rejected.len(), 1);
    assert_eq!(
        out.rejected[0].1,
        "the message is not a JSON object of move_to's parameters"
    );
    let called: Vec<Json> = server
        .published
        .lock()
        .unwrap()
        .iter()
        .filter(|(subject, _)| subject == "device-connect.lab.arm-1.cmd")
        .map(|(_, p)| serde_json::from_slice(p).unwrap())
        .collect();
    assert_eq!(called.len(), 2, "the refused message was never sent");
    assert_eq!(called[0]["method"], "move_to");
    assert_eq!(called[0]["params"], json!({"x": 0.3}));
    assert_eq!(called[0]["jsonrpc"], "2.0");
}

#[tokio::test]
async fn errors_missing_devices_and_late_answers_are_said() {
    let server = FakeNats::start(None).await;
    let (_device, _task) = device(&server, "arm-1").await;
    let mut wrong = sink(
        server.port,
        vec![
            ("device", text("arm-1")),
            ("function", text("fly")),
            ("timeout", text("1s")),
        ],
    );
    let out = wrong
        .send(vec![record(None, "{}", 1)], BTreeMap::new())
        .await
        .unwrap();
    assert_eq!(
        out.rejected[0].1,
        "arm-1 answered with an error: Unknown method: fly (code -32601)"
    );
    let mut keyed = sink(
        server.port,
        vec![
            ("device", text("{key}")),
            ("function", text("move_to")),
            ("timeout", text("1s")),
        ],
    );
    let out = keyed
        .send(
            vec![
                record(Some("arm-9"), "{}", 1),
                record(Some("a.b"), "{}", 2),
                record(Some("arm-1"), "{}", 3),
            ],
            BTreeMap::new(),
        )
        .await
        .unwrap();
    assert_eq!(out.rejected.len(), 2);
    assert_eq!(out.rejected[0].1, "no device arm-9 is listening on tenant lab");
    assert_eq!(out.rejected[1].1, "the message's key is not a device's id");
    let mut slow = sink(
        server.port,
        vec![
            ("device", text("arm-1")),
            ("function", text("slow")),
            ("timeout", text("1s")),
        ],
    );
    let out = slow
        .send(vec![record(None, "{}", 1)], BTreeMap::new())
        .await
        .unwrap();
    assert!(
        out.rejected[0]
            .1
            .contains("did not answer within 1s: the call may have been carried out"),
        "{}",
        out.rejected[0].1
    );
}

#[tokio::test]
async fn limits_stop_a_message_before_any_call() {
    let server = FakeNats::start(None).await;
    let (_device, _task) = device(&server, "arm-1").await;
    let limits_setting = Setting::Map(vec![(
        "fields".to_owned(),
        Setting::Map(vec![(
            "x".to_owned(),
            Setting::Map(vec![("max".to_owned(), text("0.5"))]),
        )]),
    )]);
    let c = connector(
        "to",
        vec![
            ("url", text(&format!("nats://127.0.0.1:{}", server.port))),
            ("tenant", text("lab")),
            ("device", text("arm-1")),
            ("function", text("move_to")),
            ("limits", limits_setting),
        ],
    );
    let mut s = crate::Sink::build(&c, "arm-moves", limits()).unwrap();
    assert!(s.describe().ends_with("within limits"), "{}", s.describe());
    let out = s
        .send(vec![record(None, r#"{"x":0.9}"#, 1)], BTreeMap::from([(0, 1)]))
        .await
        .unwrap();
    assert_eq!(out.durable, BTreeMap::from([(0, 1)]));
    assert_eq!(
        out.rejected[0].1,
        "x is 0.9, above its limit of 0.5 (limits.fields): not written"
    );
    let calls = server
        .published
        .lock()
        .unwrap()
        .iter()
        .filter(|(s, _)| s.ends_with(".cmd"))
        .count();
    assert_eq!(calls, 0, "nothing reached the device");
    let out = s
        .send(vec![record(None, r#"{"x":0.4}"#, 2)], BTreeMap::from([(0, 2)]))
        .await
        .unwrap();
    assert!(out.rejected.is_empty());
}

#[tokio::test]
async fn a_source_reads_events_and_heartbeats_of_the_devices_named() {
    let server = FakeNats::start(None).await;
    let (other, _task) = device(&server, "cam-1").await;
    let c = connector(
        "from",
        vec![
            ("url", text(&format!("nats://127.0.0.1:{}", server.port))),
            ("tenant", text("lab")),
            ("devices", Setting::List(vec![text("cam-*")])),
            ("events", Setting::List(vec![text("objectDetected")])),
            ("heartbeats", text("true")),
        ],
    );
    let mut source = DeviceConnectSource::build(&c, limits()).unwrap();
    source.start().await.unwrap();
    let event =
        |name: &str, params: Json| json!({"jsonrpc": "2.0", "method": name, "params": params}).to_string();
    other
        .publish(
            "device-connect.lab.cam-1.event.objectDetected",
            event("vision/objectDetected", json!({"label": "cup"})).as_bytes(),
        )
        .await
        .unwrap();
    other
        .publish(
            "device-connect.lab.cam-1.event.lowLight",
            event("lowLight", json!({})).as_bytes(),
        )
        .await
        .unwrap();
    other
        .publish(
            "device-connect.lab.arm-1.event.objectDetected",
            event("x", json!({})).as_bytes(),
        )
        .await
        .unwrap();
    other
        .publish(
            "device-connect.lab.cam-1.heartbeat",
            br#"{"device_id":"cam-1","ts":1}"#,
        )
        .await
        .unwrap();
    let mut got = Vec::new();
    for _ in 0..10 {
        got.extend(source.next().await.unwrap().messages);
        if got.len() >= 2 {
            break;
        }
    }
    assert_eq!(
        got.len(),
        2,
        "the other event and the other device's are left out"
    );
    assert_eq!(got[0].value.as_deref(), Some(&br#"{"label":"cup"}"#[..]));
    assert_eq!(got[0].key.as_deref(), Some(&b"cam-1"[..]));
    assert_eq!(
        got[0].headers[1],
        ("device-connect-event".to_owned(), b"objectDetected".to_vec())
    );
    assert_eq!(got[1].headers[1].1, b"heartbeat");
    source.stop().await;
}

#[tokio::test]
async fn agents_list_devices_through_the_registry_and_call_them() {
    let server = FakeNats::start(None).await;
    let (registry, _task) = device(&server, "arm-1").await;
    let mut asks = registry.subscribe("device-connect.lab.discovery").await.unwrap();
    registry.flush(Duration::from_secs(5)).await.unwrap();
    let answering = tokio::spawn(async move {
        while let Some(ask) = asks.recv().await {
            let request: Json = serde_json::from_slice(&ask.payload).unwrap();
            let result = json!({"devices": [{"device_id": "arm-1", "capabilities": {"functions": [{"name": "move_to"}]}}],
                "next_offset": null, "total_matched": 1});
            let answer = json!({"jsonrpc": "2.0", "id": request["id"], "result": result});
            registry
                .publish(ask.reply.as_deref().unwrap(), answer.to_string().as_bytes())
                .await
                .unwrap();
        }
    });
    let reach = Reach {
        url: format!("nats://127.0.0.1:{}", server.port),
        tenant: "lab".to_owned(),
        timeout: Duration::from_secs(2),
        private_network: true,
        ..Reach::default()
    };
    let devices = Devices::connect(&reach).await.unwrap();
    let listed = devices.list().await.unwrap();
    assert_eq!(listed[0]["device_id"], "arm-1");
    let moved = devices
        .call("arm-1", "move_to", json!({"x": 0.2}).as_object().unwrap().clone())
        .await
        .unwrap();
    assert_eq!(moved, json!({"at": 0.2}));
    assert_eq!(
        devices
            .call("arm-2", "move_to", Map::new())
            .await
            .unwrap_err()
            .said,
        "no device arm-2 is listening on tenant lab"
    );
    let outside = Devices::connect(&Reach {
        private_network: false,
        ..reach
    })
    .await
    .unwrap_err();
    assert!(outside.contains("own network"), "{outside}");
    answering.abort();
}

#[tokio::test]
async fn a_trigger_hears_the_events_it_names_and_a_group_shares_them_out() {
    let server = FakeNats::start(None).await;
    let reach = Reach {
        url: format!("nats://127.0.0.1:{}", server.port),
        tenant: "lab".to_owned(),
        timeout: Duration::from_secs(2),
        private_network: true,
        ..Reach::default()
    };
    let (one, two) = (
        Devices::connect(&reach).await.unwrap(),
        Devices::connect(&reach).await.unwrap(),
    );
    let names = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let (devices, events) = (names(&["incubator-*"]), names(&["temperature_alarm"]));
    let mut a = one.events(&devices, &events, Some("od-w-1")).await.unwrap();
    let mut b = two.events(&devices, &events, Some("od-w-1")).await.unwrap();
    let alarm = |t: f64| json!({"jsonrpc": "2.0", "method": "temperature_alarm", "params": {"celsius": t}});
    server.send(
        "device-connect.lab.incubator-2.event.temperature_alarm",
        &alarm(41.5),
    );
    server.send(
        "device-connect.lab.incubator-2.event.door_opened",
        &json!({"params": {}}),
    );
    server.send(
        "device-connect.lab.freezer-1.event.temperature_alarm",
        &alarm(-10.0),
    );
    server.send(
        "device-connect.lab.incubator-3.event.temperature_alarm",
        &alarm(39.0),
    );
    let mut heard = Vec::new();
    for _ in 0..2 {
        tokio::select! {
            Some(h) = a.next() => heard.push(h),
            Some(h) = b.next() => heard.push(h),
        }
    }
    heard.sort_by(|x, y| x.device.cmp(&y.device));
    assert_eq!(heard[0].device, "incubator-2");
    assert_eq!(heard[0].event, "temperature_alarm");
    assert_eq!(heard[0].value, json!({"celsius": 41.5}));
    assert_eq!(heard[1].device, "incubator-3");
    // Each event went to one member of the group, and nothing else came.
    let more = tokio::time::timeout(Duration::from_millis(300), async {
        tokio::select! {
            h = a.next() => h,
            h = b.next() => h,
        }
    })
    .await;
    assert!(more.is_err(), "{more:?}");
    // One stops: what came before its end is still given, and the next events go to the other.
    a.stop().await;
    assert!(a.next().await.is_none());
    server.send(
        "device-connect.lab.incubator-4.event.temperature_alarm",
        &alarm(40.0),
    );
    let next = tokio::time::timeout(Duration::from_secs(2), b.next())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(next.device, "incubator-4");
    let wrong = async |devices: &[String], group| {
        Devices::connect(&reach)
            .await
            .unwrap()
            .events(devices, &events, group)
            .await
            .unwrap_err()
    };
    assert!(wrong(&devices, Some("a group")).await.contains("queue group"));
    assert!(wrong(&names(&["a.b"]), None).await.contains("not a device's id"));
}

#[test]
fn a_failed_call_says_whether_the_device_may_have_acted() {
    use rpc::Failed;
    let refused = |code| Failed::Refused {
        code,
        message: String::new(),
    };
    assert_eq!(CallEnd::of(&Failed::NoDevice), CallEnd::NotSent);
    for code in [-32700, -32600, -32601, -32602] {
        assert_eq!(CallEnd::of(&refused(code)), CallEnd::Refused, "{code}");
    }
    // A driver's error while it ran (Device Connect's -32000): part of it may have been done.
    assert_eq!(CallEnd::of(&refused(-32000)), CallEnd::MayHaveActed);
    assert_eq!(
        CallEnd::of(&Failed::Late(Duration::from_secs(1))),
        CallEnd::MayHaveActed
    );
    assert_eq!(
        CallEnd::of(&Failed::Lost("gone".to_owned())),
        CallEnd::MayHaveActed
    );
    assert_eq!(CallEnd::of(&Failed::Garbled), CallEnd::MayHaveActed);
}

#[test]
fn settings_are_checked_with_where() {
    let wrong = |settings: Vec<(&str, Setting)>| {
        DeviceConnectSink::build(&connector("to", settings), limits()).unwrap_err()
    };
    let base = || vec![("device", text("arm-1")), ("function", text("move_to"))];
    let mut s = base();
    s.push(("url", text("http://x")));
    assert!(wrong(s).contains("to.device_connect.url: is the NATS server's address"));
    let mut s = base();
    s.extend([("url", text("nats://127.0.0.1")), ("tenant", text("a.b"))]);
    assert!(wrong(s).contains("is not a tenant's name"));
    let mut s = base();
    s.extend([
        ("url", text("nats://127.0.0.1")),
        ("token", text("t")),
        ("username", text("u")),
        ("password", text("p")),
    ]);
    assert!(wrong(s).contains("one way to sign in"));
    let mut s = base();
    s.extend([("url", text("nats://127.0.0.1")), ("nkey_seed", text("SUNOPE"))]);
    assert!(wrong(s).contains("to.device_connect.nkey_seed: is not an NKey seed"));
    let s = vec![
        ("url", text("nats://127.0.0.1")),
        ("device", text("arm.1")),
        ("function", text("f")),
    ];
    assert!(wrong(s).contains("is not a device's id"));
    assert_eq!(address("nats://h"), Some(("h".to_owned(), 4222, false)));
    assert_eq!(address("tls://h:4443/"), Some(("h".to_owned(), 4443, true)));
    assert_eq!(address("nats://[::1]:5"), Some(("::1".to_owned(), 5, false)));
    assert_eq!(address("h:4222"), None);
}
