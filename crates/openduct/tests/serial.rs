// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The serial connector, and the modbus connector over a serial line (Modbus RTU), as a person runs them. A
//! pseudo-terminal pair stands in for the cable: the pipeline opens one end as its serial port, and the test is the
//! device on the other. The Modbus RTU device is tokio-modbus's RTU server, an implementation independent of
//! OpenDuct's, with the pseudo-terminal's bytes relayed to it.

#![cfg(all(feature = "pipelines", unix))]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::MemoryStore;
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use tokio_modbus::server::rtu_over_tcp::{Server, accept_tcp_connection};
use tokio_modbus::{ExceptionCode, Request, Response};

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

/// A pseudo-terminal pair: the device's end, which the test reads and writes, and the path of the port the
/// pipeline opens.
struct Pty {
    device: File,
    path: String,
}

fn pty() -> Pty {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let path = ptsname(&master, Vec::new()).unwrap().into_string().unwrap();
    Pty {
        device: File::from(master),
        path,
    }
}

/// What the device's end reads until `want` bytes have come, or a few seconds have passed.
fn read_device(device: &mut File, want: usize) -> Vec<u8> {
    let (tx, rx) = mpsc::channel();
    let mut device = device.try_clone().unwrap();
    std::thread::spawn(move || {
        let mut buf = [0u8; 256];
        while let Ok(n) = device.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut got = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while got.len() < want && Instant::now() < deadline {
        if let Ok(bytes) = rx.recv_timeout(Duration::from_millis(100)) {
            got.extend(bytes);
        }
    }
    got
}

#[tokio::test(flavor = "multi_thread")]
async fn lines_from_a_device_become_messages_and_a_line_too_long_is_dropped() {
    let (broker, addr) = broker().await;
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "weights"]);
        let mut scale = pty();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("scale.yaml");
        std::fs::write(
            &file,
            format!(
                "name: scale-in\nfrom:\n  serial:\n    port: {}\n    baud: 9600\n    delimiter: \"\\r\\n\"\n    max_frame: 32\n    device: scale-1\n  format: text\nto:\n  topic: weights\n",
                scale.path
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("reading serial {} 9600 8N1, lines ending \\r\\n", scale.path));
        scale.device.write_all(b"W=12.5\r\nW=").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        scale.device.write_all(b"12.7\r\n").unwrap();
        scale.device.write_all(&[b'x'; 100]).unwrap();
        scale.device.write_all(b"\r\nW=13.0\r\n").unwrap();
        let got = wait_for_values(&a, "weights", 3);
        let log = running.stop();
        let values: Vec<&str> = got.iter().map(|m| m["value"].as_str().unwrap()).collect();
        assert_eq!(values, ["W=12.5", "W=12.7", "W=13.0"], "{log}");
        assert_eq!(got[0]["key"], "scale-1");
        assert_eq!(got[0]["headers"]["serial-port"], scale.path.as_str());
        assert!(log.contains("a frame longer than max_frame was dropped"), "{log}");
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn binary_frames_told_apart_by_a_quiet_gap_arrive_in_hex() {
    let (broker, addr) = broker().await;
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "frames"]);
        let mut meter = pty();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meter.yaml");
        std::fs::write(
            &file,
            format!(
                "name: meter-in\nfrom:\n  serial:\n    port: {}\n    baud: 115200\n    parity: even\n    framing: gap\n    gap: 50ms\n    encoding: hex\n  format: text\nto:\n  topic: frames\n",
                meter.path
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log("frames ending with 50ms quiet");
        meter.device.write_all(&[0x02, 0x10]).unwrap();
        meter.device.write_all(&[0xff]).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        meter.device.write_all(&[0x03, 0x00]).unwrap();
        let got = wait_for_values(&a, "frames", 2);
        let log = running.stop();
        let values: Vec<&str> = got.iter().map(|m| m["value"].as_str().unwrap()).collect();
        assert_eq!(values, ["0210ff", "0300"], "{log}");
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn messages_are_written_to_a_device_and_one_that_cannot_be_is_set_aside() {
    let (broker, addr) = broker().await;
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        for topic in ["display", "valves", "valves-refused"] {
            openduct(&a, &["topic", "create", topic]);
        }
        let dir = tempfile::tempdir().unwrap();

        // Lines of text, each followed by the delimiter.
        let mut display = pty();
        let file = dir.path().join("display.yaml");
        std::fs::write(
            &file,
            format!(
                "name: display-out\nfrom:\n  topic: display\n  start: earliest\n  format: text\nto:\n  serial:\n    port: {}\n    delimiter: \"\\r\\n\"\n",
                display.path
            ),
        )
        .unwrap();
        openduct(&a, &["send", "display", "LINE 1 READY", "LINE 2 STOP"]);
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("writing to serial {}", display.path));
        let heard = read_device(&mut display.device, 27);
        let log = running.stop();
        assert_eq!(String::from_utf8_lossy(&heard), "LINE 1 READY\r\nLINE 2 STOP\r\n", "{log}");

        // Frames of four bytes, given in hex: one of two bytes cannot be one, and is set aside.
        let mut valves = pty();
        let file = dir.path().join("valves.yaml");
        std::fs::write(
            &file,
            format!(
                "name: valves-out\nfrom:\n  topic: valves\n  start: earliest\n  format: text\nto:\n  serial:\n    port: {}\n    framing: length\n    length: 4\n    encoding: hex\non_error:\n  topic: valves-refused\n",
                valves.path
            ),
        )
        .unwrap();
        openduct(&a, &["send", "valves", "0a0b0c0d", "0102", "ffeeddcc"]);
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("writing to serial {}", valves.path));
        let heard = read_device(&mut valves.device, 8);
        let refused = wait_for_values(&a, "valves-refused", 1);
        let log = running.stop();
        assert_eq!(heard, [0x0a, 0x0b, 0x0c, 0x0d, 0xff, 0xee, 0xdd, 0xcc], "{log}");
        assert_eq!(refused.len(), 1, "{log}");
        assert_eq!(
            refused[0]["headers"]["openduct-error"],
            "the message is 2 bytes; each frame written is 4"
        );

        // Settings that cannot work are refused before anything starts.
        let bad = dir.path().join("bad.yaml");
        for (settings, reason) in [
            ("    port: /etc/passwd\n", "is a serial device under /dev"),
            ("    port: /dev/ttyUSB9\n    parity: mark\n", "parity: is none, even or odd, not \"mark\""),
            ("    port: /dev/ttyUSB9\n    framing: length\n", "length: is required with framing: length"),
            ("    port: /dev/ttyUSB9\n    baud_rate: 9600\n", "did you mean \"baud\""),
        ] {
            std::fs::write(&bad, format!("name: bad\nfrom:\n  serial:\n{settings}to:\n  topic: display\n")).unwrap();
            let out = Command::new(OPENDUCT).args(["pipeline", "check", bad.to_str().unwrap()]).output().unwrap();
            assert!(!out.status.success());
            assert!(String::from_utf8_lossy(&out.stderr).contains(reason), "{reason}: {out:?}");
        }
        // A port that is not there stops the pipeline, saying so.
        std::fs::write(&bad, "name: bad\nfrom:\n  serial:\n    port: /dev/openduct-no-such-port\nto:\n  topic: display\n").unwrap();
        let (ok, log) = Running::start(&a, &bad).ended();
        assert!(!ok);
        assert!(log.contains("there is no serial port /dev/openduct-no-such-port"), "{log}");
    })
    .await
    .unwrap();
    broker.shutdown().await;
}

