// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Gathering windows by their records' own times: one event and three more within `wait` give one run of four; events
//! further apart than `wait` give runs of their own; `most` and `max_events` cut a burst that never ends; two senders
//! gather apart; a record of the sender that is not gathered closes the window before it; and what the run is given.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::time::Duration;

use bytes::Bytes;
use openduct_expr::Value;
use serde_json::json;

use super::{Out, Part, Windows, gathered, merged};
use crate::model::{Gather, Workflow};
use crate::run::Event;
use crate::runner::Item;

const T: i64 = 1_800_000_000_000;

fn item(from: &str, offset: i64, at: i64, text: &str) -> Item {
    Item {
        partition: 1,
        offset,
        key: Some(Bytes::from(from.as_bytes().to_vec())),
        event: Event {
            value: Value::from_json(&json!({ "from": from, "text": text })),
            details: Value::from_json(&json!({ "trigger": "webhook", "key": from })),
        },
        original: None,
        hops: 0,
        claimed: false,
        found: None,
        again: None,
        given: None,
        at,
        parts: Vec::new(),
        unparked: None,
    }
}

fn gather(wait: u64, most: u64, max_events: u32) -> Option<Gather> {
    Some(Gather {
        wait: Duration::from_secs(wait),
        most: Duration::from_secs(most),
        max_events,
        text: None,
    })
}

/// What started, as each run's offsets.
fn runs(out: Vec<Out>) -> Vec<Vec<i64>> {
    out.into_iter()
        .map(|o| match o {
            Out::One(i) => vec![i.offset],
            Out::Gathered(items) => items.iter().map(|i| i.offset).collect(),
        })
        .collect()
}

#[test]
fn one_event_and_three_more_within_the_wait_make_one_run_of_four() {
    let mut w = Windows::default();
    let g = gather(4, 30, 20);
    for (o, s) in [(10, 0), (11, 1), (12, 3), (13, 6)] {
        assert!(
            w.add(item("A", o, T + s * 1000, "x"), g.clone()).is_empty(),
            "nothing starts while it gathers"
        );
    }
    assert!(w.due(T + 9_000).is_empty(), "4s after the last, not yet");
    assert!(w.closes_in().is_some());
    assert_eq!(runs(w.due(T + 10_400)), [vec![10, 11, 12, 13]]);
    assert!(w.closes_in().is_none(), "nothing open");
}

#[test]
fn events_further_apart_than_the_wait_run_apart() {
    let mut w = Windows::default();
    let g = gather(4, 30, 20);
    assert!(w.add(item("A", 1, T, "hi"), g.clone()).is_empty());
    // Read late (a runner that was stopped): the next one came after the window's time - the window closes first.
    assert_eq!(
        runs(w.add(item("A", 2, T + 5_000, "again"), g.clone())),
        [vec![1]]
    );
    assert_eq!(runs(w.due(T + 9_400)), [vec![2]]);
}

#[test]
fn most_cuts_a_burst_that_never_ends() {
    let mut w = Windows::default();
    let g = gather(4, 10, 100);
    let mut started = Vec::new();
    for (i, s) in (0..8).map(|i| (i, i * 3)) {
        started.extend(runs(w.add(item("A", i, T + s * 1000, "x"), g.clone())));
    }
    started.extend(runs(w.due(T + 60_000)));
    // 0s, 3s, 6s, 9s fit in the first 10s; 12s is past it and opens the next: 12, 15, 18, 21.
    assert_eq!(started, [vec![0, 1, 2, 3], vec![4, 5, 6, 7]]);
}

#[test]
fn max_events_closes_a_window_at_once() {
    let mut w = Windows::default();
    let g = gather(4, 30, 3);
    let mut started = Vec::new();
    for i in 0..5 {
        started.extend(runs(w.add(item("A", i, T + i * 100, "x"), g.clone())));
    }
    assert_eq!(
        started,
        [vec![0, 1, 2]],
        "the third fills it: it starts without waiting"
    );
    assert_eq!(runs(w.due(T + 10_000)), [vec![3, 4]]);
}

#[test]
fn two_senders_gather_apart_and_each_keeps_its_order() {
    let mut w = Windows::default();
    let g = gather(4, 30, 20);
    for (from, o) in [("A", 1), ("B", 2), ("A", 3), ("B", 4), ("A", 5)] {
        assert!(w.add(item(from, o, T + o * 100, "x"), g.clone()).is_empty());
    }
    let mut done = runs(w.due(T + 10_000));
    done.sort();
    assert_eq!(done, [vec![1, 3, 5], vec![2, 4]]);
}

#[test]
fn a_record_of_the_sender_not_gathered_closes_the_window_before_it_and_others_pass() {
    let mut w = Windows::default();
    let g = gather(4, 30, 20);
    assert!(w.add(item("A", 1, T, "x"), g.clone()).is_empty());
    assert!(w.add(item("A", 2, T + 100, "x"), g.clone()).is_empty());
    // A run again of the sender's (not gathered) runs after the window, in order.
    assert_eq!(
        runs(w.add(item("A", 3, T + 200, "x"), None)),
        [vec![1, 2], vec![3]]
    );
    // Without a sender, or of another sender: as it comes, nothing closed.
    let mut keyless = item("A", 4, T + 300, "x");
    keyless.key = None;
    assert!(w.add(item("B", 5, T + 300, "x"), g.clone()).is_empty());
    assert_eq!(runs(w.add(keyless, g)), [vec![4]]);
    assert_eq!(runs(w.due(T + 60_000)), [vec![5]]);
}

#[test]
fn the_run_is_given_the_last_event_with_all_of_them_and_their_words() {
    let workflow = Workflow::parse(
        "name: w\ntrigger: { webhook: { key: '{{ value.from }}', gather: true } }\nsteps: []\n",
    )
    .unwrap();
    let named = &workflow.triggers[0];
    let mut photo = item("A", 9, T + 200, "");
    photo.event.value = Value::from_json(&json!({ "from": "A", "image": { "id": "m-1" } }));
    let items = vec![
        item("A", 7, T, "the sink"),
        item("A", 8, T + 100, "is leaking"),
        photo,
    ];
    let run = gathered(items, Some(named)).unwrap();
    assert_eq!(run.offset, 7, "in the first record's place");
    let value: serde_json::Value = serde_json::from_str(&run.event.value.to_json()).unwrap();
    assert_eq!(value["image"]["id"], "m-1", "the last event");
    assert_eq!(value["gathered"].as_array().unwrap().len(), 3, "the photo too");
    assert_eq!(value["gathered"][0]["text"], "the sink");
    assert_eq!(
        value["gathered_text"], "the sink\nis leaking",
        "a photo has no words"
    );
    let details: serde_json::Value = serde_json::from_str(&run.event.details.to_json()).unwrap();
    assert_eq!(details["gathered"], json!(["1-7", "1-8", "1-9"]));
    assert_eq!(details["key"], "A");
    assert_eq!(run.parts.len(), 3);
    assert!(run.original.is_some(), "what CatchErr keeps, should it fail");
    // An event that is not a record is kept under value.
    let text = Part {
        event: Event {
            value: Value::text("hello"),
            details: Value::Null,
        },
        ..Part::of(&item("A", 1, T, ""))
    };
    let one: serde_json::Value = serde_json::from_str(&merged(&[text], Some(named)).value.to_json()).unwrap();
    assert_eq!(
        one,
        json!({ "value": "hello", "gathered": ["hello"], "gathered_text": "hello" })
    );
}
