// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Dates read as a layout says (`DateValue("09/14/2026", "MM/dd/yyyy")`), a date and time made of its parts
//! (`DateTime`), and how `Text` is asked to write: in a time zone, or with a language's decimal comma. The layout's
//! letters are those `Text` writes a date with. See [`super::helpers`] for the rules these share.

use chrono::{DateTime, NaiveDate, Utc};
use openduct_value::Value;
use rust_decimal::prelude::ToPrimitive;

use super::helpers::{Helper, h, needs_number};
use super::more::{DAYS, MONTHS};
use super::shared::zone_of;

pub(super) const LAYOUT: &[Helper] = &[h("datetime", "fx_datetime", 3, 6, date_time)];

/// The longest layout read, in characters.
const LONGEST: usize = 200;

/// One part of a layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// A letter, and how many times it is written: `yyyy` is `('y', 4)`.
    Letters(char, usize),
    /// AM or PM: `a`, `tt` or `AM/PM`.
    HalfDay,
    /// A character that stands for itself: a `/`, a space, or anything between quotes.
    Itself(char),
}

fn parts(layout: &str) -> Vec<Part> {
    let chars: Vec<char> = layout.chars().collect();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(c) = chars.get(at).copied() {
        if c == '\'' || c == '"' {
            // Words kept as they are, between quotes.
            let end = chars
                .iter()
                .skip(at + 1)
                .position(|x| *x == c)
                .map_or(chars.len(), |p| at + 1 + p);
            out.extend(
                chars
                    .iter()
                    .skip(at + 1)
                    .take(end.saturating_sub(at + 1))
                    .map(|c| Part::Itself(*c)),
            );
            at = end + 1;
        } else if chars
            .iter()
            .skip(at)
            .take(5)
            .collect::<String>()
            .eq_ignore_ascii_case("am/pm")
        {
            out.push(Part::HalfDay);
            at += 5;
        } else if c.is_ascii_alphabetic() {
            let run = chars.iter().skip(at).take_while(|x| **x == c).count();
            out.push(if matches!(c, 'a' | 't') {
                Part::HalfDay
            } else {
                Part::Letters(c, run)
            });
            at += run;
        } else {
            out.push(Part::Itself(c));
            at += 1;
        }
    }
    out
}

/// What a text read by a layout says, as far as it has been read.
struct Reading<'t> {
    text: &'t [char],
    at: usize,
}

impl Reading<'_> {
    /// A number of at most `most` digits; `None` when no digit stands here.
    fn number(&mut self, most: usize) -> Option<u32> {
        let digits: String = self
            .text
            .iter()
            .skip(self.at)
            .take(most.min(9))
            .take_while(|c| c.is_ascii_digit())
            .collect();
        self.at += digits.len();
        digits.parse().ok()
    }

    /// The letters standing here, in lower case: a month's or a day's name.
    fn word(&mut self) -> String {
        let word: String = self
            .text
            .iter()
            .skip(self.at)
            .take_while(|c| c.is_alphabetic())
            .collect();
        self.at += word.chars().count();
        word.to_lowercase()
    }
}

/// Which of `names` a word is, counted from 1: written in full, or by its first three letters.
fn named(word: &str, names: &[&str]) -> Option<u32> {
    let place = names.iter().position(|name| {
        let name = name.to_lowercase();
        name == word || name.get(..3) == Some(word)
    })?;
    u32::try_from(place + 1).ok()
}

/// A run of one letter takes as many digits as the text has there; a longer run at most as many as it is long.
fn width(run: usize) -> usize {
    if run == 1 { usize::MAX } else { run }
}

