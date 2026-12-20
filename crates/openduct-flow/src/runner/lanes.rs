// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One run at a time for each sender, through waits too (`one_at_a_time:` beside a trigger, model/lane.rs). The
//! runner starts one sender's records one after another already (their key, `busy`), but a run that waits for a
//! person or a time ends its part and lets the next one go. With `one_at_a_time`, a run that waits holds its sender:
//! its wait names the sender (waits/), its answer comes in the sender's place, and what the sender sends meanwhile is
//! set aside (waits/store/lanes.rs). Once the run has gone on, what was set aside is written to the workflow's topic
//! again, in the order it came, and runs - gathered again, when its trigger gathers.
//!
//! Each step is taken by the runner of the sender's partition, one record of the sender at a time. A node lost between
//! two steps loses nothing: an event set aside and sent again runs when it is read; one sent twice runs once (the
//! second finds it no longer set aside); one sent and never read is sent again after [`SENT_AGAIN_MS`].

use std::collections::HashSet;
use std::sync::Arc;

use bytes::Bytes;
use openduct_broker::client::{Outgoing, Shared};
use serde_json::{Value as Json, json};

use super::gather::{Part, merged, original_of};
use super::{Item, Runner, Topics, envelope, lane_of, now_ms};
use crate::model::Workflow;
use crate::waits::{LaneNow, Waits};

/// The header of an event set aside and sent again: the id it was set aside as.
pub(super) const UNPARKED: &str = "openduct-unparked";
/// How long an event sent again may take to come back before it is sent once more.
const SENT_AGAIN_MS: i64 = 10 * 60 * 1000;

/// A record of a sender whose runs go one at a time.
pub(super) struct One {
    workflow: Arc<Workflow>,
    lane: String,
    waits: Arc<Waits>,
}

impl One {
    /// The sender of `item`, when its trigger says one at a time and the installation keeps runs that wait. An answer
    /// a run waited for comes under the sender's key: it is one of the sender's too.
    pub(super) fn of(runner: &Runner, item: &Item) -> Option<Self> {
        // A reminder's event is the runs that wait's own: no sender's.
        if crate::waits::is_reminder(&item.event) {
            return None;
        }
        let lane = String::from_utf8(item.key.as_deref()?.to_vec()).ok()?;
        let one = if crate::waits::is_resume(&item.event) {
            runner.workflow.triggers.iter().any(|t| t.lane.one_at_a_time)
        } else {
            runner
                .workflow
                .started_by(&item.event.details)
                .is_some_and(|t| t.lane.one_at_a_time)
        };
        one.then(|| runner.effects.waits()).flatten().map(|waits| Self {
            workflow: Arc::clone(&runner.workflow),
            lane,
            waits,
        })
    }

    /// The sender it holds, should its run wait.
    pub(super) fn lane(&self) -> &str {
        &self.lane
    }

    /// Before its run: the record with what of it runs now - none when all of it is set aside behind the sender's
    /// run that waits, or ran already.
    pub(super) async fn before(&self, shared: &Shared, mut item: Item) -> Result<Option<Item>, String> {
        if crate::waits::is_resume(&item.event) {
            return Ok(Some(item));
        }
        let now = self.waits.lane(&self.workflow.id, &self.lane).await?;
        let parts = parts_of(&item);
        if now.waiting {
            for part in &parts {
                self.park(part).await?;
            }
            return Ok(None);
        }
        let parked: HashSet<&str> = now.parked.iter().map(|p| p.id.as_str()).collect();
        let mut seen = HashSet::new();
        let (sent, new): (Vec<Part>, Vec<Part>) = parts.into_iter().partition(|p| p.unparked.is_some());
        // Sent again but run already (sent twice), or twice in one window: once.
        let mut run: Vec<Part> = sent
            .into_iter()
            .filter(|p| {
                p.unparked
                    .as_deref()
                    .is_some_and(|id| parked.contains(id) && seen.insert(id.to_owned()))
            })
            .collect();
        self.release(shared, &now, &seen).await?;
        // Behind what was set aside before it, still to run: set aside too, to follow it.
        if now.parked.iter().any(|p| !seen.contains(&p.id)) {
            for part in &new {
                self.park(part).await?;
            }
        } else {
            run.extend(new);
        }
        if run.is_empty() {
            return Ok(None);
        }
        run.sort_by_key(|p| (p.came, p.offset));
        if !item.parts.is_empty() || run.iter().any(|p| p.offset != item.offset) {
            let named = self.workflow.started_by(&item.event.details);
            item.event = merged(&run, named);
            item.original = Some(original_of(&item.event));
            item.parts = run;
        }
        Ok(Some(item))
    }

    /// After its run was kept: what was set aside and ran is no longer, and - the sender's run no longer waiting -
    /// what waits behind it is sent to run.
    pub(super) async fn after(&self, shared: &Shared, item: &Item) -> Result<(), String> {
        for id in parts_of(item).iter().filter_map(|p| p.unparked.as_deref()) {
            self.waits.unpark(id).await?;
        }
        let now = self.waits.lane(&self.workflow.id, &self.lane).await?;
        if now.waiting {
            return Ok(());
        }
        self.release(shared, &now, &HashSet::new()).await
    }

    /// Sends what is set aside for the sender and was never sent - or was, too long ago to still be on its way - to
    /// the workflow's topic, in the order it came: all but `running`, which run now.
    async fn release(&self, shared: &Shared, now: &LaneNow, running: &HashSet<String>) -> Result<(), String> {
        let stale = now_ms() - SENT_AGAIN_MS;
        let topics = Topics::of(&self.workflow.id);
        for parked in now
            .parked
            .iter()
            .filter(|p| !running.contains(&p.id) && p.released.is_none_or(|at| at < stale))
        {
            let Some(event) = self.waits.parked_event(&parked.id).await? else {
                continue;
            };
            let value = event.get("value").cloned().unwrap_or(Json::Null);
            let details = event.get("details").cloned().unwrap_or(Json::Null);
            let message = Outgoing {
                key: Some(Bytes::from(self.lane.as_bytes().to_vec())),
                value: Some(Bytes::from(envelope(&value, &details))),
                headers: vec![(UNPARKED.to_owned(), Bytes::from(parked.id.as_bytes().to_vec()))],
            };
            let mut client = shared.lend().await.map_err(|e| e.to_string())?;
            let partitions = client
                .partition_count(&topics.input)
                .await
                .map_err(|e| e.to_string())?;
            client
                .produce(
                    &topics.input,
                    lane_of(&self.lane, partitions),
                    &[message],
                    now_ms(),
                )
                .await
                .map_err(|e| format!("cannot send what waited behind a run: {e}"))?;
            self.waits.released(&parked.id).await?;
        }
        Ok(())
    }

    /// Sets a record aside behind the sender's run that waits - one sent again, under the id it had.
    async fn park(&self, part: &Part) -> Result<(), String> {
        let id = part
            .unparked
            .clone()
            .unwrap_or_else(|| format!("{}:{}-{}", self.workflow.id, part.partition, part.offset));
        let as_json =
            |v: &openduct_expr::Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
        let event = json!({ "value": as_json(&part.event.value), "details": as_json(&part.event.details) });
        self.waits
            .park(&self.workflow.id, &self.lane, &id, part.came, &event)
            .await
    }
}

/// The records a run is for: those it gathered, or itself.
fn parts_of(item: &Item) -> Vec<Part> {
    if item.parts.is_empty() {
        vec![Part::of(item)]
    } else {
        item.parts.clone()
    }
}
