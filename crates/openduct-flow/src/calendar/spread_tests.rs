// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Give or take: the offset the same on every node and after a restart, runs in order and apart, the bounds refused,
//! each kind of schedule, time zones and daylight saving's changes, times missed while every node was down, and a
//! schedule without a spread exactly as it was.

use serde_json::json;

use super::*;
use crate::Workflow;

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;

fn ms(text: &str) -> i64 {
    DateTime::parse_from_rfc3339(text).unwrap().timestamp_millis()
}

fn utc(at: i64) -> String {
    crate::runner::iso(at)
}

fn read(settings: Json) -> Result<Trigger, String> {
    Workflow::from_json(
        &json!({ "name": "w", "trigger": { "schedule": settings } }),
        Some("w"),
    )
    .map(|mut w| w.triggers.remove(0).trigger)
}

fn schedule(settings: Json) -> Trigger {
    read(settings).unwrap()
}

fn refused(settings: Json) -> String {
    let wrong = read(settings).unwrap_err();
    wrong.strip_prefix("trigger: ").unwrap_or(&wrong).to_owned()
}

fn minutes(n: u64) -> Duration {
    Duration::from_secs(n * 60)
}

#[test]
fn the_offset_is_the_same_on_every_node_and_after_a_restart() {
    // Worked out from the workflow's id and the time alone: these numbers hold on any machine and in any version, so
    // nodes of a cluster that are not all on one version still agree.
    let spread = minutes(15);
    assert_eq!(
        offset("daily-report", ms("2026-12-04T09:30:00Z"), spread),
        325 * SECOND
    );
    assert_eq!(
        offset("daily-report", ms("2026-12-04T10:30:00Z"), spread),
        37 * SECOND
    );
    assert_eq!(
        offset("daily-report", ms("2026-12-04T09:30:00Z"), Duration::ZERO),
        0
    );
    // A node started again, at any moment before the run, plans it for the same time.
    let every = Interval {
        every: Duration::from_secs(3600),
        spread,
    };
    let slot = ms("2026-12-04T10:00:00Z");
    let planned = every.planned_after("orders", slot - 30 * MINUTE).unwrap();
    assert_eq!(
        planned,
        Planned {
            due: slot,
            at: slot + 625 * SECOND
        }
    );
    for restarted in [slot - 20 * MINUTE, slot - 1, slot, planned.at - 1] {
        assert_eq!(
            every.planned_after("orders", restarted),
            Some(planned),
            "{restarted}"
        );
    }
}

#[test]
fn offsets_spread_over_the_whole_spread_in_whole_seconds_and_differ_by_workflow() {
    let spread = minutes(15);
    let most = 15 * MINUTE;
    let start = ms("2026-12-01T00:00:00Z");
    let drawn: Vec<i64> = (0..2_000)
        .map(|i| offset("posts", start + i * HOUR, spread))
        .collect();
    assert!(drawn.iter().all(|o| (0..=most).contains(o) && o % SECOND == 0));
    let mean = drawn.iter().sum::<i64>() / 2_000;
    assert!((most * 2 / 5..=most * 3 / 5).contains(&mean), "mean {mean}");
    assert!(drawn.iter().any(|o| *o < MINUTE) && drawn.iter().any(|o| *o > most - MINUTE));
    // Many workflows on one schedule start at many moments, not one.
    let apart: std::collections::BTreeSet<i64> = (0..200)
        .map(|i| offset(&format!("workflow-{i}"), start, spread))
        .collect();
    assert!(
        apart.len() > 150,
        "only {} moments for 200 workflows",
        apart.len()
    );
}

