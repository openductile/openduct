// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The ros2 connector as a person runs it, against a stand-in for rosbridge in this process: a WebSocket server of
//! the test's own that speaks rosbridge's protocol (version 2) - it takes subscribe, advertise, publish and
//! unadvertise, sends the messages of the topics subscribed to, and can drop the connection. It can also refuse a
//! type with a `status` message, as the protocol's first description had servers do; rosbridge for ROS 2 only
//! logs such a failure on its side.

#![cfg(feature = "pipelines")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use base64::Engine as _;
use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::MemoryStore;
use serde_json::{Value, json};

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

    fn wait_for_log(&mut self, text: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if self.seen.iter().any(|l| l.contains(text)) {
                return;
            }
            if let Ok(line) = self.log.recv_timeout(Duration::from_millis(100)) {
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

fn wait_for_values(addr: &str, topic: &str, want: usize) -> Vec<Value> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let lines: Vec<Value> = openduct(addr, &["read", topic, "--format", "json"])
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        if lines.len() >= want || Instant::now() > deadline {
            return lines;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// --------------------------------------------------------------------------------------------- the stand-in

#[derive(Default)]
struct Rosbridge {
    /// What each topic sends when subscribed to, by connection: `{n}` in a message is the connection's number.
    script: HashMap<String, Vec<String>>,
    /// Types it refuses, with a `status` message at level error.
    unknown: Vec<String>,
    /// Close the first connection once its messages are sent.
    drop_first: bool,
    /// Every operation received, with the connection's number.
    ops: Vec<(usize, Value)>,
    connections: usize,
}

fn send(stream: &mut TcpStream, opcode: u8, payload: &[u8]) {
    let mut out = vec![0x80 | opcode];
    match payload.len() {
        n if n < 126 => out.push(n as u8),
        n if n < 65_536 => {
            out.push(126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(payload);
    let _ = stream.write_all(&out);
}

/// A client's text message; `None` once it closes.
fn receive(reader: &mut impl Read) -> Option<Value> {
    loop {
        let mut head = [0u8; 2];
        reader.read_exact(&mut head).ok()?;
        assert!(head[1] & 0x80 != 0, "a client's frames are masked");
        let len = match head[1] & 0x7f {
            126 => {
                let mut b = [0u8; 2];
                reader.read_exact(&mut b).ok()?;
                usize::from(u16::from_be_bytes(b))
            }
            127 => {
                let mut b = [0u8; 8];
                reader.read_exact(&mut b).ok()?;
                u64::from_be_bytes(b) as usize
            }
            n => usize::from(n),
        };
        let mut mask = [0u8; 4];
        reader.read_exact(&mut mask).ok()?;
        let mut payload = vec![0u8; len];
        reader.read_exact(&mut payload).ok()?;
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i % 4];
        }
        match head[0] & 0x0f {
            1 => return serde_json::from_slice(&payload).ok(),
            8 => return None,
            _ => {}
        }
    }
}

fn serve(stream: TcpStream, state: &Arc<Mutex<Rosbridge>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut stream = stream;
    let mut key = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("sec-websocket-key")
        {
            key = value.trim().to_owned();
        }
        if line == "\r\n" {
            break;
        }
    }
    let digest = ring::digest::digest(
        &ring::digest::SHA1_FOR_LEGACY_USE_ONLY,
        format!("{key}258EAFA5-E914-47DA-95CA-C5AB0DC85B11").as_bytes(),
    );
    let accept = base64::engine::general_purpose::STANDARD.encode(digest.as_ref());
    let _ = write!(
        stream,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    let n = {
        let mut s = state.lock().unwrap();
        s.connections += 1;
        s.connections
    };
    while let Some(op) = receive(&mut reader) {
        let mut s = state.lock().unwrap();
        s.ops.push((n, op.clone()));
        if op["op"] == "subscribe" || op["op"] == "advertise" {
            let kind = op["type"].as_str().unwrap_or_default().to_owned();
            if s.unknown.contains(&kind) {
                let status = json!({ "op": "status", "level": "error", "id": op["id"],
                    "msg": format!("Unable to import msg class {kind}") });
                send(&mut stream, 1, status.to_string().as_bytes());
                continue;
            }
        }
        if op["op"] == "subscribe" {
            let topic = op["topic"].as_str().unwrap().to_owned();
            for msg in s.script.get(&topic).cloned().unwrap_or_default() {
                let msg = msg.replace("{n}", &n.to_string());
                let publish = format!(r#"{{"op":"publish","topic":"{topic}","msg":{msg}}}"#);
                send(&mut stream, 1, publish.as_bytes());
            }
            if s.drop_first && n == 1 && op["topic"] == "/odom" {
                send(&mut stream, 8, &[0x03, 0xe8]);
                return;
            }
        }
    }
}

fn rosbridge(state: Rosbridge) -> (u16, Arc<Mutex<Rosbridge>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(state));
    let shared = Arc::clone(&state);
    std::thread::spawn(move || {
        for stream in listener.incoming().map_while(Result::ok) {
            let state = Arc::clone(&shared);
            std::thread::spawn(move || serve(stream, &state));
        }
    });
    (port, state)
}

#[tokio::test(flavor = "multi_thread")]
async fn topics_subscribed_to_become_messages_and_a_lost_connection_is_made_again() {
    let (broker, addr) = broker().await;
    let mut script = HashMap::new();
    script.insert(
        "/battery_state".to_owned(),
        vec![r#"{"voltage":24.1,"percentage":0.82,"power_supply_status":2}"#.to_owned()],
    );
    script.insert(
        "/odom".to_owned(),
        vec![
            r#"{"header":{"frame_id":"odom","seq":{n}},"pose":{"pose":{"position":{"x":1.5,"y":-0.25}}}}"#
                .to_owned(),
            // Longer than max_message: dropped, and said so.
            format!(r#"{{"data":"{}"}}"#, "x".repeat(5_000)),
        ],
    );
    let (port, state) = rosbridge(Rosbridge {
        script,
        drop_first: true,
        ..Rosbridge::default()
    });
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "robot"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("robot.yaml");
        std::fs::write(
            &file,
            format!(
                "name: robot-in\nfrom:\n  ros2:\n    url: ws://127.0.0.1:{port}\n    topics:\n      /battery_state: sensor_msgs/msg/BatteryState\n      /odom: nav_msgs/msg/Odometry\n    throttle: 250ms\n    max_message: 4096\nto:\n  topic: robot\n"
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("ros2 ws://127.0.0.1:{port}, topics /battery_state, /odom"));
        // Two from the first connection, two from the second, after it was dropped.
        let got = wait_for_values(&a, "robot", 4);
        let log = running.stop();
        assert_eq!(got.len(), 4, "{log}");
        assert_eq!(got[0]["key"], "/battery_state");
        assert_eq!(got[0]["headers"]["ros2-type"], "sensor_msgs/msg/BatteryState");
        assert_eq!(got[0]["value"], r#"{"voltage":24.1,"percentage":0.82,"power_supply_status":2}"#);
        assert_eq!(got[1]["headers"]["ros2-topic"], "/odom");
        assert_eq!(
            got[1]["value"],
            r#"{"header":{"frame_id":"odom","seq":1},"pose":{"pose":{"position":{"x":1.5,"y":-0.25}}}}"#
        );
        assert!(got[3]["value"].as_str().unwrap().contains(r#""seq":2"#), "{got:?}");
        assert!(log.contains("a ROS 2 message longer than max_message was dropped"), "{log}");
        assert!(log.contains("the connection to rosbridge was lost"), "{log}");
        let ops = state.lock().unwrap().ops.clone();
        let subscribes: Vec<&Value> = ops.iter().filter(|(n, _)| *n == 1).map(|(_, op)| op).collect();
        assert_eq!(
            *subscribes[0],
            json!({ "op": "subscribe", "id": "openduct:subscribe:/battery_state", "topic": "/battery_state",
                "type": "sensor_msgs/msg/BatteryState", "throttle_rate": 250 })
        );
        assert!(ops.iter().any(|(n, op)| *n == 2 && op["topic"] == "/odom"), "{ops:?}");
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subscription_refused_with_a_status_error_stops_the_pipeline_and_so_does_no_rosbridge() {
    let (broker, addr) = broker().await;
    let (port, _state) = rosbridge(Rosbridge {
        unknown: vec!["nav_msgs/msg/Odometree".to_owned()],
        ..Rosbridge::default()
    });
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "robot"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("robot.yaml");
        std::fs::write(
            &file,
            format!("name: robot-in\nfrom:\n  ros2:\n    url: ws://127.0.0.1:{port}\n    topics:\n      /odom: nav_msgs/msg/Odometree\nto:\n  topic: robot\n"),
        )
        .unwrap();
        let (ok, log) = Running::start(&a, &file).ended();
        assert!(!ok);
        assert!(
            log.contains("rosbridge refused the subscription to /odom: Unable to import msg class nav_msgs/msg/Odometree"),
            "{log}"
        );
        // Nothing listening: the reason, at once.
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        std::fs::write(
            &file,
            format!("name: robot-in\nfrom:\n  ros2:\n    url: ws://127.0.0.1:{port}\n    topics:\n      /odom: nav_msgs/msg/Odometry\nto:\n  topic: robot\n"),
        )
        .unwrap();
        let (ok, log) = Running::start(&a, &file).ended();
        assert!(!ok);
        assert!(log.contains(&format!("rosbridge at ws://127.0.0.1:{port} cannot be reached")), "{log}");
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_are_published_on_the_topic_advertised_and_one_that_is_not_an_object_is_set_aside() {
    let (broker, addr) = broker().await;
    let (port, state) = rosbridge(Rosbridge::default());
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        for topic in ["moves", "moves-refused"] {
            openduct(&a, &["topic", "create", topic]);
        }
        openduct(
            &a,
            &[
                "send",
                "moves",
                r#"{"linear":{"x":0.5,"y":0,"z":0},"angular":{"x":0,"y":0,"z":0.1}}"#,
                "[0.5, 0.1]",
                r#"{"linear":{"x":0,"y":0,"z":0},"angular":{"x":0,"y":0,"z":0}}"#,
            ],
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("moves.yaml");
        std::fs::write(
            &file,
            format!(
                "name: moves-out\nfrom:\n  topic: moves\n  start: earliest\nto:\n  ros2:\n    url: ws://127.0.0.1:{port}\n    topic: /cmd_vel\n    type: geometry_msgs/msg/Twist\non_error:\n  topic: moves-refused\n"
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("ws://127.0.0.1:{port}, topic /cmd_vel (geometry_msgs/msg/Twist)"));
        let refused = wait_for_values(&a, "moves-refused", 1);
        let deadline = Instant::now() + Duration::from_secs(10);
        while state.lock().unwrap().ops.len() < 3 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
        let log = running.stop();
        std::thread::sleep(Duration::from_millis(200));
        let ops: Vec<Value> = state.lock().unwrap().ops.iter().map(|(_, op)| op.clone()).collect();
        assert_eq!(
            ops[0],
            json!({ "op": "advertise", "id": "openduct:advertise:/cmd_vel", "topic": "/cmd_vel",
                "type": "geometry_msgs/msg/Twist" }),
            "{log}"
        );
        assert_eq!(ops[1]["op"], "publish");
        assert_eq!(ops[1]["topic"], "/cmd_vel");
        assert_eq!(ops[1]["msg"]["linear"]["x"], 0.5);
        assert_eq!(ops[2]["msg"]["angular"]["z"], 0);
        assert_eq!(ops[3], json!({ "op": "unadvertise", "topic": "/cmd_vel" }), "{ops:?}");
        assert_eq!(
            refused[0]["headers"]["openduct-error"],
            "the message is not a JSON object with the fields of geometry_msgs/msg/Twist"
        );
    })
    .await
    .unwrap();
    broker.shutdown().await;
}
