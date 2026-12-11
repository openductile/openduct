// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What is added up: each run kept in a workflow's history, counted on the day it was kept (UTC) for the workflow's
//! workspace - by how it ended, with the AI calls and tokens and the bytes it used. Counts only.
//!
//! A run that waits (a form, an approval) is kept each time it stops and when it ends: it is counted as a run once,
//! when it ends, and what each part used is added as it is kept - as the history shows one run for it. Each of its
//! records holds what the whole run used so far (`usage`) and what the parts before had used (`usage_before`): the
//! part's own is the one less the other.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// How long a day's counts are kept.
pub(crate) const KEPT_DAYS: i64 = 400;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// One day's counts for one workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Counts {
    /// Runs that ran through.
    pub done: u64,
    /// Runs that failed.
    pub failed: u64,
    /// Runs that stopped at a condition.
    pub skipped: u64,
    /// Scheduled times not run because runs were on hold.
    pub held: u64,
    pub ai_calls: u64,
    pub ai_tokens_in: u64,
    pub ai_tokens_out: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
}

impl Counts {
    pub(crate) fn add(&mut self, other: &Self) {
        self.done += other.done;
        self.failed += other.failed;
        self.skipped += other.skipped;
        self.held += other.held;
        self.ai_calls += other.ai_calls;
        self.ai_tokens_in += other.ai_tokens_in;
        self.ai_tokens_out += other.ai_tokens_out;
        self.bytes_in += other.bytes_in;
        self.bytes_out += other.bytes_out;
    }

    /// As the usage answer shows them.
    pub(crate) fn shown(&self) -> Value {
        json!({
            "runs": { "done": self.done, "failed": self.failed, "skipped": self.skipped, "held": self.held },
            "ai": { "calls": self.ai_calls, "tokens_in": self.ai_tokens_in, "tokens_out": self.ai_tokens_out },
            "bytes": { "in": self.bytes_in, "out": self.bytes_out },
        })
    }
}

/// The day (`YYYY-MM-DD`, UTC) a time in milliseconds since 1970 falls on.
pub(crate) fn day_of(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms)
        .map_or_else(|| "1970-01-01".to_owned(), |t| t.format("%Y-%m-%d").to_string())
}

/// The first day still kept, today being the day of `now_ms`.
pub(crate) fn first_kept(now_ms: i64) -> String {
    day_of(now_ms - (KEPT_DAYS - 1) * DAY_MS)
}

/// Whether `text` is a day as `YYYY-MM-DD`.
pub(crate) fn is_day(text: &str) -> bool {
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok() && text.len() == 10
}

/// The day before or after `day` by `days`.
pub(crate) fn day_shift(day: &str, days: i64) -> String {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.checked_add_signed(chrono::TimeDelta::days(days)))
        .map_or_else(|| day.to_owned(), |d| d.format("%Y-%m-%d").to_string())
}

/// Every day's counts, by day and workspace.
pub(crate) type Days = BTreeMap<(String, String), Counts>;

