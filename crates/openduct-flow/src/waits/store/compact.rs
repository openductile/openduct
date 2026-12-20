// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Keep nothing: a run that waits keeps its record on the disk only while it waits. The topic is only ever added
//! to, and the records of a run that went on sit among those of runs still waiting - so, once a run has gone on (at
//! most every [`EVERY_MS`], or as often as the program says), every run still waiting is written again further on (`again/<token>`: its record, its
//! answer if one came, whether it was told and taken up), with the events set aside behind them (`parked/<id>`), the
//! tokens finished in the last day and the key, and everything before is taken away. Done twice: the first time closes the segment the old records are in, the second
//! takes that segment from the disk.
//!
//! A run waiting past its time that nobody took up for a day more is let go, so no record outlives
//! [`super::KEEP_NOTHING_MOST`] by more than that.

use base64::Engine as _;
use serde_json::{Value as Json, json};

use super::{Head, Inner, TOPIC, Waits, claim_of, entry_of, wait_of};

/// The least time between two rewritings, unless the program says.
pub(super) const EVERY_MS: i64 = 60_000;
/// How long past its time a wait nobody took up is still kept.
const LATE_MS: i64 = 24 * 3600 * 1000;

impl Waits {
    /// Rewrites the runs still waiting, once one has gone on, at most this often (a minute unless said).
    pub fn compact_every(&self, every: std::time::Duration) {
        let ms = i64::try_from(every.as_millis()).unwrap_or(EVERY_MS).max(1);
        self.compact_every_ms
            .store(ms, std::sync::atomic::Ordering::Relaxed);
    }

    /// Writes the runs still waiting again and takes away what is before them, when the installation keeps no record
    /// values, a run went on (or none was rewritten since the node started), and the last time was [`EVERY_MS`] ago.
    pub(super) async fn compact_if_due(&self, inner: &mut Inner, now: i64) -> Result<(), String> {
        if crate::keep_values::keeps() {
            return Ok(());
        }
        let first_time = inner.compacted == 0;
        let late: Vec<String> = inner
            .entries
            .iter()
            .filter(|(_, e)| e.summary.until.saturating_add(LATE_MS) < now)
            .map(|(t, _)| t.clone())
            .collect();
        let every = self.compact_every_ms.load(std::sync::atomic::Ordering::Relaxed);
        if !(inner.ended || first_time || !late.is_empty()) || now - inner.compacted < every {
            return Ok(());
        }
        for token in late {
            inner.entries.remove(&token);
            inner.done.insert(token, now);
        }
        self.compact(inner, now).await
    }

    /// Writes the runs still waiting again and takes away what is before them, now: when keeping is turned off, so
    /// what was written as it was is written sealed and the rest goes at once. Nothing when the installation keeps
    /// values.
    pub async fn compact_now(&self) -> Result<(), String> {
        if crate::keep_values::keeps() {
            return Ok(());
        }
        let mut inner = self.inner.lock().await;
        self.read(&mut inner).await?;
        self.compact(&mut inner, crate::runner::now_ms()).await
    }

    async fn compact(&self, inner: &mut Inner, now: i64) -> Result<(), String> {
        for _ in 0..2 {
            let first = self.write_again(inner).await?;
            // Not past a run waiting whose record came in meanwhile (another node's), nor past one this did not write.
            let floor = inner
                .entries
                .values()
                .flat_map(|e| std::iter::once(e.at).chain(e.claim.as_ref().map(|c| c.2)))
                .chain(inner.parked.values().map(|p| p.at)) // one at a time: what is set aside
                .min()
                .map_or(first, |f| f.min(first));
            self.client(inner)
                .await?
                .delete_records_before(TOPIC, 0, floor)
                .await
                .map_err(|e| format!("cannot take away what finished: {e}"))?;
        }
        inner.compacted = now;
        inner.ended = false;
        Ok(())
    }

    /// Writes every run still waiting again, the tokens finished and the key: where the first of them is.
    async fn write_again(&self, inner: &mut Inner) -> Result<i64, String> {
        let mut live: Vec<(String, i64, Option<i64>)> = inner
            .entries
            .iter()
            .map(|(t, e)| (t.clone(), e.at, e.claim.as_ref().map(|c| c.2)))
            .collect();
        live.sort_by_key(|(_, at, _)| *at);
        let mut first: Option<i64> = None;
        for (token, at, claim_at) in live {
            let wait = wait_of(self.record_at(inner, at).await?);
            let claim = match claim_at {
                Some(c) => claim_of(self.record_at(inner, c).await?),
                None => Json::Null,
            };
            let (queued, resumed, remind) = inner
                .entries
                .get(&token)
                .map(|e| (e.queued, e.resumed.clone(), e.remind.again()))
                .unwrap_or_default();
            let again = json!({
                "again": true, "wait": wait, "claim": claim, "queued": queued, "resumed": resumed, "remind": remind,
            });
            let at = self.write(inner, &format!("again/{token}"), Some(&again)).await?;
            first.get_or_insert(at);
        }
        // One at a time: the events set aside behind runs that wait.
        if let Some(at) = self.park_again(inner).await? {
            first.get_or_insert(at);
        }
        let done: Vec<(String, i64)> = inner.done.iter().map(|(t, at)| (t.clone(), *at)).collect();
        for (token, at) in done {
            let written = self
                .write(inner, &format!("done/{token}"), Some(&json!({ "at": at })))
                .await?;
            first.get_or_insert(written);
        }
        if let Some(key) = inner.key.clone() {
            let value = json!({ "key": base64::engine::general_purpose::STANDARD.encode(&key) });
            let written = self.write(inner, "key", Some(&value)).await?;
            first.get_or_insert(written);
        }
        Ok(first.unwrap_or(inner.next))
    }
}

/// An `again/` record read into what the node keeps: the run waiting is now there - learnt here by a node that never
/// saw it - with its answer if one came.
pub(super) fn fold_again(inner: &mut Inner, token: String, offset: i64, value: Option<Json>) {
    let Some(v) = value else {
        return;
    };
    if inner.done.contains_key(&token) {
        return;
    }
    if !inner.entries.contains_key(&token) {
        let Some(head) = v
            .get("wait")
            .cloned()
            .and_then(|w| serde_json::from_value::<Head>(w).ok())
        else {
            return;
        };
        inner
            .entries
            .insert(token.clone(), entry_of(token.clone(), head, offset));
    }
    let Some(entry) = inner.entries.get_mut(&token) else {
        return;
    };
    entry.at = offset;
    if let Some(claim) = v.get("claim").filter(|c| c.is_object()) {
        match &mut entry.claim {
            Some((_, _, at)) => *at = offset,
            None => {
                let by = claim
                    .get("by")
                    .and_then(Json::as_str)
                    .unwrap_or("answer")
                    .to_owned();
                entry.summary.answered = Some(by.clone());
                entry.claim = Some((by, claim.get("at").and_then(Json::as_i64).unwrap_or(0), offset));
                super::closed::claimed(entry, claim);
            }
        }
    }
    if v.get("queued").and_then(Json::as_bool) == Some(true) {
        entry.queued = true;
    }
    if let Some(run) = v.get("resumed").and_then(Json::as_str) {
        entry.resumed.get_or_insert_with(|| run.to_owned());
    }
    // Reminders: which were claimed, told and sent, and where their copies are.
    super::remind::fold_again(entry, v.get("remind"));
}
