// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The MQTT connector with `version: 5`, as a person runs it, against an MQTT 5 broker in this process. The broker
//! reads and writes its packets with rumqttc's MQTT 5 codec, an implementation independent of OpenDuct's, and devices
//! are rumqttc's MQTT 5 client. It keeps sessions as a broker does: their subscriptions, and what arrives for them
//! while they are away, for their session expiry.

#![cfg(feature = "pipelines")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::MemoryStore;
use rumqttc::v5::mqttbytes::v5::{
    ConnAck, ConnAckProperties, Connect, ConnectReturnCode, Disconnect, DisconnectReasonCode, Packet, PubAck,
    PubAckProperties, PubAckReason, Publish, PublishProperties, SubAck, SubAckProperties,
    SubscribeReasonCode,
};
use rumqttc::v5::mqttbytes::{QoS, matches};
use rumqttc::v5::{AsyncClient, Event, MqttOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");

async fn broker() -> (Broker, String) {
    let mut config = BrokerConfig::new("127.0.0.1:0".parse().unwrap());
    config.group_initial_rebalance_delay = Duration::ZERO;
    let broker = Broker::start(config, Arc::new(MemoryStore::new())).await.unwrap();
    let addr = broker.local_addr().to_string();
    (broker, addr)
}

fn openduct(addr: &str, args: &[&str]) -> String {
    let out = Command::new(OPENDUCT)
        .args(args)
        .args(["--bootstrap", addr])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A running pipeline, with its log lines as they come.
struct Running {
    child: Child,
    log: mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Running {
    fn start(addr: &str, file: &std::path::Path) -> Self {
        let mut child = Command::new(OPENDUCT)
            .args(["pipeline", "run", file.to_str().unwrap(), "--bootstrap", addr])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = child.stderr.take().unwrap();
        let (tx, log) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });
        Self {
            child,
            log,
            seen: Vec::new(),
        }
    }

    fn wait_for_log(&mut self, text: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if let Some(line) = self.seen.iter().find(|l| l.contains(text)) {
                return line.clone();
            }
            if let Ok(line) = self.log.recv_timeout(Duration::from_millis(200)) {
                self.seen.push(line);
            }
        }
        panic!("no log line with {text:?}: {:?}", self.seen);
    }

    fn stop(mut self) -> String {
        Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status()
            .unwrap();
        let status = self.child.wait().unwrap();
        while let Ok(line) = self.log.recv_timeout(Duration::from_secs(2)) {
            self.seen.push(line);
        }
        let log = self.seen.join("\n");
        assert!(
            status.success(),
            "the pipeline had stopped by itself ({status}):\n{log}"
        );
        log
    }

    /// Wait for it to stop by itself; whether it succeeded, and its log.
    fn ended(mut self) -> (bool, String) {
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "it did not stop: {:?}", self.seen);
            std::thread::sleep(Duration::from_millis(100));
        };
        while let Ok(line) = self.log.recv_timeout(Duration::from_secs(1)) {
            self.seen.push(line);
        }
        (status.success(), self.seen.join("\n"))
    }
}

fn wait_for_values(addr: &str, topic: &str, want: usize) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let lines: Vec<String> = openduct(addr, &["read", topic, "--format", "json"])
            .lines()
            .map(str::to_owned)
            .collect();
        if lines.len() >= want || Instant::now() > deadline {
            return lines;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(Instant::now() < deadline, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ------------------------------------------------------------------------------------------------------ the broker

/// A client's session: what it subscribed to, and what is kept for it while it is away.
#[derive(Default)]
struct Session {
    filters: Vec<String>,
    waiting: VecDeque<Publish>,
    online: Option<tokio::sync::mpsc::UnboundedSender<Publish>>,
    expiry: u32,
}

/// The broker's state, and the faults a test asks of it.
#[derive(Default)]
struct State {
    sessions: HashMap<String, Session>,
    /// Every CONNECT, as rumqttc read it.
    connects: Vec<Connect>,
    refuse_login: Option<ConnectReturnCode>,
    /// A PUBLISH to a topic starting with this is refused, with this reason string.
    refuse_publish: Option<(String, String)>,
    /// A SUBSCRIBE to this filter is refused.
    refuse_subscribe: Option<String>,
    no_shared_subscriptions: bool,
    /// Once subscribed, the connection is ended with this reason.
    disconnect_after_subscribe: Option<DisconnectReasonCode>,
}

type Shared = Arc<Mutex<State>>;

async fn mqtt5_broker() -> (u16, Shared) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Shared::default();
    let s = Arc::clone(&state);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, Arc::clone(&s)));
        }
    });
    (port, state)
}

