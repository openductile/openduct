// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's journal as the run writes it: each step's record handed over as it is made, the batch written when a step
//! that acts outside ends (or when enough wait), one attempt's batches one after another. And where a stop finds the
//! run ([`super::handover`]).

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use openduct_broker::client::{Outgoing, Shared};
use serde_json::{Value as Json, json};

use super::handover::{Handover, Next};
use super::{BATCH_BYTES, BATCH_STEPS, Floors, MAX_KEPT, Origin};
use crate::waits::Seal;

/// How long a batch may take to be written: one that takes longer may still land, so the run's journal is written
/// no more (a crash repeats the steps after it, as before there were journals).
const WRITE_WITHIN: Duration = Duration::from_secs(10);

/// Where a run writes its journal, and what it has not written yet.
pub(crate) struct Progress {
    shared: Arc<Shared>,
    topic: String,
    partition: i32,
    /// The run's id, `<partition>-<offset>`: each batch's key.
    run: String,
    offset: i64,
    /// What a sealed batch is bound to: this run's journal and nothing else.
    bound: String,
    attempt: String,
    seal: Option<Arc<dyn Seal>>,
    floors: Arc<Floors>,
    /// Its runner's runs, as a stop sees them.
    handover: Arc<Handover>,
    /// Whether it has stopped for good, at a stop: counted once.
    stopped_here: std::sync::atomic::AtomicBool,
    open: std::sync::Mutex<Open>,
    writing: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress")
            .field("topic", &self.topic)
            .field("run", &self.run)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
struct Open {
    pending: Vec<Json>,
    pending_bytes: usize,
    drop: Vec<usize>,
    drop_given: Vec<usize>,
    /// How many records the journal holds (those set aside counted): where the next batch goes on from.
    from: usize,
    bytes: usize,
    /// Nothing more is written: the journal is full, or could not be written.
    stopped: bool,
    /// The next batch is written even with no step in it: the run has begun ([`Progress::begin`]).
    begun: bool,
}

impl Progress {
    /// The journal of the run of record `offset` in `partition`, of workflow `workflow`: written on from `from`
    /// records (the journal it read), as a new attempt.
    pub(crate) fn new(
        shared: Arc<Shared>,
        workflow: &str,
        (partition, offset): (i32, i64),
        from: usize,
        floors: Arc<Floors>,
        seal: Option<Arc<dyn Seal>>,
        handover: Arc<Handover>,
    ) -> Self {
        let run = format!("{partition}-{offset}");
        Self {
            shared,
            topic: super::topic_of(workflow),
            partition,
            offset,
            bound: format!("steps/{workflow}/{run}"),
            run,
            attempt: attempt_id(),
            seal,
            floors,
            handover,
            stopped_here: std::sync::atomic::AtomicBool::new(false),
            open: std::sync::Mutex::new(Open {
                from,
                stopped: partition >= super::MAX_PARTITIONS,
                ..Open::default()
            }),
            writing: tokio::sync::Mutex::new(()),
        }
    }

    /// A step's record, to be written with the next batch.
    pub(crate) fn add(&self, entry: Json) {
        let size = entry.to_string().len();
        let Ok(mut open) = self.open.lock() else {
            return;
        };
        if open.stopped {
            return;
        }
        if open.bytes.saturating_add(open.pending_bytes).saturating_add(size) > MAX_KEPT {
            open.stopped = true;
            return;
        }
        open.pending.push(entry);
        open.pending_bytes += size;
    }

    /// A record of the journal read, set aside: its step runs again.
    pub(crate) fn set_aside(&self, origin: Origin) {
        if let Ok(mut open) = self.open.lock() {
            match origin {
                Origin::Given(i) => open.drop_given.push(i),
                Origin::Chain(i) => open.drop.push(i),
            }
        }
    }

    /// Whether enough waits to be written now.
    pub(crate) fn due(&self) -> bool {
        self.open
            .lock()
            .is_ok_and(|o| o.pending.len() >= BATCH_STEPS || o.pending_bytes >= BATCH_BYTES)
    }

    /// Writes that the run has begun - a batch with no step in it, before its first - for a run whose record's place
    /// is committed before it runs (a scheduled time): what the next member to read its partition finds it by, should
    /// it be cut short ([`crate::runner`]'s schedule). Nothing for a run that has written already.
    pub(crate) async fn begin(&self) {
        if let Ok(mut open) = self.open.lock() {
            open.begun = open.from == 0 && open.pending.is_empty();
        }
        self.save().await;
    }

