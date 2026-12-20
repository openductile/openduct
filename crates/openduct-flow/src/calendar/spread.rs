// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Give or take: a schedule's `spread`, so that its runs do not start on the dot - posts that do not go out at
//! machine-exact times, and many workflows on one schedule that do not all call one service in the same second.
//!
//! Each time a schedule names (its slot) runs at a planned time: the slot and an offset of whole seconds, from none
//! up to the spread - never before the slot, so a time written in a schedule is never early (a launch, an opening
//! hour, data ready by then, a day that has not begun). The offset is worked out from the workflow's id and the slot
//! alone, not drawn when it runs: every node of a cluster plans the same time, a node started again plans it again,
//! and `openduct workflow check` and the studio show it ahead. A planned time stays before the next slot, so runs keep
//! their order and never come together - across a daylight-saving change too, which can bring two slots closer than
//! the schedule's clock says.
//!
//! The spread is at most half the shortest time between two of the schedule's runs, and at most [`MAX_SPREAD`].

use std::time::Duration;

use serde_json::Value as Json;

/// The longest spread a schedule takes: past it, a time of day is no longer that time.
pub const MAX_SPREAD: Duration = Duration::from_secs(12 * 3600);

/// The slots looked through for the first one planned after a moment: those due within a spread before it - at most
/// two, the spread being at most half the time between two runs - and more only where a clock change brought them
/// together.
const MAX_LOOK: usize = 1_000;

/// One time of a schedule: when it is due, and when its run is planned - the same, without a spread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Planned {
    /// When it is due, in milliseconds since 1970: the run's `value.scheduled_at` and `trigger.slot`.
    pub due: i64,
    /// When it runs, in milliseconds since 1970: the run's `value.planned_at` and `trigger.planned`.
    pub at: i64,
}

/// `spread:` as written - none when it is left out - of a schedule whose runs are at least `gap` apart (on its own
/// clock): whole seconds, at most half of `gap` and at most [`MAX_SPREAD`].
pub(super) fn read(value: Option<&Json>, gap: Option<Duration>) -> Result<Duration, String> {
    let wrong =
        || "schedule.spread: how long after each time its run may start, as 30s, 10m or 1h".to_owned();
    let spread = match value {
        None | Some(Json::Null) => return Ok(Duration::ZERO),
        Some(Json::String(text)) if text.trim().is_empty() => return Ok(Duration::ZERO),
        Some(Json::String(text)) => crate::duration(text).ok_or_else(wrong)?,
        Some(_) => return Err(wrong()),
    };
    if spread.subsec_nanos() != 0 {
        return Err("schedule.spread: whole seconds, as 30s, 10m or 1h".to_owned());
    }
    let half = gap.map_or(MAX_SPREAD, |g| Duration::from_secs(g.as_secs() / 2));
    let most = half.min(MAX_SPREAD);
    if spread <= most {
        return Ok(spread);
    }
    Err(if most == MAX_SPREAD {
        format!("schedule.spread: at most {}", super::interval(MAX_SPREAD))
    } else if most.is_zero() {
        "schedule.spread: none for a schedule whose runs are a second apart".to_owned()
    } else {
        format!(
            "schedule.spread: at most half the shortest time between two of its runs - {} here - so they stay \
             apart and in order",
            super::interval(most)
        )
    })
}

/// The offset of the run due at `slot`, in milliseconds: whole seconds from none up to `spread`, from `key` (the
/// workflow's id) and the slot alone - the same on every node, and after a restart.
pub fn offset(key: &str, slot: i64, spread: Duration) -> i64 {
    let seconds = spread.as_secs();
    if seconds == 0 {
        return 0;
    }
    let named = format!("openduct schedule spread\n{key}\n{slot}");
    let digest = ring::digest::digest(&ring::digest::SHA256, named.as_bytes());
    let drawn = digest
        .as_ref()
        .iter()
        .take(8)
        .fold(0u64, |n, b| (n << 8) | u64::from(*b));
    i64::try_from(drawn % (seconds + 1))
        .unwrap_or(0)
        .saturating_mul(1_000)
}

/// When the run due at `slot` is planned: the slot and its offset, kept at least a second before `following` (the
/// slot after it), so that runs keep their order.
pub(super) fn planned(key: &str, slot: i64, spread: Duration, following: Option<i64>) -> i64 {
    let at = slot.saturating_add(offset(key, slot, spread));
    match following {
        Some(next) => at.min(next.saturating_sub(1_000)).max(slot),
        None => at,
    }
}

/// The first time whose run is planned after `after`, of a schedule whose slots `next` gives (the first slot after a
/// moment): a slot due before `after` whose run is planned after it is that time, and one planned before it is
/// passed. Without a spread, the first slot after `after`, as always.
pub(super) fn first_after(
    key: &str,
    after: i64,
    spread: Duration,
    next: impl Fn(i64) -> Option<i64>,
) -> Option<Planned> {
    if spread.is_zero() {
        return next(after).map(|due| Planned { due, at: due });
    }
    let back = i64::try_from(spread.as_millis()).unwrap_or(i64::MAX);
    let mut slot = next(after.saturating_sub(back))?;
    for _ in 0..MAX_LOOK {
        let following = next(slot);
        let at = planned(key, slot, spread, following);
        if at > after {
            return Some(Planned { due: slot, at });
        }
        slot = following?;
    }
    None
}

/// The next `count` times after `after`, each the first planned after the one before.
pub(super) fn following(
    key: &str,
    after: i64,
    count: usize,
    spread: Duration,
    next: impl Fn(i64) -> Option<i64>,
) -> Vec<Planned> {
    let mut out: Vec<Planned> = Vec::new();
    let mut from = after;
    while out.len() < count {
        let Some(found) = first_after(key, from, spread, &next) else {
            break;
        };
        out.push(found);
        from = found.at;
    }
    out
}

/// The words a spread adds to what a schedule says: nothing without one.
pub(super) fn words(spread: Duration) -> String {
    if spread.is_zero() {
        String::new()
    } else {
        format!(", each run up to {} after its time", super::interval(spread))
    }
}
