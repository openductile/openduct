// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's journal: each step's record kept on the broker as the run goes, so that a run cut short - its node lost,
//! its program stopped - takes the steps that had finished from the journal when it runs again, and goes on from the
//! first one that had not. It is the same record a run that waits keeps of its steps ([`crate::run`]'s replay), kept
//! here while the run goes rather than when it stops.
//!
//! **Where.** Each workflow has a topic of its own for it, `<id>.steps`, with a partition for each partition of what
//! starts its runs: the run of record `p-o` writes to partition `p`, so the member of the group that runs that
//! partition is the one that reads its journals. A record is one batch of steps, keyed by the run's id.
//!
//! **When.** A step that acts outside - a request, a message, a model asked, a row written - has its record written,
//! with every record made since, as soon as it ends, and the next step waits for that; the steps that only work
//! something out (`set`, `if`, `list`, ...) are written with the next one, or every [`BATCH_STEPS`] steps or
//! [`BATCH_BYTES`]. So a crash repeats at most the step that was going, and the steps that only worked something out
//! since the last one that acted.
//!
//! **How much.** A run's journal holds at most [`MAX_KEPT`] (8 MB, what a run that waits keeps); past it, the run's
//! later steps are not kept, and a crash repeats them. Once a run is kept in its history its journal is done with: the
//! runner takes the journal's records away up to the first one a run still going needs, at each commit (once a
//! second); the topic itself keeps nothing longer than [`RETENTION`].
//!
//! **Keep nothing.** In an installation that keeps no record values, each batch is written sealed with the studio's
//! key (as a run that waits is: [`crate::waits::Seal`]), bound to its run; with no key to seal with, no journal is
//! kept, and a run cut short runs again from its first step, as before. "Turning keeping off" deletes the journals.
//!
//! **Which journal is the run's.** Every time a run is started it writes as a new attempt, on from where the journal
//! it read ended, naming the records of that journal it set aside (a step whose settings changed since, and every one
//! after it). A journal read back with a gap, two attempts writing over each other (a node thought lost still
//! running), or records from before its start already taken away, is not used: the run starts from its first step.
//!
//! **Which runs.** Every run a workflow's runner starts: of the records its trigger gives - a scheduled time too, whose
//! record's place is committed before it runs, found again by the batch it writes as it begins - and of the answers
//! a run that waits goes on with (a journal of their own, `<id>.answers.steps`: their records' places are not the
//! trigger's). A run's steps and the workflows its steps run write to the one journal.
//!
//! **A stop.** A runner that stops hands its runs over at the start of their next step, rather than cut a step off
//! ([`handover`]).

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value as Json;

mod floors;
mod handover;
mod read;
mod write;

pub(crate) use floors::Floors;
pub(crate) use handover::{Going, Handover, Next};
pub(crate) use read::{Found, scan};
pub(crate) use write::Progress;

/// The most a run's journal holds, in bytes as JSON: what a run that waits keeps.
pub(crate) const MAX_KEPT: usize = crate::waits::MAX_STATE;
/// Steps that only work something out are written once this many wait.
pub(crate) const BATCH_STEPS: usize = 256;
/// ... or once they hold this many bytes.
pub(crate) const BATCH_BYTES: usize = 256 * 1024;
/// The longest a journal's record is kept, whatever happens to its run: past the longest a run takes, with time to
/// spare for a workflow that was off when its node was lost.
pub(crate) const RETENTION: Duration = Duration::from_secs(24 * 3600);
/// The most partitions a journal topic has: a workflow started by a topic of more keeps no journal for the others.
pub(crate) const MAX_PARTITIONS: i32 = 256;

/// The header a record run again from its failed step names its run in: the first run's id, which its requests'
/// keys are made from.
pub const AGAIN: &str = "openduct-again";
/// The header a record run again from its failed step carries the steps that had ended in: their records, as a
/// JSON list, as the run's history kept them.
pub const STEPS: &str = "openduct-steps";

/// What a run of a workflow's runner starts with besides its event.
#[derive(Debug, Default)]
pub(crate) struct Resume {
    /// Its own journal, from before it was cut short.
    pub(crate) chain: Option<Chain>,
    /// The steps it was given: it is run again from its failed step.
    pub(crate) given: Vec<Json>,
    /// Where it writes its journal as it goes.
    pub(crate) progress: Option<Arc<Progress>>,
    /// What its requests' keys are made from: its run's id, or the first run's.
    pub(crate) key_base: String,
}

/// The journal topic of the workflow `id`.
pub(crate) fn topic_of(id: &str) -> String {
    format!("{}{id}.steps", crate::runner::PREFIX)
}

/// Makes the journal topic of workflow `id`, with a partition for each of the `partitions` its runs start from.
pub(crate) async fn prepare(
    client: &mut openduct_broker::client::Routed,
    id: &str,
    partitions: i32,
) -> Result<(), String> {
    let topic = topic_of(id);
    let have = client
        .topics()
        .await
        .map_err(|e| format!("cannot list topics: {e}"))?;
    if have.iter().any(|t| t.name == topic) {
        return Ok(());
    }
    let retention = i64::try_from(RETENTION.as_millis()).unwrap_or(i64::MAX);
    match client
        .create_topic(&topic, partitions.clamp(1, MAX_PARTITIONS), Some(retention))
        .await
    {
        Ok(()) | Err(openduct_broker::client::ClientError::Refused { code: 36, .. }) => Ok(()),
        Err(e) => Err(format!("cannot make the topic {topic}: {e}")),
    }
}

/// Where a step's record in a run's journal came from: the steps given with the run (a run that waited, a run run
/// again from its failed step), or the journal's own records, by their place in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Origin {
    Given(usize),
    Chain(usize),
}

