// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Benchmark (`cargo xtask bench micro`, or by hand): one pipeline's work per message on one thread, no broker -
//! parsing alone, a typed parse of only the fields used (what a fast path could reach), and whole pipelines. Ignored
//! in an ordinary test run. The lines are a fixed function of their number.
//!
//! cargo test --release -p openduct-pipeline --test bench_micro -- --ignored --nocapture

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    unreachable_pub
)]

use std::time::Instant;

use openduct_expr::Value;
use openduct_pipeline::{Message, Pipeline};

fn log_line(n: usize, size: usize) -> String {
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

fn text_line(n: usize) -> String {
    let levels = ["INFO", "INFO", "INFO", "DEBUG", "WARN", "ERROR", "INFO", "INFO"];
    format!(
        "2026-12-05T08:{:02}:{:02}.{:03}Z {} api-{} web-{:02} GET /api/v1/orders/{} {} {}ms trace={:016x} user-agent=Mozilla/5.0 region=eu-west-1",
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
    )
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

fn time(label: &str, lines: &[String], mut work: impl FnMut(&str) -> usize) {
    // warm up, then the median of 5 passes
    for l in lines.iter().take(10_000) {
        work(l);
    }
    let mut passes = Vec::new();
    let mut out = 0;
    for _ in 0..5 {
        let begun = Instant::now();
        out = 0;
        for l in lines {
            out += work(l);
        }
        passes.push(begun.elapsed().as_secs_f64());
    }
    passes.sort_by(f64::total_cmp);
    let secs = passes[2];
    let bytes: usize = lines.iter().map(String::len).sum();
    println!(
        "| {label} | {:.0} | {:.0} | {:.1} | {} |",
        secs * 1e9 / lines.len() as f64,
        lines.len() as f64 / secs,
        bytes as f64 / secs / 1e6,
        out
    );
}

fn run(pipeline: &Pipeline, line: &str) -> usize {
    let m = Message {
        key: None,
        value: Some(line.as_bytes()),
        headers: &[],
        topic: "logs",
        partition: 0,
        offset: 0,
        timestamp_ms: 0,
    };
    pipeline.process(&m).map_or(0, |o| o.len())
}

const WHERE_MAP: &str = "name: logs\nfrom:\n  topic: logs\nwhere: level == 'ERROR' || level == 'WARN'\nmap:\n  ts: ts\n  service: service\n  msg: msg\nto:\n  topic: out\n";
const WHERE_ONLY: &str =
    "name: logs\nfrom:\n  topic: logs\nwhere: level == 'ERROR' || level == 'WARN'\nto:\n  topic: out\n";
const MAP_ONLY: &str =
    "name: logs\nfrom:\n  topic: logs\nmap:\n  ts: ts\n  service: service\n  msg: msg\nto:\n  topic: out\n";
const PASS: &str = "name: logs\nfrom:\n  topic: logs\nto:\n  topic: out\n";
const TEXT: &str = "name: logs\nfrom:\n  topic: logs\n  format: text\nlet:\n  level: regex.extract(value, r'^\\S+ (\\S+) ')\nwhere: level == 'ERROR' || level == 'WARN'\nmap:\n  ts: regex.extract(value, r'^(\\S+)')\n  service: regex.extract(value, r'^\\S+ \\S+ (\\S+)')\n  status: regex.extract(value, r' (\\d{3}) ')\nto:\n  topic: out\n";
const IOT: &str = "name: iot\nfrom:\n  topic: iot\nwhere: temp_c > 30.0 || battery < 65\nmap:\n  device: device\n  temp_f: temp_c * 1.8 + 32.0\n  battery: battery\nkey: device\nto:\n  topic: out\n";

#[test]
#[ignore = "benchmark: in a release build"]
fn pipeline_work_per_message() {
    let n = 200_000;
    println!("| work | ns/msg | msg/s (1 core) | MB/s (1 core) | written |");
    println!("|---|---:|---:|---:|---:|");
    for size in [200usize, 1024] {
        let lines: Vec<String> = (0..n).map(|i| log_line(i, size)).collect();
        time(&format!("{size} B: serde_json::Value only"), &lines, |l| {
            usize::from(serde_json::from_str::<serde_json::Value>(l).is_ok())
        });
        #[derive(serde::Deserialize)]
        #[allow(dead_code)]
        struct Wanted<'a> {
            #[serde(borrow)]
            ts: &'a str,
            #[serde(borrow)]
            level: &'a str,
            #[serde(borrow)]
            service: &'a str,
            #[serde(borrow)]
            msg: &'a str,
        }
        time(
            &format!("{size} B: serde typed 4 fields, borrowed (a fast path's floor)"),
            &lines,
            |l| {
                serde_json::from_str::<Wanted<'_>>(l)
                    .map_or(0, |w| usize::from(w.level == "ERROR" || w.level == "WARN"))
            },
        );
        time(
            &format!("{size} B: Value::parse_json (serde + OpenDuct Value)"),
            &lines,
            |l| usize::from(Value::parse_json(l).is_ok()),
        );
        for (label, src) in [
            ("pass through (no where, no map)", PASS),
            ("where level in (ERROR, WARN) only", WHERE_ONLY),
            ("map 3 fields only (100% written)", MAP_ONLY),
            ("where + map 3 fields (25% written)", WHERE_MAP),
        ] {
            let p = Pipeline::parse(src).unwrap();
            time(&format!("{size} B: {label}"), &lines, |l| run(&p, l));
        }
    }
    let text: Vec<String> = (0..n).map(text_line).collect();
    let p = Pipeline::parse(TEXT).unwrap();
    time(
        "plain text ~190 B: regex level + where + 3 regex fields",
        &text,
        |l| run(&p, l),
    );
    let iot: Vec<String> = (0..n).map(iot_line).collect();
    let p = Pipeline::parse(IOT).unwrap();
    time("IoT JSON ~110 B: where + map 3 (one computed) + key", &iot, |l| {
        run(&p, l)
    });
}
