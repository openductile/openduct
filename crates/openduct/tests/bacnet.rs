// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The bacnet connector as a person runs it, against a BACnet/IP device in this process: a UDP socket that answers
//! ReadProperty, ReadPropertyMultiple and WriteProperty from a table of values written out byte by byte, with a
//! reader of its own. It can stand behind a router (answering only for its network and address), refuse
//! ReadPropertyMultiple, refuse to answer more than a few properties at once, and refuse writes to an object.

#![cfg(feature = "pipelines")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::net::UdpSocket;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::MemoryStore;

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

fn wait_for_values(addr: &str, topic: &str, want: usize) -> Vec<serde_json::Value> {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let lines: Vec<serde_json::Value> = openduct(addr, &["read", topic, "--format", "json"])
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        if lines.len() >= want || Instant::now() > deadline {
            return lines;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

// ------------------------------------------------------------------------------------------- the device

/// Object types, as numbers.
const ANALOG_INPUT: u16 = 0;
const ANALOG_VALUE: u16 = 2;
const BINARY_OUTPUT: u16 = 4;
const BINARY_VALUE: u16 = 5;
const DEVICE: u16 = 8;
const MULTI_STATE_VALUE: u16 = 19;
const INTEGER_VALUE: u16 = 45;
/// Properties.
const PRESENT_VALUE: u32 = 85;
const STATUS_FLAGS: u32 = 111;
const OBJECT_NAME: u32 = 77;
const OUT_OF_SERVICE: u32 = 81;
const OBJECT_IDENTIFIER: u32 = 75;

/// A write the device took: object type and instance, property, the value's bytes, and the priority.
type Written = (u16, u32, u32, Vec<u8>, Option<u8>);

#[derive(Default)]
struct Device {
    instance: u32,
    /// Each value as the device sends it: application tag and data.
    values: HashMap<(u16, u32, u32), Vec<u8>>,
    /// Whether it takes ReadPropertyMultiple.
    multiple: bool,
    /// The most properties it answers in one ReadPropertyMultiple before aborting (as an answer too long).
    most: usize,
    /// It answers only for this network and address, behind a router.
    route: Option<(u16, Vec<u8>)>,
    /// Objects it refuses writes to.
    locked: Vec<(u16, u32)>,
    /// Services asked for, in order.
    asked: Vec<u8>,
    /// Writes taken: object, property, value bytes, priority.
    writes: Vec<Written>,
}

/// An object identifier's four bytes.
fn oid(kind: u16, instance: u32) -> [u8; 4] {
    ((u32::from(kind) << 22) | instance).to_be_bytes()
}

/// A small reader for what the device is sent.
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> u8 {
        self.at += 1;
        self.b[self.at - 1]
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.at).copied()
    }

    fn take(&mut self, n: usize) -> &'a [u8] {
        self.at += n;
        &self.b[self.at - n..self.at]
    }

    /// A context-tagged unsigned number with tag `n`, if it comes next.
    fn context(&mut self, n: u8) -> Option<u32> {
        let t = self.peek()?;
        if t >> 4 != n || t & 0x08 == 0 || t & 0x07 > 4 {
            return None;
        }
        self.at += 1;
        let data = self.take(usize::from(t & 0x07));
        Some(data.iter().fold(0u32, |v, b| (v << 8) | u32::from(*b)))
    }

    fn object(&mut self) -> (u16, u32) {
        assert_eq!(self.byte(), 0x0c, "an object identifier, context tag 0");
        let v = u32::from_be_bytes(self.take(4).try_into().unwrap());
        ((v >> 22) as u16, v & 0x3f_ffff)
    }
}

fn property_tag(n: u8, property: u32) -> Vec<u8> {
    if property < 256 {
        vec![(n << 4) | 0x09, property as u8]
    } else {
        vec![(n << 4) | 0x0a, (property >> 8) as u8, property as u8]
    }
}

impl Device {
    fn value(&self, object: (u16, u32), property: u32) -> Result<Vec<u8>, (u8, u8)> {
        if object == (DEVICE, 4_194_303) && property == OBJECT_IDENTIFIER {
            let mut v = vec![0xc4];
            v.extend_from_slice(&oid(DEVICE, self.instance));
            return Ok(v);
        }
        if !self.values.keys().any(|(k, i, _)| (*k, *i) == object) {
            return Err((1, 31)); // object, unknown-object
        }
        self.values
            .get(&(object.0, object.1, property))
            .cloned()
            .ok_or((2, 32)) // property, unknown-property
    }

