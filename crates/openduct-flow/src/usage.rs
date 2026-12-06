// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a real run used, and what the runs of this process are doing now.
//!
//! **What a run used** - its AI calls and their tokens, the bytes that came in (what started it, and what its HTTP,
//! app and AI steps were answered) and the bytes it sent out (what those steps sent) - is counted while it runs and
//! kept with it in its history, as counts only: never a value. The installation's usage, by day and workspace, is
//! added up from those histories, so it always equals them.
//!
//! **What is going** - how many runs and polls are going in this process now, and when the last run began and ended -
//! tells whoever upgrades or stops the installation whether it is busy.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use serde_json::{Value as Json, json};

/// What one run used so far.
#[derive(Debug, Default)]
struct Used {
    ai_calls: AtomicU64,
    ai_tokens_in: AtomicU64,
    ai_tokens_out: AtomicU64,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
}

tokio::task_local! {
    /// The run going on this task: a run's steps all run on its own task.
    static RUN: Arc<Used>;
}

/// Runs `work` - one run, or one part of a run that waits - counting what it uses; [`so_far`] reads it from within.
pub(crate) async fn counted<F: Future>(work: F) -> F::Output {
    RUN.scope(Arc::default(), work).await
}

fn add(counter: impl Fn(&Used) -> &AtomicU64, n: u64) {
    if n > 0 {
        let _ = RUN.try_with(|used| counter(used).fetch_add(n, Ordering::Relaxed));
    }
}

/// An AI call answered in the run going, with the tokens the model reported.
pub(crate) fn ai_call(tokens_in: Option<u64>, tokens_out: Option<u64>) {
    add(|u| &u.ai_calls, 1);
    add(|u| &u.ai_tokens_in, tokens_in.unwrap_or(0));
    add(|u| &u.ai_tokens_out, tokens_out.unwrap_or(0));
}

/// Bytes that came in to the run going: what started it, an answer one of its steps was given.
pub(crate) fn received(bytes: usize) {
    add(|u| &u.bytes_in, u64::try_from(bytes).unwrap_or(u64::MAX));
}

/// Bytes the run going sent out: a request one of its steps made.
pub(crate) fn sent(bytes: usize) {
    add(|u| &u.bytes_out, u64::try_from(bytes).unwrap_or(u64::MAX));
}

/// What the run going on this task used so far, as its history keeps it; none outside a run (a test, a preview).
pub(crate) fn so_far() -> Option<Json> {
    RUN.try_with(|u| {
        let n = |c: &AtomicU64| c.load(Ordering::Relaxed);
        json!({
            "ai_calls": n(&u.ai_calls),
            "ai_tokens_in": n(&u.ai_tokens_in),
            "ai_tokens_out": n(&u.ai_tokens_out),
            "bytes_in": n(&u.bytes_in),
            "bytes_out": n(&u.bytes_out),
        })
    })
    .ok()
}

/// The workflows whose history this process wrote to since it was last asked: what the installation's usage reads.
static WRITTEN: std::sync::Mutex<std::collections::BTreeSet<String>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// A run of `workflow` was written to its history.
pub fn written(workflow: &str) {
    if let Ok(mut written) = WRITTEN.lock()
        && !written.contains(workflow)
    {
        written.insert(workflow.to_owned());
    }
}

/// The workflows whose history this process wrote to since this was last asked.
#[must_use]
pub fn histories_written() -> std::collections::BTreeSet<String> {
    WRITTEN
        .lock()
        .map(|mut w| std::mem::take(&mut *w))
        .unwrap_or_default()
}

static RUNS_GOING: AtomicU64 = AtomicU64::new(0);
static POLLS_GOING: AtomicU64 = AtomicU64::new(0);
static LAST_BEGAN: AtomicI64 = AtomicI64::new(0);
static LAST_ENDED: AtomicI64 = AtomicI64::new(0);

/// A run or a poll going: counted from when it is made until it is dropped.
#[derive(Debug)]
pub(crate) struct Going {
    run: bool,
}

impl Going {
    /// A run begins.
    pub(crate) fn run() -> Self {
        RUNS_GOING.fetch_add(1, Ordering::Relaxed);
        LAST_BEGAN.store(crate::runner::now_ms(), Ordering::Relaxed);
        Self { run: true }
    }

    /// A poll, or other work of a trigger (a renewal), begins.
    pub(crate) fn poll() -> Self {
        POLLS_GOING.fetch_add(1, Ordering::Relaxed);
        Self { run: false }
    }
}

impl Drop for Going {
    fn drop(&mut self) {
        if self.run {
            RUNS_GOING.fetch_sub(1, Ordering::Relaxed);
            LAST_ENDED.store(crate::runner::now_ms(), Ordering::Relaxed);
        } else {
            POLLS_GOING.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// What the runs of this process are doing now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Activity {
    /// Runs going now.
    pub runs_going: u64,
    /// Polls going now, and other work of triggers (renewing an app's webhook).
    pub polls_going: u64,
    /// When the last run began, and when the last one ended, in milliseconds since 1970; none since it started.
    pub last_run_began: Option<i64>,
    pub last_run_ended: Option<i64>,
}

/// What the runs of this process are doing now.
#[must_use]
pub fn activity() -> Activity {
    let at = |a: &AtomicI64| Some(a.load(Ordering::Relaxed)).filter(|ms| *ms > 0);
    Activity {
        runs_going: RUNS_GOING.load(Ordering::Relaxed),
        polls_going: POLLS_GOING.load(Ordering::Relaxed),
        last_run_began: at(&LAST_BEGAN),
        last_run_ended: at(&LAST_ENDED),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_run_counts_what_it_used_and_nothing_counts_outside_one() {
        ai_call(Some(5), Some(6));
        assert_eq!(so_far(), None, "outside a run nothing is counted");
        let inside = counted(async {
            ai_call(Some(12), Some(3));
            ai_call(None, Some(1));
            received(100);
            sent(40);
            sent(0);
            so_far().unwrap()
        })
        .await;
        assert_eq!(
            inside,
            json!({ "ai_calls": 2, "ai_tokens_in": 12, "ai_tokens_out": 4, "bytes_in": 100, "bytes_out": 40 })
        );
        // Another run starts from nothing.
        let other = counted(async { so_far().unwrap() }).await;
        assert_eq!(other["ai_calls"], 0);
    }

    #[test]
    fn runs_going_are_counted_while_they_go() {
        let before = activity();
        let run = Going::run();
        let poll = Going::poll();
        let during = activity();
        assert!(during.runs_going > before.runs_going || during.runs_going >= 1);
        assert!(during.last_run_began.is_some());
        drop(run);
        drop(poll);
        assert!(activity().last_run_ended.is_some());
    }
}
