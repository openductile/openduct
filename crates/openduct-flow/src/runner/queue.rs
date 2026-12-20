// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An event written to a workflow's own topic, for a run: the id its run will have.

use bytes::Bytes;
use openduct_broker::client::{Outgoing, Routed};
use serde_json::Value as Json;

use super::{Topics, envelope, now_ms, turn_for};

/// Writes an event to the workflow's own topic, for a run (a webhook's delivery, a schedule's tick, the Run button):
/// the id its run will have.
pub async fn queue(client: &mut Routed, id: &str, value: &Json, details: &Json) -> Result<String, String> {
    queue_with(client, id, value, details, Vec::new()).await
}

/// As [`queue`], the event carrying `headers`: a run again from its failed step names its first run, a webhook's
/// call the key it took. An event whose details say who sent it (`key`, model/lane.rs) is written under that key, in
/// its partition: one sender's events in order, in one place.
pub async fn queue_with(
    client: &mut Routed,
    id: &str,
    value: &Json,
    details: &Json,
    headers: Vec<(String, Bytes)>,
) -> Result<String, String> {
    let topics = Topics::of(id);
    let partitions = client
        .partition_count(&topics.input)
        .await
        .map_err(|e| format!("the workflow is not ready to run: {e}"))?;
    let key = details
        .get("key")
        .and_then(Json::as_str)
        .filter(|k| !k.is_empty());
    let turn = key.map_or_else(|| turn_for(now_ms(), partitions), |k| lane_of(k, partitions));
    let message = Outgoing {
        key: key.map(|k| Bytes::from(k.as_bytes().to_vec())),
        value: Some(Bytes::from(envelope(value, details))),
        headers,
    };
    client
        .produce(&topics.input, turn, &[message], now_ms())
        .await
        .map(|offset| format!("{turn}-{offset}"))
        .map_err(|e| format!("cannot keep the event: {e}"))
}

/// The partition of one sender's events (`key`), or of one wait's answer: always the same for one, never the
/// schedule's (0) when there are others.
pub(crate) fn lane_of(key: &str, partitions: i32) -> i32 {
    let spread = u32::try_from(partitions.max(2) - 1).unwrap_or(1);
    let hash = key
        .bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    if partitions <= 1 {
        return 0;
    }
    1 + i32::try_from(hash % spread).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::lane_of;

    #[test]
    fn one_sender_is_always_in_one_partition_never_the_schedule_s() {
        for key in ["+4915112345678", "chat:42", "C1:U7", ""] {
            let p = lane_of(key, 4);
            assert!((1..4).contains(&p), "{key}: {p}");
            assert_eq!(p, lane_of(key, 4));
        }
        assert_eq!(lane_of("anyone", 1), 0, "one partition: the only one");
        let spread: std::collections::HashSet<i32> =
            (0..40).map(|i| lane_of(&format!("+49{i}"), 4)).collect();
        assert_eq!(spread.len(), 3, "senders are spread over the partitions");
    }
}