    /// The answer to one APDU.
    fn answer(&mut self, apdu: &[u8]) -> Vec<u8> {
        let mut r = Reader { b: apdu, at: 0 };
        assert_eq!(r.byte() >> 4, 0, "a confirmed request");
        r.byte();
        let invoke = r.byte();
        let service = r.byte();
        self.asked.push(service);
        match service {
            12 => {
                let object = r.object();
                let property = r.context(1).unwrap();
                match self.value(object, property) {
                    Ok(v) => {
                        let mut out = vec![0x30, invoke, 12, 0x0c];
                        out.extend_from_slice(&oid(object.0, object.1));
                        out.extend(property_tag(1, property));
                        out.push(0x3e);
                        out.extend(v);
                        out.push(0x3f);
                        out
                    }
                    Err((class, code)) => vec![0x50, invoke, 12, 0x91, class, 0x91, code],
                }
            }
            14 if !self.multiple => vec![0x60, invoke, 9], // reject: unrecognized-service
            14 => {
                let mut specs = Vec::new();
                while r.peek().is_some() {
                    let object = r.object();
                    assert_eq!(r.byte(), 0x1e);
                    let mut props = Vec::new();
                    while r.peek() != Some(0x1f) {
                        props.push(r.context(0).unwrap());
                    }
                    r.byte();
                    specs.push((object, props));
                }
                if specs.iter().map(|(_, p)| p.len()).sum::<usize>() > self.most {
                    return vec![0x71, invoke, 4]; // abort: segmentation-not-supported
                }
                let mut out = vec![0x30, invoke, 14];
                for (object, props) in specs {
                    out.push(0x0c);
                    out.extend_from_slice(&oid(object.0, object.1));
                    out.push(0x1e);
                    for p in props {
                        out.extend(property_tag(2, p));
                        match self.value(object, p) {
                            Ok(v) => {
                                out.push(0x4e);
                                out.extend(v);
                                out.push(0x4f);
                            }
                            Err((class, code)) => out.extend([0x5e, 0x91, class, 0x91, code, 0x5f]),
                        }
                    }
                    out.push(0x1f);
                }
                out
            }
            15 => {
                let object = r.object();
                let property = r.context(1).unwrap();
                assert_eq!(r.byte(), 0x3e);
                let start = r.at;
                let tag = r.byte();
                let len = match tag & 0x07 {
                    _ if tag >> 4 <= 1 => 0,
                    5 => usize::from(r.byte()),
                    n => usize::from(n),
                };
                r.take(len);
                let value = apdu[start..r.at].to_vec();
                assert_eq!(r.byte(), 0x3f);
                let priority = r.context(4).map(|p| p as u8);
                if self.locked.contains(&object) {
                    return vec![0x50, invoke, 15, 0x91, 2, 0x91, 40]; // property, write-access-denied
                }
                self.writes
                    .push((object.0, object.1, property, value.clone(), priority));
                self.values.insert((object.0, object.1, property), value);
                vec![0x20, invoke, 15]
            }
            other => panic!("the device was asked for service {other}"),
        }
    }
}

/// The device on a UDP port of 127.0.0.1: its port, and its state to look at and change.
fn device(d: Device) -> (u16, Arc<Mutex<Device>>) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    let state = Arc::new(Mutex::new(d));
    let shared = Arc::clone(&state);
    std::thread::spawn(move || {
        let mut buf = [0u8; 1500];
        while let Ok((n, from)) = socket.recv_from(&mut buf) {
            let dg = &buf[..n];
            assert_eq!(&dg[..2], [0x81, 0x0a], "Original-Unicast-NPDU");
            assert_eq!(usize::from(u16::from_be_bytes([dg[2], dg[3]])), n);
            assert_eq!(dg[4], 0x01, "NPDU version 1");
            let control = dg[5];
            let mut at = 6;
            let mut to = None;
            if control & 0x20 != 0 {
                let net = u16::from_be_bytes([dg[at], dg[at + 1]]);
                let len = usize::from(dg[at + 2]);
                to = Some((net, dg[at + 3..at + 3 + len].to_vec()));
                at += 3 + len + 1; // and the hop count
            }
            let mut d = shared.lock().unwrap();
            if to != d.route {
                continue; // not for this device
            }
            let apdu = d.answer(&dg[at..]);
            let mut npdu = vec![0x01, 0x00];
            if let Some((net, address)) = &d.route {
                npdu[1] = 0x08;
                npdu.extend_from_slice(&net.to_be_bytes());
                npdu.push(address.len() as u8);
                npdu.extend_from_slice(address);
            }
            let len = (4 + npdu.len() + apdu.len()) as u16;
            let mut out = vec![0x81, 0x0a];
            out.extend_from_slice(&len.to_be_bytes());
            out.extend(npdu);
            out.extend(apdu);
            socket.send_to(&out, from).unwrap();
        }
    });
    (port, state)
}

