// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The keys a webhook took, kept for each workflow on a topic of its own (`<id>.keys`: one partition, kept as long as
//! its keys are, and an hour more). Every node reads it in the same order and applies each record the same way, so
//! every node agrees on which call holds a key:
//!
//! - **claim**: a call takes its key, at its place in the log, when no call holds it - or the one that did is past
//!   its time (`keep`), or said no run within [`LEASE`] (its node lost between taking the key and keeping the call),
//!   or failed and this call runs it again (`replaces`). Otherwise the claim is passed over: the call is a repeat.
//! - **run**: the holder's call was kept, as run `run`.
//! - **answer**: what the holder's caller was answered: a repeat is given it again.
//! - **keep**: how long the workflow keeps its keys now; no key held before it is kept longer.
//!
//! A node writes its claim, reads the log on past it, and the key is its call's only if the claim was taken there. So
//! two calls with one key - on one node or on two, at the same moment - start one run: the log's order decides, never
//! a look followed by a write.
//!
//! **What is kept**: a hash of the key (with the webhook it came to), a hash of the call, the run's id and the answer
//! given - never the key itself, the call's body or the caller's sign-in. A node holds a workflow's keys in memory
//! (not their answers: an answer is read from the log when a repeat needs it) while its webhook is called, and lets
//! them go after an hour without a call.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use openduct_broker::client::{ClientError, Outgoing, Shared};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use tokio::sync::Mutex;

/// A hash: of a key with its webhook, or of a call.
pub(crate) type Hash = [u8; 32];

/// The longest a claim that said no run holds its key.
pub(crate) const LEASE: Duration = Duration::from_secs(120);
/// The longest after its claim a node still keeps the call: well within [`LEASE`], so a call is never kept after
/// another took its key over.
pub(crate) const GIVE_UP: Duration = Duration::from_secs(20);
/// A key past its time this long before the newest record read counts as gone (and is let go of from memory).
const SLACK_MS: i64 = 5 * 60_000;
/// The most keys a workflow keeps at once: past it, a call with a new key is refused until some run out.
pub(crate) const MAX_KEYS: usize = 100_000;
/// How long the topic keeps records beyond the keys' own time.
const MARGIN_MS: i64 = 3_600_000;
/// A workflow's keys not used this long are let go of from this node's memory (read again from the log when needed).
const IDLE: Duration = Duration::from_secs(3600);
const READ_BYTES: i32 = 4 * 1024 * 1024;

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

pub(crate) fn now_ms() -> i64 {
    crate::workflows::now_ms()
}

