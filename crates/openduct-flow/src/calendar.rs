// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Schedules at set times: a cron expression, or the plain forms - every day, every weekday, every week on chosen
//! days, every month on chosen dates, each at a time of day, and every hour at a minute - in a time zone of the
//! schedule's own (UTC unless it says).
//!
//! Daylight saving: a time the clock skips when it goes forward runs once, at the moment it jumps (02:30 on that
//! night runs at 03:00); a time the clock passes twice when it goes back runs once, the first time. A daily schedule
//! runs once a day across both changes; an hourly one at each hour the clock shows, once - so on the night the clock
//! goes back, the hour it repeats is not run again. (An interval, `every: 15m`, keeps to real time in every zone.)
//!
//! Every node of a cluster works out the same times, and queues each one to the schedule's partition, where it is
//! claimed before it runs (see [`crate::runner`]): each time runs once, across a node's loss too.
//!
//! Any schedule - an interval or set times - may have a spread (give or take): each run then starts at a planned time
//! up to the spread after its time, never before it (see `spread.rs`).

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, NaiveDateTime, TimeZone, Timelike, Utc};
use chrono_tz::Tz;
use openduct_broker::client::Shared;
use serde_json::{Map, Value as Json, json};
use tokio::sync::watch;

use crate::model::Trigger;

mod cron;
mod plain;
mod spread;

pub(crate) use cron::Cron;
pub use spread::{MAX_SPREAD, Planned, offset};

/// A schedule every so often (`every: 15m`), counted from midnight UTC, the same in every time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Interval {
    /// How often: a second at the least.
    pub every: Duration,
    /// Give or take: how long after each time its run may start (none: on the dot).
    pub spread: Duration,
}

impl Interval {
    /// The first of its times after `after` (milliseconds since 1970).
    pub fn next_after(&self, after: i64) -> Option<i64> {
        let every = i64::try_from(self.every.as_millis()).unwrap_or(i64::MAX).max(1);
        after.div_euclid(every).checked_add(1)?.checked_mul(every)
    }

    /// The first of its times whose run is planned after `after`, as the workflow `key` plans it.
    pub fn planned_after(&self, key: &str, after: i64) -> Option<Planned> {
        spread::first_after(key, after, self.spread, |t| self.next_after(t))
    }
}

/// A schedule trigger's settings: set times (`cron`, or `every: day` with `at`, ...) or an interval (`every: 15m`),
/// either with a `spread`.
pub(crate) fn trigger(settings: &Map<String, Json>) -> Result<Trigger, String> {
    if let Some(calendar) = Calendar::from_settings(settings)? {
        return Ok(Trigger::Calendar(calendar));
    }
    let every = settings
        .get("every")
        .and_then(Json::as_str)
        .ok_or("schedule.every: how often, as 15m, 1h or 1d")?;
    let every = crate::duration(every)
        .ok_or_else(|| format!("schedule.every: {every:?} is not 30s, 15m, 1h or 1d"))?;
    if every < Duration::from_secs(1) {
        return Err("schedule.every: at least 1s".to_owned());
    }
    let spread = spread::read(settings.get("spread"), Some(every))?;
    Ok(Trigger::Every(Interval { every, spread }))
}

/// The most times (or cron expressions) one schedule lists.
pub const MAX_TIMES: usize = 24;
/// The most next times shown at once.
pub const MAX_SHOWN: usize = 50;
/// The candidates one next time looks through: a schedule of every second, from inside the hour the clock repeats.
const MAX_TRIES: usize = 100_000;
/// The longest a schedule's loop sleeps before it looks at the clock again: a clock set, or a machine that slept, is
/// noticed within it.
const LOOK_AGAIN: Duration = Duration::from_secs(60);

/// A schedule at set times, in a time zone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    /// It runs at the times of each.
    entries: Vec<Cron>,
    zone: Tz,
    /// Give or take: how long after each time its run may start (none: on the dot).
    spread: Duration,
    /// What it is, in plain words: `every weekday at 09:00 (Europe/Berlin)`.
    says: String,
}