/// The next packet, or `None` when the connection ends. A DISCONNECT with nothing after it (reason 0, which MQTT 5
/// allows to be left out) is read here, as rumqttc's reader asks for a reason code.
async fn next(stream: &mut tokio::net::tcp::OwnedReadHalf, buf: &mut BytesMut) -> Option<Packet> {
    loop {
        if buf.len() >= 2 && buf[0] == 0xe0 && buf[1] == 0 {
            let _ = buf.split_to(2);
            return Some(Packet::Disconnect(Disconnect::new(
                DisconnectReasonCode::NormalDisconnection,
            )));
        }
        match Packet::read(buf, None) {
            Ok(packet) => return Some(packet),
            Err(rumqttc::v5::mqttbytes::Error::InsufficientBytes(_)) => {}
            Err(e) => panic!("the broker could not read a packet: {e:?}"),
        }
        if stream.read_buf(buf).await.ok()? == 0 {
            return None;
        }
    }
}

async fn send(stream: &mut tokio::net::tcp::OwnedWriteHalf, packet: Packet) {
    let mut out = BytesMut::new();
    packet.write(&mut out, None).unwrap();
    let _ = stream.write_all(&out).await;
}

/// Hand a message to every session subscribed to its topic: now to those connected, later to those away.
fn route(state: &Shared, publish: &Publish) {
    let topic = String::from_utf8(publish.topic.to_vec()).unwrap();
    let mut st = state.lock().unwrap();
    for session in st.sessions.values_mut() {
        let wanted = session.filters.iter().any(|f| {
            let plain = f
                .strip_prefix("$share/")
                .and_then(|r| r.split_once('/'))
                .map_or(f.as_str(), |(_, f)| f);
            matches(&topic, plain)
        });
        if !wanted {
            continue;
        }
        let mut copy = publish.clone();
        copy.dup = false;
        match &session.online {
            Some(online) => {
                let _ = online.send(copy);
            }
            None => session.waiting.push_back(copy),
        }
    }
}