/// The topic a workflow's keys are kept in.
pub(crate) fn topic(workflow: &str) -> String {
    format!("{}{workflow}.keys", openduct_flow::runner::PREFIX)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Hash> {
    let mut out = [0u8; 32];
    if text.len() != 64 {
        return None;
    }
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(text.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// One record of a workflow's keys.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(super) struct Record {
    /// `claim`, `run`, `answer` or `keep`.
    pub(super) op: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) key: String,
    /// The claim's own name: the node's, and a number.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) by: String,
    #[serde(default)]
    pub(super) at: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(super) expires: i64,
    /// When its caller's answer is due at the latest.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(super) due: i64,
    /// The hash of the call.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) call: String,
    /// The claim a run again takes the key over from: its run failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) replaces: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) run: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) answer: Option<Json>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(super) failed: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(super) keep_ms: i64,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde's skip_serializing_if takes a reference
fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// A key held: by which claim, since when and until when, for which call, and how far its call got.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) by: String,
    pub(crate) at: i64,
    pub(crate) expires: i64,
    pub(crate) due: i64,
    pub(crate) call: Hash,
    pub(crate) run: Option<String>,
    /// Where its answer is in the log, and whether its run failed.
    pub(crate) answered: Option<(i64, bool)>,
    /// The claim it took the key from, which had said no run: its call may have been kept before its node was lost.
    pub(crate) lapsed: Option<(String, i64)>,
}

impl Entry {
    /// Whether it still holds its key at `at`, the newest record read being at `newest`.
    pub(crate) fn holds(&self, at: i64, newest: i64) -> bool {
        at < self.expires && newest < self.expires.saturating_add(SLACK_MS) && !self.lapsed_at(at)
    }

    /// Whether it said no run, nor an answer, within its lease.
    fn lapsed_at(&self, at: i64) -> bool {
        self.run.is_none() && self.answered.is_none() && at >= self.at.saturating_add(millis(LEASE))
    }

    /// Whether its run failed: what a run again may take the key over from.
    pub(crate) fn failed(&self) -> bool {
        self.answered.is_some_and(|(_, failed)| failed)
    }
}

/// A workflow's keys, as its log holds them.
#[derive(Debug)]
pub(super) struct Log {
    topic: String,
    /// The next offset to read.
    next: i64,
    pub(super) entries: HashMap<Hash, Entry>,
    /// The newest time a record says.
    newest: i64,
    /// How long the workflow keeps its keys, as the log's last `keep` record says.
    keep_ms: Option<i64>,
    /// The retention this node made the topic keep.
    retention: Option<i64>,
    used: Instant,
}

impl Log {
    pub(super) fn new(topic: String) -> Self {
        Self {
            topic,
            next: 0,
            entries: HashMap::new(),
            newest: 0,
            keep_ms: None,
            retention: None,
            used: Instant::now(),
        }
    }
}

/// The holder of the key a record is about: none when the record's claim does not hold it.
fn holder<'a>(log: &'a mut Log, r: &Record) -> Option<&'a mut Entry> {
    let key = unhex(&r.key)?;
    log.entries.get_mut(&key).filter(|e| e.by == r.by)
}

/// One record, as every node applies it, at `offset` of the log.
pub(super) fn apply(log: &mut Log, offset: i64, r: Record) {
    log.newest = log.newest.max(r.at);
    match r.op.as_str() {
        "keep" if r.keep_ms > 0 => {
            log.keep_ms = Some(r.keep_ms);
            for e in log.entries.values_mut() {
                e.expires = e.expires.min(e.at.saturating_add(r.keep_ms));
            }
        }
        "claim" => {
            let (Some(key), Some(call)) = (unhex(&r.key), unhex(&r.call)) else {
                return;
            };
            let current = log.entries.get(&key);
            let newest = log.newest;
            let taken = match current {
                None => true,
                Some(e) if !e.holds(r.at, newest) => true,
                Some(e) => r.replaces.as_deref() == Some(e.by.as_str()) && e.failed(),
            };
            if !taken {
                return;
            }
            // Taken from a claim that said no run before its time: its call may still have been kept.
            let lapsed = current
                .filter(|e| e.lapsed_at(r.at) && r.at < e.expires)
                .map(|e| (e.by.clone(), e.at));
            log.entries.insert(
                key,
                Entry {
                    by: r.by,
                    at: r.at,
                    expires: r.expires,
                    due: r.due,
                    call,
                    run: None,
                    answered: None,
                    lapsed,
                },
            );
        }
        "run" => {
            if let Some(e) = holder(log, &r) {
                e.run = r.run;
            }
        }
        "answer" => {
            if let Some(e) = holder(log, &r) {
                e.answered = Some((offset, r.failed));
                if r.run.is_some() {
                    e.run = r.run;
                }
            }
        }
        _ => {}
    }
    // What counts as gone is let go of: the same, whenever it is done.
    if log.entries.len() > 64 && offset % 256 == 0 {
        let newest = log.newest;
        log.entries
            .retain(|_, e| newest < e.expires.saturating_add(SLACK_MS));
    }
}

/// What a call's claim on its key found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// The key is this call's.
    Mine(Entry),
    /// Another call holds it.
    Held(Entry),
    /// The workflow keeps as many keys as it may.
    Full,
}

