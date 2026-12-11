// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Benchmark (`cargo xtask bench workflow`, or by hand): ONE workflow working through a burst on its topic, with a
//! quick step, at runs_at_once 10 and 50, unkeyed and keyed (per-device order). Ignored in an ordinary test run.
//!
//! cargo test --release -p openduct --test bench_workflow -- --ignored --nocapture
//!
//! BENCH_RUNS (20000), BENCH_CASES ("10:none,50:none,10:100000,50:100000,50:100": runs_at_once:keys),
//! BENCH_START_ARGS (more `openduct start` flags, such as `--fsync never`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]
#![cfg(all(feature = "studio", unix))]

mod bench_proc;
mod studio;

use std::process::Command;
use std::time::{Duration, Instant};

use bench_proc::{cpu_secs, rss_mib};
use bytes::Bytes;
use openduct_broker::client::{Client, LATEST, Outgoing, records};
use serde_json::json;
use studio::{OPENDUCT, call, owner, start_with, stop, workspace_topic};

async fn kept(client: &mut Client, id: &str) -> i64 {
    let topic = format!("__openduct.flow.{id}.runs");
    let parts = client.partition_count(&topic).await.unwrap_or(1);
    let mut total = 0;
    for p in 0..parts {
        total += client.list_offset(&topic, p, LATEST).await.unwrap_or(0);
    }
    total
}

#[test]
#[ignore = "benchmark: minutes long, in a release build"]
fn one_workflow_throughput() {
    let runs: usize = std::env::var("BENCH_RUNS").map_or(20_000, |v| v.parse().unwrap());
    let cases = std::env::var("BENCH_CASES")
        .unwrap_or_else(|_| "10:none,50:none,10:100000,50:100000,50:100".to_owned());
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let data = tempfile::tempdir().unwrap();
    let extra = std::env::var("BENCH_START_ARGS").unwrap_or_default();
    let mut args = vec!["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"];
    args.extend(extra.split_whitespace());
    let running = start_with(data.path(), &args, &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let pid = running.child.id();
    println!("| runs_at_once | keys | runs | runs/s | node cores | node RSS MiB |");
    println!("|---:|---|---:|---:|---:|---:|");
    for (n, case) in cases.split(',').enumerate() {
        let (at_once, keys) = case.split_once(':').unwrap();
        let at_once: u32 = at_once.parse().unwrap();
        let keys: Option<usize> = keys.parse().ok();
        let name = format!("bench{n}");
        let topic = workspace_topic(&studio, &signed, &name);
        let made = Command::new(OPENDUCT)
            .args([
                "topic",
                "create",
                &topic,
                "--partitions",
                "8",
                "--bootstrap",
                &running.broker,
            ])
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        // Records first, then the workflow turned on reading from the earliest: a burst it works through.
        runtime.block_on(async {
            let mut client = Client::connect(&running.broker, Duration::from_secs(10))
                .await
                .unwrap();
            let mut by_part: Vec<Vec<Outgoing>> = vec![Vec::new(); 8];
            for i in 0..runs {
                let key = keys.map(|k| format!("device-{:07}", i % k));
                let p = key
                    .as_ref()
                    .map_or((i % 8) as i32, |k| records::partition_for(k.as_bytes(), 8));
                let value =
                    json!({ "device": key, "temp_c": 20 + i % 15, "battery": 60 + i % 40 }).to_string();
                by_part[p as usize].push(Outgoing {
                    key: key.map(|k| Bytes::from(k.into_bytes())),
                    value: Some(Bytes::from(value)),
                    headers: vec![],
                });
            }
            let wanted: Vec<(String, i32, Vec<Outgoing>)> = by_part
                .into_iter()
                .enumerate()
                .map(|(p, v)| (topic.clone(), p as i32, v))
                .collect();
            for chunk in wanted.chunks(2) {
                for a in client.produce_topics(chunk, 1_764_921_600_000).await.unwrap() {
                    a.unwrap();
                }
            }
        });
        let definition = json!({
            "name": format!("Bench {n}"),
            "runs_at_once": at_once,
            "trigger": { "topic": { "name": name, "start": "earliest" } },
            "steps": [{ "name": "check", "set": { "hot": "value.temp_c > 30", "low": "value.battery < 65" } }],
        });
        let made = call(
            &studio,
            &signed,
            "POST",
            "/api/workflows",
            Some(&json!({ "definition": definition }).to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
        let id = made.body["id"].as_str().unwrap().to_owned();
        let cpu0 = cpu_secs(pid);
        let begun = Instant::now();
        let on = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/active"),
            Some(r#"{"active": true}"#),
        );
        assert_eq!(on.status, 200, "{}", on.body);
        let (mut first, mut first_n, mut done) = (None, 0, None);
        let mut rss = 0.0f64;
        runtime.block_on(async {
            let mut client = Client::connect(&running.broker, Duration::from_secs(10))
                .await
                .unwrap();
            while begun.elapsed() < Duration::from_secs(300) {
                let have = kept(&mut client, &id).await;
                if first.is_none() && have > 0 {
                    first = Some(Instant::now());
                    first_n = have;
                }
                rss = rss.max(rss_mib(pid));
                if have as usize >= runs {
                    done = Some(Instant::now());
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        let cpu1 = cpu_secs(pid);
        let off = call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/active"),
            Some(r#"{"active": false}"#),
        );
        assert_eq!(off.status, 200);
        let label = keys.map_or("unkeyed".to_owned(), |k| format!("{k} distinct"));
        match (first, done) {
            (Some(f), Some(d)) => {
                let secs = d.duration_since(f).as_secs_f64();
                println!(
                    "| {at_once} | {label} | {runs} | {:.0} | {:.2} | {rss:.0} |",
                    (runs as i64 - first_n) as f64 / secs,
                    (cpu1 - cpu0) / d.duration_since(begun).as_secs_f64()
                );
            }
            _ => println!("| {at_once} | {label} | {runs} | not done in 300 s | | |"),
        }
    }
    stop(running);
}
