// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The journals a runner reads as it takes partitions up: those of the runs past each partition's committed place
//! that are not in the history yet - the runs that were cut short, and are about to run again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{EARLIEST, LATEST, Routed, records};
use serde_json::Value as Json;

use super::{Chain, MAX_KEPT, MAX_PARTITIONS};
use crate::waits::Seal;

/// The most of a partition's journal read: more is not read (the runs whose journals are past it run from their
/// first step, as before there were journals).
const MOST_READ: usize = 256 * 1024 * 1024;
/// The most journals held, in all, until their runs start.
const MOST_HELD: usize = 8 * MAX_KEPT;
const READ_BYTES: i32 = 4 * 1024 * 1024;

/// A run's journal, found: its records, and where the first of them is.
#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) chain: Chain,
    pub(crate) first: i64,
}

/// A run's id as a journal's key says it: `<partition>-<offset>`.
fn run_of(key: &[u8]) -> Option<(i32, i64)> {
    let (partition, offset) = std::str::from_utf8(key).ok()?.split_once('-')?;
    Some((partition.parse().ok()?, offset.parse().ok()?))
}

/// The journals in `topic` of the runs at or past each partition's place in `next` that are not in `done`, by run -
/// and in the partition `times`, those of the runs before its place too (scheduled times, claimed before they run);
/// and where each partition's journal ends. A journal that cannot be read gives none: those runs start from their
/// first step.
pub(crate) async fn scan(
    client: &mut Routed,
    (topic, workflow): (&str, &str),
    next: &BTreeMap<i32, i64>,
    times: Option<i32>,
    done: &HashSet<(i32, i64)>,
    seal: Option<&Arc<dyn Seal>>,
) -> (HashMap<(i32, i64), Found>, HashMap<i32, i64>) {
    let mut found: HashMap<(i32, i64), Found> = HashMap::new();
    let mut ends = HashMap::new();
    for (&partition, &place) in next.iter().filter(|(p, _)| **p < MAX_PARTITIONS) {
        let (Ok(start), Ok(end)) = (
            client.list_offset(topic, partition, EARLIEST).await,
            client.list_offset(topic, partition, LATEST).await,
        ) else {
            continue;
        };
        ends.insert(partition, end);
        let (mut at, mut read) = (start, 0usize);
        while at < end && read < MOST_READ {
            let Ok(fetched) = client.fetch(topic, &[(partition, at)], 0, READ_BYTES).await else {
                break;
            };
            let Some(answer) = fetched.into_iter().find(|f| f.partition == partition) else {
                break;
            };
            if answer.error_code == 1 && at < answer.log_start {
                at = answer.log_start;
                continue;
            }
            if answer.error_code != 0 {
                break;
            }
            let before = at;
            read = read.saturating_add(answer.batches.len());
            let mut batches = answer.batches;
            while !batches.is_empty() {
                let Ok(set) = RecordBatchDecoder::decode_with_custom_compression(
                    &mut batches,
                    Some(records::decompress),
                ) else {
                    break;
                };
                for record in set.records {
                    if record.offset < at || record.offset >= end || record.control {
                        continue;
                    }
                    at = record.offset + 1;
                    let Some(run) = record.key.as_deref().and_then(run_of) else {
                        continue;
                    };
                    let passed = run.1 < place && times != Some(partition);
                    if run.0 != partition || passed || done.contains(&run) {
                        continue;
                    }
                    let bound = format!("steps/{workflow}/{}-{}", run.0, run.1);
                    let batch = record
                        .value
                        .as_deref()
                        .and_then(|v| serde_json::from_slice::<Json>(v).ok())
                        .and_then(|v| super::write::opened(seal, &bound, v));
                    let entry = found.entry(run).or_insert_with(|| Found {
                        chain: Chain::default(),
                        first: record.offset,
                    });
                    match batch {
                        Some(batch) => entry.chain.apply(&batch),
                        None => entry.chain.broken = true,
                    }
                }
            }
            if at == before {
                break;
            }
        }
    }
    found.retain(|_, f| !f.chain.broken);
    // Bounded: the largest past what may be held run from their first step.
    let mut held = 0usize;
    let mut by_size: Vec<((i32, i64), usize)> = found.iter().map(|(k, f)| (*k, f.chain.bytes())).collect();
    by_size.sort_by_key(|(k, size)| (*size, *k));
    for (run, size) in by_size {
        held = held.saturating_add(size);
        if held > MOST_HELD {
            found.remove(&run);
        }
    }
    (found, ends)
}

#[cfg(test)]
mod tests {
    use super::run_of;

    #[test]
    fn a_journals_key_names_its_run() {
        assert_eq!(run_of(b"2-77"), Some((2, 77)));
        assert_eq!(run_of(b"x"), None);
        assert_eq!(run_of(b"2-"), None);
    }
}
