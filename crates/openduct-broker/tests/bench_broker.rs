// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Benchmark (`cargo xtask bench broker`, or by hand): produce and consume throughput and produce latency against a
//! running broker. Ignored in an ordinary test run.
//!
//! BENCH_BROKER=127.0.0.1:19400 BENCH_BROKER_PID=<pid> cargo test --release -p openduct-broker --test bench_broker \
//!   -- --ignored --nocapture broker_throughput
//!
//! BENCH_SIZES (200,1024), BENCH_PARTS (1,8,32), BENCH_BATCH (1000,1: records per partition per request),
//! BENCH_CONNS (8), BENCH_SECS (5), BENCH_KEYS (0 = no key; N = keys cycling over N device ids). The records are a
//! fixed function of their number: every run writes the same bytes.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    unreachable_pub,
    missing_debug_implementations
)]

use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openduct_broker::client::{Client, EARLIEST, LATEST, Outgoing, records};

fn env_list(name: &str, default: &str) -> Vec<usize> {
    std::env::var(name)
        .unwrap_or_else(|_| default.to_owned())
        .split(',')
        .map(|n| n.trim().parse().unwrap())
        .collect()
}

fn env_one(name: &str, default: usize) -> usize {
    std::env::var(name).ok().map_or(default, |v| v.parse().unwrap())
}

/// CPU seconds a process has used so far: from /proc on Linux (to the clock tick), from `ps` elsewhere.
pub fn cpu_secs(pid: &str) -> f64 {
    if let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        // Past the command's name in parentheses: utime and stime are the 12th and 13th fields.
        let fields: Vec<&str> = stat
            .rsplit_once(')')
            .map_or("", |(_, rest)| rest)
            .split_whitespace()
            .collect();
        let ticks = fields[11].parse::<f64>().unwrap() + fields[12].parse::<f64>().unwrap();
        let hz = Command::new("getconf").arg("CLK_TCK").output().ok();
        let hz = hz.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok());
        return ticks / hz.unwrap_or(100.0);
    }
    let out = Command::new("ps")
        .args(["-o", "time=", "-p", pid])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .split(':')
        .fold(0.0, |total, part| {
            total * 60.0 + part.parse::<f64>().unwrap_or(0.0)
        })
}

pub fn rss_mib(pid: &str) -> f64 {
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", pid])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .unwrap_or(0.0)
        / 1024.0
}

/// A log line of about `size` bytes, as JSON.
pub fn log_line(n: usize, size: usize) -> String {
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
    while line.len() + 2 < size {
        line.push('x');
    }
    line.push_str("\"}");
    line
}

struct Plan {
    topic: String,
    parts: i32,
    batch: usize,
    conns: usize,
    secs: u64,
    keys: usize,
    size: usize,
}

/// For each partition, the messages a request carries for it, rotating over the device ids that land there.
fn pools(plan: &Plan) -> Vec<Vec<Outgoing>> {
    let mut by_part: Vec<Vec<Outgoing>> = vec![Vec::new(); plan.parts as usize];
    let count = if plan.keys == 0 {
        plan.batch.max(1) * plan.parts as usize
    } else {
        plan.keys
    };
    for n in 0..count {
        let value = Bytes::from(log_line(n, plan.size));
        if plan.keys == 0 {
            by_part[n % plan.parts as usize].push(Outgoing {
                key: None,
                value: Some(value),
                headers: vec![],
            });
        } else {
            let key = format!("device-{n:07}");
            let p = records::partition_for(key.as_bytes(), plan.parts) as usize;
            by_part[p].push(Outgoing {
                key: Some(Bytes::from(key)),
                value: Some(value),
                headers: vec![],
            });
        }
    }
    by_part
}

