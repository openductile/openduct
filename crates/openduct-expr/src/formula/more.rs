// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! More of the functions a formula calls by name: finding and matching text, encodings, dates, and `Text`, which
//! writes a number or a date as a layout says. See [`super::helpers`] for the rules they share.

use std::cmp::Ordering;

use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, TimeZone, Timelike, Utc};
use openduct_value::{Value, parse_iso_time};
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use rust_decimal::{Decimal, RoundingStrategy};

use super::helpers::{
    Helper, arg, compare, h, items, joinable, needs_number, number_of, on_text, text_of, whole,
};

pub(super) const MORE: &[Helper] = &[
    h("sort", "fx_sort", 1, 2, |a| {
        sort_by(&[arg(a, 0).clone(), arg(a, 0).clone(), arg(a, 1).clone()])
    }),
    h("find", "fx_find", 2, 3, find),
    h("char", "fx_char", 1, 1, character),
    h("unichar", "fx_unichar", 1, 1, character),
    h("words", "fx_words", 1, 1, |a| {
        Ok(Value::number(Decimal::from(
            joinable(arg(a, 0)).split_whitespace().count(),
        )))
    }),
    h("firstwords", "fx_firstwords", 2, 2, |a| {
        let n = whole(arg(a, 1), "how many words")?;
        text_of(
            joinable(arg(a, 0))
                .split_whitespace()
                .take(n)
                .collect::<Vec<_>>()
                .join(" "),
        )
    }),
    h("ismatch", "fx_ismatch", 2, 3, is_match),
    // How many bytes a text is, as a file's size is counted.
    h("lenb", "fx_lenb", 1, 1, |a| {
        Ok(Value::number(Decimal::from(joinable(arg(a, 0)).len())))
    }),
    h("patch", "fx_patch", 2, 2, patch),
    h("regexreplace", "fx_regexreplace", 3, 3, regex_replace),
    h("match", "fx_match", 2, 3, first_match),
    h("converttimezone", "fx_converttimezone", 2, 2, convert_time_zone),
    h("json", "fx_json", 1, 1, |a| text_of(arg(a, 0).to_json())),
    h("parsejson", "fx_parsejson", 1, 1, |a| match arg(a, 0) {
        Value::Null => Ok(Value::Null),
        other => Value::parse_json(&other.to_text()).map_err(|e| format!("this is not JSON: {e}")),
    }),
    h("base64encode", "fx_base64encode", 1, 1, |a| {
        on_text(a, |t| base64(t.as_bytes()))
    }),
    h("base64decode", "fx_base64decode", 1, 1, unbase64),
    h("encodeurl", "fx_encodeurl", 1, 1, |a| on_text(a, url_encode)),
    // Text a spreadsheet would run as a formula made plain text (`openduct_value::spreadsheet_safe`).
    h("spreadsheetsafe", "fx_spreadsheetsafe", 1, 1, |a| {
        Ok(openduct_value::spreadsheet_safe(arg(a, 0)))
    }),
    h("decodeurl", "fx_decodeurl", 1, 1, |a| on_text(a, url_decode)),
    h("htmlencode", "fx_htmlencode", 1, 1, |a| on_text(a, html_encode)),
    h("htmldecode", "fx_htmldecode", 1, 1, |a| on_text(a, html_decode)),
    h("datevalue", "fx_datevalue", 1, 2, |a| date_value(a, true)),
    h("datetimevalue", "fx_datetimevalue", 1, 2, |a| {
        date_value(a, false)
    }),
    h("today", "fx_today", 0, 0, |_| {
        Ok(Value::Time(midnight(Utc::now())))
    }),
    h("now", "fx_now", 0, 0, |_| Ok(Value::Time(Utc::now()))),
    h("year", "fx_year", 1, 2, |a| date_part(a, |t| i64::from(t.year()))),
    h("month", "fx_month", 1, 2, |a| {
        date_part(a, |t| i64::from(t.month()))
    }),
    h("day", "fx_day", 1, 2, |a| date_part(a, |t| i64::from(t.day()))),
    h("hour", "fx_hour", 1, 2, |a| date_part(a, |t| i64::from(t.hour()))),
    h("minute", "fx_minute", 1, 2, |a| {
        date_part(a, |t| i64::from(t.minute()))
    }),
    h("second", "fx_second", 1, 2, |a| {
        date_part(a, |t| i64::from(t.second()))
    }),
    // Sunday is 1, as a spreadsheet counts. Each part may be read in a time zone: Hour(placed, "Asia/Tokyo").
    h("weekday", "fx_weekday", 1, 2, |a| {
        date_part(a, |t| i64::from(t.weekday().num_days_from_sunday()) + 1)
    }),
    h("dateadd", "fx_dateadd", 2, 3, date_add),
    h("datediff", "fx_datediff", 2, 3, date_diff),
    h("text", "fx_text", 1, 3, text),
    h("pi", "fx_pi", 0, 0, |_| decimal(std::f64::consts::PI)),
    h("power", "fx_power", 2, 2, |a| float2(a, f64::powf)),
    h("sqrt", "fx_sqrt", 1, 1, |a| float1(a, f64::sqrt)),
    h("exp", "fx_exp", 1, 1, |a| float1(a, f64::exp)),
    h("ln", "fx_ln", 1, 1, |a| float1(a, f64::ln)),
    h("log", "fx_log", 1, 2, |a| match a.get(1) {
        Some(base) if !base.is_null() => float2(a, f64::log),
        _ => float1(a, f64::log10),
    }),
];