#[test]
fn each_kind_of_schedule_runs_after_its_time_within_its_spread_and_in_order() {
    let kinds = [
        (json!({ "every": "4h", "spread": "15m" }), minutes(15)),
        (
            json!({ "every": "hour", "at": ":15", "spread": "30m" }),
            minutes(30),
        ),
        (
            json!({ "every": "day", "at": "09:30", "spread": "12h", "timezone": "Asia/Kolkata" }),
            minutes(720),
        ),
        (
            json!({ "every": "weekday", "at": ["09:00", "17:30"], "spread": "1h" }),
            minutes(60),
        ),
        (
            json!({ "every": "week", "on": ["monday", "thursday"], "at": "08:00", "spread": "2h" }),
            minutes(120),
        ),
        (
            json!({ "every": "month", "on": [1, "last"], "at": "06:00", "spread": "45m" }),
            minutes(45),
        ),
        (
            json!({ "cron": ["0 9 * * 1-5", "30 12 * * *"], "spread": "10m", "timezone": "Europe/Berlin" }),
            minutes(10),
        ),
    ];
    // No time of any of them is due within its spread before this moment: the first of each is the next one due.
    let from = ms("2026-02-20T02:50:00Z");
    for (settings, spread) in kinds {
        let trigger = schedule(settings.clone());
        assert_eq!(super::spread(&trigger), spread, "{settings}");
        let planned = planned_runs(&trigger, "w", from, MAX_SHOWN);
        assert_eq!(planned.len(), MAX_SHOWN, "{settings}");
        // The times due are the schedule's own, as without a spread.
        let due: Vec<i64> = planned.iter().map(|p| p.due).collect();
        assert_eq!(due, next_runs(&trigger, from, MAX_SHOWN), "{settings}");
        let most = i64::try_from(spread.as_millis()).unwrap();
        for (i, p) in planned.iter().enumerate() {
            assert!(p.at >= p.due && p.at <= p.due + most, "{settings}: {p:?}");
            assert_eq!(p.at, p.due + offset("w", p.due, spread), "{settings}: {p:?}");
            if let Some(after) = planned.get(i + 1) {
                assert!(p.at < after.due, "{settings}: {p:?} runs after {after:?} is due");
            }
        }
    }
}

#[test]
fn runs_stay_in_order_and_apart_through_a_year_of_clock_changes() {
    // Half an hour apart, give or take a quarter: every run before the next is due, in every zone, all year.
    for zone in [
        "Europe/London",
        "America/New_York",
        "Australia/Lord_Howe",
        "Asia/Kolkata",
        "UTC",
    ] {
        let trigger = schedule(json!({ "cron": "0,30 * * * *", "spread": "15m", "timezone": zone }));
        let mut from = ms("2026-01-01T00:00:00Z");
        let mut last: Option<Planned> = None;
        for _ in 0..(366 * 48 / MAX_SHOWN) {
            for p in planned_runs(&trigger, "w", from, MAX_SHOWN) {
                if let Some(before) = last {
                    assert!(
                        before.due < p.due && before.at < p.at,
                        "{zone}: {before:?} then {p:?}"
                    );
                    assert!(before.at < p.due, "{zone}: {before:?} runs after {p:?} is due");
                }
                assert!(p.at >= p.due, "{zone}: {p:?}");
                last = Some(p);
                from = p.at;
            }
        }
    }
}

#[test]
fn a_clock_that_jumps_forward_never_puts_a_run_after_the_next() {
    // New York, 8 March 2026: 02:30 runs as the clock jumps to 03:00 (07:00 UTC), a quarter of an hour before 03:15 -
    // though on the clock face they are 45 minutes apart, which allows a spread of 20 minutes.
    let settings =
        json!({ "every": "day", "at": ["02:30", "03:15"], "spread": "20m", "timezone": "America/New_York" });
    let trigger = schedule(settings);
    let jump = ms("2026-03-08T07:00:00Z");
    let next = ms("2026-03-08T07:15:00Z");
    // A workflow whose offset for that night is more than the quarter of an hour.
    let key = (0..200)
        .map(|i| format!("w{i}"))
        .find(|k| offset(k, jump, minutes(20)) > 15 * MINUTE)
        .unwrap();
    let planned = planned_runs(&trigger, &key, ms("2026-03-08T06:00:00Z"), 2);
    assert_eq!(
        planned.first().map(|p| (p.due, p.at)),
        Some((jump, next - SECOND))
    );
    let second = planned.get(1).unwrap();
    assert_eq!(second.due, next);
    assert!(second.at >= next);
}

