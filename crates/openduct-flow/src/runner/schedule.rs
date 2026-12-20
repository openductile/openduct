// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's schedule: each time queued to one partition of its own topic by every node, and claimed - its place
//! committed - by the member that reads that partition before it runs it, so each time runs once.
//!
//! A time's run cut short - its node lost, its program killed, or stopped before the run ended - is not lost with it:
//! the run wrote that it had begun to its journal before its first step ([`crate::journal::Progress::begin`]), so the
//! member that takes the partition up next, though it reads on past the claimed place, finds the run by its journal
//! and runs it on from where it stopped (as any run cut short is). With no journal - Keep nothing and no key to seal
//! one with - the time is not run again, as before.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::{Record, RecordBatchDecoder};
use openduct_broker::client::{Outgoing, Routed, Shared, records};
use tokio::sync::watch;

use super::{Event, Item, Runner, Topics, event_of, now_ms};
use crate::journal::Found;

/// The partition every scheduled run is queued to: each node of a cluster queues each one, and the one member of the
/// group that reads this partition runs each time once. It holds nothing else (`turn_for`), so the claim of a time -
/// its place committed before it runs (`Runner::claim`) - is never held back by a run of another kind before it.
pub(crate) const SCHEDULE_PARTITION: i32 = 0;

/// The key a scheduled time's record carries: `schedule/<its time>`.
const KEY: &str = "schedule/";

/// The partition a run of any other kind (a webhook's delivery, the Run button) is queued to: turn by turn over all but
/// the schedule's partition - over all of them only in a topic that has no other.
pub(super) fn turn_for(now: i64, partitions: i32) -> i32 {
    let spread = i64::from(partitions.max(1));
    let turn = if spread > 1 {
        1 + now.rem_euclid(spread - 1)
    } else {
        0
    };
    i32::try_from(turn).unwrap_or(0)
}

/// Queues the scheduled time due at `due` (milliseconds since 1970) of the trigger called `name` (none: the
/// workflow's one trigger) - planned for `planned`, by a schedule's spread: a schedule's run, or a poll's or a
/// renewal's time.
pub(crate) async fn queue_scheduled(
    client: &mut Routed,
    id: &str,
    name: Option<&str>,
    due: i64,
    planned: Option<i64>,
) -> Result<(), String> {
    let key = match name {
        Some(name) => format!("{KEY}{name}/{due}"),
        None => format!("{KEY}{due}"),
    };
    let message = Outgoing {
        key: Some(Bytes::from(key.into_bytes())),
        value: Some(Bytes::from(crate::calendar::event(due, planned, name))),
        headers: Vec::new(),
    };
    client
        .produce(&Topics::of(id).input, SCHEDULE_PARTITION, &[message], now_ms())
        .await
        .map(|_| ())
        .map_err(|e| format!("cannot keep the event: {e}"))
}

/// The time a record queued as a scheduled time names, by its key: none for any other record - a scheduled run that
/// failed and is run again carries its time in its event, and is no time to claim.
pub(super) fn scheduled_slot(record: &Record) -> Option<i64> {
    let rest = std::str::from_utf8(record.key.as_deref()?)
        .ok()?
        .strip_prefix(KEY)?;
    // `schedule/<time>`, or `schedule/<trigger>/<time>` in a workflow with several triggers.
    rest.rsplit_once('/').map_or(rest, |(_, time)| time).parse().ok()
}

/// The time slot of a scheduled run, from its event's details.
pub(crate) fn slot_of(event: &Event) -> Option<i64> {
    let openduct_expr::Value::Record(details) = &event.details else {
        return None;
    };
    details
        .get("slot")
        .and_then(|s| crate::template::as_text(s).parse::<i64>().ok())
}

/// The record at `offset` in `partition` of `topic`, as it was written.
pub(super) async fn record_at(
    client: &mut Routed,
    topic: &str,
    partition: i32,
    offset: i64,
) -> Option<Record> {
    let fetched = client
        .fetch(topic, &[(partition, offset)], 0, 4 * 1024 * 1024)
        .await
        .ok()?;
    let answer = fetched
        .into_iter()
        .find(|f| f.partition == partition && f.error_code == 0)?;
    let mut batches = answer.batches;
    while !batches.is_empty() {
        let set = RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            .ok()?;
        if let Some(record) = set.records.into_iter().find(|r| r.offset == offset) {
            return Some(record);
        }
    }
    None
}