/// A list put in the order of the keys worked out for its items: `asc` unless the third value says `desc`.
pub(super) fn sort_by(args: &[Value]) -> Result<Value, String> {
    let (all, keys) = (items(arg(args, 0)), items(arg(args, 1)));
    let descending = joinable(arg(args, 2)).to_lowercase().starts_with("desc");
    let mut order: Vec<usize> = (0..all.len()).collect();
    let mut trouble = None;
    order.sort_by(|a, b| {
        let (x, y) = (
            keys.get(*a).unwrap_or(&Value::Null),
            keys.get(*b).unwrap_or(&Value::Null),
        );
        // Blanks last, whichever way.
        let ordering = match (x.is_null(), y.is_null()) {
            (true, true) => Ordering::Equal,
            (true, false) => return Ordering::Greater,
            (false, true) => return Ordering::Less,
            (false, false) => compare(x, y).unwrap_or_else(|e| {
                trouble.get_or_insert(e);
                Ordering::Equal
            }),
        };
        if descending { ordering.reverse() } else { ordering }
    });
    match trouble {
        Some(e) => Err(e),
        None => Ok(Value::list(
            order.into_iter().filter_map(|i| all.get(i).cloned()).collect(),
        )),
    }
}

/// Whether a field (or an item) is not there at all: one that is there and blank is not missing.
pub(super) fn missing(args: &[Value]) -> Result<Value, String> {
    Ok(Value::Bool(match (arg(args, 0), arg(args, 1)) {
        (Value::Record(fields), name) => !fields.contains_key(&joinable(name)),
        (Value::List(items), Value::Number(n)) => n.to_usize().is_none_or(|i| i >= items.len()),
        _ => true,
    }))
}

/// `Find(part, text)`, `Find(part, text, from)`: where the part starts, counted from 1; blank when it is not there.
fn find(args: &[Value]) -> Result<Value, String> {
    let (part, text) = (joinable(arg(args, 0)), joinable(arg(args, 1)));
    let from = match args.get(2) {
        Some(f) if !f.is_null() => whole(f, "where to start")?.max(1) - 1,
        _ => 0,
    };
    let rest: String = text.chars().skip(from).collect();
    Ok(rest.find(&part).map_or(Value::Null, |byte| {
        let before = rest.get(..byte).map_or(0, |s| s.chars().count());
        Value::number(Decimal::from(from + before + 1))
    }))
}