#[test]
fn a_clock_that_goes_back_runs_each_hour_it_shows_once() {
    // Berlin, 25 October 2026: 03:00 summer time is 02:00 winter time again. Hourly, give or take 30 minutes: the
    // hour shown twice runs once, and every run is planned on the clock of its own moment.
    let trigger = schedule(json!({ "every": "hour", "spread": "30m", "timezone": "Europe/Berlin" }));
    let planned = planned_runs(&trigger, "w", ms("2026-10-24T22:30:00Z"), 4);
    let due: Vec<String> = planned.iter().map(|p| utc(p.due)).collect();
    assert_eq!(
        due,
        [
            "2026-10-24T23:00:00Z",
            "2026-10-25T00:00:00Z",
            "2026-10-25T02:00:00Z",
            "2026-10-25T03:00:00Z"
        ]
    );
    for p in &planned {
        assert!(p.at >= p.due && p.at <= p.due + 30 * MINUTE, "{p:?}");
    }
    let shown = local(&trigger, planned.first().unwrap().at);
    assert!(
        shown.starts_with("2026-10-25T01:") && shown.ends_with("+02:00"),
        "{shown}"
    );
    let shown = local(&trigger, planned.get(2).unwrap().at);
    assert!(
        shown.starts_with("2026-10-25T03:") && shown.ends_with("+01:00"),
        "{shown}"
    );
}

#[test]
fn a_time_missed_while_every_node_was_down_is_not_run_afterwards() {
    let spread = minutes(30);
    let every = Interval {
        every: Duration::from_secs(3600),
        spread,
    };
    let slot = ms("2026-12-04T10:00:00Z");
    // A workflow whose 10:00 run is planned a while after 10:00.
    let key = (0..200)
        .map(|i| format!("w{i}"))
        .find(|k| offset(k, slot, spread) >= 2 * SECOND)
        .unwrap();
    let at = slot + offset(&key, slot, spread);
    // A node that comes up after 10:00, before the run planned for it: that run is still ahead, and runs.
    assert_eq!(
        every.planned_after(&key, slot + 1),
        Some(Planned { due: slot, at })
    );
    assert_eq!(every.planned_after(&key, at - 1), Some(Planned { due: slot, at }));
    // One that comes up once its planned time has passed: missed, as a time missed without a spread is.
    assert_eq!(every.planned_after(&key, at).map(|p| p.due), Some(slot + HOUR));
    // Down for hours: the first run planned after it is back, none of those before.
    let back = slot + 5 * HOUR + 1;
    let first = every.planned_after(&key, back).unwrap();
    assert!(first.at > back);
    assert!(
        first.due == slot + 5 * HOUR || first.due == slot + 6 * HOUR,
        "{first:?}"
    );
    assert_eq!(
        first.due == slot + 5 * HOUR,
        slot + 5 * HOUR + offset(&key, slot + 5 * HOUR, spread) > back
    );
}

#[test]
fn a_spread_is_bounded_and_a_wrong_one_said_in_plain_words() {
    // At most half the shortest time between two runs.
    assert!(read(json!({ "every": "4h", "spread": "2h" })).is_ok());
    assert_eq!(
        refused(json!({ "every": "4h", "spread": "7201s" })),
        "schedule.spread: at most half the shortest time between two of its runs - 2h here - so they stay apart \
         and in order"
    );
    assert!(read(json!({ "every": "hour", "spread": "30m" })).is_ok());
    assert!(refused(json!({ "every": "hour", "spread": "31m" })).contains("- 30m here"));
    assert!(read(json!({ "every": "day", "at": ["09:00", "09:30"], "spread": "15m" })).is_ok());
    assert!(
        refused(json!({ "every": "day", "at": ["09:00", "09:30"], "spread": "16m" })).contains("- 15m here")
    );
    assert!(refused(json!({ "cron": "*/10 * * * *", "spread": "6m" })).contains("- 5m here"));
    // And at most 12 hours, however far apart the runs are.
    assert!(read(json!({ "every": "day", "at": "09:00", "spread": "12h" })).is_ok());
    assert_eq!(
        refused(json!({ "every": "week", "on": "monday", "at": "09:00", "spread": "13h" })),
        "schedule.spread: at most 12h"
    );
    assert_eq!(
        refused(json!({ "every": "2d", "spread": "1d" })),
        "schedule.spread: at most 12h"
    );
    // A schedule of every second has no room for one.
    for settings in [
        json!({ "cron": "* * * * * *", "spread": "1s" }),
        json!({ "every": "1s", "spread": "1s" }),
    ] {
        assert_eq!(
            refused(settings),
            "schedule.spread: none for a schedule whose runs are a second apart"
        );
    }
    // Whole seconds, written as a time.
    for wrong in [json!("500ms"), json!("1500ms")] {
        assert_eq!(
            refused(json!({ "every": "1h", "spread": wrong })),
            "schedule.spread: whole seconds, as 30s, 10m or 1h"
        );
    }
    for wrong in [json!("soon"), json!(15), json!(["5m"]), json!("-5m")] {
        assert!(
            refused(json!({ "every": "1h", "spread": wrong })).starts_with("schedule.spread: how long after"),
            "{wrong}"
        );
    }
    // A setting of the schedule, named so when it is wrong.
    assert!(
        refused(json!({ "every": "1h", "jitter": "5m" })).contains("(every, at, on, cron, timezone, spread)")
    );
}

