// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a principal's quota holds back: how long a produce or fetch answer waits, and the wait itself.

use std::time::Duration;

use kafka_protocol::messages::{FetchResponse, ProduceRequest};

use crate::handlers::State;
use crate::security::Principal;
use crate::security::quota::Kind;

/// How long a principal's answer is held back for its quota (none without rules, or without a quota).
pub(super) fn throttle(state: &State, principal: &Principal, kind: Kind, bytes: u64) -> Duration {
    let Some(rules) = &state.config.security.rules else {
        return Duration::ZERO;
    };
    let quota = rules.quota(principal);
    let rate = match kind {
        Kind::Produce => quota.produce_bytes_per_sec,
        Kind::Fetch => quota.fetch_bytes_per_sec,
    };
    rate.map_or(Duration::ZERO, |r| {
        state.config.security.meter.charge(principal, kind, bytes, r)
    })
}

/// Waits out a hold. No hold answers at once: a timer, even one of no length, waits for the timer's next tick
/// (about a millisecond), which every produce and fetch would pay.
pub(super) async fn hold(held: Duration) {
    if !held.is_zero() {
        tokio::time::sleep(held).await;
    }
}

pub(super) fn produced_bytes(req: &ProduceRequest) -> u64 {
    req.topic_data
        .iter()
        .flat_map(|t| &t.partition_data)
        .map(|p| p.records.as_ref().map_or(0, |r| r.len() as u64))
        .sum()
}

pub(super) fn fetched_bytes(res: &FetchResponse) -> u64 {
    res.responses
        .iter()
        .flat_map(|t| &t.partitions)
        .map(|p| p.records.as_ref().map_or(0, |r| r.len() as u64))
        .sum()
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    use super::hold;

    #[test]
    fn no_hold_is_ready_at_once() {
        // Polled outside any runtime: a timer here would panic, and a pending answer would wait for a tick.
        let mut none = pin!(hold(Duration::ZERO));
        assert_eq!(
            none.as_mut().poll(&mut Context::from_waker(Waker::noop())),
            Poll::Ready(())
        );
    }

    #[tokio::test]
    async fn a_hold_waits() {
        let begun = std::time::Instant::now();
        hold(Duration::from_millis(20)).await;
        assert!(begun.elapsed() >= Duration::from_millis(20));
    }
}