/// `Ok(None)` when the text is not written as the layout says; `Err` when it is, and names a date or a time there
/// is none of (30 February, hour 24), or the layout cannot be read.
fn read_parts(text: &str, layout: &str) -> Result<Option<DateTime<Utc>>, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut reading = Reading { text: &chars, at: 0 };
    let (mut year, mut month, mut day) = (1970_u32, 1_u32, 1_u32);
    let (mut hour, mut minute, mut second, mut milli) = (0_u32, 0_u32, 0_u32, 0_u32);
    let (mut afternoon, mut twelve) = (None, false);
    let parts = parts(layout);
    for part in parts {
        let filled = match part {
            Part::Itself(c) => {
                let there = reading.text.get(reading.at) == Some(&c);
                reading.at += 1;
                there
            }
            Part::HalfDay => {
                let word = reading.word();
                afternoon = Some(word == "pm");
                word == "am" || word == "pm"
            }
            Part::Letters('y', run) => reading.number(width(run)).is_some_and(|n| {
                year = if run == 2 && n < 100 { 2000 + n } else { n };
                true
            }),
            Part::Letters('M', run) if run >= 3 => named(&reading.word(), &MONTHS).is_some_and(|n| {
                month = n;
                true
            }),
            Part::Letters('d' | 'E', run) if run >= 3 || part == Part::Letters('E', run) => {
                named(&reading.word(), &DAYS).is_some()
            }
            Part::Letters(letter @ ('M' | 'd' | 'H' | 'h' | 'm' | 's'), run) => {
                reading.number(width(run)).is_some_and(|n| {
                    match letter {
                        'M' => month = n,
                        'd' => day = n,
                        'h' => {
                            hour = n;
                            twelve = true;
                        }
                        'H' => hour = n,
                        'm' => minute = n,
                        _ => second = n,
                    }
                    true
                })
            }
            // Parts of a second: `S` tenths, `SSS` thousandths.
            Part::Letters('S' | 'f', run) => {
                let before = reading.at;
                reading.number(width(run)).is_some_and(|n| {
                    let digits = u32::try_from(reading.at - before).unwrap_or(9);
                    milli = if digits <= 3 {
                        n * 10_u32.pow(3 - digits)
                    } else {
                        n / 10_u32.pow(digits - 3)
                    };
                    true
                })
            }
            // Refused before the text is read.
            Part::Letters(..) => false,
        };
        if !filled {
            return Ok(None);
        }
    }
    if reading.at != chars.len() {
        return Ok(None);
    }
    // `h` is the hour of a 12-hour clock: 1 to 12, the afternoon's when PM stands beside it. Without AM or PM it is
    // read as the morning's, and 12 as noon.
    if twelve || afternoon.is_some() {
        if !(1..=12).contains(&hour) {
            return Err(format!(
                "hour {hour}: on a 12-hour clock an hour is 1 to 12 (H reads 0 to 23)"
            ));
        }
        hour = match afternoon {
            Some(true) => hour % 12 + 12,
            Some(false) => hour % 12,
            None => hour,
        };
    }
    moment([year, month, day, hour, minute, second].map(i64::from), milli).map(Some)
}

/// The moment its parts name - year, month, day, hour, minute, second - or which part there is no such date or
/// time for: nothing carries over into the next month, day or hour.
fn moment(parts: [i64; 6], milli: u32) -> Result<DateTime<Utc>, String> {
    let [year, month, day, hour, minute, second] = parts;
    let within = |value: i64, what: &str, least: i64, most: i64| -> Result<u32, String> {
        u32::try_from(value)
            .ok()
            .filter(|_| (least..=most).contains(&value))
            .ok_or_else(|| format!("{what} {value}: {} {what} is {least} to {most}", article(what)))
    };
    let month = within(month, "month", 1, 12)?;
    let year = i32::try_from(year)
        .ok()
        .filter(|y| NaiveDate::from_ymd_opt(*y, 1, 1).is_some())
        .ok_or_else(|| format!("year {year}: no date can be made in it"))?;
    let name = MONTHS
        .get(usize::try_from(month - 1).unwrap_or(0))
        .copied()
        .unwrap_or_default();
    let date = u32::try_from(day)
        .ok()
        .and_then(|day| NaiveDate::from_ymd_opt(year, month, day))
        .ok_or_else(|| {
            let days = (28..=31)
                .rev()
                .find(|d| NaiveDate::from_ymd_opt(year, month, *d).is_some())
                .unwrap_or(28);
            format!("day {day}: {name} {year} has days 1 to {days}")
        })?;
    let (hour, minute, second) = (
        within(hour, "hour", 0, 23)?,
        within(minute, "minute", 0, 59)?,
        within(second, "second", 0, 59)?,
    );
    date.and_hms_milli_opt(hour, minute, second, milli)
        .map(|at| at.and_utc())
        .ok_or_else(|| "there is no such time".to_owned())
}

fn article(what: &str) -> &'static str {
    if what == "hour" { "an" } else { "a" }
}

/// The date and time a text holds, read as the layout says: `MM/dd/yyyy`, `yyyyMMdd`, `d MMM yyyy h:mm a`. The
/// whole text is read, or it is refused.
pub(super) fn read(text: &str, layout: &str) -> Result<DateTime<Utc>, String> {
    if layout.chars().count() > LONGEST {
        return Err(format!("a date's layout is at most {LONGEST} characters"));
    }
    let text = text.trim();
    let shown: String = text.chars().take(60).collect();
    let layout_letters = parts(layout).iter().find_map(|p| match p {
        Part::Letters(c, _) if !"yMdEHhmsSf".contains(*c) => Some(*c),
        _ => None,
    });
    if let Some(other) = layout_letters {
        return Err(format!(
            "{other} is not a letter of a date's layout: one is written as yyyy-MM-dd HH:mm:ss"
        ));
    }
    match read_parts(text, layout) {
        Ok(Some(time)) => Ok(time),
        Ok(None) => Err(format!("\"{shown}\" is not a date written as {layout}")),
        Err(why) => Err(format!("\"{shown}\" is not a date written as {layout}: {why}")),
    }
}

