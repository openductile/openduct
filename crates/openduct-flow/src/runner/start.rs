// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A record's run set going, and kept in the workflow's history once it ends; or a claimed time's work that is not a
//! run - a poll, a renewal. A run of a sender whose runs go one at a time asks first whether the sender's run waits
//! (runner/lanes.rs).

use std::sync::Arc;

use bytes::Bytes;

use super::lanes::One;
use super::{
    Aside, Finished, Item, Runner, Work, feed_poll, keep, messaging, polling, rows, slot_of, storage_poll,
};
use crate::model::{Named, Workflow};
use crate::run::{Effects, Outcome};

impl Runner {
    /// A claimed time's work that is not a run - a poll, a renewal - counted as going while it goes.
    fn work(&mut self, item: Item, job: impl Future<Output = ()> + Send + 'static) {
        self.go(async move {
            let _going = crate::usage::Going::poll();
            job.await;
            (item.partition, item.offset, item.key, Ok(()))
        });
    }

    pub(super) fn launch(&mut self, item: Item) {
        // The installation's hold: a schedule's time is skipped, a poll's let go (runner/hold.rs).
        let (partition, offset) = (item.partition, item.offset);
        let Some(item) = self.held_back(item) else {
            self.floors.ended(partition, offset);
            return;
        };
        // A claimed time of a trigger that polls - an app, a table, a feed, a folder, a mailbox - is a poll, and of an
        // app webhook whose registration runs out a renewal: neither is a run. A schedule's time is one.
        // A try of a record in CatchErr is a run, whatever started its record.
        if item.claimed && crate::catcherr::try_record(&item.event.details).is_none() {
            let Some(named) = self.workflow.started_by(&item.event.details).cloned() else {
                // A time of a trigger the workflow no longer has: nothing to do.
                return self.work(item, async {});
            };
            if let Some(slot) = slot_of(&item.event)
                && let Some(job) = self.tick_of(named, slot)
            {
                return self.work(item, job);
            }
        }
        // A gathered run's other records are done with it (runner/gather.rs).
        let others = item
            .parts
            .iter()
            .map(|p| p.offset)
            .filter(|o| *o != offset)
            .collect();
        self.windows.ride(partition, offset, others);
        let going = Going {
            workflow: Arc::clone(&self.workflow),
            effects: Arc::clone(&self.effects),
            shared: Arc::clone(&self.shared),
            resume: self.resume_of(&item),
            id: self.run_id(item.partition, item.offset),
            one: One::of(self, &item),
        };
        // What the run uses is counted on its own task, and kept with it in its history (usage.rs).
        self.go(crate::usage::counted(going.run(item)));
    }

    /// The work of a claimed time of `named` at `slot`, when it is a poll or a renewal rather than a run.
    fn tick_of(&self, named: Named, slot: i64) -> Option<Work> {
        let kind = &named.trigger;
        let rows = rows::polls(kind).is_some(); // sql databases
        let feed = feed_poll::polls(kind).is_some(); // web
        let folder = storage_poll::polls(kind).is_some(); // storage
        let app = polling::polls(kind).is_some(); // app triggers
        // messaging: a mailbox's poll, or an app webhook's renewal.
        let messaging = messaging::polls(kind).is_some() || crate::app_files::hook::renews(kind);
        if !(rows || feed || folder || app || messaging) {
            return None;
        }
        let tick = polling::Tick {
            workflow: Arc::clone(&self.workflow),
            named,
            shared: Arc::clone(&self.shared),
            effects: Arc::clone(&self.effects),
            member: self.member.clone(),
            topics: Arc::clone(&self.topics),
            slot,
        };
        let work: Work = if rows {
            Box::pin(rows::tick(tick))
        } else if feed {
            Box::pin(feed_poll::tick(tick))
        } else if folder {
            Box::pin(storage_poll::tick(tick))
        } else if app {
            Box::pin(polling::tick(tick))
        } else {
            Box::pin(messaging::tick(tick))
        };
        // The secrets it is handed are not in what it says when it fails.
        Some(Box::pin(crate::unsaid::within(work)))
    }
}

/// A run about to go, with what it needs.
struct Going {
    workflow: Arc<Workflow>,
    effects: Arc<dyn Effects>,
    shared: Arc<openduct_broker::client::Shared>,
    resume: crate::journal::Resume,
    id: String,
    /// One at a time: its sender, whose run may wait.
    one: Option<One>,
}

impl Going {
    async fn run(self, item: Item) -> Finished {
        let _going = crate::usage::Going::run();
        let (partition, offset, key) = (item.partition, item.offset, item.key.clone());
        let Self {
            workflow,
            effects,
            shared,
            resume,
            id,
            one,
        } = self;
        // One at a time: behind the sender's run that waits, it is set aside instead (runner/lanes.rs).
        let mut item = match &one {
            Some(one) => match one.before(&shared, item).await {
                Ok(Some(item)) => item,
                Ok(None) => return (partition, offset, key, Ok(())),
                Err(e) => return (partition, offset, key, Err(e)),
            },
            None => item,
        };
        // The send guard: an event that names a test customer is marked so, in its run and in its history.
        if let Some(tagged) = crate::send_guard::identities::tagged(&item.event, effects.as_ref()) {
            item.event = tagged;
        }
        // A scheduled time, its place committed: its journal says it began, should it be cut short (runner/schedule.rs).
        if let Some(progress) = resume.progress.clone().filter(|_| item.claimed) {
            progress.begin().await;
        }
        crate::usage::received(item.original.as_ref().map_or(0, Bytes::len));
        let kept = if crate::waits::takes(&workflow, &item.event) {
            // forms-and-resume: a workflow with steps that wait, and a run taken up again, are run by `waits`.
            let taken = crate::waits::Taken {
                id,
                event: &item.event,
                original: item.original.as_ref(),
                hops: item.hops,
                resume,
                lane: one.as_ref().map(|o| o.lane().to_owned()),
            };
            crate::waits::launch(&workflow, &shared, effects.as_ref(), taken).await
        } else {
            let outcome = crate::run::run_resumed(&workflow, &item.event, effects.as_ref(), resume).await;
            crate::meters::run(
                match outcome.outcome {
                    Outcome::Done => crate::meters::Ended::Done,
                    Outcome::Skipped { .. } => crate::meters::Ended::Skipped,
                    // forms-and-resume: a run of a workflow without steps that wait never waits.
                    Outcome::Failed { .. } | Outcome::Waiting { .. } => crate::meters::Ended::Failed,
                },
                std::time::Duration::from_millis(outcome.ms),
            );
            let aside = Aside {
                original: item.original.as_ref(),
                hops: item.hops,
                again: item.again.as_deref(),
            };
            keep(&shared, &workflow, &id, &item.event, &outcome, aside).await
        };
        // One at a time: the sender no longer held, what waited behind its run is sent to run.
        if let (Some(one), Ok(())) = (&one, &kept)
            && let Err(e) = one.after(&shared, &item).await
        {
            return (partition, offset, key, Err(e));
        }
        (partition, offset, key, kept)
    }
}
