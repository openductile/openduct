// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's goal across its runs: how many of its measured runs met it, missed it or could not be measured, in
//! all and for each day - worked out from the runs' own records as the other metrics are, so it says the same in a
//! history that keeps whole runs and in one that keeps only outlines.

use std::collections::BTreeMap;

use serde_json::{Value, json};

/// One period's count.
#[derive(Debug, Default, Clone, Copy)]
struct Count {
    met: u64,
    missed: u64,
    not_measured: u64,
    /// The measured numbers added up (`value`, and `of` where the goal has one): only of runs that were measured.
    value: f64,
    of: f64,
    with_of: bool,
}

impl Count {
    fn add(&mut self, goal: &Value) {
        match goal.get("status").and_then(Value::as_str) {
            Some("met") => self.met += 1,
            Some("missed") => self.missed += 1,
            _ => {
                self.not_measured += 1;
                return;
            }
        }
        self.value += goal.get("value").and_then(Value::as_f64).unwrap_or(0.0);
        if let Some(of) = goal.get("of").and_then(Value::as_f64) {
            self.of += of;
            self.with_of = true;
        }
    }

    fn to_json(self) -> serde_json::Map<String, Value> {
        let mut out = serde_json::Map::new();
        out.insert("met".to_owned(), json!(self.met));
        out.insert("missed".to_owned(), json!(self.missed));
        out.insert("not_measured".to_owned(), json!(self.not_measured));
        let held = self.met + self.missed;
        #[allow(clippy::cast_precision_loss)] // run counts
        let percent = if held == 0 {
            Value::Null
        } else {
            json!((self.met as f64 / held as f64 * 1000.0).round() / 10.0)
        };
        out.insert("met_percent".to_owned(), percent);
        out.insert("value".to_owned(), json!(self.value));
        if self.with_of {
            out.insert("of".to_owned(), json!(self.of));
        }
        out
    }
}

/// The day (UTC) a run was kept, as `2026-12-06`.
pub(crate) fn day_of(run: &Value) -> String {
    run.get("at")
        .and_then(Value::as_i64)
        .map(openduct_flow::runner::iso)
        .and_then(|t| t.get(..10).map(str::to_owned))
        .unwrap_or_default()
}

/// What `runs` (newest first) say of their workflow's goal; null when none of them has one.
pub(crate) fn measure(runs: &[Value]) -> Value {
    let mut all = Count::default();
    let mut days: BTreeMap<String, Count> = BTreeMap::new();
    let mut latest = None;
    for run in runs {
        let Some(goal) = run.get("goal").filter(|g| g.is_object()) else {
            continue;
        };
        if latest.is_none() {
            latest = Some(goal);
        }
        all.add(goal);
        days.entry(day_of(run)).or_default().add(goal);
    }
    let Some(latest) = latest else {
        return Value::Null;
    };
    let mut out = all.to_json();
    for name in ["what", "target", "unit"] {
        if let Some(v) = latest.get(name) {
            out.insert(name.to_owned(), v.clone());
        }
    }
    out.insert(
        "latest".to_owned(),
        latest.get("says").cloned().unwrap_or(Value::Null),
    );
    let by_day: Vec<Value> = days
        .into_iter()
        .rev()
        .map(|(day, count)| {
            let mut one = count.to_json();
            one.insert("day".to_owned(), json!(day));
            Value::Object(one)
        })
        .collect();
    out.insert("by_day".to_owned(), Value::Array(by_day));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_met_and_missed_are_counted_in_all_and_by_day() {
        let run = |at: i64, status: &str, value: u64, of: u64| {
            json!({ "status": "done", "at": at, "goal": { "status": status, "value": value, "of": of,
                "what": "All paid", "target": "at least 95%", "unit": "invoices", "says": format!("{value} of {of}") } })
        };
        let day = 86_400_000_i64;
        let runs = vec![
            run(1_796_000_000_000 + day, "met", 412, 415),
            run(1_796_000_000_000 + day, "missed", 300, 415),
            json!({ "status": "done", "at": 1_796_000_000_000_i64 + day, "goal": { "status": "not_measured", "says": "not measured: the measure is empty" } }),
            run(1_796_000_000_000, "met", 100, 100),
            json!({ "status": "failed", "at": 1_796_000_000_000_i64 }),
        ];
        let m = measure(&runs);
        assert_eq!(
            (
                m["met"].as_u64(),
                m["missed"].as_u64(),
                m["not_measured"].as_u64()
            ),
            (Some(2), Some(1), Some(1))
        );
        assert_eq!(m["met_percent"], 66.7);
        assert_eq!(m["latest"], "412 of 415");
        assert_eq!(m["target"], "at least 95%");
        assert_eq!(m["by_day"].as_array().map(Vec::len), Some(2));
        assert_eq!(m["by_day"][0]["day"], "2026-12-01");
        assert_eq!(m["by_day"][0]["met"], 1);
        assert_eq!(m["by_day"][0]["missed"], 1);
        assert_eq!(m["by_day"][0]["value"], 712.0);
        assert_eq!(m["by_day"][0]["of"], 830.0);
        assert_eq!(m["by_day"][1]["day"], "2026-11-30");
        assert_eq!(m["by_day"][1]["met_percent"], 100.0);
        assert_eq!(measure(&[json!({ "status": "done" })]), Value::Null);
    }
}
