// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! CatchErr's tries later, kept by the member of the workflow's group that reads its schedule's partition: one node
//! of a cluster at a time. It reads what comes to CatchErr, queues each record whose try is due to that partition -
//! keyed by the record and the try, `catcherr/<offset>/<try>` - and marks the record gone from CatchErr. The member
//! claims a try before it runs it, as it claims a scheduled time, so each try runs once: one queued twice (its node
//! lost between the try and its mark) is passed by. While runs are on hold no try is queued, and one that comes is
//! put back. At each look it says how many records CatchErr holds and how long the oldest has waited.

use std::collections::HashMap;
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{EARLIEST, LATEST, Outgoing, Routed, records};

use super::{Reads, Runner, SCHEDULE_PARTITION, now_ms};
use crate::catcherr::{self, Fold, HELD, Held};

/// How often the keeper looks: soon, when the workflow tries its records again; else only to count them.
const LOOK_EVERY: Duration = Duration::from_secs(5);
const LOOK_SELDOM: Duration = Duration::from_secs(60);
/// How far back the keeper reads CatchErr when it begins: older records are tried by hand.
const READ_BACK: i64 = 10_000;
/// The most tries queued at one look.
const MOST_AT_ONCE: usize = 100;
/// The most read of CatchErr at once, in bytes.
const READ_BYTES: i32 = 4 * 1024 * 1024;

/// What the keeper knows.
#[derive(Debug, Default)]
pub(super) struct Keeper {
    /// The next of CatchErr's records to read: none until it keeps the tries.
    next: Option<i64>,
    fold: Fold,
    /// The latest try of each record claimed here: one queued twice runs once.
    claimed: HashMap<i64, u32>,
    look_at: Option<tokio::time::Instant>,
}

impl Runner {
    /// Whether this runner keeps CatchErr's tries: it reads the workflow's own topic, holds its schedule's partition,
    /// and the installation keeps records.
    fn keeps_catcherr(&self) -> bool {
        self.reads == Reads::Trigger
            && self.enveloped
            && self.failed_from.is_none()
            && self.source == self.topics.input
            && self.progress.fetch_at.contains_key(&SCHEDULE_PARTITION)
            && crate::keep_values::keeps()
    }

    /// How long until the keeper looks again; none when this runner keeps no tries.
    pub(super) fn catcherr_in(&mut self) -> Option<Duration> {
        if !self.keeps_catcherr() {
            self.let_catcherr_go();
            return None;
        }
        let at = *self
            .catcherr
            .look_at
            .get_or_insert_with(tokio::time::Instant::now);
        Some(at.saturating_duration_since(tokio::time::Instant::now()))
    }

    /// It keeps the tries no longer (its partitions shared out again, its runner stopping): what it knew goes.
    pub(super) fn let_catcherr_go(&mut self) {
        if self.catcherr.next.is_some() {
            catcherr::gauges::kept(&self.workflow.id, None);
        }
        self.catcherr = Keeper::default();
    }

    /// Reads what came to CatchErr, queues each try that is due, and says how many it holds and the oldest's age.
    pub(super) async fn look_after_catcherr(&mut self) {
        let trying = self
            .workflow
            .runs
            .catcherr
            .as_ref()
            .is_some_and(|c| c.run_again.is_some());
        let every = if trying { LOOK_EVERY } else { LOOK_SELDOM };
        self.catcherr.look_at = Some(tokio::time::Instant::now() + every);
        if let Err(e) = self.looking(trying).await {
            tracing::debug!(
                workflow = self.workflow.id,
                error = e,
                "CatchErr was not looked after this time"
            );
        }
    }

    async fn looking(&mut self, trying: bool) -> Result<(), String> {
        let mut client = self.shared.lend().await.map_err(|e| e.to_string())?;
        self.read_catcherr(&mut client).await?;
        let now = now_ms();
        let holding = self.catcherr.fold.holding(trying);
        catcherr::gauges::kept(&self.workflow.id, Some(&holding));
        if !trying || self.hold.is_on() {
            return Ok(());
        }
        let due = holding
            .into_iter()
            .filter(|h| h.state == HELD && h.next.is_some_and(|n| n <= now))
            .take(MOST_AT_ONCE);
        for held in due {
            self.try_again(&mut client, &held).await?;
        }
        Ok(())
    }