#[test]
fn without_a_spread_a_schedule_is_exactly_as_it_was() {
    let kinds = [
        json!({ "every": "15m" }),
        json!({ "every": "hour", "at": ":05" }),
        json!({ "every": "weekday", "at": "08:30", "timezone": "America/New_York" }),
        json!({ "cron": "*/15 * * * *", "timezone": "Europe/Berlin" }),
    ];
    let from = ms("2026-03-29T00:50:00Z");
    for settings in kinds {
        let plain = schedule(settings.clone());
        for none in [json!("0s"), json!("0"), json!(""), Json::Null] {
            let mut with = settings.clone();
            with["spread"] = none;
            assert_eq!(schedule(with), plain, "{settings}");
        }
        assert_eq!(super::spread(&plain), Duration::ZERO);
        assert!(!says(&plain).unwrap().contains("after its time"));
        let planned = planned_runs(&plain, "w", from, 10);
        assert!(planned.iter().all(|p| p.at == p.due), "{settings}");
        let due: Vec<i64> = planned.iter().map(|p| p.due).collect();
        assert_eq!(due, next_runs(&plain, from, 10), "{settings}");
    }
    // A time due exactly now has run: the next is the one after, as always.
    let every = Interval {
        every: Duration::from_secs(900),
        spread: Duration::ZERO,
    };
    let slot = ms("2026-12-04T10:00:00Z");
    assert_eq!(
        every.planned_after("w", slot),
        Some(Planned {
            due: slot + 15 * MINUTE,
            at: slot + 15 * MINUTE
        })
    );
    // The event its run is given: as it always was.
    let event: Json = serde_json::from_slice(&event(slot, None, None)).unwrap();
    assert_eq!(
        event,
        json!({
            "value": { "scheduled_at": "2026-12-04T10:00:00Z" },
            "details": { "trigger": "schedule", "at": "2026-12-04T10:00:00Z", "slot": slot },
        })
    );
    assert!(planned_runs(&Trigger::Manual, "w", slot, 3).is_empty());
    assert_eq!(super::spread(&Trigger::Manual), Duration::ZERO);
}

#[test]
fn a_run_is_given_when_it_was_due_and_when_it_was_planned() {
    let slot = ms("2026-12-04T09:30:00Z");
    let event: Json = serde_json::from_slice(&event(slot, Some(slot + 325 * SECOND), None)).unwrap();
    assert_eq!(
        event,
        json!({
            "value": { "scheduled_at": "2026-12-04T09:30:00Z", "planned_at": "2026-12-04T09:35:25Z" },
            "details": {
                "trigger": "schedule", "at": "2026-12-04T09:30:00Z", "slot": slot,
                "planned_at": "2026-12-04T09:35:25Z", "planned": slot + 325 * SECOND,
            },
        })
    );
}

#[test]
fn a_spread_is_said_in_plain_words() {
    assert_eq!(
        says(&schedule(json!({ "every": "4h", "spread": "15m" }))).unwrap(),
        "every 4h, counted from midnight UTC, each run up to 15m after its time"
    );
    assert_eq!(
        says(&schedule(
            json!({ "every": "day", "at": "09:30", "spread": "10m", "timezone": "Europe/Paris" })
        ))
        .unwrap(),
        "every day at 09:30 (Europe/Paris), each run up to 10m after its time"
    );
    // How often it runs is how often it runs: the spread moves each run, not how many there are.
    assert_eq!(
        fastest(&schedule(json!({ "every": "4h", "spread": "2h" }))),
        Some(Duration::from_secs(4 * 3600))
    );
}
