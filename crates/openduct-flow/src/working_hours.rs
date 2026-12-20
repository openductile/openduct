// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Working hours: the days and hours a workspace works, in its time zone, and the days it does not (holidays) - so a
//! wait counted in working hours (`hours: business` on a form or an approval) runs only while someone is there to
//! answer, and a reminder due "in 4 working hours" on a Friday evening comes on Monday morning.
//!
//! They are the workspace's own settings, its variables (`vars`): `working_hours`, as `Mon-Fri 09:00-17:00
//! Europe/Madrid`, and `holidays`, the days it does not work, as `2026-12-25, 2027-01-01`. With no `working_hours`,
//! Monday to Friday, 9 to 5, UTC. Booking and slot rules read the same two.

use std::collections::BTreeSet;
use std::time::Duration;

use chrono::{Datelike, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use openduct_expr::Value;

/// The variable that holds the working days, hours and time zone.
pub const VARIABLE: &str = "working_hours";
/// The variable that holds the days not worked.
pub const HOLIDAYS: &str = "holidays";
/// The hours when the workspace says none.
pub const DEFAULT: &str = "Mon-Fri 09:00-17:00 UTC";
/// The most holidays read.
const MAX_HOLIDAYS: usize = 1_000;
/// How far ahead a time is looked for, in days: past it, the hours leave no time to wait in.
const MOST_DAYS: i64 = 20_000;

const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// A workspace's working hours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hours {
    zone: Tz,
    /// Monday first.
    days: [bool; 7],
    /// From and to, in minutes after midnight.
    start: u32,
    end: u32,
    holidays: BTreeSet<NaiveDate>,
}

fn day_of(name: &str) -> Option<usize> {
    let name = name.trim().to_ascii_lowercase();
    DAYS.iter().position(|d| name.starts_with(d))
}

/// `09:00` or `9`: minutes after midnight (`24:00` is the day's end).
fn minutes(text: &str) -> Option<u32> {
    let (h, m) = text.split_once(':').unwrap_or((text, "0"));
    let (h, m): (u32, u32) = (h.trim().parse().ok()?, m.trim().parse().ok()?);
    (m < 60 && (h < 24 || (h == 24 && m == 0))).then_some(h * 60 + m)
}

impl Hours {
    /// Reads `Mon-Fri 09:00-17:00 Europe/Madrid` (the days, the hours and the zone, in any order; days as `Mon,Wed`
    /// or a range, `Sun-Thu` too) and the holidays, days as `2026-12-25`, apart by commas or spaces.
    pub fn read(text: &str, holidays: &str) -> Result<Self, String> {
        let mut zone: Option<Tz> = None;
        let mut days: Option<[bool; 7]> = None;
        let mut span: Option<(u32, u32)> = None;
        for word in text.split([' ', ',', ';', '\t', '\n']).filter(|w| !w.is_empty()) {
            if let Ok(z) = word.parse::<Tz>() {
                zone = Some(z);
            } else if word.contains(':') || word.chars().next().is_some_and(|c| c.is_ascii_digit()) {
                let (from, to) = word
                    .split_once('-')
                    .ok_or_else(|| format!("working hours: {word:?} is not hours, as 09:00-17:00"))?;
                let (from, to) = minutes(from)
                    .zip(minutes(to))
                    .filter(|(f, t)| f < t)
                    .ok_or_else(|| format!("working hours: {word:?} is not hours, as 09:00-17:00"))?;
                span = Some((from, to));
            } else {
                let set = days.get_or_insert([false; 7]);
                let (first, last) = word.split_once('-').unwrap_or((word, word));
                let (first, last) = day_of(first)
                    .zip(day_of(last))
                    .ok_or_else(|| format!("working hours: {word:?} is not days, a time zone or hours"))?;
                let mut d = first;
                loop {
                    if let Some(on) = set.get_mut(d) {
                        *on = true;
                    }
                    if d == last {
                        break;
                    }
                    d = (d + 1) % 7;
                }
            }
        }
        let days = days.unwrap_or([true, true, true, true, true, false, false]);
        let (start, end) = span.unwrap_or((9 * 60, 17 * 60));
        let mut off = BTreeSet::new();
        for word in holidays
            .split([' ', ',', ';', '\t', '\n'])
            .filter(|w| !w.is_empty())
        {
            let day = NaiveDate::parse_from_str(word, "%Y-%m-%d")
                .map_err(|_| format!("holidays: {word:?} is not a day, as 2026-12-25"))?;
            off.insert(day);
            if off.len() > MAX_HOLIDAYS {
                return Err(format!("holidays: at most {MAX_HOLIDAYS} days"));
            }
        }
        Ok(Self {
            zone: zone.unwrap_or(Tz::UTC),
            days,
            start,
            end,
            holidays: off,
        })
    }

