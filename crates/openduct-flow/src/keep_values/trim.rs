// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In Keep nothing, what starts runs is taken from the disk soon after it has run, and so is every other record a
//! run's values pass through. Every [`EVERY`] (a minute) a sweep looks at each topic:
//!
//! - **A workflow's own events** (`<id>.in`: webhooks, forms, the Run button, chat messages, answers that wake a waiting
//!   run): taken away up to where its runs have got (the group's committed place), never further, so an event not yet
//!   run - a workflow that is off, or held - is still there. In the schedule's partition, where polls also keep what
//!   they have seen, up to the last record of that too - of each trigger's, for a workflow with several: a poll's finds
//!   go with the next poll.
//! - **Every other topic of records** (a topic a `topic` step writes or a workflow is started by, the files runs make
//!   and are sent): records written more than [`AT_MOST`] (an hour) ago - and, for a topic workflows are started by,
//!   as soon as every one of them that is on has run them (their groups' committed places), whichever comes first. A
//!   reader of the topic outside OpenDuct has an hour.
//! - Not touched: configuration and the audit log (`__openduct.model.*`, `__openduct.audit*`), runs' histories (their
//!   outlines), the runs that wait (their own store takes a finished one away), and the broker's own topics.
//!
//! The store takes a record from the disk as soon as nothing after it in its segment is left, or when a later sweep
//! passes that segment's end - so a record is gone within two sweeps of being let go.

use std::collections::HashMap;
use std::time::Duration;

use openduct_broker::client::{Routed, Shared};

use crate::runner::{PREFIX, SCHEDULE_PARTITION};

/// How often the sweep looks, unless the program says.
pub const EVERY: Duration = Duration::from_secs(60);
/// The longest a record of any other topic is kept.
pub const AT_MOST: Duration = Duration::from_secs(3600);

/// What the sweep does with a topic.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Kind {
    /// A workflow's own events: up to where its group `group` has got.
    Events { group: String },
    /// Records kept at most [`AT_MOST`].
    Aged,
    /// Left as it is.
    Kept,
}

fn kind_of(topic: &str) -> Kind {
    if let Some(id) = topic
        .strip_prefix(PREFIX)
        .and_then(|rest| rest.strip_suffix(".in"))
    {
        return Kind::Events {
            group: format!("{PREFIX}{id}"),
        };
    }
    if topic.starts_with("__openduct.run-files.") {
        return Kind::Aged;
    }
    // The broker's, the studio's configuration and audit log, the histories, the runs that wait.
    if topic.starts_with('_') {
        return Kind::Kept;
    }
    Kind::Aged
}

/// The groups of the workflows started by each topic, by the topic's name on the broker.
pub type Readers = HashMap<String, Vec<String>>;

/// One sweep, at `now_ms`: how many partitions it took records from. Nothing when the installation keeps values.
/// `readers`: the workflows (their groups) that are started by a topic.
pub async fn sweep(shared: &Shared, now_ms: i64, readers: &Readers) -> Result<usize, String> {
    if super::keeps() {
        return Ok(0);
    }
    let mut client = shared
        .lend()
        .await
        .map_err(|e| format!("cannot reach the broker: {e}"))?;
    let topics = client
        .topics()
        .await
        .map_err(|e| format!("cannot list topics: {e}"))?;
    let mut trimmed = 0;
    for topic in topics {
        let partitions: Vec<i32> = (0..i32::try_from(topic.partitions).unwrap_or(0)).collect();
        let cuts = match kind_of(&topic.name) {
            Kind::Kept => continue,
            Kind::Events { group } => events(&mut client, &topic.name, &group, &partitions).await,
            Kind::Aged => {
                let groups = readers.get(&topic.name).map_or(&[][..], Vec::as_slice);
                aged(&mut client, &topic.name, &partitions, now_ms, groups).await
            }
        };
        for (partition, cut) in cuts {
            match client.delete_records_before(&topic.name, partition, cut).await {
                Ok(_) => trimmed += 1,
                Err(e) => {
                    tracing::warn!(topic = topic.name, partition, error = %e, "records could not be taken away")
                }
            }
        }
    }
    Ok(trimmed)
}

