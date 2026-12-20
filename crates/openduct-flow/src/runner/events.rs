// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A record read, as the run it starts sees it: its value, and its details - what kind of trigger, when, from where,
//! and for a workflow with several triggers which one (`name`). A scheduled time says its time (`slot`), and which
//! trigger's it is: each trigger's times are claimed apart, so two schedules (or a schedule and a poll) never pass
//! each other's times by.

use std::collections::{BTreeMap, HashMap};

use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{EARLIEST, Routed, records};
use openduct_expr::{Record, Value};
use serde_json::{Value as Json, json};

use super::{SCHEDULE_PARTITION, scheduled_slot};
use crate::run::Event;

/// How many records before a member's starting place it looks back through for the latest scheduled time claimed:
/// every node queues each time, and one that queued late puts an earlier time after a later one.
const CLAIM_WINDOW: i64 = 64;

/// The latest scheduled time claimed in the schedule's partition before `next` - what the member that read it before
/// ran, or claimed to run - for each trigger (by its name; none for a workflow's one trigger), looking back over the
/// last `CLAIM_WINDOW` records.
pub(super) async fn slots_before(
    client: &mut Routed,
    topic: &str,
    next: &BTreeMap<i32, i64>,
) -> HashMap<Option<String>, i64> {
    let mut latest: HashMap<Option<String>, i64> = HashMap::new();
    let Some(next) = next.get(&SCHEDULE_PARTITION).copied().filter(|o| *o > 0) else {
        return latest;
    };
    let earliest = client
        .list_offset(topic, SCHEDULE_PARTITION, EARLIEST)
        .await
        .unwrap_or(0);
    let from = (next - CLAIM_WINDOW).max(earliest).max(0);
    let Ok(fetched) = client
        .fetch(topic, &[(SCHEDULE_PARTITION, from)], 0, 256 * 1024)
        .await
    else {
        return latest;
    };
    let Some(answer) = fetched
        .into_iter()
        .find(|f| f.partition == SCHEDULE_PARTITION && f.error_code == 0)
    else {
        return latest;
    };
    let mut batches = answer.batches;
    while !batches.is_empty() {
        let Ok(set) =
            RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
        else {
            break;
        };
        for record in set.records.iter().filter(|r| r.offset >= from && r.offset < next) {
            // A time is claimed by its record's key: a scheduled run that failed and is run again carries its time in
            // its event, and is no time to claim (runner/schedule.rs).
            if let Some(slot) = scheduled_slot(record) {
                let event = event_of(record, (topic, SCHEDULE_PARTITION, record.offset), true);
                let at = latest.entry(name_of(&event.details)).or_insert(slot);
                *at = (*at).max(slot);
            }
        }
    }
    latest
}

/// The trigger a run's details name (`name`): none for a workflow's one trigger.
pub fn name_of(details: &Value) -> Option<String> {
    match details {
        Value::Record(fields) => fields.get("name").map(crate::template::as_text),
        _ => None,
    }
}

/// Details with the name of the trigger that started the run, for a workflow with several.
pub(crate) fn named(details: Value, name: &str) -> Value {
    let mut fields = match details {
        Value::Record(fields) => (*fields).clone(),
        _ => Record::new(),
    };
    fields.insert("name".to_owned(), Value::text(name));
    Value::record(fields)
}

/// Details, as JSON, with the name of the trigger that started the run - for a workflow with several (none: left as
/// they are): what the studio and the polls write.
pub fn named_json(mut details: Json, name: Option<&str>) -> Json {
    if let (Some(name), Some(fields)) = (name, details.as_object_mut()) {
        fields.insert("name".to_owned(), Json::String(name.to_owned()));
    }
    details
}

/// The failed runs another workflow sends here, in a workflow with several triggers: given the name of the trigger
/// that takes them (`name`), the failed workflow's own name kept as `workflow_name`. What a run sent here says alone
/// (`hops`, from its `on_failure`) tells it from a record another workflow set aside, read by a trigger apart.
pub(super) fn failed_run_named(details: Value, trigger: &str) -> Value {
    let Value::Record(fields) = &details else {
        return details;
    };
    if fields.contains_key("workflow_name") || !fields.contains_key("hops") {
        return details;
    }
    let mut fields = (**fields).clone();
    if let Some(was) = fields.shift_remove("name") {
        fields.insert("workflow_name".to_owned(), was);
    }
    fields.insert("name".to_owned(), Value::text(trigger));
    Value::record(fields)
}

pub(super) fn event_of(
    record: &kafka_protocol::records::Record,
    (topic, partition, offset): (&str, i32, i64),
    enveloped: bool,
) -> Event {
    let bytes = record.value.as_deref().unwrap_or_default();
    let parsed = Value::parse_json(&String::from_utf8_lossy(bytes))
        .unwrap_or_else(|_| Value::text(String::from_utf8_lossy(bytes).as_ref()));
    if enveloped && let Value::Record(fields) = &parsed {
        return Event {
            value: fields.get("value").cloned().unwrap_or(Value::Null),
            details: fields.get("details").cloned().unwrap_or(Value::Null),
        };
    }
    let key = record
        .key
        .as_deref()
        .map(|k| String::from_utf8_lossy(k).into_owned());
    Event {
        value: parsed,
        details: Value::from_json(&json!({
            "trigger": "topic", "topic": topic, "partition": partition, "offset": offset, "key": key,
            "timestamp": record.timestamp,
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trigger_s_name_is_added_to_its_runs_details_and_read_back() {
        let details = Value::from_json(&json!({ "trigger": "webhook", "path": "/" }));
        assert_eq!(name_of(&details), None);
        let named = named(details, "orders");
        assert_eq!(name_of(&named), Some("orders".to_owned()));
        assert_eq!(
            named_json(json!({ "trigger": "form" }), Some("ask")),
            json!({ "trigger": "form", "name": "ask" })
        );
        assert_eq!(
            named_json(json!({ "trigger": "form" }), None),
            json!({ "trigger": "form" })
        );
    }

    #[test]
    fn a_failed_run_sent_here_keeps_its_workflow_s_name_apart_from_the_trigger_s() {
        let sent =
            Value::from_json(&json!({ "trigger": "failed", "workflow": "w1", "name": "Orders", "hops": 1 }));
        let read = failed_run_named(sent, "errors");
        let as_json: Json = serde_json::from_str(&read.to_json()).unwrap_or_default();
        assert_eq!(as_json["name"], "errors");
        assert_eq!(as_json["workflow_name"], "Orders");
        // Read again (run again): as it was.
        let again = failed_run_named(read.clone(), "errors");
        assert_eq!(again.to_json(), read.to_json());
        // A record another workflow set aside, read by a trigger apart and run again here: its name stays.
        let aside =
            Value::from_json(&json!({ "trigger": "failed", "workflow": "w1", "name": "orders_errors" }));
        assert_eq!(
            failed_run_named(aside.clone(), "errors").to_json(),
            aside.to_json()
        );
    }
}
