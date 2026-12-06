// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! How long a topic keeps its records, changed while it runs, and its oldest records taken away: what the workflows'
//! histories use to keep the runs their settings say.

use kafka_protocol::messages::delete_records_request::{DeleteRecordsPartition, DeleteRecordsTopic};
use kafka_protocol::messages::incremental_alter_configs_request::{AlterConfigsResource, AlterableConfig};
use kafka_protocol::messages::{DeleteRecordsRequest, IncrementalAlterConfigsRequest, TopicName};
use kafka_protocol::protocol::StrBytes;

use super::{Client, ClientError};

/// Kafka's resource type of a topic.
const TOPIC: i8 = 2;
/// Kafka's SET operation of IncrementalAlterConfigs.
const SET: i8 = 0;

impl Client {
    /// Sets how long `topic` keeps its records, in milliseconds (`-1`: for ever).
    pub async fn set_retention(&mut self, topic: &str, retention_ms: i64) -> Result<(), ClientError> {
        let request = IncrementalAlterConfigsRequest::default().with_resources(vec![
            AlterConfigsResource::default()
                .with_resource_type(TOPIC)
                .with_resource_name(StrBytes::from_string(topic.to_owned()))
                .with_configs(vec![
                    AlterableConfig::default()
                        .with_name(StrBytes::from_static_str("retention.ms"))
                        .with_config_operation(SET)
                        .with_value(Some(StrBytes::from_string(retention_ms.to_string()))),
                ]),
        ]);
        let response = self.send(&request, 1).await?;
        match response.responses.first() {
            Some(r) if r.error_code == 0 => Ok(()),
            Some(r) => Err(ClientError::Refused {
                code: r.error_code,
                message: r.error_message.as_ref().map(|m| m.to_string()),
            }),
            None => Err(ClientError::Protocol("no answer for the topic".into())),
        }
    }

    /// Takes away the records of `partition` of `topic` before `offset`: the partition's new start.
    pub async fn delete_records_before(
        &mut self,
        topic: &str,
        partition: i32,
        offset: i64,
    ) -> Result<i64, ClientError> {
        let request = DeleteRecordsRequest::default()
            .with_topics(vec![
                DeleteRecordsTopic::default()
                    .with_name(TopicName(StrBytes::from_string(topic.to_owned())))
                    .with_partitions(vec![
                        DeleteRecordsPartition::default()
                            .with_partition_index(partition)
                            .with_offset(offset),
                    ]),
            ])
            .with_timeout_ms(30_000);
        let response = self.send(&request, 2).await?;
        let answer = response
            .topics
            .first()
            .and_then(|t| t.partitions.first())
            .ok_or_else(|| ClientError::Protocol("no answer for the partition".into()))?;
        if answer.error_code != 0 {
            return Err(ClientError::Refused {
                code: answer.error_code,
                message: None,
            });
        }
        Ok(answer.low_watermark)
    }
}