async fn serve(stream: tokio::net::TcpStream, state: Shared) {
    let (mut rd, mut wr) = stream.into_split();
    let mut buf = BytesMut::new();
    let Some(Packet::Connect(connect, _, _)) = next(&mut rd, &mut buf).await else {
        return;
    };
    let id = connect.client_id.clone();
    let (tx, mut outgoing) = tokio::sync::mpsc::unbounded_channel();
    let refuse = {
        let mut st = state.lock().unwrap();
        st.connects.push(connect.clone());
        st.refuse_login
    };
    if let Some(code) = refuse {
        let refused = ConnAck {
            session_present: false,
            code,
            properties: None,
        };
        send(&mut wr, Packet::ConnAck(refused)).await;
        return;
    }
    let (present, kept, shared) = {
        let mut st = state.lock().unwrap();
        if connect.clean_start {
            st.sessions.remove(&id);
        }
        let present = st.sessions.contains_key(&id);
        let session = st.sessions.entry(id.clone()).or_default();
        session.expiry = connect
            .properties
            .as_ref()
            .and_then(|p| p.session_expiry_interval)
            .unwrap_or(0);
        session.online = Some(tx);
        let kept: Vec<Publish> = session.waiting.drain(..).collect();
        (present, kept, !st.no_shared_subscriptions)
    };
    let properties = ConnAckProperties {
        session_expiry_interval: None,
        receive_max: None,
        max_qos: None,
        retain_available: None,
        max_packet_size: None,
        assigned_client_identifier: None,
        topic_alias_max: None,
        reason_string: None,
        user_properties: vec![],
        wildcard_subscription_available: None,
        subscription_identifiers_available: None,
        shared_subscription_available: Some(u8::from(shared)),
        server_keep_alive: None,
        response_information: None,
        server_reference: None,
        authentication_method: None,
        authentication_data: None,
    };
    let accepted = ConnAck {
        session_present: present,
        code: ConnectReturnCode::Success,
        properties: Some(properties),
    };
    send(&mut wr, Packet::ConnAck(accepted)).await;
    let mut inflight: HashMap<u16, Publish> = HashMap::new();
    let mut pkid = 0u16;
    let mut deliver = |mut p: Publish, inflight: &mut HashMap<u16, Publish>| {
        pkid = pkid % 60_000 + 1;
        p.pkid = pkid;
        p.qos = QoS::AtLeastOnce;
        inflight.insert(pkid, p.clone());
        p
    };
    for p in kept {
        let p = deliver(p, &mut inflight);
        send(&mut wr, Packet::Publish(p)).await;
    }
    loop {
        tokio::select! {
            packet = next(&mut rd, &mut buf) => match packet {
                Some(Packet::Subscribe(subscribe)) => {
                    let (refuse, end) = {
                        let st = state.lock().unwrap();
                        (st.refuse_subscribe.clone(), st.disconnect_after_subscribe)
                    };
                    let codes = subscribe.filters.iter().map(|f| {
                        if refuse.as_deref() == Some(f.path.as_str()) {
                            SubscribeReasonCode::NotAuthorized
                        } else {
                            SubscribeReasonCode::Success(QoS::AtLeastOnce)
                        }
                    }).collect();
                    {
                        let mut st = state.lock().unwrap();
                        let session = st.sessions.get_mut(&id).unwrap();
                        for f in &subscribe.filters {
                            if !session.filters.contains(&f.path) {
                                session.filters.push(f.path.clone());
                            }
                        }
                    }
                    let properties = SubAckProperties { reason_string: Some("by the test's rules".to_owned()), user_properties: vec![] };
                    send(&mut wr, Packet::SubAck(SubAck { pkid: subscribe.pkid, return_codes: codes, properties: Some(properties) })).await;
                    if let Some(code) = end {
                        send(&mut wr, Packet::Disconnect(Disconnect::new(code))).await;
                        break;
                    }
                }
                Some(Packet::Publish(publish)) => {
                    let topic = String::from_utf8(publish.topic.to_vec()).unwrap();
                    let refused = state.lock().unwrap().refuse_publish.clone().filter(|(prefix, _)| topic.starts_with(prefix));
                    if refused.is_none() {
                        route(&state, &publish);
                    }
                    if publish.qos == QoS::AtLeastOnce {
                        let ack = match refused {
                            None => PubAck::new(publish.pkid, None),
                            Some((_, why)) => PubAck {
                                pkid: publish.pkid,
                                reason: PubAckReason::NotAuthorized,
                                properties: Some(PubAckProperties { reason_string: Some(why), user_properties: vec![] }),
                            },
                        };
                        send(&mut wr, Packet::PubAck(ack)).await;
                    }
                }
                Some(Packet::PubAck(ack)) => {
                    inflight.remove(&ack.pkid);
                }
                Some(Packet::PingReq(_)) => send(&mut wr, Packet::PingResp(rumqttc::v5::mqttbytes::v5::PingResp)).await,
                Some(Packet::Disconnect(_)) | None => break,
                Some(other) => panic!("the broker was sent {other:?}"),
            },
            Some(p) = outgoing.recv() => {
                let p = deliver(p, &mut inflight);
                send(&mut wr, Packet::Publish(p)).await;
            }
        }
    }
    // Away: what was not acknowledged is sent again next time, if the session is kept at all.
    let mut st = state.lock().unwrap();
    if let Some(session) = st.sessions.get_mut(&id) {
        session.online = None;
        let mut unacked: Vec<(u16, Publish)> = inflight.into_iter().collect();
        unacked.sort_by_key(|(k, _)| std::cmp::Reverse(*k));
        for (_, p) in unacked {
            session.waiting.push_front(p);
        }
        if session.expiry == 0 {
            st.sessions.remove(&id);
        }
    }
}

