// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an installation may set for scripts: how many run at once (the rest wait their turn, none refused) and how
//! much memory each process may take.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use openduct_script::{Isolated, Language, MEMORY, Script};
use serde_json::Map;

fn program() -> Isolated {
    Isolated::new(PathBuf::from(env!("CARGO_BIN_EXE_openduct-python")))
}

fn script(language: Language, code: &str, time: Duration) -> Script {
    Script {
        language,
        code: code.to_owned(),
        names: Map::new(),
        time,
    }
}

/// A script that keeps its process busy for `ms` milliseconds and answers when it started and ended, by its own
/// clock.
fn busy(ms: u64, time: Duration) -> Script {
    script(
        Language::JavaScript,
        &format!(
            "const start = Date.now(); while (Date.now() - start < {ms}) {{}} return [start, Date.now()];"
        ),
        time,
    )
}

/// Runs `count` copies of `s` on `runner` all at once; their answers' [start, end] times, and how long it took.
fn all_at_once(runner: &Isolated, s: &Script, count: usize) -> (Vec<(i64, i64)>, Duration) {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let started = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..count {
            let (runner, s) = (runner.clone(), s.clone());
            set.spawn(async move { runner.run(&s).await });
        }
        let mut spans = Vec::new();
        while let Some(done) = set.join_next().await {
            let answer = done
                .unwrap()
                .unwrap_or_else(|f| panic!("a script failed: {}", f.error));
            let span = answer.result.as_array().unwrap().clone();
            spans.push((span[0].as_i64().unwrap(), span[1].as_i64().unwrap()));
        }
        (spans, started.elapsed())
    })
}

/// The most of `spans` that were running at the same moment.
fn most_at_once(spans: &[(i64, i64)]) -> usize {
    spans
        .iter()
        .map(|(start, _)| spans.iter().filter(|(s, e)| s <= start && start < e).count())
        .max()
        .unwrap_or(0)
}

#[test]
fn scripts_beyond_the_number_at_once_wait_their_turn_and_every_one_finishes() {
    let runner = program().with_at_once(2);
    let (spans, took) = all_at_once(&runner, &busy(400, Duration::from_secs(5)), 7);
    assert_eq!(spans.len(), 7, "none refused, none lost");
    assert!(
        most_at_once(&spans) <= 2,
        "never more than two at once: {spans:?}"
    );
    assert!(
        took >= Duration::from_millis(4 * 400),
        "seven of 0.4 s, two at a time, take four turns: {took:?}"
    );
}

#[test]
fn a_script_that_waits_its_turn_still_has_all_its_time() {
    // One at a time, each busy for 0.6 s with 1 s of its own: the last waits about 1.8 s, longer than its time,
    // and is not stopped for it - its time starts when it does.
    let runner = program().with_at_once(1);
    let (spans, took) = all_at_once(&runner, &busy(600, Duration::from_secs(1)), 4);
    assert_eq!(spans.len(), 4);
    assert_eq!(most_at_once(&spans), 1, "one at a time: {spans:?}");
    assert!(took >= Duration::from_millis(4 * 600), "{took:?}");
}

#[test]
fn without_a_number_scripts_are_not_held_back() {
    let (spans, _) = all_at_once(&program(), &busy(300, Duration::from_secs(5)), 3);
    assert_eq!(spans.len(), 3);
}

#[test]
fn the_memory_given_is_checked_and_1_gib_unless_said() {
    assert_eq!(program().memory(), MEMORY);
    assert_eq!(
        program().with_memory_mib(768).unwrap().memory(),
        768 * 1024 * 1024
    );
    let too_little = program().with_memory_mib(16).unwrap_err();
    assert!(too_little.contains("512 to 65536 MiB"), "{too_little}");
}

/// The operating system holds a script's process to the memory given (on Linux: macOS keeps no address-space limit).
#[cfg(target_os = "linux")]
#[test]
fn a_script_is_held_to_the_memory_the_installation_gives() {
    use serde_json::{Value as Json, json};
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let big = script(
        Language::Python,
        "x = 'a' * (700 * 1024 ** 2)\nresult = len(x)",
        // Making 700 MiB in a test build on a busy runner took longer than 20 s (CI, 2026-12-10): the time is not
        // what is tested here.
        Duration::from_secs(120),
    );
    let small = program().with_memory_mib(512).unwrap();
    let stopped = rt.block_on(small.run(&big)).unwrap_err();
    assert_eq!(
        stopped.error,
        "the script used more memory than a script may: it was stopped"
    );
    let roomy = program().with_memory_mib(4096).unwrap();
    let answer = rt.block_on(roomy.run(&big)).unwrap();
    assert_eq!(answer.result, json!(700 * 1024 * 1024));
    let fits = rt
        .block_on(small.run(&script(
            Language::JavaScript,
            "return [1, 2, 3].length;",
            Duration::from_secs(5),
        )))
        .unwrap();
    assert_eq!(fits.result, Json::from(3), "a script that fits runs");
}
