// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `only_new` with the clock moved by hand: `forget_after` forgets a key not seen for that long, a key offered again is
//! seen again, a history kept before the setting is read, and what the step promised before still holds - `remember`
//! as the cap, two runs at once passing a key once, a repeated run passing again what it passed.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Barrier;

use super::*;
use crate::tables::{MemoryTables, Tables};

const DAY: u32 = 24 * 60;
/// A minute in 2026, where the tests' clock starts.
const T0: u32 = 29_500_000;

fn step(remember: usize, forget_after_days: Option<u64>) -> OnlyNewStep {
    OnlyNewStep {
        items: crate::template::Template::text(""),
        key: None,
        keep: Keep::New,
        remember,
        forget_after: forget_after_days.map(|d| Duration::from_secs(d * 86_400)),
        history: "ads".to_owned(),
        clear: false,
    }
}

fn texts(v: &Value) -> Vec<String> {
    match v {
        Value::List(items) => items
            .iter()
            .map(|i| match i {
                Value::Text(t) => t.to_string(),
                other => panic!("{other:?}"),
            })
            .collect(),
        other => panic!("{other:?}"),
    }
}

/// The plan of a run of `step` offered the keys `ids`, as the event `mark`, at minute `now`.
fn planned<'a>(step: &'a OnlyNewStep, ids: &[impl AsRef<str>], mark: &str, now: u32) -> StatePlan<'a> {
    let items: Vec<Value> = ids.iter().map(|id| Value::text(id.as_ref())).collect();
    let keys = Keys::Prints(items.iter().map(|v| print_of(&v.to_json())).collect());
    plan(named(&step.history), items, keys, mark.to_owned(), step, now)
}

/// A run of `step` offered `ids`, as the event `mark`, at minute `now`: what it passes, the state changed as it says.
fn offer(state: &mut Record, step: &OnlyNewStep, ids: &[&str], mark: &str, now: u32) -> Vec<String> {
    let (next, passed) = planned(step, ids, mark, now)(state).unwrap();
    *state = next.unwrap();
    texts(&passed)
}

fn history(state: &Record) -> Record {
    match state.get("only_new.ads") {
        Some(Value::Record(r)) => r.as_ref().clone(),
        other => panic!("{other:?}"),
    }
}

/// How many keys the history remembers.
fn remembered_count(state: &Record) -> usize {
    text_at(&history(state), "seen").len() / PRINT
}

#[test]
fn a_key_passes_again_only_once_it_was_not_seen_for_forget_after() {
    let ads = step(1_000, Some(30));
    let mut state = Record::new();
    assert_eq!(offer(&mut state, &ads, &["a"], "1", T0), ["a"]);
    // Inside the 30 days, it is held back - and seen, so the 30 days start again.
    assert!(offer(&mut state, &ads, &["a"], "2", T0 + 10).is_empty());
    assert_eq!(
        offer(&mut state, &ads, &["b"], "3", T0 + 10 + 30 * DAY - 1),
        ["b"]
    );
    assert_eq!(
        remembered_count(&state),
        2,
        "a is still remembered a minute before"
    );
    // 30 days after it was last seen, to the minute, it is forgotten and passes again - and is remembered anew.
    assert_eq!(
        offer(&mut state, &ads, &["a", "b"], "4", T0 + 10 + 30 * DAY),
        ["a"]
    );
    assert!(offer(&mut state, &ads, &["a", "b"], "5", T0 + 10 + 30 * DAY + 1).is_empty());
    // A key forgotten and not offered is left out of the history: it takes no room.
    offer(&mut state, &ads, &["c"], "6", T0 + 100 * DAY);
    assert_eq!(remembered_count(&state), 1);
    let kept = history(&state);
    assert_eq!(text_at(&kept, "seen_at").len(), TIME);
}

#[test]
fn a_listing_that_stays_up_is_not_passed_again_while_it_stays() {
    let ads = step(1_000, Some(30));
    let mut state = Record::new();
    assert_eq!(offer(&mut state, &ads, &["flat-12"], "0", T0), ["flat-12"]);
    // Listed for four months, seen by a run each week: never passed again.
    for week in 1..=17 {
        let now = T0 + week * 7 * DAY;
        assert!(
            offer(&mut state, &ads, &["flat-12"], &format!("w{week}"), now).is_empty(),
            "week {week}"
        );
    }
    // Taken down for a month, then listed again: it passes.
    let last_seen = T0 + 17 * 7 * DAY;
    assert!(offer(&mut state, &ads, &[] as &[&str], "gone", last_seen + 29 * DAY).is_empty());
    assert_eq!(
        offer(&mut state, &ads, &["flat-12"], "back", last_seen + 30 * DAY),
        ["flat-12"]
    );
}