/// A device: rumqttc's MQTT 5 client, publishing with QoS 1 and waiting until the broker has every message.
async fn publish(port: u16, messages: &[(&str, &str, PublishProperties)]) {
    let (client, mut events) = AsyncClient::new(MqttOptions::new("device", "127.0.0.1", port), 100);
    for (topic, payload, properties) in messages {
        client
            .publish_with_properties(
                *topic,
                QoS::AtLeastOnce,
                false,
                payload.as_bytes().to_vec(),
                properties.clone(),
            )
            .await
            .unwrap();
    }
    let mut acked = 0;
    while acked < messages.len() {
        if let Event::Incoming(Packet::PubAck(_)) = events.poll().await.unwrap() {
            acked += 1;
        }
    }
    client.disconnect().await.unwrap();
    while events.poll().await.is_ok() {}
}

#[tokio::test(flavor = "multi_thread")]
async fn mqtt5_properties_become_headers_and_the_session_outlives_a_restart() {
    let (broker, addr) = broker().await;
    let (port, state) = mqtt5_broker().await;
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        let rt = tokio::runtime::Handle::current();
        openduct(&a, &["topic", "create", "plant"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plant.yaml");
        std::fs::write(
            &file,
            format!(
                "name: plant-in\nfrom:\n  mqtt:\n    url: mqtt://127.0.0.1:{port}\n    version: 5\n    topics: [plant/+/state]\n    client_id: plant-reader\n    session_expiry: 1h\nto:\n  topic: plant\n"
            ),
        )
        .unwrap();
        let subscribed = || {
            state.lock().unwrap().sessions.get("plant-reader").is_some_and(|s| !s.filters.is_empty() && s.online.is_some())
        };
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("reading mqtt mqtt://127.0.0.1:{port} plant/+/state (MQTT 5)"));
        wait_until("the subscription", subscribed);
        let properties = PublishProperties {
            content_type: Some("application/json".to_owned()),
            response_topic: Some("replies/press-1".to_owned()),
            correlation_data: Some(Bytes::from_static(b"r-17")),
            message_expiry_interval: Some(3600),
            user_properties: vec![("site".to_owned(), "north".to_owned()), ("line".to_owned(), "2".to_owned())],
            ..PublishProperties::default()
        };
        rt.block_on(publish(port, &[("plant/press-1/state", r#"{"on":true}"#, properties)]));
        let got = wait_for_values(&a, "plant", 1);
        let log = running.stop();
        assert_eq!(got.len(), 1, "{log}");
        let first: serde_json::Value = serde_json::from_str(&got[0]).unwrap();
        let headers = first["headers"].to_string();
        for want in [
            r#""mqtt-topic":"plant/press-1/state""#,
            r#""mqtt-content-type":"application/json""#,
            r#""mqtt-response-topic":"replies/press-1""#,
            r#""mqtt-correlation-data":"r-17""#,
            r#""site":"north""#,
            r#""line":"2""#,
        ] {
            assert!(headers.contains(want), "{want} in {headers}");
        }
        assert!(headers.contains("mqtt-message-expiry"), "{headers}");

        // Stopped: the broker keeps the session for its hour, and what arrives for it.
        wait_until("the session to be away", || !subscribed() && state.lock().unwrap().sessions.contains_key("plant-reader"));
        rt.block_on(publish(
            port,
            &[
                ("plant/press-2/state", r#"{"on":false}"#, PublishProperties::default()),
                ("plant/press-3/state", r#"{"on":true}"#, PublishProperties::default()),
            ],
        ));
        let running = Running::start(&a, &file);
        let got = wait_for_values(&a, "plant", 3);
        // Anything delivered twice would arrive now.
        std::thread::sleep(Duration::from_secs(1));
        let log = running.stop();
        let all = wait_for_values(&a, "plant", 3);
        assert_eq!(got.len(), 3, "{got:?}\n{log}");
        assert_eq!(all.len(), 3, "nothing twice: {all:?}");
        assert!(all[1].contains("press-2") && all[2].contains("press-3"), "{all:?}");
        let connects: Vec<Connect> =
            state.lock().unwrap().connects.iter().filter(|c| c.client_id == "plant-reader").cloned().collect();
        assert_eq!(connects.len(), 2);
        for c in &connects {
            assert!(!c.clean_start, "a persistent session");
            assert_eq!(c.properties.as_ref().and_then(|p| p.session_expiry_interval), Some(3600));
            assert_eq!(c.properties.as_ref().and_then(|p| p.max_packet_size), Some(16 * 1024 * 1024));
        }
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mqtt5_headers_go_out_as_user_properties_and_a_refused_message_is_set_aside() {
    let (broker, addr) = broker().await;
    let (port, state) = mqtt5_broker().await;
    state.lock().unwrap().refuse_publish = Some(("valves/locked/".to_owned(), "valve is locked".to_owned()));
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        let rt = tokio::runtime::Handle::current();
        for topic in ["commands", "commands-refused"] {
            openduct(&a, &["topic", "create", topic]);
        }
        // A valve's view: subscribed to every valve's commands, through rumqttc's MQTT 5 client.
        let heard: Arc<Mutex<Vec<Publish>>> = Arc::default();
        let mut options = MqttOptions::new("valves", "127.0.0.1", port);
        options.set_clean_start(true);
        let (client, mut events) = AsyncClient::new(options, 100);
        rt.block_on(client.subscribe("valves/+/set", QoS::AtLeastOnce)).unwrap();
        let h = Arc::clone(&heard);
        rt.spawn(async move {
            while let Ok(event) = events.poll().await {
                if let Event::Incoming(Packet::Publish(p)) = event {
                    h.lock().unwrap().push(p);
                }
            }
        });
        wait_until("the valves' subscription", || {
            state.lock().unwrap().sessions.get("valves").is_some_and(|s| !s.filters.is_empty())
        });

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("commands.yaml");
        std::fs::write(
            &file,
            format!(
                "name: commands-out\nfrom:\n  topic: commands\n  start: earliest\nto:\n  mqtt:\n    url: mqtt://127.0.0.1:{port}\n    version: 5\n    topic: \"valves/{{key}}/set\"\n    content_type: application/json\n    message_expiry: 5m\non_error:\n  topic: commands-refused\n"
            ),
        )
        .unwrap();
        openduct(&a, &["send", "commands", "--key", "valve-1", "--header", "site=north", "--header", "mqtt-correlation-data=c-1", r#"{"open":true}"#]);
        openduct(&a, &["send", "commands", "--key", "locked", r#"{"open":true}"#]);
        openduct(&a, &["send", "commands", "--key", "valve-2", "--header", "mqtt-content-type=text/plain", r#"{"open":false}"#]);
        let running = Running::start(&a, &file);
        let refused = wait_for_values(&a, "commands-refused", 1);
        let deadline = Instant::now() + Duration::from_secs(20);
        while heard.lock().unwrap().len() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let log = running.stop();
        let heard = heard.lock().unwrap().clone();
        assert_eq!(heard.len(), 2, "{heard:?}\n{refused:?}\n{log}");
        let one = heard[0].properties.clone().unwrap();
        assert_eq!(heard[0].topic, Bytes::from_static(b"valves/valve-1/set"));
        assert_eq!(heard[0].payload, Bytes::from_static(br#"{"open":true}"#));
        assert_eq!(one.user_properties, vec![("site".to_owned(), "north".to_owned())]);
        assert_eq!(one.content_type.as_deref(), Some("application/json"));
        assert_eq!(one.correlation_data, Some(Bytes::from_static(b"c-1")));
        assert_eq!(one.message_expiry_interval.map(|s| s <= 300 && s > 250), Some(true));
        let two = heard[1].properties.clone().unwrap();
        assert_eq!(two.content_type.as_deref(), Some("text/plain"), "a header wins over the setting");
        assert!(two.user_properties.is_empty());
        assert_eq!(refused.len(), 1, "{refused:?}\n{log}");
        assert!(
            refused[0].contains("the MQTT broker refused the message: not authorized (reason code 0x87): valve is locked"),
            "{}",
            refused[0]
        );
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn mqtt5_refusals_stop_the_pipeline_with_reasons_in_words() {
    let (broker, addr) = broker().await;
    let a = addr.clone();
    let rt = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "plant"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("plant.yaml");
        type Fault = fn(&mut State);
        let cases: [(&str, Fault, &str); 4] = [
            ("plant/#", |s| s.refuse_login = Some(ConnectReturnCode::BadUserNamePassword),
             "the MQTT broker refused the username or password (reason code 0x86)"),
            ("plant/#", |s| s.refuse_subscribe = Some("plant/#".to_owned()),
             "the MQTT broker refused the subscription to plant/#: not authorized (reason code 0x87): by the test's rules"),
            ("$share/line-1/plant/#", |s| s.no_shared_subscriptions = true,
             "the MQTT broker does not take shared subscriptions ($share/...)"),
            ("plant/#", |s| s.disconnect_after_subscribe = Some(DisconnectReasonCode::SessionTakenOver),
             "the MQTT broker ended the connection: session taken over (reason code 0x8e); another client connected with the same client_id"),
        ];
        for (filter, fault, reason) in cases {
            let (port, state) = rt.block_on(mqtt5_broker());
            fault(&mut state.lock().unwrap());
            std::fs::write(
                &file,
                format!("name: plant-in\nfrom:\n  mqtt:\n    url: mqtt://127.0.0.1:{port}\n    version: 5\n    topics: [\"{filter}\"]\nto:\n  topic: plant\n"),
            )
            .unwrap();
            let (ok, log) = Running::start(&a, &file).ended();
            assert!(!ok, "{reason}: {log}");
            assert!(log.contains(reason), "{reason}: {log}");
            assert_eq!(state.lock().unwrap().connects.len(), 1, "a refusal that lasts is not tried again: {reason}");
        }

        // Settings that cannot work are refused before anything starts.
        let bad = dir.path().join("bad.yaml");
        for (settings, reason) in [
            ("    topics: [plant/#]\n    session_expiry: 1h\n", "session_expiry: is for MQTT 5 only: add version: 5"),
            ("    version: 4.0\n    topics: [plant/#]\n", "is 3.1.1 (the default) or 5"),
            ("    version: 5\n    topics: [\"$share/a+b/plant\"]\n", "is not an MQTT topic filter"),
        ] {
            std::fs::write(&bad, format!("name: bad\nfrom:\n  mqtt:\n    url: mqtt://127.0.0.1:1883\n{settings}to:\n  topic: plant\n")).unwrap();
            let out = Command::new(OPENDUCT).args(["pipeline", "check", bad.to_str().unwrap()]).output().unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains(reason), "{reason}: {out:?}");
        }
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

/// A name no earlier run used: a real MQTT broker keeps sessions between runs.
fn run_name() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("t{:x}", nanos % (1 << 40))
}

/// A real MQTT broker's host and port, when `OPENDUCT_TEST_MQTT` names one (`cargo xtask services up` starts one).
fn real_mqtt() -> Option<(String, u16)> {
    let url = std::env::var("OPENDUCT_TEST_MQTT").ok()?;
    let (host, port) = url.trim_start_matches("mqtt://").split_once(':')?;
    Some((host.to_owned(), port.parse().ok()?))
}

#[tokio::test(flavor = "multi_thread")]
async fn mqtt5_against_a_real_broker_keeps_properties_and_the_session() {
    let Some((host, port)) = real_mqtt() else {
        eprintln!("skipped: OPENDUCT_TEST_MQTT is not set (cargo xtask services up)");
        return;
    };
    let (broker, addr) = broker().await;
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        let rt = tokio::runtime::Handle::current();
        let run = run_name();
        for topic in ["readings", "echo"] {
            openduct(&a, &["topic", "create", topic]);
        }
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("readings.yaml");
        std::fs::write(
            &file,
            format!(
                "name: readings-in\nfrom:\n  mqtt:\n    url: mqtt://{host}:{port}\n    version: 5\n    topics: [{run}/+/temperature]\n    client_id: openduct-test-{run}\n    session_expiry: 10m\nto:\n  topic: readings\n"
            ),
        )
        .unwrap();
        let device = |messages: Vec<(String, PublishProperties)>| {
            let host = host.clone();
            async move {
                let (client, mut events) = AsyncClient::new(MqttOptions::new(run_name(), host, port), 100);
                for (topic, properties) in &messages {
                    client
                        .publish_with_properties(topic.clone(), QoS::AtLeastOnce, false, br#"{"c":20.5}"#.to_vec(), properties.clone())
                        .await
                        .unwrap();
                }
                let mut acked = 0;
                while acked < messages.len() {
                    if let Event::Incoming(Packet::PubAck(_)) = events.poll().await.unwrap() {
                        acked += 1;
                    }
                }
                client.disconnect().await.unwrap();
                while events.poll().await.is_ok() {}
            }
        };
        let mut running = Running::start(&a, &file);
        running.wait_for_log("(MQTT 5)");
        std::thread::sleep(Duration::from_secs(1));
        let properties = PublishProperties {
            content_type: Some("application/json".to_owned()),
            user_properties: vec![("site".to_owned(), "north".to_owned())],
            ..PublishProperties::default()
        };
        rt.block_on(device(vec![(format!("{run}/boiler-1/temperature"), properties)]));
        let got = wait_for_values(&a, "readings", 1);
        let log = running.stop();
        assert_eq!(got.len(), 1, "{log}");
        assert!(got[0].contains(r#""site":"north""#) && got[0].contains(r#""mqtt-content-type":"application/json""#), "{}", got[0]);

        // Stopped: the MQTT broker keeps what arrives for the session, for its ten minutes.
        rt.block_on(device(vec![
            (format!("{run}/boiler-2/temperature"), PublishProperties::default()),
            (format!("{run}/boiler-3/temperature"), PublishProperties::default()),
        ]));
        let running = Running::start(&a, &file);
        let got = wait_for_values(&a, "readings", 3);
        std::thread::sleep(Duration::from_secs(2));
        let log = running.stop();
        let all = wait_for_values(&a, "readings", 3);
        assert_eq!(got.len(), 3, "{got:?}\n{log}");
        assert_eq!(all.len(), 3, "nothing twice: {all:?}");

        // Writing: headers arrive as user properties, through the real MQTT broker.
        let heard: Arc<Mutex<Vec<Publish>>> = Arc::default();
        let (client, mut events) = AsyncClient::new(MqttOptions::new(run_name(), host.clone(), port), 100);
        rt.block_on(client.subscribe(format!("{run}/echo"), QoS::AtLeastOnce)).unwrap();
        let h = Arc::clone(&heard);
        rt.spawn(async move {
            while let Ok(event) = events.poll().await {
                if let Event::Incoming(Packet::Publish(p)) = event {
                    h.lock().unwrap().push(p);
                }
            }
        });
        std::thread::sleep(Duration::from_millis(500));
        let out = dir.path().join("echo.yaml");
        std::fs::write(
            &out,
            format!("name: echo-out\nfrom:\n  topic: echo\n  start: earliest\nto:\n  mqtt:\n    url: mqtt://{host}:{port}\n    version: 5\n    topic: {run}/echo\n"),
        )
        .unwrap();
        openduct(&a, &["send", "echo", "--header", "line=7", r#"{"ok":true}"#]);
        let running = Running::start(&a, &out);
        let deadline = Instant::now() + Duration::from_secs(20);
        while heard.lock().unwrap().is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        let log = running.stop();
        let heard = heard.lock().unwrap().clone();
        assert_eq!(heard.len(), 1, "{log}");
        let user = heard[0].properties.clone().unwrap().user_properties;
        assert_eq!(user, vec![("line".to_owned(), "7".to_owned())]);
    })
    .await
    .unwrap();
    broker.shutdown().await;
}