/// Adds one record of a history to `days`, for `workspace`: the key it changed, if any.
pub(crate) fn fold(days: &mut Days, workspace: &str, run: &Value, now_ms: i64) -> Option<(String, String)> {
    let at = run.get("at").and_then(Value::as_i64).unwrap_or(now_ms);
    let mut add = Counts::default();
    match run.get("status").and_then(Value::as_str) {
        Some("done") => add.done = 1,
        Some("failed") => add.failed = 1,
        Some("skipped") => add.skipped = 1,
        Some("held") => add.held = 1,
        // A run that waits is counted when it ends.
        _ => {}
    }
    if let Some(used) = run.get("usage") {
        // What the parts before used was added when they were kept.
        let of = |from: Option<&Value>, name: &str| {
            from.and_then(|u| u.get(name))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let before = run.get("usage_before");
        let n = |name: &str| of(Some(used), name).saturating_sub(of(before, name));
        add.ai_calls = n("ai_calls");
        add.ai_tokens_in = n("ai_tokens_in");
        add.ai_tokens_out = n("ai_tokens_out");
        add.bytes_in = n("bytes_in");
        add.bytes_out = n("bytes_out");
    }
    if add == Counts::default() {
        return None;
    }
    let key = (day_of(at), workspace.to_owned());
    days.entry(key.clone()).or_default().add(&add);
    Some(key)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DEC_5: i64 = 1_764_928_800_000; // 2025-12-05T10:00:00Z

    #[test]
    fn runs_are_counted_by_how_they_ended_on_their_day_for_their_workspace() {
        let mut days = Days::new();
        let used = json!({ "ai_calls": 2, "ai_tokens_in": 30, "ai_tokens_out": 7, "bytes_in": 100, "bytes_out": 50 });
        fold(
            &mut days,
            "a",
            &json!({ "status": "done", "at": DEC_5, "usage": used }),
            0,
        );
        fold(&mut days, "a", &json!({ "status": "failed", "at": DEC_5 }), 0);
        fold(&mut days, "a", &json!({ "status": "skipped", "at": DEC_5 }), 0);
        fold(&mut days, "a", &json!({ "status": "held", "at": DEC_5 }), 0);
        fold(
            &mut days,
            "b",
            &json!({ "status": "done", "at": DEC_5 + DAY_MS }),
            0,
        );
        let a = &days[&("2025-12-05".to_owned(), "a".to_owned())];
        assert_eq!((a.done, a.failed, a.skipped, a.held), (1, 1, 1, 1));
        assert_eq!((a.ai_calls, a.ai_tokens_in, a.ai_tokens_out), (2, 30, 7));
        assert_eq!((a.bytes_in, a.bytes_out), (100, 50));
        assert_eq!(days[&("2025-12-06".to_owned(), "b".to_owned())].done, 1);
        assert_eq!(days.len(), 2, "per day and per workspace");
    }

    #[test]
    fn a_run_that_waits_is_counted_once_when_it_ends_and_each_part_s_usage_added() {
        let mut days = Days::new();
        let part = |status: &str, tokens: u64| json!({ "status": status, "at": DEC_5, "usage": { "ai_calls": 1, "ai_tokens_in": tokens } });
        assert!(fold(&mut days, "a", &part("waiting", 10), 0).is_some());
        fold(&mut days, "a", &part("waiting", 20), 0);
        fold(&mut days, "a", &part("done", 5), 0);
        let a = &days[&("2025-12-05".to_owned(), "a".to_owned())];
        assert_eq!((a.done, a.ai_calls, a.ai_tokens_in), (1, 3, 35));
        // A later part's record holds the whole run's usage, and what the parts before used: only its own is added.
        let mut days = Days::new();
        let first = json!({ "ai_calls": 1, "ai_tokens_in": 10, "bytes_in": 100 });
        let whole = json!({ "ai_calls": 3, "ai_tokens_in": 35, "bytes_in": 150 });
        fold(
            &mut days,
            "a",
            &json!({ "status": "waiting", "at": DEC_5, "usage": first }),
            0,
        );
        let last = json!({ "status": "done", "at": DEC_5, "usage": whole, "usage_before": first });
        fold(&mut days, "a", &last, 0);
        let a = &days[&("2025-12-05".to_owned(), "a".to_owned())];
        assert_eq!((a.done, a.ai_calls, a.ai_tokens_in, a.bytes_in), (1, 3, 35, 150));
        // A waiting part that used nothing changes nothing.
        assert!(fold(&mut days, "a", &json!({ "status": "waiting", "at": DEC_5 }), 0).is_none());
    }

    #[test]
    fn days_are_told_and_counted_back_and_counts_add_up() {
        assert_eq!(day_of(DEC_5), "2025-12-05");
        assert_eq!(first_kept(DEC_5), "2024-11-01");
        assert!(is_day("2026-02-28") && !is_day("2026-02-30") && !is_day("26-2-1"));
        assert_eq!(day_shift("2026-03-01", -1), "2026-02-28");
        let mut total = Counts::default();
        total.add(&Counts {
            done: 2,
            bytes_out: 9,
            ..Counts::default()
        });
        total.add(&Counts {
            done: 1,
            failed: 1,
            ..Counts::default()
        });
        assert_eq!(
            total.shown()["runs"],
            json!({ "done": 3, "failed": 1, "skipped": 0, "held": 0 })
        );
        assert_eq!(total.shown()["bytes"]["out"], 9);
    }
}
