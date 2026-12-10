// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! How far a runner may take its journals away: in each partition, up to the first record a run still going (or
//! about to run again) needs - or, with none going, up to the end. The runner takes them away as it commits.

use std::collections::HashMap;

/// Where each run going began its journal, and where each partition's journal ends.
#[derive(Debug, Default)]
pub(crate) struct Floors {
    inner: std::sync::Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    /// The first journal record each run going needs, by its record (`partition`, `offset`).
    going: HashMap<(i32, i64), i64>,
    /// Where each partition's journal ends, as far as this runner knows.
    end: HashMap<i32, i64>,
    /// What was taken away already, by partition.
    trimmed: HashMap<i32, i64>,
}

impl Floors {
    /// The partitions taken up, each journal's end: what was known before is forgotten.
    pub(crate) fn begin(&self, ends: HashMap<i32, i64>) {
        if let Ok(mut inner) = self.inner.lock() {
            *inner = Inner {
                end: ends,
                ..Inner::default()
            };
        }
    }

    /// The run of record `run` in `partition` needs its journal from `first` on.
    pub(crate) fn needs(&self, partition: i32, run: i64, first: i64) {
        if let Ok(mut inner) = self.inner.lock() {
            let at = inner.going.entry((partition, run)).or_insert(first);
            *at = (*at).min(first);
        }
    }

    /// The run of record `run` in `partition` wrote a batch at `at`.
    pub(crate) fn wrote(&self, partition: i32, run: i64, at: i64) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.going.entry((partition, run)).or_insert(at);
            let end = inner.end.entry(partition).or_insert(0);
            *end = (*end).max(at + 1);
        }
    }

    /// The run of record `run` in `partition` is kept in its history: its journal is done with.
    pub(crate) fn ended(&self, partition: i32, run: i64) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.going.remove(&(partition, run));
        }
    }

    /// What may be taken away now: in each partition known, everything before this.
    pub(crate) fn due(&self) -> Vec<(i32, i64)> {
        let Ok(inner) = self.inner.lock() else {
            return Vec::new();
        };
        inner
            .end
            .iter()
            .filter_map(|(&partition, &end)| {
                let floor = inner
                    .going
                    .iter()
                    .filter(|((p, _), _)| *p == partition)
                    .map(|(_, first)| *first)
                    .min()
                    .unwrap_or(end);
                (floor > inner.trimmed.get(&partition).copied().unwrap_or(0)).then_some((partition, floor))
            })
            .collect()
    }

    /// Everything before `at` in `partition` is taken away.
    pub(crate) fn trimmed(&self, partition: i32, at: i64) {
        if let Ok(mut inner) = self.inner.lock() {
            let t = inner.trimmed.entry(partition).or_insert(0);
            *t = (*t).max(at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_journal_is_taken_away_up_to_what_a_run_going_needs() {
        let floors = Floors::default();
        floors.begin([(0, 10)].into());
        assert_eq!(floors.due(), [(0, 10)], "nothing going: up to the end");
        floors.trimmed(0, 10);
        assert!(floors.due().is_empty());
        floors.wrote(0, 500, 12);
        floors.wrote(0, 501, 13);
        floors.wrote(0, 500, 14);
        assert_eq!(floors.due(), [(0, 12)], "run 500 needs its record at 12");
        floors.trimmed(0, 12);
        assert!(floors.due().is_empty());
        floors.ended(0, 500);
        assert_eq!(floors.due(), [(0, 13)]);
        floors.ended(0, 501);
        assert_eq!(floors.due(), [(0, 15)]);
        floors.needs(0, 600, 11);
        floors.trimmed(0, 15);
        assert!(floors.due().is_empty(), "never back");
    }
}