/// A press controller with holding registers and coils; any other address is refused.
#[derive(Clone, Default)]
struct Press {
    holding: Arc<Mutex<HashMap<u16, u16>>>,
    coils: Arc<Mutex<HashMap<u16, bool>>>,
}

impl tokio_modbus::server::Service for Press {
    type Request = Request<'static>;
    type Response = Response;
    type Exception = ExceptionCode;
    type Future = std::future::Ready<Result<Response, ExceptionCode>>;

    fn call(&self, req: Request<'static>) -> Self::Future {
        std::future::ready(match req {
            Request::ReadHoldingRegisters(at, n) => {
                let map = self.holding.lock().unwrap();
                (at..at + n)
                    .map(|a| map.get(&a).copied().ok_or(ExceptionCode::IllegalDataAddress))
                    .collect::<Result<Vec<_>, _>>()
                    .map(Response::ReadHoldingRegisters)
            }
            Request::ReadCoils(at, n) => {
                let coils = self.coils.lock().unwrap();
                (at..at + n)
                    .map(|a| coils.get(&a).copied().ok_or(ExceptionCode::IllegalDataAddress))
                    .collect::<Result<Vec<_>, _>>()
                    .map(Response::ReadCoils)
            }
            _ => Err(ExceptionCode::IllegalFunction),
        })
    }
}