/// A call's claim on its key.
#[derive(Debug, Clone)]
pub(crate) struct Claim {
    pub(crate) key: Hash,
    pub(crate) call: Hash,
    pub(crate) keep: Duration,
    /// How long after the claim its caller's answer is due at the latest.
    pub(crate) due_in: Duration,
    /// The claim of a failed run this call runs again.
    pub(crate) replaces: Option<String>,
}

/// The keys of every workflow whose webhook treats repeats as one, as this node reads them.
#[derive(Debug)]
pub(crate) struct Keys {
    /// This node's name in the claims it writes.
    node: String,
    asked: AtomicU64,
    logs: std::sync::Mutex<HashMap<String, Arc<Mutex<Log>>>>,
}

fn broker(e: &ClientError) -> String {
    format!("cannot reach the keys of repeats: {e}")
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            node: crate::model::new_id(),
            asked: AtomicU64::new(0),
            logs: std::sync::Mutex::new(HashMap::new()),
        }
    }
}

impl Keys {
    /// Forgets every workflow's keys it holds in memory: what was kept is deleted (keeping turned off).
    pub(crate) fn forget_all(&self) {
        if let Ok(mut logs) = self.logs.lock() {
            logs.clear();
        }
    }

    /// A workflow's log; those not used for an hour let go of.
    fn log(&self, workflow: &str) -> Result<Arc<Mutex<Log>>, String> {
        let mut logs = self
            .logs
            .lock()
            .map_err(|_| "the keys of repeats are unavailable")?;
        logs.retain(|_, l| {
            Arc::strong_count(l) > 1 || l.try_lock().map_or(true, |l| l.used.elapsed() < IDLE)
        });
        Ok(Arc::clone(logs.entry(workflow.to_owned()).or_insert_with(|| {
            Arc::new(Mutex::new(Log::new(topic(workflow))))
        })))
    }

    /// The topic made, kept as long as `keep` asks; the log read; and a `keep` record written when the workflow
    /// keeps its keys for another time than the log says.
    async fn ready(&self, shared: &Shared, log: &mut Log, keep: Duration) -> Result<(), String> {
        log.used = Instant::now();
        let keep_ms = millis(keep);
        let retention = keep_ms.saturating_add(MARGIN_MS);
        if log.retention != Some(retention) {
            let mut client = shared.lend().await.map_err(|e| broker(&e))?;
            match client.create_topic(&log.topic, 1, Some(retention)).await {
                Ok(()) => {}
                Err(ClientError::Refused { code: 36, .. }) => {
                    if let Err(e) = client.set_retention(&log.topic, retention).await {
                        tracing::warn!(topic = log.topic, error = %e, "how long the keys are kept could not be set");
                    }
                }
                Err(e) => return Err(broker(&e)),
            }
            log.retention = Some(retention);
        }
        catch_up(shared, log).await?;
        if log.keep_ms != Some(keep_ms) {
            let record = Record {
                op: "keep".to_owned(),
                at: now_ms(),
                keep_ms,
                ..Record::default()
            };
            let at = write(shared, &log.topic, &record).await?;
            read_past(shared, log, at).await?;
        }
        Ok(())
    }

    /// A call's claim on its key, in `workflow`'s log: whether the key is its call's, or another's.
    pub(crate) async fn take(&self, shared: &Shared, workflow: &str, claim: &Claim) -> Result<Seen, String> {
        let log = self.log(workflow)?;
        let mut log = log.lock().await;
        self.ready(shared, &mut log, claim.keep).await?;
        let now = now_ms();
        let newest = log.newest.max(now);
        if let Some(e) = log.entries.get(&claim.key).filter(|e| e.holds(now, newest)) {
            let taking_over = claim.replaces.as_deref() == Some(e.by.as_str()) && e.failed();
            if !taking_over {
                return Ok(Seen::Held(e.clone()));
            }
        }
        if claim.replaces.is_none() && log.entries.len() >= MAX_KEYS {
            log.entries
                .retain(|_, e| newest < e.expires.saturating_add(SLACK_MS));
            if log.entries.len() >= MAX_KEYS {
                return Ok(Seen::Full);
            }
        }
        let by = format!("{}/{}", self.node, self.asked.fetch_add(1, Ordering::Relaxed));
        let record = Record {
            op: "claim".to_owned(),
            key: hex(&claim.key),
            by: by.clone(),
            at: now,
            expires: now.saturating_add(millis(claim.keep)),
            due: now.saturating_add(millis(claim.due_in)),
            call: hex(&claim.call),
            replaces: claim.replaces.clone(),
            ..Record::default()
        };
        let at = write(shared, &log.topic, &record).await?;
        read_past(shared, &mut log, at).await?;
        match log.entries.get(&claim.key) {
            Some(e) if e.by == by => Ok(Seen::Mine(e.clone())),
            Some(e) => Ok(Seen::Held(e.clone())),
            None => Err("the claim on the key was not read back".to_owned()),
        }
    }