/// `DateTime(year, month, day, hour, minute, second)`: that moment; the time of day is midnight where it is not
/// given. A date or a time there is none of - month 13, 30 February, hour 24 - is refused, and the part that is out
/// of range named: nothing carries over.
fn date_time(args: &[Value]) -> Result<Value, String> {
    if args.iter().any(Value::is_null) {
        return Ok(Value::Null);
    }
    let mut given = [1970_i64, 1, 1, 0, 0, 0];
    for (part, value) in given.iter_mut().zip(args) {
        let number = needs_number(value)?;
        *part = number
            .trunc()
            .to_i64()
            .ok_or_else(|| format!("{number} is too large a part of a date"))?;
    }
    moment(given, 0).map(Value::Time)
}

/// How `Text` is asked to write, by its third value: a language (`"de-DE"`), or settings
/// (`{ timeZone: "America/New_York", locale: "de-DE" }`).
#[derive(Debug, Default, Clone, Copy)]
pub(super) struct How {
    /// The zone whose clock a time is written by; UTC when none.
    pub zone: Option<chrono_tz::Tz>,
    /// A comma before the decimals and a point between the thousands.
    pub decimal_comma: bool,
}

/// The languages that write a comma before the decimals and a point between the thousands.
const DECIMAL_COMMA: &[&str] = &["de", "es", "it", "nl", "pt", "tr", "id", "da"];

fn decimal_comma(locale: &Value) -> bool {
    let locale = match locale {
        Value::Text(t) => t.trim().to_lowercase(),
        _ => return false,
    };
    let language = locale.split(['-', '_']).next().unwrap_or_default();
    DECIMAL_COMMA.contains(&language)
}

pub(super) fn how(value: &Value) -> Result<How, String> {
    Ok(match value {
        Value::Null => How::default(),
        Value::Record(settings) => How {
            zone: zone_of(settings.get("timeZone").unwrap_or(&Value::Null))?,
            decimal_comma: settings.get("locale").is_some_and(decimal_comma),
        },
        Value::Text(_) => How {
            zone: None,
            decimal_comma: decimal_comma(value),
        },
        other => {
            return Err(format!(
                "{} is not a language (\"de-DE\") or settings ({{ timeZone: \"Europe/London\" }})",
                other.describe()
            ));
        }
    })
}

