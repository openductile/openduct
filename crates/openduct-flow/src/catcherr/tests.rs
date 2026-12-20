// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! CatchErr's tries later: the schedule as written, which errors a try may mend and which go to a person, where a
//! record stands as its tries are spent, and what is left once records are tried, put back or resolved.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::{Record, TimestampType};
use serde_json::json;

use super::*;
use crate::delivery::{Delivery, Failure};

fn read_one(setting: serde_json::Value) -> Result<Option<CatchErr>, String> {
    read(Some(&setting))
}

const MIN: Duration = Duration::from_secs(60);

#[test]
fn tries_double_from_the_first_wait_never_past_the_most() {
    let doubling =
        read_one(json!({ "run_again": { "times": 5, "first": "5m", "then": "double", "most": "30m" } }))
            .unwrap()
            .unwrap()
            .run_again
            .unwrap();
    let waits: Vec<_> = (1..=6).map(|n| doubling.wait_before(n)).collect();
    assert_eq!(
        waits,
        [
            Some(5 * MIN),
            Some(10 * MIN),
            Some(20 * MIN),
            Some(30 * MIN),
            Some(30 * MIN),
            None
        ]
    );
    assert_eq!(doubling.wait_before(0), None);
    // true: three tries, 5, 10 and 20 minutes after each failure.
    let default = read_one(json!({ "run_again": true }))
        .unwrap()
        .unwrap()
        .run_again
        .unwrap();
    assert_eq!(
        (1..=4).map(|n| default.wait_before(n)).collect::<Vec<_>>(),
        [Some(5 * MIN), Some(10 * MIN), Some(20 * MIN), None]
    );
    // Waits of one's own, in turn.
    let listed = read_one(json!({ "run_again": ["5m", "15m", "1h"], "alert": { "oldest_over": "30m" } }))
        .unwrap()
        .unwrap();
    assert_eq!(listed.alert_over, Some(30 * MIN));
    let listed = listed.run_again.unwrap();
    assert_eq!(listed.times(), 3);
    assert_eq!(listed.wait_before(2), Some(15 * MIN));
    assert_eq!(listed.wait_before(4), None);
    assert_eq!(read(None).unwrap(), None);
    assert_eq!(
        read_one(json!({ "run_again": false }))
            .unwrap()
            .unwrap()
            .run_again,
        None
    );
    assert_eq!(written(90 * MIN), "90m");
    assert_eq!(written(Duration::from_secs(7 * 86_400)), "7d");
}

#[test]
fn a_setting_that_cannot_work_is_refused_saying_why() {
    for (setting, said) in [
        (json!("3 times"), "catcherr: { run_again"),
        (
            json!({ "retry": true }),
            "catcherr.retry: not a setting of catcherr (run_again, alert)",
        ),
        (
            json!({ "run_again": { "times": 0 } }),
            "catcherr.run_again.times: 1 to 20",
        ),
        (
            json!({ "run_again": { "times": 21 } }),
            "catcherr.run_again.times: 1 to 20",
        ),
        (
            json!({ "run_again": { "first": "5 minutes" } }),
            "catcherr.run_again.first: a wait as 30s, 5m or 2h, from 1s to 7d",
        ),
        (json!({ "run_again": { "first": "8d" } }), "from 1s to 7d"),
        (
            json!({ "run_again": { "first": "1h", "most": "30m" } }),
            "catcherr.run_again.most: at least as long as first",
        ),
        (
            json!({ "run_again": { "then": "linear" } }),
            "catcherr.run_again.then: double",
        ),
        (json!({ "run_again": [] }), "catcherr.run_again: 1 to 20 waits"),
        (
            json!({ "run_again": ["5m", "soon"] }),
            "catcherr.run_again: a wait",
        ),
        (
            json!({ "alert": { "oldest_over": "10s" } }),
            "catcherr.alert.oldest_over: a wait as 30s, 5m or 2h, from 1m to 30d",
        ),
        (
            json!({ "alert": { "to": "#ops" } }),
            "catcherr.alert.to: not a setting of catcherr.alert (oldest_over)",
        ),
        (json!({ "alert": {} }), "catcherr.alert: { oldest_over: 30m }"),
    ] {
        let e = read_one(setting.clone()).unwrap_err();
        assert!(e.contains(said), "{setting}: {e}");
    }
    // Nothing would take the tries of a workflow started by a topic.
    let e = crate::Workflow::parse(
        "name: T\ntrigger: { topic: { name: orders } }\ncatcherr: { run_again: true }\nsteps:\n  - set: { a: 1 }\n",
    )
    .unwrap_err();
    assert!(
        e.contains("catcherr.run_again: a workflow started by a topic"),
        "{e}"
    );
    assert!(
        crate::Workflow::parse(
            "name: T\ntrigger: { topic: { name: orders } }\ncatcherr: { alert: { oldest_over: 1h } }\nsteps:\n  - set: { a: 1 }\n"
        )
        .is_ok()
    );
}

