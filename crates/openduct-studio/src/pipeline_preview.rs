// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `POST /api/pipelines/preview` with `{source}`: the pipeline as it is being edited, run on the newest messages of
//! the topic it reads - real messages, read only - each shown with what it would write, and nothing written. A topic
//! with none says so; a pipeline that reads a connector has no kept messages to run on, and says that.

use hyper::StatusCode;
use kafka_protocol::records::Record;
use openduct_broker::client::Routed;
use openduct_pipeline::{Message, Output, Pipeline};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;

/// How many of the topic's newest messages a preview runs on.
pub(crate) const NEWEST: i64 = 5;

pub(crate) async fn preview(state: &State, call: &Call) -> Answer {
    // Who asks is settled before the file is read: a caller who may not edit here learns nothing of it.
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let p = match crate::pipelines::source_of(call).and_then(|s| crate::pipelines::parsed(&s)) {
        Ok(p) => p,
        Err(answer) => return answer,
    };
    let p = &p;
    if let Some(connector) = &p.source {
        return problem(
            StatusCode::CONFLICT,
            &format!(
                "it reads a {} connector, not a topic: there are no kept messages to preview it on",
                connector.kind
            ),
        );
    }
    let topic = openduct_flow::workspace_topic(&access.workspace.id, &p.from_topic);
    let read = state
        .with_client(|client| Box::pin(async move { newest(client, &topic).await }))
        .await;
    let records = match read {
        Ok(r) => r,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    let messages: Vec<Value> = records.iter().map(|r| shown(p, r)).collect();
    json(
        StatusCode::OK,
        &json!({ "topic": p.from_topic, "messages": messages }),
    )
}

/// The topic's newest messages, oldest first: none when it has none, or is not there yet.
async fn newest(client: &mut Routed, topic: &str) -> Result<Vec<Record>, String> {
    let there = client
        .topics()
        .await
        .map_err(|e| format!("cannot list the topics: {e}"))?
        .iter()
        .any(|t| t.name == topic);
    if !there {
        return Ok(Vec::new());
    }
    crate::history::tail(client, topic, NEWEST, 0).await
}

/// One message as it came in, and what the pipeline would write for it - or why it would go to `on_error`.
fn shown(p: &Pipeline, record: &Record) -> Value {
    let headers: Vec<(String, Vec<u8>)> = record
        .headers
        .iter()
        .map(|(k, v)| (k.to_string(), v.as_ref().map(|b| b.to_vec()).unwrap_or_default()))
        .collect();
    let message = Message {
        key: record.key.as_deref(),
        value: record.value.as_deref(),
        headers: &headers,
        topic: &p.from_topic,
        partition: 0,
        offset: record.offset,
        timestamp_ms: record.timestamp,
    };
    let came = json!({
        "offset": record.offset,
        "key": record.key.as_deref().map(|k| String::from_utf8_lossy(k).into_owned()),
        "value": record.value.as_deref().map(readable),
    });
    match p.process(&message) {
        Ok(outputs) => json!({ "in": came, "out": outputs.iter().map(written).collect::<Vec<_>>() }),
        Err(failure) => json!({ "in": came, "error": failure.reason }),
    }
}

/// What one output would be written as: its key, its value, and the headers the pipeline adds.
fn written(o: &Output) -> Value {
    let mut out = json!({ "key": o.key, "value": readable(&o.value) });
    if !o.added_headers.is_empty()
        && let Some(fields) = out.as_object_mut()
    {
        let added: serde_json::Map<String, Value> = o
            .added_headers
            .iter()
            .map(|(k, v)| (k.clone(), Value::String(v.clone())))
            .collect();
        fields.insert("headers".to_owned(), Value::Object(added));
    }
    out
}

/// A message's bytes as they read: its JSON, else its text.
fn readable(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(bytes).into_owned()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn record(offset: i64, value: &str) -> Record {
        Record {
            transactional: false,
            control: false,
            delete_horizon: false,
            partition_leader_epoch: 0,
            producer_id: -1,
            producer_epoch: -1,
            timestamp_type: kafka_protocol::records::TimestampType::Creation,
            offset,
            sequence: 0,
            timestamp: 0,
            key: Some(bytes::Bytes::from_static(b"k")),
            value: Some(bytes::Bytes::copy_from_slice(value.as_bytes())),
            headers: Default::default(),
        }
    }

    #[test]
    fn each_message_is_shown_with_what_it_would_write_or_why_not() {
        let p = Pipeline::parse(
            "name: x\nfrom:\n  topic: orders\nwhere: status != 'test'\nmap:\n  total: qty * price\nto:\n  topic: clean\n",
        )
        .unwrap();
        let paid = shown(&p, &record(7, r#"{"status": "paid", "qty": 2, "price": 5}"#));
        assert_eq!(paid["in"]["offset"], 7);
        assert_eq!(paid["in"]["value"]["status"], "paid");
        assert_eq!(paid["out"][0]["value"], json!({ "total": 10 }));
        let left_out = shown(&p, &record(8, r#"{"status": "test", "qty": 1, "price": 1}"#));
        assert_eq!(left_out["out"], json!([]));
        let broken = shown(&p, &record(9, "not json"));
        assert!(broken["error"].as_str().unwrap().contains("JSON"), "{broken}");
        assert_eq!(broken["in"]["value"], "not json");
    }
}