/// Where each partition of a workflow's own events is cut: at its group's committed place - in the schedule's
/// partition, no further than the last record of what its polls have seen.
async fn events(client: &mut Routed, topic: &str, group: &str, partitions: &[i32]) -> Vec<(i32, i64)> {
    let committed = match client.committed(group, topic, partitions).await {
        Ok(c) => c,
        Err(e) => {
            tracing::debug!(topic, error = %e, "where its runs have got is not known yet");
            return Vec::new();
        }
    };
    let mut out = Vec::new();
    for (partition, at) in committed.into_iter().filter(|(_, at)| *at > 0) {
        let mut cut = at;
        if partition == SCHEDULE_PARTITION {
            match crate::runner::polling::seen_floor(client, topic).await {
                Ok(Some(seen)) => cut = cut.min(seen),
                Ok(None) => {}
                Err(_) => continue,
            }
        }
        if let Ok(start) = client
            .list_offset(topic, partition, openduct_broker::client::EARLIEST)
            .await
            && cut > start
        {
            out.push((partition, cut));
        }
    }
    out
}

/// Where each partition of a topic is cut to keep no record older than [`AT_MOST`]: before its first record written
/// since then, or at its end when there is none - or further, up to where every group in `groups` has got.
async fn aged(
    client: &mut Routed,
    topic: &str,
    partitions: &[i32],
    now_ms: i64,
    groups: &[String],
) -> Vec<(i32, i64)> {
    let since = now_ms.saturating_sub(i64::try_from(AT_MOST.as_millis()).unwrap_or(i64::MAX));
    let read = read_by_all(client, topic, partitions, groups).await;
    let mut out = Vec::new();
    for &partition in partitions {
        let (Ok(start), Ok(end)) = (
            client
                .list_offset(topic, partition, openduct_broker::client::EARLIEST)
                .await,
            client
                .list_offset(topic, partition, openduct_broker::client::LATEST)
                .await,
        ) else {
            continue;
        };
        let cut = match client.list_offset(topic, partition, since).await {
            Ok(at) if at >= 0 => at,
            Ok(_) => end,
            Err(_) => continue,
        };
        let cut = read.get(&partition).map_or(cut, |&all| cut.max(all.min(end)));
        if cut > start {
            out.push((partition, cut));
        }
    }
    out
}

/// Where every one of `groups` has got in each partition of `topic`: the least of their committed places, for the
/// partitions all of them have committed.
async fn read_by_all(
    client: &mut Routed,
    topic: &str,
    partitions: &[i32],
    groups: &[String],
) -> HashMap<i32, i64> {
    let mut least: HashMap<i32, i64> = HashMap::new();
    for (n, group) in groups.iter().enumerate() {
        let Ok(committed) = client.committed(group, topic, partitions).await else {
            return HashMap::new();
        };
        let committed: HashMap<i32, i64> = committed.into_iter().filter(|(_, at)| *at > 0).collect();
        if n == 0 {
            least = committed;
        } else {
            least.retain(|p, at| match committed.get(p) {
                Some(&c) => {
                    *at = (*at).min(c);
                    true
                }
                None => false,
            });
        }
    }
    least
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_topic_is_cut_its_own_way() {
        assert_eq!(
            kind_of("__openduct.flow.orders.in"),
            Kind::Events {
                group: "__openduct.flow.orders".to_owned()
            }
        );
        for kept in [
            "__openduct.flow.orders.runs",
            "__openduct.flow.orders.failed",
            "__openduct.flow.waits",
            "__openduct.model.workflows",
            "__openduct.model.tables",
            "__openduct.audit.ws-1",
            "__consumer_offsets",
        ] {
            assert_eq!(kind_of(kept), Kind::Kept, "{kept}");
        }
        assert_eq!(kind_of("__openduct.run-files.ws-1"), Kind::Aged);
        assert_eq!(kind_of("readings"), Kind::Aged);
    }
}
