// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A single-record produce or fetch is answered as soon as it is done: no timer tick (about a millisecond) on top.

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use openduct_broker::client::{Client, Outgoing};
use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::MemoryStore;

fn median(mut micros: Vec<u128>) -> u128 {
    micros.sort_unstable();
    micros[micros.len() / 2]
}

/// Median round trips in microseconds of ApiVersions (which never waits), a one-record produce and a fetch of
/// what is there, taken in turn so that a busy machine slows all three alike.
async fn round_trips(c: &mut Client, message: &[Outgoing]) -> (u128, u128, u128) {
    let (mut plain, mut produce, mut fetch) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..200 {
        let begun = Instant::now();
        c.api_versions().await.unwrap();
        plain.push(begun.elapsed().as_micros());
        let begun = Instant::now();
        c.produce("one", 0, message, 0).await.unwrap();
        produce.push(begun.elapsed().as_micros());
        let begun = Instant::now();
        let got = c.fetch("one", &[(0, 0)], 0, 1024).await.unwrap();
        fetch.push(begun.elapsed().as_micros());
        assert_eq!(got[0].error_code, 0);
    }
    (median(plain), median(produce), median(fetch))
}

#[tokio::test]
async fn a_single_record_produce_and_fetch_wait_for_no_timer() {
    let broker = Broker::start(
        BrokerConfig::new("127.0.0.1:0".parse().unwrap()),
        Arc::new(MemoryStore::new()),
    )
    .await
    .unwrap();
    let mut c = Client::connect(&broker.local_addr().to_string(), Duration::from_secs(10))
        .await
        .unwrap();
    c.create_topic("one", 1, None).await.unwrap();
    let message = [Outgoing {
        key: None,
        value: Some(Bytes::from_static(b"x")),
        headers: vec![],
    }];
    // A timer tick adds 0.5-1.3 ms to every produce and fetch; their own work is tens of microseconds more than
    // ApiVersions. Busy runners get three tries.
    let mut seen = Vec::new();
    for _ in 0..3 {
        let (plain, produce, fetch) = round_trips(&mut c, &message).await;
        seen.push((plain, produce, fetch));
        if produce < plain + 400 && fetch < plain + 400 {
            broker.shutdown().await;
            return;
        }
    }
    panic!(
        "a produce or fetch took a timer tick longer than ApiVersions (median µs: plain, produce, fetch): {seen:?}"
    );
}