#[test]
fn a_history_kept_before_forget_after_is_read_as_seen_now() {
    let before = step(1_000, None);
    let mut state = Record::new();
    assert_eq!(offer(&mut state, &before, &["a", "b"], "1", T0), ["a", "b"]);
    assert!(history(&state).get("seen_at").is_none());
    // A hundred days on, the setting is given: what it remembers is not passed again at once.
    let after = step(1_000, Some(30));
    let now = T0 + 100 * DAY;
    assert_eq!(offer(&mut state, &after, &["c"], "2", now), ["c"]);
    assert_eq!(text_at(&history(&state), "seen_at").len(), 3 * TIME);
    assert_eq!(offer(&mut state, &after, &["x"], "3", now + 30 * DAY - 1), ["x"]);
    assert_eq!(remembered_count(&state), 4);
    // It is forgotten 30 days after the setting was first read.
    assert_eq!(
        offer(&mut state, &after, &["a", "b", "x"], "4", now + 30 * DAY),
        ["a", "b"]
    );
    // c, not seen for 30 days, was forgotten with them.
    assert_eq!(remembered_count(&state), 3);
    // The setting taken away again: the times are left out, and the keys kept by count as before.
    assert!(offer(&mut state, &before, &["a", "x"], "5", now + 31 * DAY).is_empty());
    assert!(history(&state).get("seen_at").is_none());
    assert_eq!(remembered_count(&state), 3);
}

#[test]
fn times_not_written_here_or_ahead_of_the_clock_are_read_as_now() {
    let ads = step(1_000, Some(30));
    let mut state = Record::new();
    offer(&mut state, &ads, &["a", "b"], "1", T0);
    let mut entry = history(&state);
    for wrong in ["", "!!!!!!!!!!", "AAAAA", "AAAAAAAAAAAAAAA"] {
        // Not a time, or not one a key: every key is read as seen now.
        entry.insert("seen_at".to_owned(), Value::text(wrong));
        assert_eq!(remembered(&entry, T0 + 99 * DAY, 30 * DAY).len(), 2, "{wrong:?}");
    }
    // A time ahead of the clock (another node's), as now: forgotten 30 days after the run that read it, not a year on.
    let mut ahead = String::new();
    push_time(T0 + 365 * DAY, &mut ahead);
    push_time(T0 + 365 * DAY, &mut ahead);
    entry.insert("seen_at".to_owned(), Value::text(ahead));
    let seen = text_at(&entry, "seen").to_owned();
    assert_eq!(
        remembered(&entry, T0, 30 * DAY),
        [(&seen[..PRINT], T0), (&seen[PRINT..], T0)]
    );
    state.insert("only_new.ads".to_owned(), Value::record(entry));
    assert_eq!(offer(&mut state, &ads, &["c"], "2", T0), ["c"]);
    assert!(offer(&mut state, &ads, &["b"], "3", T0 + 30 * DAY - 1).is_empty());
    assert_eq!(offer(&mut state, &ads, &["a", "b"], "4", T0 + 30 * DAY), ["a"]);
}

#[test]
fn remember_still_caps_and_forgets_first_the_key_seen_longest_ago() {
    let ads = step(3, Some(30));
    let mut state = Record::new();
    assert_eq!(
        offer(&mut state, &ads, &["a", "b", "c"], "1", T0),
        ["a", "b", "c"]
    );
    // a is seen again: it moves after b and c, so d pushes out b, the one seen longest ago.
    assert_eq!(offer(&mut state, &ads, &["a", "d"], "2", T0 + 1), ["d"]);
    assert_eq!(remembered_count(&state), 3);
    assert_eq!(text_at(&history(&state), "seen_at").len(), 3 * TIME);
    assert_eq!(offer(&mut state, &ads, &["b", "c", "a"], "3", T0 + 2), ["b"]);
    // More new keys in one run than it remembers: all pass, the last 3 are remembered.
    assert_eq!(
        offer(&mut state, &ads, &["e", "f", "g", "h"], "4", T0 + 3).len(),
        4
    );
    assert_eq!(offer(&mut state, &ads, &["e", "f", "g", "h"], "5", T0 + 4), ["e"]);
    // Without forget_after, as before: the oldest passed is forgotten first, though it was offered again.
    let by_count = step(3, None);
    let mut state = Record::new();
    offer(&mut state, &by_count, &["a", "b", "c"], "1", T0);
    assert_eq!(offer(&mut state, &by_count, &["a", "d"], "2", T0 + 1), ["d"]);
    assert_eq!(offer(&mut state, &by_count, &["a", "b", "c"], "3", T0 + 2), ["a"]);
}