impl Calendar {
    /// A schedule trigger's settings, when they name set times (`cron`, or `every: day` with `at`, ...); `None` when
    /// they are an interval (`every: 15m`), which the schedule trigger reads itself.
    pub(crate) fn from_settings(settings: &Map<String, Json>) -> Result<Option<Self>, String> {
        const ALLOWED: &[&str] = &["every", "at", "on", "cron", "timezone", "spread"];
        if let Some(k) = settings.keys().find(|k| !ALLOWED.contains(&k.as_str())) {
            return Err(format!(
                "schedule.{k}: not a setting of schedule (every, at, on, cron, timezone, spread)"
            ));
        }
        let every = settings.get("every");
        let interval = every
            .and_then(Json::as_str)
            .is_some_and(|e| plain::Period::of(e).is_none());
        if settings.get("cron").is_none() && (interval || every.is_some_and(|e| !e.is_string())) {
            // An interval: it runs on the clock itself, the same in every time zone.
            for k in ["at", "on", "timezone"] {
                if settings.contains_key(k) {
                    return Err(format!(
                        "schedule.{k}: goes with set times - every: day, weekday, week, month or hour, or cron - \
                         not with an interval (every: 15m runs every 15 minutes of the clock, counted from \
                         midnight UTC)"
                    ));
                }
            }
            return Ok(None);
        }
        let zone = match settings.get("timezone") {
            None | Some(Json::Null) => Tz::UTC,
            Some(Json::String(name)) if name.trim().is_empty() => Tz::UTC,
            Some(Json::String(name)) => name.trim().parse::<Tz>().map_err(|_| {
                format!("schedule.timezone: {name:?} is not a time zone: a name as Europe/London or America/New_York")
            })?,
            Some(_) => return Err("schedule.timezone: a time zone's name, as Europe/London".to_owned()),
        };
        let (entries, says) = match (settings.get("cron"), every) {
            (Some(cron), None) => {
                for k in ["at", "on"] {
                    if settings.contains_key(k) {
                        return Err(format!(
                            "schedule.{k}: a cron expression names its own times: give cron, or every with at"
                        ));
                    }
                }
                crons(cron)?
            }
            (Some(_), Some(_)) => {
                return Err("schedule: either every or cron, not both".to_owned());
            }
            (None, Some(every)) => plain::read(every, settings.get("at"), settings.get("on"))?,
            (None, None) => {
                return Err(
                    "schedule: how often - every: 15m, every: day with at: \"09:00\", or cron: \
                     \"0 9 * * 1-5\""
                        .to_owned(),
                );
            }
        };
        let gap = cron::shortest_gap(&entries).map(Duration::from_secs);
        let spread = spread::read(settings.get("spread"), gap)?;
        Ok(Some(Self {
            entries,
            zone,
            spread,
            says: format!("{says} ({}){}", zone.name(), spread::words(spread)),
        }))
    }

    /// What it is, in plain words.
    pub fn says(&self) -> &str {
        &self.says
    }

    /// Give or take: how long after each time its run may start (none: on the dot).
    pub fn spread(&self) -> Duration {
        self.spread
    }

    /// The first of its times whose run is planned after `after`, as the workflow `key` plans it.
    pub fn planned_after(&self, key: &str, after: i64) -> Option<Planned> {
        spread::first_after(key, after, self.spread, |t| self.next_after(t))
    }

    /// Its time zone's name: `UTC`, `Europe/Berlin`.
    pub fn timezone(&self) -> &str {
        self.zone.name()
    }

    /// The shortest time between two of its runs, on its own clock (the clock's changes for daylight saving left
    /// aside); `None` when it never runs.
    pub fn shortest_gap(&self) -> Option<Duration> {
        cron::shortest_gap(&self.entries).map(Duration::from_secs)
    }

    /// The first time it runs after `after` (milliseconds since 1970), as milliseconds since 1970.
    pub fn next_after(&self, after: i64) -> Option<i64> {
        self.entries.iter().filter_map(|c| self.next_of(c, after)).min()
    }