    /// The call holding `key` by claim `by` was kept as run `run`.
    pub(crate) async fn started(
        &self,
        shared: &Shared,
        workflow: &str,
        key: &Hash,
        by: &str,
        run: &str,
    ) -> Result<(), String> {
        let record = Record {
            op: "run".to_owned(),
            key: hex(key),
            by: by.to_owned(),
            at: now_ms(),
            run: Some(run.to_owned()),
            ..Record::default()
        };
        write(shared, &topic(workflow), &record).await.map(|_| ())
    }

    /// The caller of the call holding `key` by claim `by` was answered `answer` (which names its run).
    pub(crate) async fn answered(
        &self,
        shared: &Shared,
        workflow: &str,
        key: &Hash,
        by: &str,
        answer: Json,
        failed: bool,
    ) -> Result<(), String> {
        let record = Record {
            op: "answer".to_owned(),
            key: hex(key),
            by: by.to_owned(),
            at: now_ms(),
            run: answer.get("run").and_then(Json::as_str).map(str::to_owned),
            answer: Some(answer),
            failed,
            ..Record::default()
        };
        write(shared, &topic(workflow), &record).await.map(|_| ())
    }

    /// The answer kept at `offset` of `workflow`'s log.
    pub(crate) async fn answer(&self, shared: &Shared, workflow: &str, offset: i64) -> Result<Json, String> {
        let topic = topic(workflow);
        let mut client = shared.lend().await.map_err(|e| broker(&e))?;
        let fetched = client
            .fetch(&topic, &[(0, offset)], 0, READ_BYTES)
            .await
            .map_err(|e| broker(&e))?;
        let mut next = offset;
        let found = fetched
            .into_iter()
            .flat_map(|f| crate::history::records_from(f.batches, &mut next))
            .find(|r| r.offset == offset)
            .and_then(|r| r.value)
            .and_then(|v| serde_json::from_slice::<Record>(&v).ok())
            .and_then(|r| r.answer);
        found.ok_or_else(|| "the first call's answer is no longer kept".to_owned())
    }

    /// How many keys `workflow` keeps now: none when its log cannot be read.
    pub(crate) async fn held(&self, shared: &Shared, workflow: &str) -> usize {
        let Ok(log) = self.log(workflow) else {
            return 0;
        };
        let mut log = log.lock().await;
        if catch_up(shared, &mut log).await.is_err() {
            return 0;
        }
        let now = now_ms();
        let newest = log.newest.max(now);
        log.entries.values().filter(|e| e.holds(now, newest)).count()
    }
}

/// Reads what was written since the last read.
async fn catch_up(shared: &Shared, log: &mut Log) -> Result<(), String> {
    let mut client = shared.lend().await.map_err(|e| broker(&e))?;
    loop {
        let from = log.next;
        let fetched = client
            .fetch(&log.topic, &[(0, from)], 0, READ_BYTES)
            .await
            .map_err(|e| broker(&e))?;
        let Some(answer) = fetched.into_iter().next() else {
            return Ok(());
        };
        match answer.error_code {
            0 => {}
            // Records before the log's start were taken away (their keys long gone): on from its start.
            1 if from < answer.log_start => {
                log.next = answer.log_start;
                continue;
            }
            code => return Err(format!("cannot read the keys of repeats (error code {code})")),
        }
        let before = log.next;
        for record in crate::history::records_from(answer.batches, &mut log.next) {
            let Some(value) = record.value.as_ref() else {
                continue;
            };
            match serde_json::from_slice::<Record>(value) {
                Ok(r) => apply(log, record.offset, r),
                Err(e) => tracing::warn!(error = %e, "a record of the keys of repeats is not one"),
            }
        }
        if log.next == before || log.next >= answer.high_watermark {
            return Ok(());
        }
    }
}

