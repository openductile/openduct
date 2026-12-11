// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Benchmark (`cargo xtask bench pipeline`, or by hand): copies of `openduct pipeline run` working through a topic
//! filled beforehand - a log job (keep WARN and ERROR, three fields out) or an IoT job (a threshold, a computed
//! field, keyed by device). Ignored in an ordinary test run. The records are a fixed function of their number.
//!
//! BENCH_BROKER=127.0.0.1:19400 BENCH_BROKER_PID=<pid> cargo test --release -p openduct --test bench_pipeline \
//!   -- --ignored --nocapture
//!
//! BENCH_PARTS (1,8,32), BENCH_COPIES (1,4,8: only those <= partitions), BENCH_RECORDS (1000000), BENCH_KIND (log|iot).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
#![cfg(unix)]

mod bench_proc;

use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bench_proc::{cpu_secs, rss_mib};
use bytes::Bytes;
use openduct_broker::client::{Client, Outgoing, records};

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");

fn env_list(name: &str, default: &str) -> Vec<usize> {
    std::env::var(name)
        .unwrap_or_else(|_| default.to_owned())
        .split(',')
        .map(|n| n.trim().parse().unwrap())
        .collect()
}

fn log_line(n: usize) -> String {
    let levels = ["INFO", "INFO", "INFO", "DEBUG", "WARN", "ERROR", "INFO", "INFO"];
    let mut line = format!(
        r#"{{"ts":"2026-12-05T08:{:02}:{:02}.{:03}Z","level":"{}","service":"api-{}","host":"web-{:02}","msg":"GET /api/v1/orders/{} {} {}ms","trace":"{:016x}","pad":""#,
        (n / 60_000) % 60,
        (n / 1000) % 60,
        n % 1000,
        levels[n % levels.len()],
        n % 17,
        n % 12,
        n,
        if n % 8 == 5 { 500 } else { 200 },
        n % 97,
        (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
    );
    while line.len() + 2 < 200 {
        line.push('x');
    }
    line.push_str("\"}");
    line
}

fn iot_line(n: usize) -> String {
    format!(
        r#"{{"device":"device-{:07}","ts":1764921600{:03},"temp_c":{}.{},"humidity":{},"battery":{},"fw":"2.4.1"}}"#,
        n % 100_000,
        n % 1000,
        15 + n % 20,
        n % 10,
        30 + n % 50,
        60 + n % 40
    )
}

const LOG: &str = "name: bench\nfrom:\n  topic: {from}\n  group: {group}\n  start: earliest\nwhere: level == 'ERROR' || level == 'WARN'\nmap:\n  ts: ts\n  service: service\n  msg: msg\nto:\n  topic: {to}\n";
const IOT: &str = "name: bench\nfrom:\n  topic: {from}\n  group: {group}\n  start: earliest\nwhere: temp_c > 30.0 || battery < 65\nmap:\n  device: device\n  temp_f: temp_c * 1.8 + 32.0\n  battery: battery\nkey: device\nto:\n  topic: {to}\n";

/// Fills `topic` with `total` records: keyed by device for IoT (100,000 device ids), unkeyed for logs.
async fn fill(broker: &str, topic: &str, parts: i32, total: usize, iot: bool) {
    let conns = (parts as usize).min(8);
    let mut tasks = Vec::new();
    let per = total / conns;
    for c in 0..conns {
        let (broker, topic) = (broker.to_owned(), topic.to_owned());
        tasks.push(tokio::spawn(async move {
            let mut client = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
            let mut by_part: Vec<Vec<Outgoing>> = vec![Vec::new(); parts as usize];
            for i in 0..per {
                let n = c * per + i;
                let (key, value) = if iot {
                    let line = iot_line(n);
                    let key = format!("device-{:07}", n % 100_000);
                    (Some(key), line)
                } else {
                    (None, log_line(n))
                };
                let p = key.as_ref().map_or((n % parts as usize) as i32, |k| {
                    records::partition_for(k.as_bytes(), parts)
                });
                by_part[p as usize].push(Outgoing {
                    key: key.map(|k| Bytes::from(k.into_bytes())),
                    value: Some(Bytes::from(value)),
                    headers: vec![],
                });
                if by_part.iter().map(Vec::len).sum::<usize>() >= 4000 || i + 1 == per {
                    let wanted: Vec<(String, i32, Vec<Outgoing>)> = by_part
                        .iter_mut()
                        .enumerate()
                        .filter(|(_, v)| !v.is_empty())
                        .map(|(p, v)| (topic.clone(), p as i32, std::mem::take(v)))
                        .collect();
                    for a in client.produce_topics(&wanted, 1_764_921_600_000).await.unwrap() {
                        a.unwrap();
                    }
                }
            }
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
}

fn spawn_copy(file: &std::path::Path, broker: &str, log: &std::path::Path) -> Child {
    Command::new(OPENDUCT)
        .args(["pipeline", "run"])
        .arg(file)
        .args(["--bootstrap", broker])
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(log).unwrap())
        .spawn()
        .unwrap()
}

#[test]
#[ignore = "benchmark: against a running broker, in a release build"]
fn pipeline_throughput() {
    let broker = std::env::var("BENCH_BROKER").unwrap_or_else(|_| "127.0.0.1:19400".to_owned());
    let broker_pid: Option<u32> = std::env::var("BENCH_BROKER_PID").ok().map(|p| p.parse().unwrap());
    let total = env_list("BENCH_RECORDS", "1000000")[0];
    let iot = std::env::var("BENCH_KIND").is_ok_and(|k| k == "iot");
    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(8)
            .enable_all()
            .build()
            .unwrap(),
    );
    let dir = tempfile::tempdir().unwrap();
    let run = std::process::id();
    println!(
        "| kind | parts | copies | records | rec/s | MB/s in | pipeline cores | broker cores | rec/s per pipeline core | pipeline RSS MiB (each) |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    for parts in env_list("BENCH_PARTS", "1,8,32") {
        let parts = parts as i32;
        let from = format!("benchin-{parts}-{run}-{}", if iot { "iot" } else { "log" });
        let bytes_each = if iot { iot_line(1).len() } else { log_line(1).len() };
        runtime.block_on(async {
            let mut admin = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
            admin.create_topic(&from, parts, None).await.unwrap();
            fill(&broker, &from, parts, total, iot).await;
        });
        let filled = (total / (parts as usize).min(8)) * (parts as usize).min(8);
        for (rep, copies) in env_list("BENCH_COPIES", "1,4,8").into_iter().enumerate() {
            if copies > parts as usize {
                continue;
            }
            let to = format!("benchout-{parts}-{copies}-{run}-{rep}");
            let group = format!("benchg-{parts}-{copies}-{run}-{rep}");
            runtime.block_on(async {
                let mut admin = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
                admin.create_topic(&to, parts, None).await.unwrap();
            });
            let file = dir.path().join(format!("{group}.yaml"));
            let text = if iot { IOT } else { LOG }
                .replace("{from}", &from)
                .replace("{to}", &to)
                .replace("{group}", &group);
            std::fs::write(&file, text).unwrap();
            let children: Vec<Child> = (0..copies)
                .map(|i| spawn_copy(&file, &broker, &dir.path().join(format!("{group}-{i}.log"))))
                .collect();
            let partitions: Vec<i32> = (0..parts).collect();
            let (mut first, mut first_count) = (None, 0i64);
            let (mut cpu0, mut bcpu0) = (0.0, 0.0);
            let deadline = Instant::now() + Duration::from_secs(240);
            let mut done_at = None;
            let mut rss = 0.0f64;
            while Instant::now() < deadline {
                let sum: i64 = runtime.block_on(async {
                    let mut admin = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
                    admin
                        .committed(&group, &from, &partitions)
                        .await
                        .unwrap()
                        .iter()
                        .map(|(_, o)| (*o).max(0))
                        .sum()
                });
                if first.is_none() && sum > 0 {
                    first = Some(Instant::now());
                    first_count = sum;
                    cpu0 = children.iter().map(|c| cpu_secs(c.id())).sum();
                    bcpu0 = broker_pid.map_or(0.0, cpu_secs);
                }
                rss = rss.max(children.iter().map(|c| rss_mib(c.id())).fold(0.0, f64::max));
                if sum as usize >= filled {
                    done_at = Some(Instant::now());
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let cpu1: f64 = children.iter().map(|c| cpu_secs(c.id())).sum();
            let bcpu1 = broker_pid.map_or(0.0, cpu_secs);
            for c in &children {
                let _ = Command::new("kill").args(["-TERM", &c.id().to_string()]).status();
            }
            for mut c in children {
                let _ = c.wait();
            }
            let (Some(first), Some(done)) = (first, done_at) else {
                println!(
                    "| {} | {parts} | {copies} | {filled} | did not finish in 240 s | | | | | |",
                    if iot { "iot" } else { "log" }
                );
                continue;
            };
            let secs = done.duration_since(first).as_secs_f64();
            let n = (filled as i64 - first_count) as f64;
            let cores = (cpu1 - cpu0) / secs;
            println!(
                "| {} | {parts} | {copies} | {filled} | {:.0} | {:.1} | {:.2} | {:.2} | {:.0} | {:.0} |",
                if iot { "iot" } else { "log" },
                n / secs,
                n * bytes_each as f64 / secs / 1e6,
                cores,
                (bcpu1 - bcpu0) / secs,
                n / secs / cores.max(0.01),
                rss
            );
            runtime.block_on(async {
                let mut admin = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
                let _ = admin.delete_topic(&to).await;
            });
        }
        runtime.block_on(async {
            let mut admin = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
            let _ = admin.delete_topic(&from).await;
        });
    }
}
