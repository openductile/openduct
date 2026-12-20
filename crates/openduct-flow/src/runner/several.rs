// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow with several triggers, run: one reader of its own topic - where its webhooks, forms, chat, apps, polls,
//! schedules and Run button put their runs, and where the answers its waiting runs wait for come - and one more for
//! each trigger that reads a topic of its own (a topic, another workflow's failures), each in a group of its own so
//! the nodes of a cluster share each one's partitions and every record runs once.
//!
//! **Runs at once.** `runs_at_once` is the workflow's on each node, whichever trigger started them: its readers share
//! one count. **Order.** Records with the same key run one after another within one trigger's topic (and within one
//! partition of it), as with one trigger; the triggers keep no order among themselves.
//!
//! **A run's id.** A run of the workflow's own topic is `<partition>-<offset>`, as always; one of a trigger read apart
//! is `<trigger>.<partition>-<offset>`, so the two never share an id in the history. A run of a trigger read apart
//! that fails is set aside with what started it (its value and its details), so *Run again* runs it from the
//! workflow's own topic as started by that trigger still.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use openduct_broker::client::Shared;
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;

use super::{Hold, MAX_RUNS_AT_ONCE, Reads, Runner, serve_runner};
use crate::model::Workflow;
use crate::run::Effects;

/// How many runs may go at once on this node: one reader's own count, or one count its workflow's readers share.
#[derive(Debug)]
pub(super) struct Room {
    at_once: usize,
    going: AtomicUsize,
    freed: Notify,
}

impl Room {
    /// Room for a workflow's runs: its `runs_at_once`.
    pub(super) fn of(workflow: &Workflow) -> Arc<Self> {
        Arc::new(Self {
            at_once: usize::try_from(workflow.runs_at_once.clamp(1, MAX_RUNS_AT_ONCE)).unwrap_or(1),
            going: AtomicUsize::new(0),
            freed: Notify::new(),
        })
    }

    pub(super) fn at_once(&self) -> usize {
        self.at_once
    }

    /// Whether as many go as may.
    pub(super) fn full(&self) -> bool {
        self.going.load(Ordering::SeqCst) >= self.at_once
    }

    /// One more goes: a claimed time takes its place whether there is room or not.
    pub(super) fn take(&self) {
        self.going.fetch_add(1, Ordering::SeqCst);
    }

    /// `n` have ended: their room is given back, and the readers waiting for it told.
    pub(super) fn give(&self, n: usize) {
        if n == 0 {
            return;
        }
        let _ = self
            .going
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |g| Some(g.saturating_sub(n)));
        self.freed.notify_waiters();
    }

    /// Resolves when another reader's run ends.
    pub(super) async fn freed(&self) {
        self.freed.notified().await;
    }
}

/// Runs a workflow with several triggers until `stop` says so: its own topic's reader, and a reader for each trigger
/// read apart, sharing its runs at once. One that fails stops the others: they start again together.
pub(super) async fn serve(
    workflow: Arc<Workflow>,
    shared: Arc<Shared>,
    effects: Arc<dyn Effects>,
    stop: watch::Receiver<bool>,
    hold: Hold,
) -> Result<(), String> {
    let room = Room::of(&workflow);
    let mut reads = vec![Reads::Trigger];
    reads.extend(
        workflow
            .triggers
            .iter()
            .filter(|t| t.trigger.reads_apart())
            .filter_map(|t| t.name.clone())
            .map(Reads::Apart),
    );
    let mut runners = Vec::with_capacity(reads.len());
    for read in reads {
        runners.push(
            Runner::start(
                Arc::clone(&workflow),
                Arc::clone(&shared),
                Arc::clone(&effects),
                hold.clone(),
                read,
                Arc::clone(&room),
            )
            .await?,
        );
    }
    let mut serving = JoinSet::new();
    for runner in runners {
        serving.spawn(serve_runner(runner, stop.clone()));
    }
    while let Some(done) = serving.join_next().await {
        match done {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(e),
            Err(e) => {
                return Err(format!(
                    "workflow {}: a reader stopped unexpectedly: {e}",
                    workflow.id
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn readers_share_one_count_of_runs_at_once_and_are_told_when_room_is_given_back() {
        let workflow = Workflow::parse(
            "name: w\nruns_at_once: 2\ntriggers:\n  - { name: a, webhook: {} }\n  - { name: b, manual: }\n",
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let room = Room::of(&workflow);
        assert_eq!(room.at_once(), 2);
        room.take();
        assert!(!room.full());
        room.take();
        assert!(room.full(), "two going, from any reader");
        let waiting = {
            let room = Arc::clone(&room);
            tokio::spawn(async move { room.freed().await })
        };
        tokio::task::yield_now().await;
        room.give(1);
        assert!(!room.full());
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(5), waiting)
                .await
                .is_ok(),
            "a reader waiting for room is woken"
        );
        room.give(5);
        assert!(!room.full(), "never below none");
    }
}