fn failure(delivery: Delivery, may_send_twice: bool) -> Option<Failure> {
    Some(Failure {
        delivery,
        may_send_twice,
    })
}

#[test]
fn what_a_try_later_may_mend_is_tried_and_the_rest_goes_to_a_person() {
    for (failure, error) in [
        (
            failure(Delivery::Answered(429), false),
            "CRM answered 429: slow down",
        ),
        (
            failure(Delivery::Answered(503), false),
            "CRM answered 503: down for maintenance",
        ),
        (
            failure(Delivery::MayHaveArrived(Some(502)), false),
            "CRM answered 502",
        ),
        (failure(Delivery::MayHaveArrived(None), false), "no answer in 30s"),
        (
            failure(Delivery::NotSent, false),
            "the name crm.example did not resolve",
        ),
        (
            failure(Delivery::Answered(409), false),
            "CRM answered 409: locked",
        ),
        (None, "the run took longer than its timeout of 10m"),
    ] {
        assert_eq!(later(failure, error), Ok(()), "{error}");
    }
    for (failure, error, why) in [
        (
            failure(Delivery::Answered(401), false),
            "CRM answered 401: bad key",
            "credential",
        ),
        (
            None,
            "crm: it is not connected yet: connect it under Credentials",
            "credential",
        ),
        (
            failure(Delivery::Answered(422), false),
            "CRM answered 422: email is not valid",
            "would answer the same",
        ),
        (
            failure(Delivery::Answered(404), false),
            "CRM answered 404",
            "would answer the same",
        ),
        (
            failure(Delivery::MayHaveArrived(Some(500)), true),
            "CRM answered 500",
            "may send it twice",
        ),
        (
            None,
            "the formula could not be worked out: no field total",
            "in the workflow itself",
        ),
    ] {
        let e = later(failure, error).unwrap_err();
        assert!(e.contains(why), "{error}: {e}");
    }
}

#[test]
fn a_record_is_held_for_its_tries_then_handed_to_a_person() {
    let setting = read_one(json!({ "run_again": { "times": 3, "first": "5m" } })).unwrap();
    let now = 1_000_000;
    let busy = (failure(Delivery::Answered(503), false), "CRM answered 503");
    // The first failure: held, its first try 5 minutes on.
    let first = place(setting.as_ref(), &json!({ "trigger": "webhook" }), busy, now);
    assert_eq!(
        first,
        Placed {
            state: HELD,
            tries: 0,
            next: Some(now + 300_000),
            why: None,
            since: now
        }
    );
    // Its second try failed: the third waits twice as long again; the first failure's time is kept.
    let second = place(
        setting.as_ref(),
        &json!({ "catcherr": { "tries": 2, "since": 5 } }),
        busy,
        now,
    );
    assert_eq!(
        (second.state, second.next, second.since),
        (HELD, Some(now + 1_200_000), 5)
    );
    // Its third and last try failed: a person must look.
    let last = place(
        setting.as_ref(),
        &json!({ "catcherr": { "tries": 3, "since": 5 } }),
        busy,
        now,
    );
    assert_eq!((last.state, last.tries, last.next), (REVIEW, 3, None));
    assert_eq!(
        last.why.as_deref(),
        Some("tried again 3 times: a person must look")
    );
    // No try mends a refused key: straight to a person.
    let refused = place(
        setting.as_ref(),
        &json!({}),
        (failure(Delivery::Answered(401), false), "answered 401"),
        now,
    );
    assert_eq!(refused.state, REVIEW);
    assert!(refused.why.unwrap().contains("credential"));
    // Tries later not set: it waits for a person, as before, with no word of why.
    let by_hand = place(None, &json!({}), busy, now);
    assert_eq!((by_hand.state, by_hand.why), (REVIEW, None));
    // What the workflow that looks after failures reads, and the headers the record carries.
    let fields = first.fields();
    assert_eq!(
        (fields["state"].clone(), fields["tries"].clone()),
        (json!("held"), json!(0))
    );
    assert!(fields["next_try"].as_str().unwrap().ends_with('Z'));
    let names: Vec<String> = first.headers().into_iter().map(|(k, _)| k).collect();
    assert_eq!(names, [STATE, TRIES, SINCE, NEXT]);
}

fn record(offset: i64, key: &str, headers: &[(&str, &str)], timestamp: i64) -> Record {
    Record {
        transactional: false,
        control: false,
        partition_leader_epoch: 0,
        producer_id: -1,
        producer_epoch: -1,
        timestamp_type: TimestampType::Creation,
        offset,
        sequence: 0,
        timestamp,
        delete_horizon: false,
        key: Some(Bytes::from(key.to_owned())),
        value: Some(Bytes::from_static(
            b"{\"value\":{\"id\":7},\"details\":{\"trigger\":\"webhook\"}}",
        )),
        headers: headers
            .iter()
            .map(|(k, v)| {
                (
                    kafka_protocol::protocol::StrBytes::from_string((*k).to_owned()),
                    Some(Bytes::from((*v).to_owned())),
                )
            })
            .collect(),
    }
}

