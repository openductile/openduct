// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `cargo xtask bench`: the benchmarks, each an ignored test that prints its own table, run against a broker this
//! task starts and stops. Nothing here writes a number: every figure comes from the run.
//!
//! ```text
//! cargo xtask bench [broker] [latency] [pipeline] [workflow] [micro] [--fsync always|never|both] [--quick]
//! ```

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

const SCENARIOS: &[&str] = &["broker", "latency", "pipeline", "workflow", "micro"];

/// What a run was asked for.
struct Ask {
    scenarios: Vec<&'static str>,
    fsync: Vec<&'static str>,
    quick: bool,
}

fn ask(args: &[String]) -> Result<Ask, String> {
    let mut scenarios = Vec::new();
    let mut fsync = vec!["always"];
    let mut quick = false;
    let mut rest = args.iter();
    while let Some(a) = rest.next() {
        match a.as_str() {
            "--quick" => quick = true,
            "--fsync" => {
                fsync = match rest.next().map(String::as_str) {
                    Some("always") => vec!["always"],
                    Some("never") => vec!["never"],
                    Some("both") => vec!["always", "never"],
                    other => return Err(format!("--fsync takes always, never or both, not {other:?}")),
                }
            }
            name => match SCENARIOS.iter().find(|s| **s == name) {
                Some(s) => scenarios.push(*s),
                None => {
                    return Err(format!(
                        "no benchmark {name:?}; there are {}",
                        SCENARIOS.join(", ")
                    ));
                }
            },
        }
    }
    if scenarios.is_empty() {
        scenarios = SCENARIOS.to_vec();
    }
    Ok(Ask {
        scenarios,
        fsync,
        quick,
    })
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| workspace().join("target"), PathBuf::from)
}

