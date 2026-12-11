// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The can connector as a person runs it. Frames go through a virtual CAN interface, `vcan0`, which the test reads
//! and writes with its own socket. Making one needs root and the vcan module:
//!
//! ```sh
//! sudo modprobe vcan && sudo ip link add vcan0 type vcan && sudo ip link set up vcan0
//! ```
//!
//! Without it these tests say so and pass; elsewhere than Linux, they check the connector says it needs Linux.

#![cfg(feature = "pipelines")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::process::Command;

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");

/// Whether the vcan0 tests can run here; if not, why, said once per test. Elsewhere than Linux they are not built.
#[cfg(target_os = "linux")]
fn vcan0() -> bool {
    if !std::path::Path::new("/sys/class/net/vcan0").exists() {
        eprintln!(
            "skipping the vcan0 tests: there is no vcan0 interface (sudo modprobe vcan && sudo ip link add vcan0 \
             type vcan && sudo ip link set up vcan0)"
        );
        return false;
    }
    true
}

#[test]
fn a_can_pipeline_is_checked_and_elsewhere_than_linux_says_it_needs_linux() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("can.yaml");
    let check = |yaml: &str| {
        std::fs::write(&file, yaml).unwrap();
        let out = Command::new(OPENDUCT)
            .args(["pipeline", "check", file.to_str().unwrap()])
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let good = "name: engine\nfrom:\n  can:\n    interface: vcan0\n    ids: [0x0cf00400]\n    signals:\n      rpm: { id: 0x0cf00400, start: 24, length: 16, scale: 0.125 }\nto:\n  topic: engine\n";
    let (ok, err) = check(good);
    if cfg!(target_os = "linux") {
        assert!(ok, "{err}");
    } else {
        eprintln!("the vcan0 tests are not built here: CAN needs Linux (SocketCAN)");
        assert!(!ok);
        assert!(err.contains("from.can: CAN needs Linux (SocketCAN)"), "{err}");
    }
    let (ok, err) =
        check("name: engine\nfrom:\n  can:\n    interface: vcan0\n    ids: [0x123q]\nto:\n  topic: engine\n");
    assert!(!ok);
    assert!(err.contains("\"0x123q\" is not a CAN id"), "{err}");
}

#[cfg(target_os = "linux")]
mod on_linux {
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};

    use openduct_broker::{Broker, BrokerConfig};
    use openduct_storage::MemoryStore;
    use socketcan::id::FdFlags;
    use socketcan::{
        CanAnyFrame, CanDataFrame, CanFdFrame, CanFdSocket, EmbeddedFrame, ExtendedId, Frame as _, Socket,
        StandardId,
    };

    use super::{OPENDUCT, vcan0};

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

    fn standard(id: u16, data: &[u8]) -> CanAnyFrame {
        CanDataFrame::new(StandardId::new(id).unwrap(), data)
            .unwrap()
            .into()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn frames_on_the_bus_become_messages_with_their_signals() {
        if !vcan0() {
            return;
        }
        let (broker, addr) = broker().await;
        let a = addr.clone();
        tokio::task::spawn_blocking(move || {
            openduct(&a, &["topic", "create", "engine"]);
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("engine.yaml");
            std::fs::write(
                &file,
                "name: engine-in\nfrom:\n  can:\n    interface: vcan0\n    ids: [0x0cf00400, \"0x100/0x700\"]\n    signals:\n      rpm: { id: 0x0cf00400, start: 24, length: 16, scale: 0.125 }\n      load: { id: 0x0cf00400, start: 16, length: 8 }\nto:\n  topic: engine\n",
            )
            .unwrap();
            let mut running = Running::start(&a, &file);
            running.wait_for_log("can vcan0, ids 0x0cf00400, 0x100/0x700, 2 signals");
            let bus = CanFdSocket::open("vcan0").unwrap();
            let engine = CanDataFrame::new(ExtendedId::new(0x0cf0_0400).unwrap(), &[0, 0, 0x32, 0x70, 0x17]).unwrap();
            bus.write_frame(&CanAnyFrame::from(engine)).unwrap();
            // Not among the ids: the kernel keeps it back.
            bus.write_frame(&standard(0x200, &[9])).unwrap();
            bus.write_frame(&standard(0x123, &[1, 2])).unwrap();
            let fd = CanFdFrame::with_flags(StandardId::new(0x150).unwrap(), &[7; 12], FdFlags::BRS).unwrap();
            bus.write_frame(&CanAnyFrame::from(fd)).unwrap();
            let got = wait_for_values(&a, "engine", 3);
            let log = running.stop();
            let values: Vec<&str> = got.iter().map(|m| m["value"].as_str().unwrap()).collect();
            assert_eq!(
                values,
                [
                    r#"{"id":"0x0cf00400","data":"0000327017","extended":true,"signals":{"rpm":750,"load":50}}"#,
                    r#"{"id":"0x123","data":"0102"}"#,
                    r#"{"id":"0x150","data":"070707070707070707070707","fd":true,"brs":true}"#,
                ],
                "{log}"
            );
            assert_eq!(got[1]["key"], "0x123");
            assert_eq!(got[1]["headers"]["can-interface"], "vcan0");
        })
        .await
        .unwrap();
        broker.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn messages_become_frames_and_an_id_not_listed_is_set_aside() {
        if !vcan0() {
            return;
        }
        let (broker, addr) = broker().await;
        let a = addr.clone();
        tokio::task::spawn_blocking(move || {
            for topic in ["commands", "commands-refused"] {
                openduct(&a, &["topic", "create", topic]);
            }
            let bus = CanFdSocket::open("vcan0").unwrap();
            bus.set_read_timeout(Duration::from_millis(200)).unwrap();
            openduct(
                &a,
                &[
                    "send",
                    "commands",
                    r#"{"id":"0x321","data":"0102"}"#,
                    r#"{"id":"0x322","data":"01"}"#,
                    r#"{"id":"0x18fef100","data":"7d"}"#,
                    r#"{"id":"0x321","data":"00112233445566778899aabb","brs":true}"#,
                ],
            );
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("out.yaml");
            std::fs::write(
                &file,
                "name: can-out\nfrom:\n  topic: commands\n  start: earliest\nto:\n  can:\n    interface: vcan0\n    ids: [0x321, 0x18fef100]\non_error:\n  topic: commands-refused\n",
            )
            .unwrap();
            let mut running = Running::start(&a, &file);
            running.wait_for_log("writing to can vcan0, only ids 0x321, 0x18fef100");
            let mut heard = Vec::new();
            let deadline = Instant::now() + Duration::from_secs(10);
            while heard.len() < 3 && Instant::now() < deadline {
                if let Ok(frame) = bus.read_frame() {
                    heard.push(frame);
                }
            }
            let refused = wait_for_values(&a, "commands-refused", 1);
            let log = running.stop();
            assert_eq!(heard.len(), 3, "{log}");
            assert_eq!((heard[0].raw_id(), heard[0].data()), (0x321, &[1u8, 2][..]));
            assert!(heard[1].is_extended());
            assert_eq!((heard[1].raw_id(), heard[1].data()), (0x18fe_f100, &[0x7du8][..]));
            match heard[2] {
                CanAnyFrame::Fd(f) => {
                    assert!(f.is_brs());
                    assert_eq!(f.data().len(), 12);
                }
                other => panic!("not a CAN FD frame: {other:?}"),
            }
            assert_eq!(
                refused[0]["headers"]["openduct-error"],
                "id 0x322 is not one this pipeline writes (ids)"
            );
        })
        .await
        .unwrap();
        broker.shutdown().await;
    }
}