    /// A step about to start (`waited`: one a stop waits for, [`super::handover`]): taken, or the run stops here.
    pub(crate) fn next_step(&self, waited: bool) -> Next {
        self.handover.next(waited)
    }

    /// The run stops here for good, its runner stopping (its caller has written what it did): it goes on from here
    /// where its record is run next. For a run whose journal does not hold it, this returns at once: the run goes on,
    /// until it ends or its runner's time to stop is up.
    pub(crate) async fn stop_here(&self) {
        if self.open.lock().map_or(true, |o| o.stopped) {
            return;
        }
        if !self.stopped_here.swap(true, std::sync::atomic::Ordering::SeqCst) {
            self.handover.stopped();
        }
        std::future::pending::<()>().await;
    }

    /// Writes what waits, and waits until the broker holds it. A journal that cannot be written is written no more:
    /// the run goes on, and a crash repeats its steps from there.
    pub(crate) async fn save(&self) {
        let _one_at_a_time = self.writing.lock().await;
        let (steps, drop, drop_given, from, bytes) = {
            let Ok(mut open) = self.open.lock() else {
                return;
            };
            let begun = std::mem::take(&mut open.begun);
            if open.stopped
                || (open.pending.is_empty() && open.drop.is_empty() && open.drop_given.is_empty() && !begun)
            {
                return;
            }
            let bytes = std::mem::take(&mut open.pending_bytes);
            (
                std::mem::take(&mut open.pending),
                std::mem::take(&mut open.drop),
                std::mem::take(&mut open.drop_given),
                open.from,
                bytes,
            )
        };
        let count = steps.len();
        let written = match self.batch(&steps, &drop, &drop_given, from) {
            Some(value) => {
                let message = Outgoing {
                    key: Some(Bytes::from(self.run.clone().into_bytes())),
                    value: Some(Bytes::from(value.to_string().into_bytes())),
                    headers: Vec::new(),
                };
                tokio::time::timeout(
                    WRITE_WITHIN,
                    self.shared.produce(&self.topic, self.partition, vec![message]),
                )
                .await
                .map_err(|_| "it took longer than 10 seconds".to_owned())
                .and_then(|r| r.map_err(|e| e.to_string()))
            }
            None => Err(String::new()),
        };
        let Ok(mut open) = self.open.lock() else {
            return;
        };
        match written {
            Ok(at) => {
                open.from += count;
                open.bytes += bytes;
                self.floors.wrote(self.partition, self.offset, at);
            }
            Err(why) => {
                if !why.is_empty() {
                    tracing::warn!(
                        run = self.run,
                        error = why,
                        "a run's journal could not be written"
                    );
                }
                open.stopped = true;
            }
        }
    }

    /// A batch as it is written: sealed when the installation keeps no values, or when it holds a file link's token
    /// (never written as it is) - and nothing at all when there is no key to seal it with.
    fn batch(&self, steps: &[Json], drop: &[usize], drop_given: &[usize], from: usize) -> Option<Json> {
        let batch = json!({
            "attempt": self.attempt, "from": from, "steps": steps, "drop": drop, "drop_given": drop_given,
        });
        if crate::keep_values::keeps() && !crate::files::share::holds_token(&batch) {
            return Some(batch);
        }
        let seal = self.seal.as_ref()?;
        let sealed = seal.seal(&self.bound, batch.to_string().as_bytes()).ok()?;
        Some(json!({ "sealed": sealed }))
    }
}

/// A new attempt's own name: 16 hex digits, random (the time, should the system have no randomness).
fn attempt_id() -> String {
    let mut bytes = [0_u8; 8];
    if ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes).is_err() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        bytes = now
            .to_le_bytes()
            .get(..8)
            .and_then(|b| b.try_into().ok())
            .unwrap_or_default();
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A batch as it was written, opened when it was sealed (nothing when it cannot be).
pub(super) fn opened(seal: Option<&Arc<dyn Seal>>, bound: &str, value: Json) -> Option<Json> {
    let Some(text) = value.get("sealed").and_then(Json::as_str) else {
        return Some(value);
    };
    seal?
        .open(bound, text)
        .and_then(|plain| serde_json::from_slice(&plain).ok())
}