    /// The next `count` times it runs after `after` (at most [`MAX_SHOWN`]).
    pub fn next(&self, after: i64, count: usize) -> Vec<i64> {
        let mut out = Vec::new();
        let mut from = after;
        while out.len() < count.min(MAX_SHOWN) {
            let Some(at) = self.next_after(from) else {
                break;
            };
            out.push(at);
            from = at;
        }
        out
    }

    /// A time as the schedule's clock shows it: `2026-11-30T09:00:00+01:00`.
    pub fn local(&self, at: i64) -> String {
        DateTime::<Utc>::from_timestamp_millis(at).map_or_else(
            || at.to_string(),
            |t| {
                t.with_timezone(&self.zone)
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, false)
            },
        )
    }

    /// The first moment after `after` that one entry names.
    fn next_of(&self, cron: &Cron, after: i64) -> Option<i64> {
        let instant = DateTime::<Utc>::from_timestamp_millis(after)?;
        let mut from = instant
            .with_timezone(&self.zone)
            .naive_local()
            .with_nanosecond(0)?
            .checked_add_signed(chrono::TimeDelta::seconds(1))?;
        // The clock face goes forward; the moments it names do too - except inside an hour the clock repeats, whose
        // times ran the first time round: those are passed over.
        for _ in 0..MAX_TRIES {
            let face = cron.next_from(from)?;
            let at = moment(self.zone, face)?;
            if at > after {
                return Some(at);
            }
            from = face.checked_add_signed(chrono::TimeDelta::seconds(1))?;
        }
        None
    }
}