/// Reads on until the record at `offset` is read.
async fn read_past(shared: &Shared, log: &mut Log, offset: i64) -> Result<(), String> {
    for _ in 0..50 {
        catch_up(shared, log).await?;
        if log.next > offset {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    Err("the keys of repeats could not be read back".to_owned())
}

/// Writes `record` to `topic`: its offset.
async fn write(shared: &Shared, topic: &str, record: &Record) -> Result<i64, String> {
    let value = serde_json::to_vec(record).map_err(|e| e.to_string())?;
    let message = Outgoing {
        key: (!record.key.is_empty()).then(|| Bytes::from(record.key.clone().into_bytes())),
        value: Some(Bytes::from(value)),
        headers: Vec::new(),
    };
    let mut client = shared.lend().await.map_err(|e| broker(&e))?;
    client
        .produce(topic, 0, &[message], now_ms())
        .await
        .map_err(|e| broker(&e))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn claim(key: u8, by: &str, at: i64, call: u8) -> Record {
        Record {
            op: "claim".to_owned(),
            key: hex(&[key; 32]),
            by: by.to_owned(),
            at,
            expires: at + 86_400_000,
            due: at + 30_000,
            call: hex(&[call; 32]),
            ..Record::default()
        }
    }

    fn holder_of(log: &Log, key: u8) -> Option<&str> {
        log.entries.get(&[key; 32]).map(|e| e.by.as_str())
    }

    #[test]
    fn the_first_claim_in_the_log_holds_a_key_and_a_later_one_is_a_repeat() {
        let mut log = Log::new("t".to_owned());
        apply(&mut log, 0, claim(1, "a", 1_000, 7));
        apply(&mut log, 1, claim(1, "b", 1_000, 7));
        assert_eq!(holder_of(&log, 1), Some("a"));
        // Only the holder says its run and its answer.
        let run = |by: &str, run: &str| Record {
            op: "run".to_owned(),
            key: hex(&[1; 32]),
            by: by.to_owned(),
            run: Some(run.to_owned()),
            ..Record::default()
        };
        apply(&mut log, 2, run("b", "1-9"));
        assert_eq!(log.entries[&[1; 32]].run, None);
        apply(&mut log, 3, run("a", "1-4"));
        assert_eq!(log.entries[&[1; 32]].run.as_deref(), Some("1-4"));
        let answer = Record {
            op: "answer".to_owned(),
            key: hex(&[1; 32]),
            by: "a".to_owned(),
            answer: Some(serde_json::json!({ "failed": true })),
            failed: true,
            ..Record::default()
        };
        apply(&mut log, 4, answer);
        assert_eq!(log.entries[&[1; 32]].answered, Some((4, true)));
        // Another key is another's.
        apply(&mut log, 5, claim(2, "b", 1_000, 7));
        assert_eq!(holder_of(&log, 2), Some("b"));
    }

    #[test]
    fn a_key_past_its_time_or_its_lease_goes_to_the_next_claim() {
        let mut log = Log::new("t".to_owned());
        let mut short = claim(1, "a", 1_000, 7);
        short.expires = 61_000;
        apply(&mut log, 0, short);
        apply(&mut log, 1, claim(1, "b", 60_999, 7));
        assert_eq!(holder_of(&log, 1), Some("a"), "still its time");
        apply(&mut log, 2, claim(1, "b", 61_000, 7));
        assert_eq!(holder_of(&log, 1), Some("b"), "past its time");
        assert_eq!(log.entries[&[1; 32]].lapsed, None);

        // A claim that said no run within its lease lapses: the next takes the key, and knows whose it was.
        let lease = millis(LEASE);
        apply(&mut log, 3, claim(3, "c", 1_000, 7));
        apply(&mut log, 4, claim(3, "d", 1_000 + lease - 1, 7));
        assert_eq!(holder_of(&log, 3), Some("c"));
        apply(&mut log, 5, claim(3, "d", 1_000 + lease, 7));
        assert_eq!(holder_of(&log, 3), Some("d"));
        assert_eq!(log.entries[&[3; 32]].lapsed, Some(("c".to_owned(), 1_000)));
        // One that said its run does not lapse.
        apply(&mut log, 6, claim(4, "e", 1_000, 7));
        apply(
            &mut log,
            7,
            Record {
                op: "run".to_owned(),
                key: hex(&[4; 32]),
                by: "e".to_owned(),
                run: Some("0-1".to_owned()),
                ..Record::default()
            },
        );
        apply(&mut log, 8, claim(4, "f", 1_000 + lease * 10, 7));
        assert_eq!(holder_of(&log, 4), Some("e"));
    }

    #[test]
    fn a_failed_run_is_taken_over_only_by_a_claim_that_names_it() {
        let mut log = Log::new("t".to_owned());
        apply(&mut log, 0, claim(1, "a", 1_000, 7));
        let mut again = claim(1, "b", 2_000, 7);
        again.replaces = Some("a".to_owned());
        apply(&mut log, 1, again.clone());
        assert_eq!(holder_of(&log, 1), Some("a"), "a's run has not failed");
        apply(
            &mut log,
            2,
            Record {
                op: "answer".to_owned(),
                key: hex(&[1; 32]),
                by: "a".to_owned(),
                failed: true,
                answer: Some(serde_json::json!({ "failed": true })),
                ..Record::default()
            },
        );
        apply(&mut log, 3, claim(1, "c", 3_000, 7));
        assert_eq!(holder_of(&log, 1), Some("a"), "a plain repeat is a repeat");
        again.by = "d".to_owned();
        apply(&mut log, 4, again.clone());
        assert_eq!(holder_of(&log, 1), Some("d"));
        // Two at once: the second names a, which no longer holds it.
        again.by = "e".to_owned();
        apply(&mut log, 5, again);
        assert_eq!(holder_of(&log, 1), Some("d"));
    }

    #[test]
    fn a_shorter_keep_shortens_the_keys_held_and_gone_keys_are_let_go_of() {
        let mut log = Log::new("t".to_owned());
        for k in 0..100u8 {
            apply(&mut log, i64::from(k), claim(k, "a", 1_000, 7));
        }
        apply(
            &mut log,
            100,
            Record {
                op: "keep".to_owned(),
                at: 2_000,
                keep_ms: 60_000,
                ..Record::default()
            },
        );
        assert_eq!(log.entries[&[5; 32]].expires, 61_000);
        apply(&mut log, 101, claim(5, "b", 61_000, 7));
        assert_eq!(holder_of(&log, 5), Some("b"));
        // A record long after: the others count as gone, and are let go of at the next sweep.
        apply(&mut log, 256, claim(200, "z", 61_000 + SLACK_MS + 1, 7));
        assert!(log.entries.len() <= 3, "{}", log.entries.len());
    }

    #[test]
    fn hashes_read_back_and_a_record_written_small() {
        assert_eq!(unhex(&hex(&[171; 32])), Some([171; 32]));
        assert_eq!(unhex("zz"), None);
        let text = serde_json::to_string(&Record {
            op: "run".to_owned(),
            key: hex(&[1; 32]),
            by: "n/1".to_owned(),
            at: 5,
            run: Some("1-2".to_owned()),
            ..Record::default()
        })
        .unwrap();
        assert!(!text.contains("answer") && !text.contains("expires"), "{text}");
    }
}