#[test]
fn what_catcherr_holds_is_its_records_less_those_marked_gone_and_those_put_back_return() {
    let held = |offset, next: &str| {
        record(
            offset,
            &format!("1-{offset}"),
            &[(STATE, "held"), (TRIES, "1"), (NEXT, next), (SINCE, "100")],
            200,
        )
    };
    let records = vec![
        // Set aside before tries were kept: a person's.
        record(0, "1-0", &[("openduct-error", "add: answered 500")], 50),
        held(1, "9000"),
        held(2, "9500"),
        record(
            3,
            "1-3",
            &[
                (STATE, "review"),
                (TRIES, "3"),
                (WHY, "tried again 3 times"),
                (SINCE, "60"),
            ],
            300,
        ),
        // Record 1's try queued, then record 2's; record 2's came while runs were on hold.
        record(4, "done/1", &[], 400),
        record(5, "done/2", &[], 410),
        record(6, "back/2", &[], 420),
        // A person resolved the first.
        record(7, "done/0", &[], 500),
    ];
    let left = holding(&records, true);
    assert_eq!(left.iter().map(|h| h.offset).collect::<Vec<_>>(), [2, 3]);
    // Put back: due as soon as runs go on, its tries and its first failure kept.
    assert_eq!(
        (left[0].state, left[0].next, left[0].tries, left[0].since),
        (HELD, Some(420), 1, 100)
    );
    assert_eq!(
        (left[1].state, left[1].why.as_deref()),
        (REVIEW, Some("tried again 3 times"))
    );
    // Tries later turned off since: a held record waits for a person too.
    assert_eq!(holding(&records, false)[0].state, REVIEW);
    assert!(is_mark(&records[4]) && !is_mark(&records[1]));
    // What a record before tries were kept says of itself.
    let legacy = holding(&records[..1], true);
    assert_eq!(
        (legacy[0].state, legacy[0].tries, legacy[0].since),
        (REVIEW, 0, 50)
    );
}

#[test]
fn a_try_names_its_record_and_its_count_and_carries_the_event_as_it_came() {
    let failed = record(
        12,
        "2-40",
        &[(STATE, "held"), (TRIES, "1"), (NEXT, "1"), (SINCE, "77")],
        90,
    );
    let held = holding(std::slice::from_ref(&failed), true).remove(0);
    let value: serde_json::Value = serde_json::from_slice(&try_value(&failed, &held).unwrap()).unwrap();
    assert_eq!(value["value"], json!({ "id": 7 }));
    assert_eq!(value["details"]["trigger"], "webhook");
    assert_eq!(
        value["details"]["catcherr"],
        json!({ "tries": 2, "since": 77, "of": 12 })
    );
    assert_eq!(tried(&value["details"]), Some((2, 77)));
    let details = openduct_expr::Value::from_json(&value["details"]);
    assert_eq!(try_record(&details), Some(12));
    let queued = record(30, std::str::from_utf8(&try_key(12, 2)).unwrap(), &[], 0);
    assert_eq!(try_of(&queued), Some((12, 2)));
    assert_eq!(try_of(&record(31, "schedule/1700000000000", &[], 0)), None);
}

#[test]
fn the_gauges_count_by_state_and_age_the_oldest_without_naming_a_workflow() {
    let now = 10_000_000;
    let held = |since, state| Held {
        offset: 0,
        at: since,
        state,
        tries: 0,
        next: None,
        why: None,
        since,
    };
    gauges::kept(
        "gauges-a",
        Some(&[
            held(now - 7_200_000, REVIEW),
            held(now - 60_000, HELD),
            held(now - 30_000, HELD),
        ]),
    );
    gauges::kept("gauges-b", Some(&[held(now - 600_000, HELD)]));
    let mut out = String::new();
    gauges::write(&mut out, now);
    let line = |name: &str| {
        out.lines()
            .find(|l| l.starts_with(name))
            .unwrap()
            .rsplit(' ')
            .next()
            .unwrap()
            .parse::<i64>()
            .unwrap()
    };
    assert!(line("openduct_catcherr_held{state=\"held\"}") >= 3);
    assert!(line("openduct_catcherr_oldest_seconds{state=\"held\"}") >= 600);
    assert!(line("openduct_catcherr_oldest_seconds{state=\"review\"}") >= 7_200);
    assert!(!out.contains("gauges-a"));
    gauges::kept("gauges-a", None);
    gauges::kept("gauges-b", None);
}