fn air_handler() -> Device {
    let mut values = HashMap::new();
    // 21.5 as a real; status flags in-alarm=0, fault=1, overridden=0, out-of-service=0; a name.
    values.insert(
        (ANALOG_INPUT, 1, PRESENT_VALUE),
        vec![0x44, 0x41, 0xac, 0x00, 0x00],
    );
    values.insert((ANALOG_INPUT, 1, STATUS_FLAGS), vec![0x82, 0x04, 0x40]);
    let mut name = vec![0x75, 0x0b, 0x00];
    name.extend_from_slice(b"Supply air");
    values.insert((ANALOG_INPUT, 1, OBJECT_NAME), name);
    values.insert((BINARY_OUTPUT, 2, PRESENT_VALUE), vec![0x91, 0x01]);
    values.insert((MULTI_STATE_VALUE, 1, PRESENT_VALUE), vec![0x21, 0x03]);
    values.insert((INTEGER_VALUE, 1, PRESENT_VALUE), vec![0x31, 0xfb]);
    values.insert((BINARY_VALUE, 1, OUT_OF_SERVICE), vec![0x10]);
    values.insert(
        (ANALOG_VALUE, 3, PRESENT_VALUE),
        vec![0x44, 0x41, 0xa0, 0x00, 0x00],
    );
    values.insert(
        (ANALOG_VALUE, 4, PRESENT_VALUE),
        vec![0x44, 0x00, 0x00, 0x00, 0x00],
    );
    Device {
        instance: 1201,
        values,
        multiple: true,
        most: 3,
        ..Device::default()
    }
}

const READ: &str = "    read:
      supply_temp: { object: analog-input:1 }
      flags: { object: analog-input:1, property: status-flags }
      name: { object: analog-input:1, property: object-name }
      fan: { object: binary-output:2 }
      mode: { object: multi-state-value:1 }
      offset: { object: integer-value:1 }
      bypass: { object: binary-value:1, property: out_of_service }
      setpoint: { object: analog-value:3 }
";

const VALUES: &str = r#"{"supply_temp":21.5,"flags":[false,true,false,false],"name":"Supply air","fan":1,"mode":3,"offset":-5,"bypass":false,"setpoint":20.0}"#;