#[test]
fn a_repeated_run_passes_again_what_it_passed_the_first_time() {
    let ads = step(1_000, Some(30));
    let mut state = Record::new();
    assert_eq!(offer(&mut state, &ads, &["a", "b"], "m1", T0), ["a", "b"]);
    // The same event, after a crash: what it passed, again.
    assert_eq!(offer(&mut state, &ads, &["a", "b"], "m1", T0 + 5), ["a", "b"]);
    assert_eq!(offer(&mut state, &ads, &["a", "b", "c"], "m2", T0 + 6), ["c"]);
    // After the 30 days: passed again, and again by its repeat, but not by another run.
    let later = T0 + 6 + 30 * DAY;
    assert_eq!(offer(&mut state, &ads, &["a"], "m3", later), ["a"]);
    assert_eq!(offer(&mut state, &ads, &["a"], "m3", later + 3), ["a"]);
    assert!(offer(&mut state, &ads, &["a"], "m4", later + 3).is_empty());
    // What a run held back stays held back when it is repeated after the key's 30 days would have ended: the run saw
    // the key, so its 30 days started again.
    assert_eq!(offer(&mut state, &ads, &["d"], "m5", later + 10), ["d"]);
    assert!(offer(&mut state, &ads, &["d"], "m6", later + 10 + 30 * DAY - 1).is_empty());
    assert!(offer(&mut state, &ads, &["d"], "m6", later + 10 + 30 * DAY + 60).is_empty());
}

#[test]
fn two_runs_at_once_pass_a_key_once() {
    let ads = step(1_000, Some(30));
    let tables = MemoryTables::new();
    let ids: Vec<String> = (0..40).map(|i| format!("ad-{i}")).collect();
    for round in 0..2 {
        let start = T0 + round * 31 * DAY;
        let together = Barrier::new(8);
        let passed: Vec<Vec<String>> = std::thread::scope(|s| {
            let runs: Vec<_> = (0..8_u32)
                .map(|n| {
                    let (tables, together, ads, ids) = (&tables, &together, &ads, &ids);
                    s.spawn(move || {
                        let plan = planned(ads, ids, &format!("run-{round}-{n}"), start + n);
                        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
                        together.wait();
                        texts(&runtime.block_on(tables.change_state("wf", plan)).unwrap())
                    })
                })
                .collect();
            runs.into_iter().map(|r| r.join().unwrap()).collect()
        });
        // Each key passed by exactly one of the eight, in each round: the second round is after the 30 days.
        let mut all: Vec<String> = passed.into_iter().flatten().collect();
        all.sort();
        let mut want = ids.clone();
        want.sort();
        assert_eq!(all, want, "round {round}");
    }
}

#[test]
fn ten_thousand_keys_and_their_times_fit_in_a_workflow_s_state() {
    let ads = step(10_000, Some(30));
    let mut state = Record::new();
    for round in 0..2_u32 {
        let ids: Vec<String> = (0..10_000).map(|i| format!("{}", i + round * 10_000)).collect();
        let (next, passed) = planned(&ads, &ids, &format!("r{round}"), T0 + round)(&state).unwrap();
        state = next.unwrap();
        assert_eq!(texts(&passed).len(), 10_000);
    }
    assert!(Value::record(state).size() < MAX_STATE_BYTES);
}

#[test]
fn times_are_kept_in_five_characters_to_the_minute() {
    for minute in [0, 1, 63, 64, T0, LAST_MINUTE] {
        let mut text = String::new();
        push_time(minute, &mut text);
        assert_eq!(text.len(), TIME);
        assert_eq!(times(&text), Some(vec![minute]), "{text}");
    }
    assert_eq!(times(""), Some(vec![]));
    assert_eq!(times("AAAA"), None);
    assert_eq!(times("AAAA!"), None);
    assert_eq!(minute_at(-5), 0);
    assert_eq!(minute_at(119_999), 1);
    assert_eq!(minute_at(i64::MAX), LAST_MINUTE);
    assert_eq!(minutes(Duration::from_secs(90)), 2);
    assert_eq!(minutes(Duration::from_secs(30 * 86_400)), 30 * DAY);
}