fn character(args: &[Value]) -> Result<Value, String> {
    let code = u32::try_from(whole(arg(args, 0), "the character's number")?).unwrap_or(u32::MAX);
    char::from_u32(code)
        .map(|c| Value::text(c.to_string()))
        .ok_or_else(|| format!("{code} is not a character's number"))
}

/// `IsMatch(text, pattern)`: the whole text fits the pattern; `IsMatch(text, pattern, "IgnoreCase")`, `"Contains"`,
/// `"BeginsWith"`, `"EndsWith"` say otherwise.
fn is_match(args: &[Value]) -> Result<Value, String> {
    let (text, pattern) = (joinable(arg(args, 0)), joinable(arg(args, 1)));
    let options = joinable(arg(args, 2)).to_lowercase();
    if pattern.len() > 1000 {
        return Err("a pattern is at most 1,000 characters".to_owned());
    }
    let (open, close) = if options.contains("contains") {
        ("", "")
    } else if options.contains("beginswith") {
        ("^", "")
    } else if options.contains("endswith") {
        ("", "$")
    } else {
        ("^", "$")
    };
    let case = if options.contains("ignorecase") {
        "(?i)"
    } else {
        ""
    };
    let compiled = regex::RegexBuilder::new(&format!("{case}{open}(?:{pattern}){close}"))
        .size_limit(1 << 20)
        .build()
        .map_err(|e| format!("this pattern cannot be read: {e}"))?;
    Ok(Value::Bool(compiled.is_match(&text)))
}

/// `Patch(record, changes)`: the record with the changes' fields set over its own.
fn patch(args: &[Value]) -> Result<Value, String> {
    match (arg(args, 0), arg(args, 1)) {
        (Value::Record(base), Value::Record(changes)) => {
            let mut out = (**base).clone();
            for (name, value) in changes.iter() {
                out.insert(name.clone(), value.clone());
            }
            Ok(Value::record(out))
        }
        (base, Value::Null) => Ok(base.clone()),
        (Value::Null, changes @ Value::Record(_)) => Ok(changes.clone()),
        (base, changes) => Err(format!(
            "Patch takes a record and its changes, not {} and {}",
            base.describe(),
            changes.describe()
        )),
    }
}

pub(super) fn pattern_of(pattern: &str, ignore_case: bool) -> Result<regex::Regex, String> {
    if pattern.len() > 1000 {
        return Err("a pattern is at most 1,000 characters".to_owned());
    }
    regex::RegexBuilder::new(pattern)
        .case_insensitive(ignore_case)
        .size_limit(1 << 20)
        .build()
        .map_err(|e| format!("this pattern cannot be read: {e}"))
}

/// `RegexReplace(text, pattern, with)`: every place the pattern fits, replaced.
fn regex_replace(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let compiled = pattern_of(&joinable(arg(args, 1)), false)?;
    // The replacement is text as written: a `$` in it is a `$`.
    let with = joinable(arg(args, 2));
    text_of(
        compiled
            .replace_all(&arg(args, 0).to_text(), regex::NoExpand(&with))
            .into_owned(),
    )
}

/// `Match(text, pattern)`: the first place the pattern fits - `FullMatch`, where it starts (`StartMatch`, from 1)
/// and its groups (`SubMatches`) - or blank when it fits nowhere.
fn first_match(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let text = arg(args, 0).to_text();
    let compiled = pattern_of(
        &joinable(arg(args, 1)),
        joinable(arg(args, 2)).to_lowercase().contains("ignorecase"),
    )?;
    let Some(found) = compiled.captures(&text) else {
        return Ok(Value::Null);
    };
    let whole = found.get(0).map_or("", |m| m.as_str());
    let start = found
        .get(0)
        .map_or(0, |m| text.get(..m.start()).map_or(0, |s| s.chars().count()) + 1);
    let groups: Vec<Value> = found
        .iter()
        .skip(1)
        .map(|g| g.map_or(Value::Null, |m| Value::text(m.as_str())))
        .collect();
    let mut fields = openduct_value::Record::new();
    fields.insert("FullMatch".to_owned(), Value::text(whole));
    fields.insert("StartMatch".to_owned(), Value::number(Decimal::from(start)));
    fields.insert("SubMatches".to_owned(), Value::list(groups));
    Ok(Value::record(fields))
}