    /// The workspace's, from its variables (`vars`): its `working_hours` and `holidays`, or the default.
    pub fn of(vars: &Value) -> Result<Self, String> {
        let text = |name: &str| match vars {
            Value::Record(r) => r.get(name).map(crate::template::as_text).unwrap_or_default(),
            _ => String::new(),
        };
        let hours = text(VARIABLE);
        let hours = if hours.trim().is_empty() {
            DEFAULT.to_owned()
        } else {
            hours
        };
        Self::read(&hours, &text(HOLIDAYS))
    }

    /// Its time zone.
    pub fn zone(&self) -> Tz {
        self.zone
    }

    /// Whether a day is worked.
    fn works(&self, day: NaiveDate) -> bool {
        let weekday = day.weekday().num_days_from_monday() as usize;
        self.days.get(weekday).copied().unwrap_or(false) && !self.holidays.contains(&day)
    }

    /// A day's time at `minutes` after its midnight, in the zone, as milliseconds since 1970 (a time a clock change
    /// skips is taken as the next that is).
    fn at(&self, day: NaiveDate, minutes: u32) -> Option<i64> {
        let (h, m) = (minutes / 60, minutes % 60);
        let local = if h == 24 {
            day.succ_opt()?.and_time(NaiveTime::MIN)
        } else {
            day.and_hms_opt(h, m, 0)?
        };
        let mut at = local;
        for _ in 0..4 {
            if let Some(t) = self.zone.from_local_datetime(&at).earliest() {
                return Some(t.timestamp_millis());
            }
            at += chrono::Duration::minutes(30);
        }
        None
    }

    /// The time `span` of working time after `from` (milliseconds since 1970): none when the hours leave no such
    /// time in the years ahead.
    pub fn add(&self, from: i64, span: Duration) -> Option<i64> {
        let mut left = i64::try_from(span.as_millis()).ok()?;
        let start = Utc.timestamp_millis_opt(from).single()?.with_timezone(&self.zone);
        let mut day = start.date_naive();
        for _ in 0..MOST_DAYS {
            if self.works(day) {
                let (open, close) = (self.at(day, self.start)?, self.at(day, self.end)?);
                let begin = open.max(from);
                if begin < close {
                    let room = close - begin;
                    if left <= room {
                        return Some(begin + left);
                    }
                    left -= room;
                }
            }
            day = day.succ_opt()?;
        }
        None
    }

    /// The time `span` after `from` - working time when `hours` are given, else by the clock.
    pub fn after(hours: Option<&Self>, from: i64, span: Duration) -> Result<i64, String> {
        match hours {
            Some(h) => h.add(from, span).ok_or_else(|| {
                "the working hours leave no time to wait in: see the variable working_hours".to_owned()
            }),
            None => Ok(from.saturating_add(i64::try_from(span.as_millis()).unwrap_or(i64::MAX))),
        }
    }
}

/// A time as a person reads it in `zone`: `14:03 on Sat 14 Dec` and the zone's name.
pub fn shown(at: i64, zone: Tz) -> String {
    match Utc.timestamp_millis_opt(at).single() {
        Some(t) => {
            let local = t.with_timezone(&zone);
            format!(
                "{} {} on {}",
                local.format("%H:%M"),
                zone.name(),
                local.format("%a %-d %b")
            )
        }
        None => String::new(),
    }
}