#[tokio::test(flavor = "multi_thread")]
async fn properties_are_read_together_and_in_fewer_at_a_time_when_answers_would_not_fit() {
    let (broker, addr) = broker().await;
    let (port, state) = device(air_handler());
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "ahu"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ahu.yaml");
        std::fs::write(
            &file,
            format!(
                "name: ahu-in\nfrom:\n  bacnet:\n    url: bacnet://127.0.0.1:{port}\n    device_instance: 1201\n    every: 200ms\n{READ}to:\n  topic: ahu\n"
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("bacnet://127.0.0.1:{port} device 1201, 8 values every 200ms"));
        let got = wait_for_values(&a, "ahu", 2);
        let log = running.stop();
        assert!(got.len() >= 2, "{log}");
        assert_eq!(got[0]["value"], VALUES, "{log}");
        assert_eq!(got[0]["key"], format!("127.0.0.1:{port}/1201"));
        assert_eq!(got[0]["headers"]["bacnet-device"], format!("127.0.0.1:{port}/1201"));
        // The device's identity first; then 8 at once, refused; 4, refused; and then 2 at a time.
        let asked = state.lock().unwrap().asked.clone();
        assert_eq!(asked[..7], [12, 14, 14, 14, 14, 14, 14], "{asked:?}");
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_behind_a_router_without_read_property_multiple_is_read_one_property_at_a_time() {
    let (broker, addr) = broker().await;
    let (port, state) = device(Device {
        multiple: false,
        route: Some((5, vec![12])),
        ..air_handler()
    });
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "ahu"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ahu.yaml");
        std::fs::write(
            &file,
            format!(
                "name: ahu-in\nfrom:\n  bacnet:\n    url: bacnet://127.0.0.1:{port}\n    network: 5\n    address: 12\n    device: ahu-1\n    every: 200ms\n    changes_only: true\n{READ}to:\n  topic: ahu\n"
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log("does not take ReadPropertyMultiple");
        let got = wait_for_values(&a, "ahu", 1);
        // Unchanged values are not written again; a change is.
        std::thread::sleep(Duration::from_millis(600));
        state
            .lock()
            .unwrap()
            .values
            .insert((ANALOG_INPUT, 1, PRESENT_VALUE), vec![0x44, 0x41, 0xb0, 0x00, 0x00]);
        let changed = wait_for_values(&a, "ahu", 2);
        let log = running.stop();
        assert_eq!(got[0]["value"], VALUES, "{log}");
        assert_eq!(got[0]["key"], "ahu-1");
        assert_eq!(changed.len(), 2, "{log}");
        assert!(changed[1]["value"].as_str().unwrap().starts_with(r#"{"supply_temp":22.0,"#));
        let asked = state.lock().unwrap().asked.clone();
        assert_eq!(asked[..2], [14, 12], "{asked:?}");
        assert!(!asked[2..].contains(&14), "{asked:?}");
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_object_the_device_does_not_have_or_another_device_stops_the_pipeline_saying_why() {
    let (broker, addr) = broker().await;
    let (port, _state) = device(air_handler());
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "ahu"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ahu.yaml");
        for (settings, reason) in [
            (
                "    read:\n      t: { object: analog-input:99 }\n".to_owned(),
                "the device refused reading analog-input:99 present-value: unknown object (object error)".to_owned(),
            ),
            (
                "    device_instance: 1202\n    read:\n      t: { object: analog-input:1 }\n".to_owned(),
                format!("the device at 127.0.0.1:{port} is device:1201, not device:1202: is url right?"),
            ),
        ] {
            std::fs::write(
                &file,
                format!("name: ahu-in\nfrom:\n  bacnet:\n    url: bacnet://127.0.0.1:{port}\n{settings}to:\n  topic: ahu\n"),
            )
            .unwrap();
            let (ok, log) = Running::start(&a, &file).ended();
            assert!(!ok);
            assert!(log.contains(&reason), "{reason}: {log}");
        }
        // Settings that cannot work are refused before anything starts.
        for (settings, reason) in [
            ("    read:\n      t: { object: analog_inptu:1 }\n", "is an object type and instance number"),
            ("    read:\n      t: { object: analog-input:1, property: all }\n", "is a property such as present-value"),
            ("    network: 5\n    read:\n      t: { object: analog-input:1 }\n", "address: is required with network"),
        ] {
            std::fs::write(
                &file,
                format!("name: bad\nfrom:\n  bacnet:\n    url: bacnet://127.0.0.1:{port}\n{settings}to:\n  topic: ahu\n"),
            )
            .unwrap();
            let out = Command::new(OPENDUCT).args(["pipeline", "check", file.to_str().unwrap()]).output().unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains(reason), "{reason}: {out:?}");
        }
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_write_only_the_properties_write_names_and_a_refused_one_is_set_aside() {
    let (broker, addr) = broker().await;
    let mut d = air_handler();
    d.locked.push((ANALOG_VALUE, 4));
    let (port, state) = device(d);
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        for topic in ["commands", "commands-refused"] {
            openduct(&a, &["topic", "create", topic]);
        }
        openduct(
            &a,
            &[
                "send",
                "commands",
                r#"{"setpoint":22.5,"fan":"active"}"#,
                r#"{"setpoint":null}"#,
                r#"{"valve":1}"#,
                r#"{"locked":5}"#,
            ],
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("hvac.yaml");
        std::fs::write(
            &file,
            format!(
                "name: hvac-out\nfrom:\n  topic: commands\n  start: earliest\nto:\n  bacnet:\n    url: bacnet://127.0.0.1:{port}\n    device_instance: 1201\n    write:\n      setpoint: {{ object: analog-value:3, priority: 8 }}\n      fan: {{ object: binary-output:2, priority: 8 }}\n      locked: {{ object: analog-value:4, priority: 8 }}\non_error:\n  topic: commands-refused\n"
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("bacnet://127.0.0.1:{port} device 1201, writing 3 properties"));
        let refused = wait_for_values(&a, "commands-refused", 2);
        let log = running.stop();
        let reasons: Vec<&str> = refused.iter().map(|m| m["headers"]["openduct-error"].as_str().unwrap()).collect();
        assert_eq!(
            reasons,
            [
                "the message has \"valve\", which write: does not name",
                "locked: the device refused writing analog-value:4 present-value: write access denied (property error)",
            ],
            "{log}"
        );
        let writes = state.lock().unwrap().writes.clone();
        assert_eq!(
            writes,
            [
                (ANALOG_VALUE, 3, PRESENT_VALUE, vec![0x44, 0x41, 0xb4, 0x00, 0x00], Some(8)),
                (BINARY_OUTPUT, 2, PRESENT_VALUE, vec![0x91, 0x01], Some(8)),
                (ANALOG_VALUE, 3, PRESENT_VALUE, vec![0x00], Some(8)),
            ]
        );
    })
    .await
    .unwrap();
    broker.shutdown().await;
}