/// A run's journal as its records are read, in order: its steps (those set aside as `None`), the given steps set
/// aside, and whether it can be used.
#[derive(Debug, Default, Clone)]
pub(crate) struct Chain {
    pub(crate) entries: Vec<Option<Json>>,
    pub(crate) given_dropped: BTreeSet<usize>,
    attempts: Vec<String>,
    pub(crate) broken: bool,
    bytes: usize,
}

impl Chain {
    /// The next batch of the journal, as it was written: `{attempt, from, steps, drop, drop_given}`.
    pub(crate) fn apply(&mut self, batch: &Json) {
        if self.broken {
            return;
        }
        let attempt = batch.get("attempt").and_then(Json::as_str).unwrap_or_default();
        let from = batch
            .get("from")
            .and_then(Json::as_u64)
            .and_then(|n| usize::try_from(n).ok());
        let steps = batch.get("steps").and_then(Json::as_array);
        let (Some(from), Some(steps), false) = (from, steps, attempt.is_empty()) else {
            self.broken = true;
            return;
        };
        // A gap (a record taken away, or lost), or two attempts writing over each other.
        if from != self.entries.len() {
            self.broken = true;
            return;
        }
        match self.attempts.last() {
            Some(last) if last == attempt => {}
            // An attempt before the last one, still writing: a node thought lost and still running.
            _ if self.attempts.iter().any(|a| a == attempt) => {
                self.broken = true;
                return;
            }
            _ => self.attempts.push(attempt.to_owned()),
        }
        for i in batch.get("drop").and_then(Json::as_array).into_iter().flatten() {
            match i
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| self.entries.get_mut(i))
            {
                Some(entry) => *entry = None,
                None => {
                    self.broken = true;
                    return;
                }
            }
        }
        self.given_dropped.extend(
            batch
                .get("drop_given")
                .and_then(Json::as_array)
                .into_iter()
                .flatten()
                .filter_map(|i| i.as_u64().and_then(|i| usize::try_from(i).ok())),
        );
        for step in steps {
            self.bytes = self.bytes.saturating_add(step.to_string().len());
            self.entries.push(Some(step.clone()));
        }
        // Never more than a run writes.
        if self.bytes > MAX_KEPT.saturating_mul(2) {
            self.broken = true;
        }
    }

    /// Its steps not set aside, each with where it is in the journal.
    pub(crate) fn kept(&self) -> Vec<(usize, Json)> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| e.clone().map(|e| (i, e)))
            .collect()
    }

    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }
}

/// What a step's journal record stands for when it is no step: the run - or the workflow a step of it ran, at
/// `place` - began undoing its steps, having failed at `at` with `error` ([`crate::run`]'s undo). As `(place, at,
/// error)`.
pub(crate) fn undoing_of(entry: &Json) -> Option<(String, String, String)> {
    let u = entry.get("undoing")?;
    Some((
        u.get("place")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned(),
        u.get("at")?.as_str()?.to_owned(),
        u.get("error")?.as_str()?.to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use serde_json::json;

    use super::*;

    fn batch(attempt: &str, from: usize, steps: &[&str], drop: &[usize]) -> Json {
        let steps: Vec<Json> = steps.iter().map(|n| json!({ "name": n })).collect();
        json!({ "attempt": attempt, "from": from, "steps": steps, "drop": drop })
    }

    fn names(chain: &Chain) -> Vec<String> {
        chain
            .kept()
            .into_iter()
            .map(|(_, e)| e["name"].as_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn a_journal_is_its_batches_in_order_and_a_later_attempt_goes_on_from_where_it_read() {
        let mut chain = Chain::default();
        chain.apply(&batch("a", 0, &["one", "two"], &[]));
        chain.apply(&batch("a", 2, &["three"], &[]));
        // Run again after a crash: "three" changed since, so it is set aside, and run again.
        chain.apply(&batch("b", 3, &["three"], &[2]));
        assert!(!chain.broken);
        assert_eq!(names(&chain), ["one", "two", "three"]);
        assert_eq!(chain.kept()[2].0, 3, "the new record, not the one set aside");
    }

    #[test]
    fn a_gap_or_an_earlier_attempt_writing_again_makes_a_journal_unusable() {
        let mut gap = Chain::default();
        gap.apply(&batch("a", 1, &["two"], &[]));
        assert!(gap.broken, "its first records were taken away");
        let mut both = Chain::default();
        both.apply(&batch("a", 0, &["one"], &[]));
        both.apply(&batch("b", 1, &["two"], &[]));
        both.apply(&batch("a", 2, &["two"], &[]));
        assert!(both.broken, "a node thought lost still writing");
        let mut over = Chain::default();
        over.apply(&batch("a", 0, &["one"], &[]));
        over.apply(&batch("b", 0, &["one"], &[]));
        assert!(over.broken, "an attempt that did not read the whole journal");
        let mut odd = Chain::default();
        odd.apply(&json!({ "steps": [] }));
        assert!(odd.broken);
    }

    #[test]
    fn the_undoing_mark_names_where_the_run_failed() {
        assert_eq!(
            undoing_of(&json!({ "undoing": { "at": "pay", "error": "declined" } })),
            Some((String::new(), "pay".to_owned(), "declined".to_owned()))
        );
        assert_eq!(
            undoing_of(&json!({ "undoing": { "at": "a", "error": "no", "place": "call:run" } })),
            Some(("call:run".to_owned(), "a".to_owned(), "no".to_owned()))
        );
        assert_eq!(undoing_of(&json!({ "name": "pay" })), None);
    }
}