/// tokio-modbus's RTU server behind a pseudo-terminal: every byte from the port goes to it, and every byte back.
async fn rtu_device(press: Press) -> Pty {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = listener.local_addr().unwrap();
    let server = Server::new(listener);
    tokio::spawn(async move {
        let on_connected = move |stream, addr| {
            let press = press.clone();
            async move { accept_tcp_connection(stream, addr, move |_| Ok(Some(press.clone()))) }
        };
        let _ = server.serve(&on_connected, |e| eprintln!("device: {e}")).await;
    });
    let line = pty();
    let mut from_port = line.device.try_clone().unwrap();
    let mut to_port = line.device.try_clone().unwrap();
    let tcp = std::net::TcpStream::connect(at).unwrap();
    let mut to_device = tcp.try_clone().unwrap();
    let mut from_device = tcp;
    std::thread::spawn(move || {
        let mut buf = [0u8; 512];
        // Before the pipeline opens its end, reading may fail: wait and try again.
        loop {
            match from_port.read(&mut buf) {
                Ok(0) | Err(_) => std::thread::sleep(Duration::from_millis(20)),
                Ok(n) => {
                    if to_device.write_all(&buf[..n]).is_err() {
                        return;
                    }
                }
            }
        }
    });
    std::thread::spawn(move || {
        let mut buf = [0u8; 512];
        while let Ok(n) = from_device.read(&mut buf) {
            if n == 0 || to_port.write_all(&buf[..n]).is_err() {
                return;
            }
        }
    });
    line
}

#[tokio::test(flavor = "multi_thread")]
async fn a_press_on_a_serial_line_is_read_with_modbus_rtu() {
    let (broker, addr) = broker().await;
    let press = Press::default();
    {
        let mut h = press.holding.lock().unwrap();
        h.insert(100, 215); // 21.5 degrees, in tenths
        h.insert(101, 0x4088); // 4.25 bar as a 32-bit float, high word first
        h.insert(102, 0x0000);
        press.coils.lock().unwrap().insert(3, true);
    }
    let line = rtu_device(press.clone()).await;
    // The second run's own line: on Linux a pseudo-terminal keeps the first run's exclusive open (TIOCEXCL) while
    // the test holds its other end, which a real port, closed by its last program, does not.
    let again = rtu_device(press).await;
    let a = addr.clone();
    tokio::task::spawn_blocking(move || {
        openduct(&a, &["topic", "create", "press"]);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("press.yaml");
        std::fs::write(
            &file,
            format!(
                "name: press-in\nfrom:\n  modbus:\n    url: modbus-rtu://{}\n    serial: {{ baud: 19200 }}\n    unit: 7\n    every: 200ms\n    read:\n      temperature: {{ address: 100, type: i16, scale: 0.1 }}\n      pressure: {{ address: 101, type: f32 }}\n      running: {{ table: coil, address: 3 }}\nto:\n  topic: press\n",
                line.path
            ),
        )
        .unwrap();
        let mut running = Running::start(&a, &file);
        running.wait_for_log(&format!("modbus-rtu://{} 19200 8E1 unit 7, 3 values in 2 reads every 200ms", line.path));
        let got = wait_for_values(&a, "press", 2);
        let log = running.stop();
        assert!(got.len() >= 2, "{log}");
        assert_eq!(got[0]["value"], r#"{"temperature":21.5,"pressure":4.25,"running":true}"#, "{log}");
        assert_eq!(got[0]["key"], format!("{}/7", line.path));

        // An address the device does not have: its exception, in words, through the same line.
        std::fs::write(
            &file,
            format!("name: press-in\nfrom:\n  modbus:\n    url: modbus-rtu://{}\n    unit: 7\n    read:\n      speed: {{ address: 900 }}\nto:\n  topic: press\n", again.path),
        )
        .unwrap();
        let (ok, log) = Running::start(&a, &file).ended();
        assert!(!ok);
        assert!(
            log.contains("the device refused reading holding register 900: it has no such address (illegal data address)"),
            "{log}"
        );
    })
    .await
    .unwrap();
    broker.shutdown().await;
}
