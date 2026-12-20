// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The installation's hold, as a workflow's runner keeps it. While runs are held:
//!
//! - **nothing new starts.** What comes in - a webhook's delivery, a form's answers, a chat message, the Run button, a
//!   record on a topic - is kept on the workflow's topic as always, and runs when the hold ends, in the order it came.
//! - **a schedule's times are skipped**, each written in the workflow's history as not run, saying why. A time is
//!   claimed as it always is, so it is skipped once in a cluster and never run late when the hold ends.
//! - **polls wait**: a poll's time passes without asking. When the hold ends the next poll asks for everything new
//!   since the last one, so nothing is missed.
//! - **runs already going finish**, and are kept as always.
//!
//! What keeps deliveries coming goes on: renewing an app's webhook registration is not a run.

use bytes::Bytes;
use openduct_broker::client::Outgoing;
use serde_json::json;
use tokio::sync::watch;

use super::{Item, Runner, SCHEDULE_PARTITION, iso, now_ms, slot_of};
use crate::model::Trigger;

/// Whether the installation holds new runs: one switch, seen by every runner of the process.
#[derive(Debug, Clone)]
pub struct Hold(watch::Receiver<bool>);

impl Hold {
    /// The switch and what runners read of it, held or not to begin with.
    #[must_use]
    pub fn switch(on: bool) -> (watch::Sender<bool>, Self) {
        let (switch, seen) = watch::channel(on);
        (switch, Self(seen))
    }

    /// A hold never on: for a runner of no installation.
    #[must_use]
    pub fn never() -> Self {
        Self::switch(false).1
    }

    /// Whether runs are held now.
    #[must_use]
    pub fn is_on(&self) -> bool {
        *self.0.borrow()
    }

    /// Resolves when the hold is turned on or off; never, once no one can turn it.
    pub(super) async fn changed(&mut self) {
        if self.0.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// The words a scheduled time not run is kept with.
pub fn skipped_words(due: &str) -> String {
    format!(
        "Not run: runs were on hold when this scheduled time came ({due}). Scheduled times are skipped while runs \
         are on hold; the schedule goes on when the hold ends."
    )
}

impl Runner {
    /// Where to read from now: every partition held - or, while runs are held, only the schedule's partition of the
    /// workflow's own topic, so its times are claimed (and skipped) as they come while everything else stays kept.
    pub(super) fn reading(&self) -> Vec<(i32, i64)> {
        let held = self.hold.is_on();
        let own = self.enveloped && self.failed_from.is_none();
        self.progress
            .fetch_at
            .iter()
            .filter(|(p, _)| !held || (own && **p == SCHEDULE_PARTITION))
            .map(|(p, o)| (*p, *o))
            .collect()
    }

    /// Whether the record taken in starts now: while runs are held, only a claimed time does (to be skipped, or a
    /// renewal made).
    pub(super) fn may_start(&self, item: &Item) -> bool {
        !self.hold.is_on() || item.claimed
    }

    /// A claimed time while runs are held, when it is a schedule's or a poll's: a schedule's time written in the
    /// history as not run, a poll's let go. `None`: it is taken as always (a renewal goes on).
    pub(super) fn held_back(&mut self, item: Item) -> Option<Item> {
        // The trigger whose time it is: of several, the one its details name.
        let trigger = self.workflow.started_by(&item.event.details).map(|t| &t.trigger);
        if !item.claimed || !self.hold.is_on() || trigger.is_some_and(crate::app_files::hook::renews) {
            return Some(item);
        }
        // A try of a record in CatchErr: put back, to be tried once runs go on (runner/catcherr.rs).
        if let Some(of) = crate::catcherr::try_record(&item.event.details) {
            let back = self.put_try_back(of);
            self.go(async move { (item.partition, item.offset, item.key, back.await) });
            return None;
        }
        let scheduled = matches!(trigger, Some(Trigger::Every(_) | Trigger::Calendar(_)));
        let (shared, topics) = (
            std::sync::Arc::clone(&self.shared),
            std::sync::Arc::clone(&self.topics),
        );
        let run = self.run_id(item.partition, item.offset);
        self.go(async move {
            let mut kept = Ok(());
            if scheduled {
                let due = slot_of(&item.event).map_or_else(String::new, iso);
                let details: serde_json::Value =
                    serde_json::from_str(&item.event.details.to_json()).unwrap_or_default();
                let record = json!({
                    "run": run, "status": "held", "at": now_ms(), "ms": 0, "steps": [],
                    "trigger": details, "note": skipped_words(&due),
                });
                let message = Outgoing {
                    key: Some(Bytes::from(run.into_bytes())),
                    value: Some(Bytes::from(record.to_string().into_bytes())),
                    headers: Vec::new(),
                };
                kept = shared
                    .produce(&topics.runs, 0, vec![message])
                    .await
                    .map(|_| crate::usage::written(topics.id()))
                    .map_err(|e| format!("cannot keep the time skipped: {e}"));
            }
            (item.partition, item.offset, item.key, kept)
        });
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_hold_is_seen_by_every_runner_and_its_change_wakes_them() {
        let (switch, seen) = Hold::switch(false);
        let mut other = seen.clone();
        assert!(!seen.is_on());
        let woken = tokio::spawn(async move {
            other.changed().await;
            other.is_on()
        });
        switch.send_replace(true);
        assert!(seen.is_on());
        assert!(
            woken.await.unwrap_or(false),
            "a runner waiting is woken, and sees the hold"
        );
        assert!(!Hold::never().is_on());
        assert!(skipped_words("2026-12-05T09:00:00Z").contains("on hold"));
    }
}
