// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The run that should have started and did not. A failed run says so itself; a workflow that never starts says
//! nothing - its schedule stopped, the service that calls it lost its address, the mailbox it reads stopped
//! answering. This works out, from when a workflow last ran, the time by which it should have run again:
//!
//! - a schedule's own next time, with a margin for a slow start;
//! - for any trigger, the workflow's `expect_run_every` (`1d`, `6h`): "this runs at least this often".
//!
//! Only arithmetic is here; the studio asks it for each workflow that is on and raises the alert.

use std::time::Duration;

use serde_json::Value as Json;

use crate::Trigger;
use crate::calendar::next_runs;

/// The shortest `expect_run_every`: a shorter one would call a quiet minute a stopped workflow.
pub const MIN_EXPECTED: Duration = Duration::from_secs(60);
/// The longest: 366 days.
pub const MAX_EXPECTED: Duration = Duration::from_secs(366 * 86_400);
/// A schedule's run may start this much after its time before it is called late, at the least...
const MARGIN_MIN_MS: i64 = 2 * 60_000;
/// ...and at the most; between them, half the time to the run after it.
const MARGIN_MAX_MS: i64 = 60 * 60_000;

/// A workflow's `expect_run_every`, as written in its file: nothing when it has none.
pub fn expected(setting: Option<&Json>) -> Result<Option<Duration>, String> {
    let wrong = || "expect_run_every: how often it runs at the least, as 6h or 1d (1m to 366d)".to_owned();
    match setting {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => crate::duration(text)
            .filter(|d| (MIN_EXPECTED..=MAX_EXPECTED).contains(d))
            .map(Some)
            .ok_or_else(wrong),
        Some(_) => Err(wrong()),
    }
}

/// A run that is late: when it was due, and why it was expected then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Late {
    /// When it should have started (milliseconds since 1970).
    pub due: i64,
    /// Whether its schedule said so (`true`) or its `expect_run_every` (`false`).
    pub scheduled: bool,
}

