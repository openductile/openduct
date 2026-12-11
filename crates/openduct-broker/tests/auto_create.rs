// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Topics made on first use: by a write or a Metadata request that allows it, never by a fetch; and none at all when
//! it is turned off.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::messages::create_topics_request::CreatableTopic;
use kafka_protocol::messages::metadata_request::MetadataRequestTopic;
use kafka_protocol::messages::{CreateTopicsRequest, MetadataRequest, TopicName};
use kafka_protocol::protocol::StrBytes;
use openduct_broker::client::{Client, ClientError, Outgoing};
use openduct_broker::{Broker, BrokerConfig};
use openduct_storage::MemoryStore;

const UNKNOWN_TOPIC_OR_PARTITION: i16 = 3;

async fn start(auto_create: bool) -> (Broker, Client) {
    let mut config = BrokerConfig::new("127.0.0.1:0".parse().unwrap());
    config.auto_create_topics = auto_create;
    config.default_partitions = 3;
    let broker = Broker::start(config, Arc::new(MemoryStore::new())).await.unwrap();
    let client = Client::connect(&broker.local_addr().to_string(), Duration::from_secs(10))
        .await
        .unwrap();
    (broker, client)
}

fn name(text: &str) -> TopicName {
    TopicName(StrBytes::from_string(text.to_owned()))
}

/// A Metadata request for `topic` (v12, as current clients send it): its error code and partition count.
async fn metadata(c: &mut Client, topic: &str, allow: bool) -> (i16, usize) {
    let request = MetadataRequest::default()
        .with_topics(Some(vec![
            MetadataRequestTopic::default().with_name(Some(name(topic))),
        ]))
        .with_allow_auto_topic_creation(allow);
    let answer = c.send(&request, 12).await.unwrap();
    (answer.topics[0].error_code, answer.topics[0].partitions.len())
}

async fn produce(c: &mut Client, topic: &str) -> Result<i64, ClientError> {
    let message = [Outgoing {
        key: None,
        value: Some(Bytes::from_static(b"first")),
        headers: vec![],
    }];
    c.produce(topic, 0, &message, 0).await
}

async fn fetch(c: &mut Client, topic: &str) -> i16 {
    c.fetch(topic, &[(0, 0)], 0, 1024).await.unwrap()[0].error_code
}

async fn partitions(c: &mut Client, topic: &str) -> Option<usize> {
    c.topics()
        .await
        .unwrap()
        .into_iter()
        .find(|t| t.name == topic)
        .map(|t| t.partitions)
}

#[tokio::test]
async fn on_a_write_or_a_metadata_request_makes_the_topic_and_a_fetch_does_not() {
    let (broker, mut c) = start(true).await;
    // A topic created with no partition count, for comparison: auto-created topics get the same.
    let explicit = CreateTopicsRequest::default()
        .with_topics(vec![
            CreatableTopic::default()
                .with_name(name("explicit"))
                .with_num_partitions(-1)
                .with_replication_factor(-1),
        ])
        .with_timeout_ms(5_000);
    assert_eq!(c.send(&explicit, 7).await.unwrap().topics[0].error_code, 0);
    let made = partitions(&mut c, "explicit").await;
    assert_eq!(made, Some(3));

    assert_eq!(metadata(&mut c, "asked", true).await, (0, 3));
    assert_eq!(partitions(&mut c, "asked").await, made);

    assert_eq!(produce(&mut c, "written").await.unwrap(), 0);
    assert_eq!(partitions(&mut c, "written").await, made);
    assert_eq!(fetch(&mut c, "written").await, 0);

    // A fetch only reads, and a Metadata request that asks not to create does not.
    assert_eq!(fetch(&mut c, "read").await, UNKNOWN_TOPIC_OR_PARTITION);
    assert_eq!(partitions(&mut c, "read").await, None);
    assert_eq!(
        metadata(&mut c, "looked", false).await,
        (UNKNOWN_TOPIC_OR_PARTITION, 0)
    );
    assert_eq!(partitions(&mut c, "looked").await, None);
    broker.shutdown().await;
}

#[tokio::test]
async fn off_nothing_makes_a_topic_but_a_create() {
    let (broker, mut c) = start(false).await;
    assert_eq!(
        metadata(&mut c, "asked", true).await,
        (UNKNOWN_TOPIC_OR_PARTITION, 0)
    );
    match produce(&mut c, "written").await {
        Err(ClientError::Refused { code, .. }) => assert_eq!(code, UNKNOWN_TOPIC_OR_PARTITION),
        other => panic!("a write to a missing topic answered {other:?}"),
    }
    assert_eq!(fetch(&mut c, "read").await, UNKNOWN_TOPIC_OR_PARTITION);
    assert!(c.topics().await.unwrap().is_empty());
    broker.shutdown().await;
}