/// `ConvertTimeZone(time, "Europe/London")`: the clock time in that zone, to be written with `Text`.
fn convert_time_zone(args: &[Value]) -> Result<Value, String> {
    let Some(time) = time_of(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    let name = joinable(arg(args, 1));
    let zone: chrono_tz::Tz = name
        .parse()
        .map_err(|_| format!("{name} is not a time zone: one is written as Europe/London"))?;
    let local = time.with_timezone(&zone).naive_local();
    Ok(Value::Time(Utc.from_utc_datetime(&local)))
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) fn base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let at = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let n = (at(0) << 16) | (at(1) << 8) | at(2);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                let index = usize::try_from((n >> shift) & 63).unwrap_or(0);
                out.push(char::from(BASE64.get(index).copied().unwrap_or(b'A')));
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn unbase64(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let bytes = base64_bytes(&arg(args, 0).to_text())?;
    text_of(String::from_utf8(bytes).map_err(|_| "what it holds is not text".to_owned())?)
}

/// The bytes Base64 text holds (the URL-safe letters too).
pub(super) fn base64_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0u32);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let c = match c {
            b'-' => b'+',
            b'_' => b'/',
            c => c,
        };
        let value = BASE64
            .iter()
            .position(|b| *b == c)
            .ok_or("this is not Base64 text")?;
        buffer = (buffer << 6) | u32::try_from(value).unwrap_or(0);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            bytes.push(u8::try_from((buffer >> bits) & 0xff).unwrap_or(0));
        }
    }
    Ok(bytes)
}

fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(b) = bytes.get(i) {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b, hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 2;
            }
            (b'+', _) => out.push(b' '),
            _ => out.push(*b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn html_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn html_decode(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", "\u{a0}")
        .replace("&amp;", "&")
}

// ---------------------------------------------------------------------------------------------- dates

fn midnight(time: DateTime<Utc>) -> DateTime<Utc> {
    Utc.from_utc_datetime(&time.date_naive().and_hms_opt(0, 0, 0).unwrap_or_default())
}

/// A date or a time as a value gives one: a time, or text written as ISO 8601 (`2026-09-14`,
/// `2026-09-14T15:42:10Z`).
pub(super) fn time_of(value: &Value) -> Result<Option<DateTime<Utc>>, String> {
    match value {
        Value::Null => Ok(None),
        Value::Time(t) => Ok(Some(*t)),
        // A number is seconds since 1970, as clocks count.
        Value::Number(n) => n
            .trunc()
            .to_i64()
            .and_then(|s| DateTime::from_timestamp(s, 0))
            .map(Some)
            .ok_or_else(|| format!("{n} is not a time in seconds since 1970")),
        Value::Text(t) => {
            let text = t.trim();
            if let Some(time) = parse_iso_time(text) {
                return Ok(Some(time));
            }
            for layout in ["%Y-%m-%d", "%Y/%m/%d", "%m/%d/%Y"] {
                if let Ok(day) = NaiveDate::parse_from_str(text, layout) {
                    return Ok(Some(
                        Utc.from_utc_datetime(&day.and_hms_opt(0, 0, 0).unwrap_or_default()),
                    ));
                }
            }
            for layout in [
                "%Y-%m-%dT%H:%M:%S",
                "%Y-%m-%d %H:%M:%S",
                "%Y-%m-%dT%H:%M",
                "%Y-%m-%d %H:%M",
            ] {
                if let Ok(at) = chrono::NaiveDateTime::parse_from_str(text, layout) {
                    return Ok(Some(Utc.from_utc_datetime(&at)));
                }
            }
            Err(format!("{} is not a date", value.describe()))
        }
        other => Err(format!("{} is not a date", other.describe())),
    }
}

/// `DateValue(text)`, `DateTimeValue(text)`: the date the text holds. With a layout, the text is read as it says:
/// `DateValue("09/14/2026", "MM/dd/yyyy")`.
fn date_value(args: &[Value], day_only: bool) -> Result<Value, String> {
    let layout = joinable(arg(args, 1));
    // An order in place of a pattern: a date in numbers, as a document writes it.
    if day_only
        && openduct_value::written::is_order(&layout)
        && let Value::Text(text) = arg(args, 0)
    {
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        return openduct_value::written::read_date(text, &layout)
            .map(|d| Value::Time(Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).unwrap_or_default())));
    }
    let time = match arg(args, 0) {
        Value::Text(t) if t.trim().is_empty() && !layout.is_empty() => None,
        value @ (Value::Text(_) | Value::Number(_) | Value::BigNumber(_)) if !layout.is_empty() => {
            Some(super::layout::read(&value.to_text(), &layout)?)
        }
        value => time_of(value)?,
    };
    Ok(time.map_or(Value::Null, |t| {
        Value::Time(if day_only { midnight(t) } else { t })
    }))
}