/// Whether a workflow that last ran - or, never having run, was last turned on or saved - at `since` is late at
/// `now` (both milliseconds since 1970). The earlier of the two expectations, when both are missed.
pub fn late(trigger: &Trigger, expect: Option<Duration>, since: i64, now: i64) -> Option<Late> {
    // A schedule's spread: its run may start that much after its time, as planned.
    let spread = i64::try_from(crate::calendar::spread(trigger).as_millis()).unwrap_or(i64::MAX);
    let scheduled = match next_runs(trigger, since, 2).as_slice() {
        [due, after, ..] => {
            let margin = (after.saturating_sub(*due) / 2).clamp(MARGIN_MIN_MS, MARGIN_MAX_MS);
            (now > due.saturating_add(margin).saturating_add(spread)).then_some(Late {
                due: *due,
                scheduled: true,
            })
        }
        [due] => (now > due.saturating_add(MARGIN_MAX_MS).saturating_add(spread)).then_some(Late {
            due: *due,
            scheduled: true,
        }),
        [] => None,
    };
    let expected = expect.and_then(|every| {
        let due = since.saturating_add(i64::try_from(every.as_millis()).unwrap_or(i64::MAX));
        (now > due).then_some(Late {
            due,
            scheduled: false,
        })
    });
    match (scheduled, expected) {
        (Some(a), Some(b)) => Some(if a.due <= b.due { a } else { b }),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use serde_json::json;

    use super::*;
    use crate::Workflow;

    /// Friday 27 November 2026, 10:00 UTC.
    const NOW: i64 = 1_795_773_600_000;
    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;

    fn trigger(settings: Json) -> Trigger {
        Workflow::from_json(&json!({ "name": "w", "trigger": settings, "steps": [] }), None)
            .unwrap()
            .triggers
            .remove(0)
            .trigger
    }

    #[test]
    fn a_schedule_that_ran_on_time_is_not_late_and_one_that_stopped_is() {
        let every = trigger(json!({ "schedule": { "every": "15m" } }));
        // It ran at 10:00; at 10:16 the 10:15 run is a minute old - within the margin (half of 15 minutes).
        assert_eq!(late(&every, None, NOW, NOW + 16 * MINUTE), None);
        // At 10:23 the 10:15 run is past its margin.
        assert_eq!(
            late(&every, None, NOW, NOW + 23 * MINUTE),
            Some(Late {
                due: NOW + 15 * MINUTE,
                scheduled: true
            })
        );
        // A run a little after its time counts for that time: the next is due at the tick after.
        assert_eq!(
            late(&every, None, NOW + 15 * MINUTE + 4_000, NOW + 23 * MINUTE),
            None
        );
    }

    #[test]
    fn the_margin_is_bounded_both_ways() {
        // Every minute: half a minute would be too jumpy, so two minutes.
        let fast = trigger(json!({ "schedule": { "every": "1m" } }));
        assert_eq!(late(&fast, None, NOW, NOW + 3 * MINUTE), None);
        assert!(late(&fast, None, NOW, NOW + 3 * MINUTE + 1).is_some());
        // Every day at 09:00 UTC: an hour, not half a day.
        let daily = trigger(json!({ "schedule": { "every": "day", "at": "09:00", "timezone": "UTC" } }));
        let due = NOW + 23 * HOUR;
        assert_eq!(late(&daily, None, NOW, due + HOUR), None);
        assert_eq!(
            late(&daily, None, NOW, due + HOUR + 1),
            Some(Late { due, scheduled: true })
        );
    }

    #[test]
    fn a_run_planned_within_its_spread_is_not_late() {
        // Every hour, give or take 20 minutes: the 11:00 run may be planned for 11:20.
        let every = trigger(json!({ "schedule": { "every": "1h", "spread": "20m" } }));
        assert_eq!(late(&every, None, NOW, NOW + HOUR + 20 * MINUTE), None);
        // Past the spread and the margin (half an hour), it is late - and said for when it was due.
        assert_eq!(late(&every, None, NOW, NOW + HOUR + 50 * MINUTE), None);
        assert_eq!(
            late(&every, None, NOW, NOW + HOUR + 50 * MINUTE + 1),
            Some(Late {
                due: NOW + HOUR,
                scheduled: true
            })
        );
    }

    #[test]
    fn any_trigger_is_late_past_what_it_is_expected_to_run() {
        let hook = trigger(json!({ "webhook": {} }));
        let day = Some(Duration::from_secs(86_400));
        assert_eq!(late(&hook, None, NOW, NOW + 400 * 24 * HOUR), None);
        assert_eq!(late(&hook, day, NOW, NOW + 24 * HOUR), None);
        assert_eq!(
            late(&hook, day, NOW, NOW + 24 * HOUR + 1),
            Some(Late {
                due: NOW + 24 * HOUR,
                scheduled: false
            })
        );
        // Both missed: the earlier is said.
        let every = trigger(json!({ "schedule": { "every": "1h" } }));
        let found = late(&every, Some(Duration::from_secs(600)), NOW, NOW + 5 * HOUR).unwrap();
        assert_eq!(
            found,
            Late {
                due: NOW + 10 * MINUTE,
                scheduled: false
            }
        );
    }

    #[test]
    fn the_setting_is_read_and_a_wrong_one_refused() {
        assert_eq!(expected(None).unwrap(), None);
        assert_eq!(
            expected(Some(&json!("6h"))).unwrap(),
            Some(Duration::from_secs(21_600))
        );
        for wrong in [json!("30s"), json!("400d"), json!("often"), json!(6)] {
            assert!(
                expected(Some(&wrong))
                    .unwrap_err()
                    .starts_with("expect_run_every:"),
                "{wrong}"
            );
        }
        let kept = Workflow::from_json(
            &json!({ "name": "w", "trigger": { "webhook": {} }, "steps": [], "expect_run_every": "1d" }),
            None,
        );
        assert!(kept.is_ok());
        let refused = Workflow::from_json(
            &json!({ "name": "w", "trigger": { "webhook": {} }, "steps": [], "expect_run_every": "soon" }),
            None,
        );
        assert!(refused.unwrap_err().starts_with("expect_run_every:"));
    }
}