fn output(program: &str, args: &[&str]) -> String {
    Command::new(program)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

/// Where and on what the numbers below were taken, and how busy the machine was.
fn describe(what: &str) {
    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_else(|_| output("uptime", &[]));
    println!("\n## {what}\n");
    println!(
        "- commit {} on {}; {} cores; load {}",
        output("git", &["rev-parse", "--short", "HEAD"]),
        output("uname", &["-srm"]),
        std::thread::available_parallelism().map_or(0, std::num::NonZero::get),
        load.trim()
    );
}

/// Runs `cargo <args>` with `env`; false when it fails.
fn cargo(args: &[&str], env: &[(&str, String)]) -> bool {
    let mut command = Command::new("cargo");
    command.args(args).current_dir(workspace());
    for (k, v) in env {
        command.env(k, v);
    }
    command.status().is_ok_and(|s| s.success())
}

/// A benchmark - the ignored test `name` in `package`'s test file `file`, in a release build. Its table goes to
/// standard output.
fn bench_test(package: &str, file: &str, name: &str, env: &[(&str, String)]) -> bool {
    let args = [
        "test",
        "--release",
        "--locked",
        "-p",
        package,
        "--test",
        file,
        "--",
        "--ignored",
        "--nocapture",
    ];
    cargo(&[&args[..], &["--exact", name]].concat(), env)
}

/// A broker of its own, on a free port and an empty data directory.
struct Running {
    child: Child,
    addr: String,
    data: PathBuf,
}

impl Running {
    fn start(fsync: &str) -> Result<Self, String> {
        let port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr())
            .map_err(|e| e.to_string())?
            .port();
        let addr = format!("127.0.0.1:{port}");
        let data = target_dir().join(format!("bench-data-{}-{port}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let binary = target_dir().join("release").join("openduct");
        let log = std::fs::File::create(target_dir().join(format!("bench-broker-{port}.log")))
            .map_err(|e| e.to_string())?;
        let child = Command::new(&binary)
            .args(["serve", "--listen", &addr, "--fsync", fsync, "--log-dir", "none"])
            .arg("--data-dir")
            .arg(&data)
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", binary.display()))?;
        let running = Self { child, addr, data };
        let wanted: SocketAddr = running.addr.parse().map_err(|e| format!("{e}"))?;
        let begun = Instant::now();
        while TcpStream::connect_timeout(&wanted, Duration::from_millis(200)).is_err() {
            if begun.elapsed() > Duration::from_secs(30) {
                return Err(format!(
                    "the broker did not listen on {} within 30 s",
                    running.addr
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(running)
    }

    fn env(&self) -> Vec<(&'static str, String)> {
        vec![
            ("BENCH_BROKER", self.addr.clone()),
            ("BENCH_BROKER_PID", self.child.id().to_string()),
        ]
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

fn with(mut env: Vec<(&'static str, String)>, more: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    env.extend(more.iter().map(|(k, v)| (*k, (*v).to_owned())));
    env
}

/// The scenarios that need a broker of their own, with `fsync`.
fn against_a_broker(ask: &Ask, fsync: &str) -> Result<bool, String> {
    let mut ok = true;
    for scenario in ask
        .scenarios
        .iter()
        .filter(|s| matches!(**s, "broker" | "latency" | "pipeline"))
    {
        let broker = Running::start(fsync)?;
        describe(&format!("{scenario}, --fsync {fsync}"));
        ok &= match *scenario {
            "broker" => {
                let quick: &[(&str, &str)] = &[
                    ("BENCH_SIZES", "200"),
                    ("BENCH_PARTS", "1,8"),
                    ("BENCH_SECS", "3"),
                ];
                bench_test(
                    "openduct-broker",
                    "bench_broker",
                    "broker_throughput",
                    &with(broker.env(), if ask.quick { quick } else { &[] }),
                )
            }
            "latency" => {
                let one = &[
                    ("BENCH_SIZES", "200"),
                    ("BENCH_PARTS", "1"),
                    ("BENCH_BATCH", "1"),
                    ("BENCH_CONNS", "1"),
                ];
                bench_test(
                    "openduct-broker",
                    "bench_broker",
                    "broker_throughput",
                    &with(broker.env(), one),
                )
            }
            _ => {
                let records = if ask.quick { "200000" } else { "1000000" };
                let log = &[
                    ("BENCH_PARTS", "8"),
                    ("BENCH_COPIES", "1,8"),
                    ("BENCH_RECORDS", records),
                ];
                bench_test(
                    "openduct",
                    "bench_pipeline",
                    "pipeline_throughput",
                    &with(broker.env(), log),
                )
            }
        };
    }
    if ask.scenarios.contains(&"workflow") {
        describe(&format!("workflow, --fsync {fsync}"));
        let start_args = format!("--fsync {fsync}");
        let runs = if ask.quick { "5000" } else { "20000" };
        let env = [
            ("BENCH_START_ARGS", start_args),
            ("BENCH_RUNS", runs.to_owned()),
            ("BENCH_CASES", "10:none,50:none,50:100000".to_owned()),
        ];
        ok &= bench_test("openduct", "bench_workflow", "one_workflow_throughput", &env);
    }
    Ok(ok)
}

pub(crate) fn run(args: &[String]) -> ExitCode {
    let ask = match ask(args) {
        Ok(a) => a,
        Err(why) => {
            eprintln!(
                "xtask: {why}\nusage: cargo xtask bench [{}] [--fsync always|never|both] [--quick]",
                SCENARIOS.join("] [")
            );
            return ExitCode::from(2);
        }
    };
    eprintln!("== cargo build --release --locked -p openduct");
    if !cargo(&["build", "--release", "--locked", "-p", "openduct"], &[]) {
        eprintln!("xtask: the release build failed");
        return ExitCode::FAILURE;
    }
    println!("# OpenDuct benchmarks");
    let mut ok = true;
    for fsync in &ask.fsync {
        match against_a_broker(&ask, fsync) {
            Ok(done) => ok &= done,
            Err(why) => {
                eprintln!("xtask: {why}");
                return ExitCode::FAILURE;
            }
        }
    }
    if ask.scenarios.contains(&"micro") {
        describe("micro: one pipeline's work per message, one thread");
        ok &= bench_test(
            "openduct-pipeline",
            "bench_micro",
            "pipeline_work_per_message",
            &[],
        );
    }
    if ok { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