    /// Reads CatchErr from where it was read to: from the last [`READ_BACK`] records the first time.
    async fn read_catcherr(&mut self, client: &mut Routed) -> Result<(), String> {
        let failed = self.topics.failed.clone();
        let end = client
            .list_offset(&failed, 0, LATEST)
            .await
            .map_err(|e| e.to_string())?;
        let mut at = match self.catcherr.next {
            Some(at) => at,
            None => {
                let earliest = client
                    .list_offset(&failed, 0, EARLIEST)
                    .await
                    .map_err(|e| e.to_string())?;
                (end - READ_BACK).max(earliest).max(0)
            }
        };
        while at < end {
            let fetched = client
                .fetch(&failed, &[(0, at)], 0, READ_BYTES)
                .await
                .map_err(|e| e.to_string())?;
            let Some(answer) = fetched
                .into_iter()
                .find(|f| f.partition == 0 && f.error_code == 0)
            else {
                break;
            };
            let from = at;
            let mut batches = answer.batches;
            while !batches.is_empty() {
                let Ok(set) = RecordBatchDecoder::decode_with_custom_compression(
                    &mut batches,
                    Some(records::decompress),
                ) else {
                    break;
                };
                for record in set.records.iter().filter(|r| r.offset >= from) {
                    self.catcherr.fold.add(record);
                    at = at.max(record.offset + 1);
                }
            }
            if at == from {
                break;
            }
        }
        self.catcherr.next = Some(at);
        Ok(())
    }

    /// Queues the next try of the record `held` describes, from the step it failed at with the first run's keys, then
    /// marks the record gone from CatchErr - a try that fails sets it aside again.
    async fn try_again(&mut self, client: &mut Routed, held: &Held) -> Result<(), String> {
        let Some(record) = super::schedule::record_at(client, &self.topics.failed, 0, held.offset).await
        else {
            return Err(format!("CatchErr's record at {} could not be read", held.offset));
        };
        let run = catcherr::header(&record, crate::journal::AGAIN)
            .or_else(|| catcherr::header(&record, "openduct-run"))
            .map(|r| Bytes::from(r.into_bytes()));
        let steps = record
            .headers
            .iter()
            .find(|(k, _)| k.as_str() == crate::journal::STEPS)
            .and_then(|(_, v)| v.clone());
        let mut headers = catcherr::again::again_headers(run, None);
        if !headers.is_empty() {
            headers.extend(steps.map(|s| (crate::journal::STEPS.to_owned(), s)));
        }
        let try_record = Outgoing {
            key: Some(catcherr::try_key(held.offset, held.tries + 1)),
            value: catcherr::try_value(&record, held).or_else(|| record.value.clone()),
            headers,
        };
        client
            .produce(&self.topics.input, SCHEDULE_PARTITION, &[try_record], now_ms())
            .await
            .map_err(|e| format!("cannot queue a try: {e}"))?;
        client
            .produce(
                &self.topics.failed,
                0,
                &[catcherr::mark(held.offset, "tried", None, None)],
                now_ms(),
            )
            .await
            .map_err(|e| format!("cannot mark a record tried: {e}"))?;
        self.catcherr.fold.left(held.offset);
        Ok(())
    }

    /// Whether try `n` of the record at `of` is to run: one queued twice runs once.
    pub(super) fn claim_try(&mut self, of: i64, n: u32) -> bool {
        if self.catcherr.claimed.get(&of).is_some_and(|last| n <= *last) {
            return false;
        }
        self.catcherr.claimed.insert(of, n);
        true
    }

    /// A try claimed while runs are on hold: its record put back in CatchErr, to be tried once they go on.
    pub(super) fn put_try_back(
        &mut self,
        of: i64,
    ) -> impl Future<Output = Result<(), String>> + Send + 'static {
        self.catcherr.claimed.remove(&of);
        let (shared, failed) = (std::sync::Arc::clone(&self.shared), self.topics.failed.clone());
        async move {
            shared
                .produce(&failed, 0, vec![catcherr::put_back(of)])
                .await
                .map(drop)
                .map_err(|e| format!("cannot put a try back in CatchErr: {e}"))
        }
    }
}