/// A time as the clock of a zone shows it.
pub(super) fn in_zone(time: DateTime<Utc>, zone: Option<chrono_tz::Tz>) -> DateTime<Utc> {
    match zone {
        Some(zone) => time.with_timezone(&zone).naive_local().and_utc(),
        None => time,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn iso(text: &str, layout: &str) -> String {
        read(text, layout)
            .unwrap()
            .to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)
    }

    fn n(n: i64) -> Value {
        Value::number(rust_decimal::Decimal::from(n))
    }

    #[test]
    fn a_date_is_read_as_its_layout_says() {
        assert_eq!(iso("09/14/2026", "MM/dd/yyyy"), "2026-09-14T00:00:00Z");
        assert_eq!(iso("9/4/2026", "M/d/yyyy"), "2026-09-04T00:00:00Z");
        assert_eq!(iso("9/4/2026", "MM/dd/yyyy"), "2026-09-04T00:00:00Z");
        assert_eq!(iso("20260914", "yyyyMMdd"), "2026-09-14T00:00:00Z");
        assert_eq!(iso("260914", "yyMMdd"), "2026-09-14T00:00:00Z");
        assert_eq!(iso("20260914154210", "yyyyMMddHHmmss"), "2026-09-14T15:42:10Z");
        assert_eq!(
            iso(" 14.09.2026 15:42 ", "dd.MM.yyyy HH:mm"),
            "2026-09-14T15:42:00Z"
        );
        assert_eq!(
            iso("2026-09-14T15:42:10", "yyyy-MM-dd'T'HH:mm:ss"),
            "2026-09-14T15:42:10Z"
        );
        assert_eq!(iso("15:42:10.25", "HH:mm:ss.SSS"), "1970-01-01T15:42:10.250Z");
        // Names, in either case; a day's name is read and not checked against the date.
        assert_eq!(
            iso("Sep 14, 2026 3:42 PM", "MMM d, yyyy h:mm a"),
            "2026-09-14T15:42:00Z"
        );
        assert_eq!(
            iso("monday, SEPTEMBER 14 2026", "EEEE, MMMM d yyyy"),
            "2026-09-14T00:00:00Z"
        );
        assert_eq!(iso("Mon 14 Sep 2026", "ddd d MMM yyyy"), "2026-09-14T00:00:00Z");
        assert_eq!(iso("12:05 am", "h:mm tt"), "1970-01-01T00:05:00Z");
        assert_eq!(iso("12:05PM", "hh:mmAM/PM"), "1970-01-01T12:05:00Z");
        // `h` without AM or PM: the hours of the morning, and 12 for noon.
        assert_eq!(iso("9:05", "h:mm"), "1970-01-01T09:05:00Z");
        assert_eq!(iso("12:05", "hh:mm"), "1970-01-01T12:05:00Z");
        // A leap day, where the year has one.
        assert_eq!(iso("29/02/2028", "dd/MM/yyyy"), "2028-02-29T00:00:00Z");
    }

    #[test]
    fn what_is_not_written_so_is_refused_in_plain_words() {
        for (text, layout) in [
            ("29/02/2026", "dd/MM/yyyy"),
            ("14/09/2026", "MM/dd/yyyy"),
            ("2026-09-14", "MM/dd/yyyy"),
            ("09/14/2026 10:00", "MM/dd/yyyy"),
            ("09/14", "MM/dd/yyyy"),
            ("", "yyyy"),
            ("13:00 PM", "h:mm a"),
            ("3:42 XM", "h:mm a"),
            ("Sept 14", "MMM d"),
            ("٢٠٢٦", "yyyy"),
            ("99999999999", "y"),
            ("25:00", "HH:mm"),
        ] {
            let said = read(text, layout).unwrap_err();
            assert!(
                said.contains("is not a date written as"),
                "{text} {layout}: {said}"
            );
        }
        // A date or a time there is none of: the part is named, and nothing carries over.
        for (text, layout, says) in [
            (
                "29/02/2026",
                "dd/MM/yyyy",
                "day 29: February 2026 has days 1 to 28",
            ),
            ("14/09/2026", "MM/dd/yyyy", "month 14: a month is 1 to 12"),
            ("00/01/2026", "MM/dd/yyyy", "month 0: a month is 1 to 12"),
            ("31.04.2026", "dd.MM.yyyy", "day 31: April 2026 has days 1 to 30"),
            ("20260931", "yyyyMMdd", "day 31: September 2026 has days 1 to 30"),
            ("25:00", "HH:mm", "hour 25: an hour is 0 to 23"),
            ("24:00", "HH:mm", "hour 24: an hour is 0 to 23"),
            ("10:60", "HH:mm", "minute 60: a minute is 0 to 59"),
            ("10:00:61", "HH:mm:ss", "second 61: a second is 0 to 59"),
            (
                "13:00 PM",
                "h:mm a",
                "hour 13: on a 12-hour clock an hour is 1 to 12",
            ),
            (
                "0:30 AM",
                "h:mm a",
                "hour 0: on a 12-hour clock an hour is 1 to 12",
            ),
            (
                "15:42",
                "h:mm",
                "hour 15: on a 12-hour clock an hour is 1 to 12 (H reads 0 to 23)",
            ),
        ] {
            let said = read(text, layout).unwrap_err();
            assert!(
                said.contains("is not a date written as") && said.contains(says),
                "{text} {layout}: {said}"
            );
        }
        assert!(read("2026", "yyyy QQ").unwrap_err().contains("Q is not a letter"));
        assert!(read("x", &"y".repeat(201)).unwrap_err().contains("at most 200"));
        // A long text is shown by its start.
        assert!(read(&"x".repeat(5000), "yyyy").unwrap_err().len() < 200);
        // An unclosed quote, and a layout of nothing.
        assert_eq!(iso("2026 at", "yyyy' at"), "2026-01-01T00:00:00Z");
        assert_eq!(iso("", ""), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn a_date_and_time_is_made_of_its_parts() {
        let made = |parts: &[i64]| {
            let args: Vec<Value> = parts.iter().map(|p| n(*p)).collect();
            date_time(&args).map(|v| v.to_text())
        };
        assert_eq!(made(&[2026, 9, 14, 8, 0, 0]).unwrap(), "2026-09-14T08:00:00Z");
        assert_eq!(made(&[2026, 9, 14]).unwrap(), "2026-09-14T00:00:00Z");
        assert_eq!(made(&[2028, 2, 29, 23, 59, 59]).unwrap(), "2028-02-29T23:59:59Z");
        assert_eq!(made(&[2026, 12, 31, 0, 0, 0]).unwrap(), "2026-12-31T00:00:00Z");
        assert_eq!(made(&[-44, 3, 15]).unwrap(), "-0044-03-15T00:00:00Z");
        // Nothing carries over: the part there is none of is named.
        for (parts, says) in [
            (vec![2026, 13, 1], "month 13: a month is 1 to 12"),
            (vec![2026, 0, 1], "month 0: a month is 1 to 12"),
            (vec![2026, -1, 1], "month -1: a month is 1 to 12"),
            (vec![2026, 2, 30], "day 30: February 2026 has days 1 to 28"),
            (vec![2026, 2, 29], "day 29: February 2026 has days 1 to 28"),
            (vec![2028, 2, 30], "day 30: February 2028 has days 1 to 29"),
            (vec![2026, 4, 31], "day 31: April 2026 has days 1 to 30"),
            (vec![2026, 1, 0], "day 0: January 2026 has days 1 to 31"),
            (vec![2026, 1, -5], "day -5: January 2026 has days 1 to 31"),
            (vec![2026, 1, 1, 24], "hour 24: an hour is 0 to 23"),
            (vec![2026, 1, 1, -1], "hour -1: an hour is 0 to 23"),
            (vec![2026, 1, 1, 0, 60], "minute 60: a minute is 0 to 59"),
            (vec![2026, 1, 1, 0, 0, 60], "second 60: a second is 0 to 59"),
            (vec![2026, 1, 1, 0, 0, -1], "second -1: a second is 0 to 59"),
            (vec![i64::MAX, 1, 1], "no date can be made in it"),
            (vec![999_999, 1, 1], "year 999999: no date can be made in it"),
            (vec![2026, i64::MAX, 1], "a month is 1 to 12"),
            (vec![2026, 1, i64::MAX], "has days 1 to 31"),
            (
                vec![2026, 1, 1, i64::MIN, i64::MIN, i64::MIN],
                "an hour is 0 to 23",
            ),
        ] {
            assert!(
                made(&parts).unwrap_err().contains(says),
                "{parts:?}: {:?}",
                made(&parts)
            );
        }
        assert!(date_time(&[n(2026), Value::Null, n(1)]).unwrap().is_null());
        assert!(
            date_time(&[n(2026), Value::text("May"), n(1)])
                .unwrap_err()
                .contains("is not a number")
        );
    }

    #[test]
    fn text_is_asked_for_a_zone_or_a_language() {
        assert!(how(&Value::text("de-DE")).unwrap().decimal_comma);
        assert!(how(&Value::text(" PT_br ")).unwrap().decimal_comma);
        assert!(!how(&Value::text("en-US")).unwrap().decimal_comma);
        assert!(!how(&Value::text("no such")).unwrap().decimal_comma);
        assert!(!how(&Value::Null).unwrap().decimal_comma);
        let settings = Value::parse_json(r#"{"timeZone": "America/New_York", "locale": "de-DE"}"#).unwrap();
        let asked = how(&settings).unwrap();
        assert!(asked.decimal_comma && asked.zone == Some(chrono_tz::America::New_York));
        assert!(how(&Value::parse_json("{}").unwrap()).unwrap().zone.is_none());
        let wrong = Value::parse_json(r#"{"timeZone": "Mars/Olympus"}"#).unwrap();
        assert!(how(&wrong).unwrap_err().contains("is not a time zone"));
        assert!(how(&n(3)).unwrap_err().contains("is not a language"));
        // The hour clocks change: 01:30 UTC is still the day before in New York, an hour apart in summer and winter.
        let at = |text: &str| openduct_value::parse_iso_time(text).unwrap();
        let shown = |text: &str| in_zone(at(text), asked.zone).to_rfc3339();
        assert_eq!(shown("2026-03-08T06:59:59Z"), "2026-03-08T01:59:59+00:00");
        assert_eq!(shown("2026-03-08T07:00:00Z"), "2026-03-08T03:00:00+00:00");
        assert_eq!(shown("2026-11-01T05:30:00Z"), "2026-11-01T01:30:00+00:00");
        assert_eq!(shown("2026-11-01T06:30:00Z"), "2026-11-01T01:30:00+00:00");
        assert_eq!(
            in_zone(at("2026-11-01T06:30:00Z"), None),
            at("2026-11-01T06:30:00Z")
        );
    }
}