/// `cron:` as one expression or a list of them.
fn crons(value: &Json) -> Result<(Vec<Cron>, String), String> {
    let texts: Vec<&str> = match value {
        Json::String(s) => vec![s.as_str()],
        Json::Array(list) if !list.is_empty() && list.len() <= MAX_TIMES => list
            .iter()
            .map(|v| v.as_str().ok_or("schedule.cron: each a cron expression, as text"))
            .collect::<Result<_, _>>()?,
        Json::Array(_) => return Err(format!("schedule.cron: 1 to {MAX_TIMES} cron expressions")),
        _ => return Err("schedule.cron: a cron expression, as \"0 9 * * 1-5\"".to_owned()),
    };
    let entries = texts
        .iter()
        .map(|t| Cron::parse(t).map_err(|e| format!("schedule.cron: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    let shown: Vec<String> = texts.iter().map(|t| t.trim().to_owned()).collect();
    Ok((entries, format!("cron {}", shown.join(" and "))))
}

/// The moment a time on the zone's clock face is: the first of two when the clock passes it twice, the moment the
/// clock jumps when it skips it.
fn moment(zone: Tz, face: NaiveDateTime) -> Option<i64> {
    match zone.from_local_datetime(&face) {
        chrono::LocalResult::Single(t) => Some(t.timestamp_millis()),
        chrono::LocalResult::Ambiguous(first, _) => Some(first.timestamp_millis()),
        chrono::LocalResult::None => jumped(zone, face),
    }
}

/// The moment the clock jumped over `face`: the first second after it that the clock shows.
fn jumped(zone: Tz, face: NaiveDateTime) -> Option<i64> {
    let shown = |t: NaiveDateTime| zone.from_local_datetime(&t).earliest();
    // A clock skips an hour, sometimes half of one or two; once, in the Pacific, a whole day.
    let mut later = [1, 30, 60, 120, 180, 1500]
        .into_iter()
        .filter_map(|m| face.checked_add_signed(chrono::TimeDelta::minutes(m)))
        .find(|t| shown(*t).is_some())?
        .and_utc()
        .timestamp();
    let mut skipped = face.and_utc().timestamp();
    while later - skipped > 1 {
        let mid = skipped + (later - skipped) / 2;
        let t = DateTime::<Utc>::from_timestamp(mid, 0)?.naive_utc();
        if shown(t).is_some() {
            later = mid;
        } else {
            skipped = mid;
        }
    }
    shown(DateTime::<Utc>::from_timestamp(later, 0)?.naive_utc()).map(|t| t.timestamp_millis())
}

/// The next `count` times a trigger starts a run after `after` (milliseconds since 1970): for a schedule, an
/// interval's or set times'; nothing for any other trigger.
pub fn next_runs(trigger: &Trigger, after: i64, count: usize) -> Vec<i64> {
    let count = count.min(MAX_SHOWN);
    match trigger {
        Trigger::Every(interval) => {
            let every = i64::try_from(interval.every.as_millis())
                .unwrap_or(i64::MAX)
                .max(1);
            let first = after.div_euclid(every).saturating_add(1).saturating_mul(every);
            (0..count)
                .map_while(|i| i64::try_from(i).ok()?.checked_mul(every)?.checked_add(first))
                .collect()
        }
        Trigger::Calendar(calendar) => calendar.next(after, count),
        _ => Vec::new(),
    }
}

/// The next `count` runs of a schedule after `after` (milliseconds since 1970), each with the time it is due and the
/// time it is planned for, as the workflow `key` (its id) plans them; nothing for any other trigger. Without a
/// spread, each is planned for when it is due: [`next_runs`].
pub fn planned_runs(trigger: &Trigger, key: &str, after: i64, count: usize) -> Vec<Planned> {
    let count = count.min(MAX_SHOWN);
    match trigger {
        Trigger::Every(interval) => {
            spread::following(key, after, count, interval.spread, |t| interval.next_after(t))
        }
        Trigger::Calendar(calendar) => {
            spread::following(key, after, count, calendar.spread, |t| calendar.next_after(t))
        }
        _ => Vec::new(),
    }
}

/// Give or take: how long after each of its times a schedule's run may start; none for any other trigger.
pub fn spread(trigger: &Trigger) -> Duration {
    match trigger {
        Trigger::Every(interval) => interval.spread,
        Trigger::Calendar(calendar) => calendar.spread,
        _ => Duration::ZERO,
    }
}

/// How often a trigger starts runs at the most: the shortest time between two runs of a schedule, or between two
/// looks of a trigger that looks for new items (a table's rows, a folder's files, a feed, a mailbox, an app's poll);
/// `None` for a trigger that is not on a clock (a webhook, a topic, a form, a chat ...).
pub fn fastest(trigger: &Trigger) -> Option<Duration> {
    match trigger {
        Trigger::Every(interval) => Some(interval.every),
        Trigger::Calendar(calendar) => calendar.shortest_gap(),
        Trigger::App(app) => app.every,
        Trigger::Rows(rows) => Some(rows.every),
        Trigger::Storage(watch) => watch.every(),
        Trigger::Feed(feed) => Some(feed.every()),
        Trigger::Mailbox(mailbox) => Some(mailbox.every),
        _ => None,
    }
}

/// A schedule trigger in plain words - `every weekday at 09:00 (Europe/Berlin)`, `every 15m, counted from midnight
/// UTC`; nothing for any other trigger.
pub fn says(trigger: &Trigger) -> Option<String> {
    match trigger {
        Trigger::Every(every) => Some(format!(
            "every {}, counted from midnight UTC{}",
            interval(every.every),
            spread::words(every.spread)
        )),
        Trigger::Calendar(calendar) => Some(calendar.says().to_owned()),
        _ => None,
    }
}

/// A time as a trigger's clock shows it: in a schedule's time zone, UTC for anything else.
pub fn local(trigger: &Trigger, at: i64) -> String {
    match trigger {
        Trigger::Calendar(calendar) => calendar.local(at),
        _ => crate::runner::iso(at),
    }
}

/// An interval as it is written: `15m`, `1d`, `90s`, `500ms`.
pub fn interval(every: Duration) -> String {
    let ms = every.as_millis();
    [(86_400_000, "d"), (3_600_000, "h"), (60_000, "m"), (1_000, "s")]
        .into_iter()
        .find(|(unit, _)| ms > 0 && ms.is_multiple_of(*unit))
        .map_or_else(
            || format!("{ms}ms"),
            |(unit, name)| format!("{}{name}", ms / unit),
        )
}

/// The event a scheduled time's run is given, as the workflow's own topic holds it: `value.scheduled_at`, and as its
/// trigger `at` and `slot`, when it was due; with a spread, `value.planned_at`, and as its trigger `planned_at` and
/// `planned`, when it was planned to run; in a workflow with several triggers, the trigger's `name`.
pub(crate) fn event(due: i64, planned: Option<i64>, name: Option<&str>) -> Vec<u8> {
    let at = crate::runner::iso(due);
    let mut value = json!({ "scheduled_at": at });
    let mut details = json!({ "trigger": "schedule", "at": at, "slot": due });
    if let (Some(planned), Some(v), Some(d)) = (planned, value.as_object_mut(), details.as_object_mut()) {
        let planned_at = crate::runner::iso(planned);
        v.insert("planned_at".to_owned(), json!(planned_at));
        d.insert("planned_at".to_owned(), json!(planned_at));
        d.insert("planned".to_owned(), json!(planned));
    }
    crate::runner::envelope(&value, &crate::runner::named_json(details, name))
}

/// Queues each of the schedule's times to the workflow's own topic as it comes, until `stop` says so. In a cluster
/// every node queues each time, to the schedule's partition and naming the time: the member reading that partition
/// claims each time before it runs it, so a time runs once - across a node's loss too. With a spread, each node queues
/// each time at its planned time, the same on every node. Its times are those of the trigger called `name`, in a
/// workflow with several.
pub async fn schedule(
    id: String,
    name: Option<String>,
    calendar: Calendar,
    shared: Arc<Shared>,
    stop: watch::Receiver<bool>,
) {
    let spread = calendar.spread;
    keep_planned(id, name, spread, shared, stop, move |key, after| {
        calendar.planned_after(key, after)
    })
    .await;
}

/// [`schedule`] for an interval with a spread (`every: 4h, spread: 15m`). One without a spread is queued on the dot
/// as a poll's times are ([`crate::runner::schedule`]).
pub async fn every(
    id: String,
    name: Option<String>,
    interval: Interval,
    shared: Arc<Shared>,
    stop: watch::Receiver<bool>,
) {
    keep_planned(id, name, interval.spread, shared, stop, move |key, after| {
        interval.planned_after(key, after)
    })
    .await;
}

/// Queues each time `plan` gives (the first planned after a moment) at its planned time, until `stop` says so: a time
/// whose planned time passed while the node was down is not queued.
async fn keep_planned(
    id: String,
    name: Option<String>,
    spread: Duration,
    shared: Arc<Shared>,
    mut stop: watch::Receiver<bool>,
    plan: impl Fn(&str, i64) -> Option<Planned>,
) {
    loop {
        let Some(Planned { due, at }) = plan(&id, crate::runner::now_ms()) else {
            // Nothing within the years looked through: look again later.
            tracing::warn!(
                workflow = id,
                "the schedule names no time ahead: looking again in an hour"
            );
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(3600)) => continue,
                _ = stop.changed() => return,
            }
        };
        loop {
            let now = crate::runner::now_ms();
            if now >= at {
                break;
            }
            let wait = Duration::from_millis(u64::try_from(at - now).unwrap_or(0)).min(LOOK_AGAIN);
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                _ = stop.changed() => return,
            }
            if *stop.borrow() {
                return;
            }
        }
        let planned = (!spread.is_zero()).then_some(at);
        let queued = async {
            let mut client = shared.lend().await.map_err(|e| e.to_string())?;
            crate::runner::queue_scheduled(&mut client, &id, name.as_deref(), due, planned).await
        };
        if let Err(e) = queued.await {
            tracing::warn!(workflow = id, error = e, "a scheduled run could not be queued");
        }
    }
}

#[cfg(test)]
mod spread_tests;
#[cfg(test)]
mod tests;