async fn produce(broker: &str, plan: &Plan) -> (u64, u64, Vec<Duration>) {
    let pools = Arc::new(pools(plan));
    let deadline = Instant::now() + Duration::from_secs(plan.secs);
    let conns = plan.conns.min(plan.parts as usize).max(1);
    let mut tasks = Vec::new();
    for c in 0..conns {
        let owned: Vec<i32> = (0..plan.parts).filter(|p| *p as usize % conns == c).collect();
        let (broker, topic, batch, pools) = (
            broker.to_owned(),
            plan.topic.clone(),
            plan.batch,
            Arc::clone(&pools),
        );
        tasks.push(tokio::spawn(async move {
            let mut client = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
            let mut cursor = vec![0usize; owned.len()];
            let (mut records, mut bytes, mut lat) = (0u64, 0u64, Vec::new());
            while Instant::now() < deadline {
                let mut wanted = Vec::with_capacity(owned.len());
                for (i, p) in owned.iter().enumerate() {
                    let pool = &pools[*p as usize];
                    if pool.is_empty() {
                        continue;
                    }
                    let mut msgs = Vec::with_capacity(batch);
                    for _ in 0..batch {
                        let m = &pool[cursor[i] % pool.len()];
                        cursor[i] += 1;
                        bytes += m.value.as_ref().map_or(0, Bytes::len) as u64
                            + m.key.as_ref().map_or(0, Bytes::len) as u64;
                        msgs.push(m.clone());
                    }
                    records += msgs.len() as u64;
                    wanted.push((topic.clone(), *p, msgs));
                }
                let begun = Instant::now();
                let answers = client.produce_topics(&wanted, 1_764_921_600_000).await.unwrap();
                lat.push(begun.elapsed());
                for a in answers {
                    a.unwrap();
                }
            }
            (records, bytes, lat)
        }));
    }
    let (mut records, mut bytes, mut lat) = (0, 0, Vec::new());
    for t in tasks {
        let (r, b, l) = t.await.unwrap();
        records += r;
        bytes += b;
        lat.extend(l);
    }
    lat.sort();
    (records, bytes, lat)
}

/// Reads every partition from the start to `ends`, counting records from the batch headers only.
async fn consume(broker: &str, topic: &str, ends: &[i64], conns: usize) -> u64 {
    let conns = conns.min(ends.len()).max(1);
    let mut tasks = Vec::new();
    for c in 0..conns {
        let mine: Vec<(i32, i64)> = ends
            .iter()
            .enumerate()
            .filter(|(p, _)| p % conns == c)
            .map(|(p, e)| (p as i32, *e))
            .collect();
        let (broker, topic) = (broker.to_owned(), topic.to_owned());
        tasks.push(tokio::spawn(async move {
            let mut client = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
            let mut next: Vec<(i32, i64)> = mine.iter().map(|(p, _)| (*p, 0)).collect();
            let mut records = 0u64;
            loop {
                let wanted: Vec<(i32, i64)> = next
                    .iter()
                    .zip(&mine)
                    .filter(|((_, at), (_, end))| at < end)
                    .map(|(n, _)| *n)
                    .collect();
                if wanted.is_empty() {
                    break;
                }
                let got = client
                    .fetch_topics(&[(topic.clone(), wanted)], 500, 4 * 1024 * 1024, 32 * 1024 * 1024)
                    .await
                    .unwrap();
                for (_, f) in got {
                    let b = &f.batches;
                    let mut pos = 0usize;
                    let mut last = None;
                    while pos + 61 <= b.len() {
                        let base = i64::from_be_bytes(b[pos..pos + 8].try_into().unwrap());
                        let len = i32::from_be_bytes(b[pos + 8..pos + 12].try_into().unwrap()) as usize;
                        if pos + 12 + len > b.len() {
                            break;
                        }
                        let delta = i32::from_be_bytes(b[pos + 23..pos + 27].try_into().unwrap());
                        let count = i32::from_be_bytes(b[pos + 57..pos + 61].try_into().unwrap());
                        records += count as u64;
                        last = Some(base + i64::from(delta) + 1);
                        pos += 12 + len;
                    }
                    if let Some(l) = last {
                        for n in &mut next {
                            if n.0 == f.partition {
                                n.1 = l;
                            }
                        }
                    }
                }
            }
            records
        }));
    }
    let mut total = 0;
    for t in tasks {
        total += t.await.unwrap();
    }
    total
}