impl Runner {
    /// The scheduled times whose runs were cut short - found in `found`, their journals, before the schedule's
    /// partition's place in `next` - that are not in the history: each held to run on from its journal. Not claimed
    /// again: its place is committed already, and it is a run now, whatever its trigger polls.
    pub(super) async fn take_up_cut_short(
        &mut self,
        client: &mut Routed,
        found: &mut HashMap<(i32, i64), Found>,
        next: &BTreeMap<i32, i64>,
    ) {
        let Some(&place) = next.get(&SCHEDULE_PARTITION) else {
            return;
        };
        let cut: Vec<i64> = found
            .keys()
            .filter(|(p, o)| *p == SCHEDULE_PARTITION && *o < place)
            .map(|(_, o)| *o)
            .collect();
        let Some(&first) = cut.iter().min() else {
            return;
        };
        let since = BTreeMap::from([(SCHEDULE_PARTITION, first)]);
        let kept = super::resume::already_run(client, &self.topics.runs, &since, &self.run_id_prefix()).await;
        for offset in cut {
            let Some(journal) = found.remove(&(SCHEDULE_PARTITION, offset)) else {
                continue;
            };
            if kept.contains(&(SCHEDULE_PARTITION, offset)) {
                continue;
            }
            let Some(record) = record_at(client, &self.source, SCHEDULE_PARTITION, offset).await else {
                continue;
            };
            if scheduled_slot(&record).is_none() {
                continue;
            }
            tracing::info!(
                workflow = self.workflow.id,
                run = format!("{SCHEDULE_PARTITION}-{offset}"),
                "a scheduled run cut short goes on from where it stopped"
            );
            self.held.push_back(Item {
                partition: SCHEDULE_PARTITION,
                offset,
                key: record.key.clone(),
                event: event_of(&record, (&self.source, SCHEDULE_PARTITION, offset), true),
                original: record.value.clone(),
                hops: 0,
                claimed: false,
                found: Some(journal),
                again: None,
                given: None,
                at: record.timestamp,
                parts: Vec::new(),
                unparked: None,
            });
        }
    }
}

/// Writes a tick of `every` to the workflow's own topic, on the interval, counted from midnight UTC. In a cluster every
/// node writes each tick, to the same partition and naming its time: the member that reads that partition claims each
/// time (commits past it) before it runs it, so a schedule goes on while any node is up and never runs twice for one
/// time - across a node's loss too. A time whose run that loss cut short goes on from its journal (see above). Its
/// times are those of the trigger called `name`, in a workflow with several.
pub async fn schedule(
    id: String,
    name: Option<String>,
    every: Duration,
    shared: Arc<Shared>,
    mut stop: watch::Receiver<bool>,
) -> Result<(), String> {
    let every_ms = i64::try_from(every.as_millis()).unwrap_or(i64::MAX).max(1);
    loop {
        let now = now_ms();
        let due = (now / every_ms + 1) * every_ms;
        let wait = Duration::from_millis(u64::try_from(due - now).unwrap_or(0));
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            _ = stop.changed() => return Ok(()),
        }
        if *stop.borrow() {
            return Ok(());
        }
        let queued = async {
            let mut client = shared.lend().await.map_err(|e| e.to_string())?;
            queue_scheduled(&mut client, &id, name.as_deref(), due, None).await
        };
        if let Err(e) = queued.await {
            tracing::warn!(workflow = id, error = e, "a scheduled run could not be queued");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_of_another_kind_never_goes_to_the_schedules_partition() {
        let turns: std::collections::BTreeSet<i32> = (0..1000)
            .map(|now| turn_for(now, super::super::PARTITIONS))
            .collect();
        assert!(!turns.contains(&SCHEDULE_PARTITION), "{turns:?}");
        assert_eq!(
            turns,
            (1..super::super::PARTITIONS).collect(),
            "spread over every other partition"
        );
        assert_eq!(turn_for(7, 1), 0, "a topic of one partition has no other");
    }

    #[test]
    fn only_a_record_queued_as_a_time_is_a_time_to_claim() {
        let record = |key: Option<&str>| Record {
            transactional: false,
            control: false,
            delete_horizon: false,
            partition_leader_epoch: 0,
            producer_id: -1,
            producer_epoch: -1,
            timestamp_type: kafka_protocol::records::TimestampType::Creation,
            offset: 3,
            sequence: -1,
            timestamp: 0,
            key: key.map(|k| Bytes::from(k.as_bytes().to_vec())),
            value: None,
            headers: Default::default(),
        };
        assert_eq!(
            scheduled_slot(&record(Some("schedule/1700000000000"))),
            Some(1_700_000_000_000)
        );
        // Run again from its failed step: its event names its time, its record is no time to claim.
        assert_eq!(scheduled_slot(&record(None)), None);
        assert_eq!(scheduled_slot(&record(Some("0-12"))), None);
        assert_eq!(scheduled_slot(&record(Some("schedule/soon"))), None);
        // A workflow with several triggers: each trigger's times are keyed by its name.
        assert_eq!(
            scheduled_slot(&record(Some("schedule/nightly/1700000000000"))),
            Some(1_700_000_000_000)
        );
        assert_eq!(scheduled_slot(&record(Some("schedule/nightly/soon"))), None);
    }
}