/// The same, in the zone named (UTC when it names none).
pub fn shown_in(at: i64, zone: &str) -> String {
    shown(at, zone.parse().unwrap_or(Tz::UTC))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn ms(text: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(text)
            .unwrap()
            .timestamp_millis()
    }

    fn iso(at: i64) -> String {
        Utc.timestamp_millis_opt(at).single().unwrap().to_rfc3339()
    }

    #[test]
    fn working_time_skips_the_weekend_and_a_holiday() {
        // Fri 2026-12-18, 9 to 5 in Madrid (UTC+1): 4 working hours from 15:00 there are 2 on Friday and 2 on Monday
        // - but Monday the 21st is a holiday, so Tuesday.
        let hours = Hours::read("Mon-Fri 09:00-17:00 Europe/Madrid", "2026-12-21").unwrap();
        let from = ms("2026-12-18T14:00:00Z");
        let at = hours.add(from, Duration::from_secs(4 * 3600)).unwrap();
        assert_eq!(iso(at), "2026-12-22T10:00:00+00:00");
        // No holiday: Monday.
        let plain = Hours::read("Mon-Fri 09:00-17:00 Europe/Madrid", "").unwrap();
        assert_eq!(
            iso(plain.add(from, Duration::from_secs(4 * 3600)).unwrap()),
            "2026-12-21T10:00:00+00:00"
        );
        // Asked on a Saturday: it starts on Monday morning.
        let saturday = ms("2026-12-19T12:00:00Z");
        assert_eq!(
            iso(plain.add(saturday, Duration::from_secs(3600)).unwrap()),
            "2026-12-21T09:00:00+00:00"
        );
        // 48 working hours are six working days: to 17:00 in Madrid on the sixth.
        let monday = ms("2026-12-07T08:00:00Z");
        assert_eq!(
            iso(plain.add(monday, Duration::from_secs(48 * 3600)).unwrap()),
            "2026-12-14T16:00:00+00:00"
        );
        // By the clock: as it says.
        assert_eq!(
            Hours::after(None, from, Duration::from_secs(60)).unwrap(),
            from + 60_000
        );
    }

    #[test]
    fn working_hours_read_days_hours_and_a_zone_in_any_order() {
        let h = Hours::read("Europe/London sun-thu 8-16", "").unwrap();
        assert_eq!(h.zone(), Tz::Europe__London);
        assert_eq!(h.days, [true, true, true, true, false, false, true]);
        assert_eq!((h.start, h.end), (480, 960));
        assert_eq!(Hours::read("", "").unwrap(), Hours::read(DEFAULT, "").unwrap());
        for wrong in [
            "Mon-Fri 17:00-09:00",
            "Mon-Fri 9:00",
            "Funday",
            "Mon-Fri 25:00-26:00",
        ] {
            assert!(Hours::read(wrong, "").is_err(), "{wrong}");
        }
        assert!(Hours::read(DEFAULT, "Christmas").is_err());
        let vars = Value::from_json(
            &serde_json::json!({ "working_hours": "Mon-Sat 10-18 Asia/Kolkata", "holidays": "2026-12-25" }),
        );
        let h = Hours::of(&vars).unwrap();
        assert_eq!((h.zone(), h.holidays.len()), (Tz::Asia__Kolkata, 1));
        assert_eq!(Hours::of(&Value::Null).unwrap().zone(), Tz::UTC);
        // A week with no working day leaves no time.
        let never = Hours::read("Mon 09:00-17:00", "").unwrap();
        assert!(
            never
                .add(ms("2026-12-15T00:00:00Z"), Duration::from_secs(3600))
                .is_some()
        );
        assert_eq!(
            shown(ms("2026-12-19T15:00:00Z"), Tz::UTC),
            "15:00 UTC on Sat 19 Dec"
        );
    }
}