fn date_part(args: &[Value], part: impl Fn(DateTime<Utc>) -> i64) -> Result<Value, String> {
    let Some(time) = time_of(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    // In a zone, the clock there: its local time, read as if it were UTC.
    let time = match super::shared::zone_of(arg(args, 1))? {
        Some(zone) => Utc.from_utc_datetime(&time.with_timezone(&zone).naive_local()),
        None => time,
    };
    Ok(Value::number(Decimal::from(part(time))))
}

const UNITS: &str = "days, hours, minutes, seconds, weeks, months, quarters, years";

fn unit_of(value: &Value) -> String {
    let unit = joinable(value).to_lowercase();
    if unit.is_empty() {
        "days".to_owned()
    } else {
        unit.trim_end_matches('s').to_owned() + "s"
    }
}

pub(super) fn date_add(args: &[Value]) -> Result<Value, String> {
    let Some(time) = time_of(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    let n = needs_number(arg(args, 1))?
        .trunc()
        .to_i64()
        .ok_or("too many to add")?;
    let months = |m: i64| -> Option<DateTime<Utc>> {
        let by = Months::new(u32::try_from(m.unsigned_abs()).ok()?);
        if m >= 0 {
            time.checked_add_months(by)
        } else {
            time.checked_sub_months(by)
        }
    };
    let far = || "that is too far".to_owned();
    let moved = match unit_of(arg(args, 2)).as_str() {
        "days" => time.checked_add_signed(Duration::try_days(n).ok_or_else(far)?),
        "hours" => time.checked_add_signed(Duration::try_hours(n).ok_or_else(far)?),
        "minutes" => time.checked_add_signed(Duration::try_minutes(n).ok_or_else(far)?),
        "seconds" => time.checked_add_signed(Duration::try_seconds(n).ok_or_else(far)?),
        "weeks" => time.checked_add_signed(Duration::try_weeks(n).ok_or_else(far)?),
        "months" => months(n),
        "quarters" => months(n.saturating_mul(3)),
        "years" => months(n.saturating_mul(12)),
        other => return Err(format!("{other} is not a unit of time: {UNITS}")),
    };
    moved
        .map(Value::Time)
        .ok_or_else(|| "that date is out of range".to_owned())
}

pub(super) fn date_diff(args: &[Value]) -> Result<Value, String> {
    let (Some(from), Some(to)) = (time_of(arg(args, 0))?, time_of(arg(args, 1))?) else {
        return Ok(Value::Null);
    };
    let between = to.signed_duration_since(from);
    let months = i64::from(to.year() - from.year()) * 12 + i64::from(to.month()) - i64::from(from.month());
    let n = match unit_of(arg(args, 2)).as_str() {
        // Whole days between the two dates, whatever the time of day.
        "days" => to
            .date_naive()
            .signed_duration_since(from.date_naive())
            .num_days(),
        "hours" => between.num_hours(),
        "minutes" => between.num_minutes(),
        "seconds" => between.num_seconds(),
        "weeks" => between.num_weeks(),
        "months" => months,
        "quarters" => months / 3,
        "years" => i64::from(to.year() - from.year()),
        other => return Err(format!("{other} is not a unit of time: {UNITS}")),
    };
    Ok(Value::number(Decimal::from(n)))
}

// ---------------------------------------------------------------------------------------------- Text

/// `Text(value)`: as text. `Text(number, "#,##0.00")`, `Text(date, "yyyy-MM-dd")`: written as the layout says. A
/// third value says how: a language whose numbers have a decimal comma (`"de-DE"`), or the time zone whose clock a
/// time is written by (`{ timeZone: "America/New_York" }`).
fn text(args: &[Value]) -> Result<Value, String> {
    let (value, layout) = (arg(args, 0), joinable(arg(args, 1)));
    if value.is_null() {
        return Ok(Value::Null);
    }
    let how = super::layout::how(arg(args, 2))?;
    if layout.is_empty() {
        return text_of(value.to_text());
    }
    if let Value::Time(time) = value {
        return text_of(date_text(super::layout::in_zone(*time, how.zone), &layout));
    }
    match number_of(value) {
        Some(n) => text_of(number_text(n, &layout, how.decimal_comma)),
        None => match time_of(value) {
            Ok(Some(time)) => text_of(date_text(super::layout::in_zone(time, how.zone), &layout)),
            _ => text_of(value.to_text()),
        },
    }
}

pub(super) const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
pub(super) const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn date_text(time: DateTime<Utc>, layout: &str) -> String {
    let chars: Vec<char> = layout.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let month = MONTHS
        .get(usize::try_from(time.month0()).unwrap_or(0))
        .copied()
        .unwrap_or_default();
    let day = DAYS
        .get(usize::try_from(time.weekday().num_days_from_sunday()).unwrap_or(0))
        .copied()
        .unwrap_or_default();
    // `h` is the hour of a 12-hour clock, with or without AM or PM beside it; `H` the hour of the day.
    let hour = if time.hour().is_multiple_of(12) {
        12
    } else {
        time.hour() % 12
    };
    let half = if time.hour() < 12 { "AM" } else { "PM" };
    while let Some(c) = chars.get(i).copied() {
        let run = chars.iter().skip(i).take_while(|x| **x == c).count();
        let mut took = run;
        match (c, run) {
            ('y', 1 | 2) => out.push_str(&format!("{:02}", time.year() % 100)),
            ('y', _) => out.push_str(&format!("{:04}", time.year())),
            ('M', 1) => out.push_str(&time.month().to_string()),
            ('M', 2) => out.push_str(&format!("{:02}", time.month())),
            ('M', 3) => out.push_str(month.get(..3).unwrap_or(month)),
            ('M', _) => out.push_str(month),
            ('d', 1) => out.push_str(&time.day().to_string()),
            ('d', 2) => out.push_str(&format!("{:02}", time.day())),
            ('d', 3) => out.push_str(day.get(..3).unwrap_or(day)),
            ('d', _) => out.push_str(day),
            ('E', 1..=3) => out.push_str(day.get(..3).unwrap_or(day)),
            ('E', _) => out.push_str(day),
            ('H', 1) => out.push_str(&time.hour().to_string()),
            ('H', _) => out.push_str(&format!("{:02}", time.hour())),
            ('h', 1) => out.push_str(&hour.to_string()),
            ('h', _) => out.push_str(&format!("{hour:02}")),
            ('m', 1) => out.push_str(&time.minute().to_string()),
            ('m', _) => out.push_str(&format!("{:02}", time.minute())),
            ('s', 1) => out.push_str(&time.second().to_string()),
            ('s', _) => out.push_str(&format!("{:02}", time.second())),
            ('t', _) => out.push_str(half),
            ('A' | 'a', _)
                if chars
                    .iter()
                    .skip(i)
                    .take(5)
                    .collect::<String>()
                    .eq_ignore_ascii_case("am/pm") =>
            {
                out.push_str(half);
                took = 5;
            }
            ('a', _) => out.push_str(half),
            ('\'' | '"', _) => {
                // Words kept as they are, between quotes.
                let end = chars
                    .iter()
                    .skip(i + 1)
                    .position(|x| *x == c)
                    .map_or(chars.len(), |p| i + 1 + p);
                out.extend(chars.iter().skip(i + 1).take(end.saturating_sub(i + 1)));
                took = end + 1 - i;
            }
            (other, _) => {
                out.push(other);
                took = 1;
            }
        }
        i += took.max(1);
    }
    out
}

/// A number written as a layout of `#`, `0`, `,` and `.` says, with whatever stands before and after them
/// (`"$#,##0.00"`, `"0.0%"`).
fn number_text(number: Decimal, layout: &str, decimal_comma: bool) -> String {
    let is_digit = |c: char| matches!(c, '#' | '0' | ',' | '.');
    let start = layout.find(is_digit).unwrap_or(layout.len());
    let end = layout.rfind(is_digit).map_or(start, |e| e + 1);
    let (before, digits, after) = (
        layout.get(..start).unwrap_or_default(),
        layout.get(start..end).unwrap_or_default(),
        layout.get(end..).unwrap_or_default(),
    );
    let value = if layout.contains('%') {
        number * Decimal::ONE_HUNDRED
    } else {
        number
    };
    let (whole_part, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let places = fraction.chars().filter(|c| matches!(c, '0' | '#')).count();
    let least = fraction.chars().filter(|c| *c == '0').count();
    let rounded = value.round_dp_with_strategy(
        u32::try_from(places).unwrap_or(0),
        RoundingStrategy::MidpointAwayFromZero,
    );
    let written = format!("{:.places$}", rounded.abs());
    let (int, mut frac) = written
        .split_once('.')
        .map_or((written.as_str(), String::new()), |(i, f)| (i, f.to_owned()));
    while frac.len() > least && frac.ends_with('0') {
        frac.pop();
    }
    let least_whole = whole_part.chars().filter(|c| *c == '0').count();
    let mut int = format!("{int:0>least_whole$}");
    if least_whole == 0 && int == "0" && !frac.is_empty() {
        int.clear();
    }
    if whole_part.contains(',') {
        let mut grouped = String::new();
        for (n, c) in int.chars().rev().enumerate() {
            if n > 0 && n % 3 == 0 {
                grouped.push(if decimal_comma { '.' } else { ',' });
            }
            grouped.push(c);
        }
        int = grouped.chars().rev().collect();
    }
    let sign = if rounded.is_sign_negative() && !rounded.is_zero() {
        "-"
    } else {
        ""
    };
    let point = match (frac.is_empty(), decimal_comma) {
        (true, _) => "",
        (false, true) => ",",
        (false, false) => ".",
    };
    format!("{sign}{before}{int}{point}{frac}{after}")
}

fn float1(args: &[Value], make: impl Fn(f64) -> f64) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let x = needs_number(arg(args, 0))?
        .to_f64()
        .ok_or("not a number that can be worked with")?;
    decimal(make(x))
}

fn float2(args: &[Value], make: impl Fn(f64, f64) -> f64) -> Result<Value, String> {
    let of = |v: &Value| -> Result<f64, String> {
        needs_number(v)?
            .to_f64()
            .ok_or_else(|| "not a number that can be worked with".to_owned())
    };
    decimal(make(of(arg(args, 0))?, of(arg(args, 1))?))
}

fn decimal(answer: f64) -> Result<Value, String> {
    if !answer.is_finite() {
        return Err("the answer is not a number".to_owned());
    }
    // As many digits as a double holds truly.
    Decimal::from_f64(answer)
        .map(|d| Value::number(d.round_dp(12)))
        .ok_or_else(|| "the answer is too large a number".to_owned())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn n(text: &str) -> Decimal {
        text.parse().unwrap()
    }

    #[test]
    fn a_number_is_written_as_its_layout_says() {
        assert_eq!(number_text(n("3920.5"), "#,##0.00", false), "3,920.50");
        assert_eq!(number_text(n("1250"), "$#,##0.00", false), "$1,250.00");
        assert_eq!(number_text(n("0.256"), "0.0%", false), "25.6%");
        assert_eq!(number_text(n("7"), "000", false), "007");
        assert_eq!(number_text(n("-1234.5"), "#,##0", false), "-1,235");
        assert_eq!(number_text(n("12.3"), "0.###", false), "12.3");
        // A decimal comma, and a point between the thousands: what stands around the number stays as written.
        assert_eq!(number_text(n("1234.5"), "#,##0.00", true), "1.234,50");
        assert_eq!(
            number_text(n("-1234567.891"), "#,##0.0 EUR", true),
            "-1.234.567,9 EUR"
        );
        assert_eq!(number_text(n("0.256"), "0.0%", true), "25,6%");
        assert_eq!(number_text(n("1234"), "#,##0", true), "1.234");
    }

    #[test]
    fn a_date_is_written_as_its_layout_says() {
        let at = parse_iso_time("2026-09-14T15:42:10Z").unwrap();
        assert_eq!(date_text(at, "yyyy-MM-dd"), "2026-09-14");
        assert_eq!(date_text(at, "d MMM yyyy, HH:mm:ss"), "14 Sep 2026, 15:42:10");
        assert_eq!(date_text(at, "dddd, MMMM d"), "Monday, September 14");
        assert_eq!(date_text(at, "h:mm tt"), "3:42 PM");
        // `a` is AM or PM and makes the hours a 12-hour clock's; `E` is the day's name, short or in full.
        assert_eq!(date_text(at, "MMM d, yyyy h:mm a"), "Sep 14, 2026 3:42 PM");
        assert_eq!(date_text(at, "EEEE, MMMM d"), "Monday, September 14");
        assert_eq!(date_text(at, "E EEE"), "Mon Mon");
        assert_eq!(date_text(at, "hh 'a' a"), "03 a PM");
        assert_eq!(date_text(at, "HH 'a'"), "15 a");
        // `h` is the hour of a 12-hour clock with or without AM or PM beside it; `H` the hour of the day.
        assert_eq!(date_text(at, "h:mm"), "3:42");
        assert_eq!(date_text(at, "hh:mm / HH:mm / H"), "03:42 / 15:42 / 15");
        let morning = parse_iso_time("2026-09-14T00:05:09Z").unwrap();
        assert_eq!(date_text(morning, "hh:mm h / HH H"), "12:05 12 / 00 0");
        let noon = parse_iso_time("2026-09-14T12:00:00Z").unwrap();
        assert_eq!(date_text(noon, "h hh H HH"), "12 12 12 12");
        let night = parse_iso_time("2028-02-29T00:05:00Z").unwrap();
        assert_eq!(
            date_text(night, "EEEE d MMMM, h:mm a"),
            "Tuesday 29 February, 12:05 AM"
        );
    }

    #[test]
    fn text_is_encoded_and_read_back() {
        assert_eq!(base64(b"hello!"), "aGVsbG8h");
        assert_eq!(base64(b"hi"), "aGk=");
        assert_eq!(unbase64(&[Value::text("aGk=")]).unwrap().to_text(), "hi");
        assert_eq!(url_decode(&url_encode("a b&c/é")), "a b&c/é");
        assert_eq!(html_decode(&html_encode("<b>R&D</b>")), "<b>R&D</b>");
    }
}