#[test]
#[ignore = "benchmark: against a running broker, in a release build"]
fn broker_throughput() {
    let broker = std::env::var("BENCH_BROKER").unwrap_or_else(|_| "127.0.0.1:19400".to_owned());
    let pid = std::env::var("BENCH_BROKER_PID").ok();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(8)
        .enable_all()
        .build()
        .unwrap();
    let keys = env_one("BENCH_KEYS", 0);
    println!(
        "| size B | parts | batch | conns | keys | produce rec/s | produce MB/s | p50 ms | p99 ms | broker cores (produce) | consume rec/s | consume MB/s | broker cores (consume) | broker RSS MiB |"
    );
    println!("|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    for size in env_list("BENCH_SIZES", "200,1024") {
        for parts in env_list("BENCH_PARTS", "1,8,32") {
            for batch in env_list("BENCH_BATCH", "1000,1") {
                let plan = Plan {
                    topic: format!("bench-{size}-{parts}-{batch}-{keys}-{}", std::process::id()),
                    parts: parts as i32,
                    batch,
                    conns: env_one("BENCH_CONNS", 8),
                    secs: env_one("BENCH_SECS", 5) as u64,
                    keys,
                    size,
                };
                runtime.block_on(async {
                    let mut admin = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
                    admin.create_topic(&plan.topic, plan.parts, None).await.unwrap();
                    let cpu0 = pid.as_deref().map_or(0.0, cpu_secs);
                    let begun = Instant::now();
                    let (records, bytes, lat) = produce(&broker, &plan).await;
                    let took = begun.elapsed().as_secs_f64();
                    let cpu1 = pid.as_deref().map_or(0.0, cpu_secs);
                    let rss = pid.as_deref().map_or(0.0, rss_mib);
                    let mut ends = Vec::new();
                    for p in 0..plan.parts {
                        let end = admin.list_offset(&plan.topic, p, LATEST).await.unwrap();
                        let start = admin.list_offset(&plan.topic, p, EARLIEST).await.unwrap();
                        assert_eq!(start, 0);
                        ends.push(end);
                    }
                    assert_eq!(ends.iter().sum::<i64>() as u64, records, "every record stored");
                    let begun = Instant::now();
                    let read = consume(&broker, &plan.topic, &ends, plan.conns).await;
                    let read_took = begun.elapsed().as_secs_f64();
                    let cpu2 = pid.as_deref().map_or(0.0, cpu_secs);
                    assert_eq!(read, records);
                    // Consume MB/s counts payload (key + value), as produce does.
                    let pct = |q: f64| lat.get(((lat.len() as f64 - 1.0) * q) as usize).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
                    println!(
                        "| {size} | {parts} | {batch} | {} | {keys} | {:.0} | {:.1} | {:.2} | {:.2} | {:.2} | {:.0} | {:.1} | {:.2} | {rss:.0} |",
                        plan.conns.min(parts),
                        records as f64 / took,
                        bytes as f64 / took / 1e6,
                        pct(0.5),
                        pct(0.99),
                        (cpu1 - cpu0) / took,
                        read as f64 / read_took,
                        (bytes as f64 / records as f64) * read as f64 / read_took / 1e6,
                        (cpu2 - cpu1) / read_took,
                    );
                    admin.delete_topic(&plan.topic).await.unwrap();
                });
            }
        }
    }
}

/// Watches a topic fill to BENCH_TARGET records (BENCH_BROKER, BENCH_TOPIC, BENCH_WAIT_SECS): the rate from the first
/// record on, for a log shipper or a Kafka tool writing into OpenDuct.
#[test]
#[ignore = "benchmark: against a running broker, in a release build"]
fn watch_topic_fill() {
    let broker = std::env::var("BENCH_BROKER").unwrap_or_else(|_| "127.0.0.1:19430".to_owned());
    let topic = std::env::var("BENCH_TOPIC").unwrap();
    let target: i64 = std::env::var("BENCH_TARGET").unwrap().parse().unwrap();
    let secs: u64 = std::env::var("BENCH_WAIT_SECS").map_or(240, |v| v.parse().unwrap());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut c = Client::connect(&broker, Duration::from_secs(10)).await.unwrap();
        let deadline = Instant::now() + Duration::from_secs(secs);
        let (mut first, mut last_n) = (None, 0i64);
        while Instant::now() < deadline {
            let parts = c.partition_count(&topic).await.unwrap_or(0);
            let mut n = 0;
            for p in 0..parts {
                n += c.list_offset(&topic, p, LATEST).await.unwrap_or(0);
            }
            if first.is_none() && n > 0 {
                first = Some((Instant::now(), n));
            }
            last_n = n;
            if n >= target {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        match first {
            Some((t, n0)) => {
                let s = t.elapsed().as_secs_f64();
                println!("WATCH {topic}: {last_n} of {target} records; {:.0} rec/s from the first record over {s:.1} s", (last_n - n0) as f64 / s);
            }
            None => println!("WATCH {topic}: nothing arrived"),
        }
    });
}
