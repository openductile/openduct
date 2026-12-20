// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The functions of the formula language that the spreadsheet names do not already cover: times written and
//! read with a format and a zone, text and patterns, records and lists, digests and identifiers, and compressed text.
//! See [`super::helpers`] for the rules they share, and [`super::xml`] for XML.

use std::fmt::Write as _;
use std::io::{Read as _, Write as _};

use chrono::format::{Item, StrftimeItems};
use chrono::{DateTime, Datelike, NaiveDate, NaiveDateTime, SecondsFormat, TimeZone, Timelike, Utc};
use openduct_value::{Record, Value};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};
use sha2::{Digest, Sha256};

use super::helpers::{
    ANY, Helper, MAX_TEXT, arg, equal, h, items, joinable, list_of, needs_number, text_of, whole,
};
use super::more::{base64, base64_bytes, date_add, date_diff, pattern_of, time_of};

pub(super) const SHARED: &[Helper] = &[
    h("format_time", "fx_format_time", 1, 3, format_time),
    h("parse_time", "fx_parse_time", 1, 3, parse_time),
    // add_time(time, amount, unit) is DateAdd's order; diff_time(later, earlier, unit) is DateDiff's the other way.
    h("add_time", "fx_add_time", 3, 3, date_add),
    h("diff_time", "fx_diff_time", 3, 3, |a| {
        date_diff(&[arg(a, 1).clone(), arg(a, 0).clone(), arg(a, 2).clone()])
    }),
    h("trunc_time", "fx_trunc_time", 2, 3, trunc_time),
    h("from_unix", "fx_from_unix", 1, 1, from_unix),
    h("to_unix", "fx_to_unix", 1, 1, |a| {
        Ok(time_of(arg(a, 0))?.map_or(Value::Null, |t| Value::number(Decimal::from(t.timestamp()))))
    }),
    h("contains", "fx_contains", 2, 2, contains),
    // As written, letter for letter (StartsWith and EndsWith do not mind case).
    h("starts_with", "fx_starts_with", 2, 2, |a| {
        Ok(Value::Bool(
            !arg(a, 0).is_null() && arg(a, 0).to_text().starts_with(&joinable(arg(a, 1))),
        ))
    }),
    h("ends_with", "fx_ends_with", 2, 2, |a| {
        Ok(Value::Bool(
            !arg(a, 0).is_null() && arg(a, 0).to_text().ends_with(&joinable(arg(a, 1))),
        ))
    }),
    h("replace", "fx_replace", 3, 4, replace),
    h("substring", "fx_substring", 2, 3, substring),
    h("pad_left", "fx_pad_left", 2, 3, |a| pad(a, true)),
    h("pad_right", "fx_pad_right", 2, 3, |a| pad(a, false)),
    h("join", "fx_join_list", 1, 2, join),
    h("fixed", "fx_fixed", 2, 2, fixed),
    h("ceil", "fx_ceil", 1, 1, |a| on_number(a, |n| n.ceil())),
    h("floor", "fx_floor", 1, 1, |a| on_number(a, |n| n.floor())),
    // Text as people type it (`openduct_value::matching`): accents off, how alike two texts are, slips between them.
    h("unaccent", "fx_unaccent", 1, 1, |a| match arg(a, 0) {
        Value::Null => Ok(Value::Null),
        other => text_of(openduct_value::matching::unaccent(&other.to_text())),
    }),
    h("similarity", "fx_similarity", 2, 2, |a| {
        openduct_value::matching::similarity_number(&joinable(arg(a, 0)), &joinable(arg(a, 1)))
            .map(Value::number)
    }),
    h("edit_distance", "fx_edit_distance", 2, 2, |a| {
        openduct_value::matching::edit_distance(&joinable(arg(a, 0)), &joinable(arg(a, 1)))
            .map(|slips| Value::number(Decimal::from(slips)))
    }),
    // Numbers and dates as a document writes them (`openduct_value::written`).
    h("number_style", "fx_number_style", 1, 1, |a| {
        Ok(openduct_value::written::number_style(&joinable(arg(a, 0))))
    }),
    h("date_order", "fx_date_order", 1, 1, |a| {
        Ok(openduct_value::written::date_order(&joinable(arg(a, 0))))
    }),
    h("amounts_in", "fx_amounts_in", 2, 2, |a| {
        openduct_value::written::amounts_in(&joinable(arg(a, 0)), &joinable(arg(a, 1)))
            .map(|all| Value::List(std::sync::Arc::new(all.into_iter().map(Value::number).collect())))
    }),
    // The web addresses a text holds, each with where it is (`openduct_value::links`).
    h("links_in", "fx_links_in", 1, 1, |a| {
        Ok(openduct_value::links::links_value(&joinable(arg(a, 0))))
    }),
    h("regex_match", "fx_regex_match", 2, 2, regex_match),
    h("regex_extract", "fx_regex_extract", 2, 3, regex_extract),
    h("regex_replace", "fx_regex_replace", 3, 3, regex_replace),
    h("is_null", "fx_is_null", 1, 1, |a| {
        Ok(Value::Bool(arg(a, 0).is_null()))
    }),
    h("get", "fx_get", 2, 3, get),
    h("pick", "fx_pick", 1, ANY, |a| choose(a, true)),
    h("omit", "fx_omit", 1, ANY, |a| choose(a, false)),
    h("merge", "fx_merge", 1, ANY, merge),
    h("keys", "fx_keys", 1, 1, |a| fields(a, true)),
    h("values", "fx_values", 1, 1, |a| fields(a, false)),
    h("reverse", "fx_reverse", 1, 1, reverse),
    h("hmac_sha256", "fx_hmac_sha256", 2, 2, hmac_sha256),
    h("uuid", "fx_uuid", 0, 0, |_| uuid()),
    h("compress", "fx_compress", 1, 1, compress),
    h("decompress", "fx_decompress", 1, 1, decompress),
];

// ---------------------------------------------------------------------------------------------- times

pub(super) fn zone_of(value: &Value) -> Result<Option<chrono_tz::Tz>, String> {
    let name = joinable(value);
    if name.trim().is_empty() {
        return Ok(None);
    }
    name.trim()
        .parse()
        .map(Some)
        .map_err(|_| format!("{name} is not a time zone: one is written as Europe/London"))
}

/// A format's parts, refused when one cannot be read (chrono would fail only when it writes).
fn format_items(format: &str) -> Result<Vec<Item<'_>>, String> {
    if format.len() > 200 {
        return Err("a time format is at most 200 characters".to_owned());
    }
    let parts: Vec<Item<'_>> = StrftimeItems::new(format).collect();
    if parts.iter().any(|i| matches!(i, Item::Error)) {
        return Err(format!(
            "this time format cannot be read: {format} (it is written as %Y-%m-%d %H:%M)"
        ));
    }
    Ok(parts)
}

/// `format_time(time, format?, zone?)`: ISO 8601 without a format, in UTC unless a zone is given.
fn format_time(args: &[Value]) -> Result<Value, String> {
    let Some(time) = time_of(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    let format = joinable(arg(args, 1));
    let zone = zone_of(arg(args, 2))?;
    let mut out = String::new();
    if format.is_empty() {
        out = match zone {
            Some(z) => time
                .with_timezone(&z)
                .to_rfc3339_opts(SecondsFormat::AutoSi, true),
            None => time.to_rfc3339_opts(SecondsFormat::AutoSi, true),
        };
        return text_of(out);
    }
    let parts = format_items(&format)?;
    let written = match zone {
        Some(z) => write!(out, "{}", time.with_timezone(&z).format_with_items(parts.iter())),
        None => write!(out, "{}", time.format_with_items(parts.iter())),
    };
    written.map_err(|_| format!("the time cannot be written as {format}"))?;
    text_of(out)
}

/// `parse_time(text, format?, zone?)`: the time the text describes; ISO 8601 without a format. A format without a
/// time of day reads a date, at midnight; a time without an offset is in the zone given, or UTC.
fn parse_time(args: &[Value]) -> Result<Value, String> {
    let value = arg(args, 0);
    if value.is_null() || matches!(value, Value::Text(t) if t.trim().is_empty()) {
        return Ok(Value::Null);
    }
    let format = joinable(arg(args, 1));
    let zone = zone_of(arg(args, 2))?;
    if format.is_empty() {
        let Some(time) = time_of(value)? else {
            return Ok(Value::Null);
        };
        return Ok(Value::Time(time));
    }
    format_items(&format)?;
    let text = value.to_text();
    let text = text.trim();
    if let Ok(t) = DateTime::parse_from_str(text, &format) {
        return Ok(Value::Time(t.with_timezone(&Utc)));
    }
    let naive = NaiveDateTime::parse_from_str(text, &format)
        .or_else(|_| NaiveDate::parse_from_str(text, &format).map(|d| d.and_time(chrono::NaiveTime::MIN)))
        .map_err(|_| format!("{text} is not a time written as {format}"))?;
    let time = match zone {
        Some(z) => z
            .from_local_datetime(&naive)
            .earliest()
            .map(|t| t.with_timezone(&Utc))
            .ok_or_else(|| format!("{text} is not a time in {z}"))?,
        None => Utc.from_utc_datetime(&naive),
    };
    Ok(Value::Time(time))
}

/// `trunc_time(time, unit, zone?)`: the start of its minute, hour, day, week (a Monday), month or year.
fn trunc_time(args: &[Value]) -> Result<Value, String> {
    let Some(time) = time_of(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    let unit = joinable(arg(args, 1)).to_lowercase();
    let zone = zone_of(arg(args, 2))?.unwrap_or(chrono_tz::UTC);
    let local = time.with_timezone(&zone).naive_local();
    let day = local.date();
    let start = match unit.trim_end_matches('s') {
        "second" => local.with_nanosecond(0),
        "minute" => local.with_second(0).and_then(|t| t.with_nanosecond(0)),
        "hour" => day.and_hms_opt(local.hour(), 0, 0),
        "day" => day.and_hms_opt(0, 0, 0),
        "week" => (day - chrono::Duration::days(i64::from(day.weekday().num_days_from_monday())))
            .and_hms_opt(0, 0, 0),
        "month" => day.with_day(1).and_then(|d| d.and_hms_opt(0, 0, 0)),
        "year" => NaiveDate::from_ymd_opt(day.year(), 1, 1).and_then(|d| d.and_hms_opt(0, 0, 0)),
        other => {
            return Err(format!(
                "{other} is not a unit: minute, hour, day, week, month or year"
            ));
        }
    };
    let start = start.ok_or("that time has no start of the unit")?;
    zone.from_local_datetime(&start)
        .earliest()
        .map(|t| Value::Time(t.with_timezone(&Utc)))
        .ok_or_else(|| "that time has no start of the unit in its zone".to_owned())
}

fn from_unix(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let seconds = needs_number(arg(args, 0))?;
    let whole_seconds = seconds.trunc().to_i64().ok_or("too many seconds")?;
    let nanos = ((seconds - seconds.trunc()) * Decimal::from(1_000_000_000))
        .trunc()
        .to_u32()
        .unwrap_or(0);
    DateTime::from_timestamp(whole_seconds, nanos)
        .map(Value::Time)
        .ok_or_else(|| format!("{seconds} is not a time in seconds since 1970"))
}

// ---------------------------------------------------------------------------------------------- text

/// `contains(text, part)`; of a list, whether one of its items is the value.
fn contains(args: &[Value]) -> Result<Value, String> {
    Ok(Value::Bool(match arg(args, 0) {
        Value::Null => false,
        Value::List(list) => list.iter().any(|item| equal(item, arg(args, 1))),
        other => other.to_text().contains(&joinable(arg(args, 1))),
    }))
}

/// `replace(text, find, with)`: every `find` replaced. With four values it is the spreadsheet's, by place:
/// `Replace(card, 1, 12, "************")` puts the last text in for 12 characters from the first (counting from 1).
fn replace(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    if args.len() == 4 {
        let text: Vec<char> = arg(args, 0).to_text().chars().collect();
        let start = whole(arg(args, 1), "the start")?
            .saturating_sub(1)
            .min(text.len());
        let end = start
            .saturating_add(whole(arg(args, 2), "the count")?)
            .min(text.len());
        let before: String = text.get(..start).unwrap_or_default().iter().collect();
        let after: String = text.get(end..).unwrap_or_default().iter().collect();
        return text_of(before + &joinable(arg(args, 3)) + &after);
    }
    let (text, find) = (arg(args, 0).to_text(), joinable(arg(args, 1)));
    if find.is_empty() {
        return text_of(text);
    }
    text_of(text.replace(&find, &joinable(arg(args, 2))))
}

/// `substring(text, start, count?)`: counting characters from 0.
fn substring(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let text = arg(args, 0).to_text();
    let start = whole(arg(args, 1), "the start")?;
    let part = text.chars().skip(start);
    text_of(match arg(args, 2) {
        Value::Null => part.collect(),
        count => part.take(whole(count, "the count")?).collect(),
    })
}

/// `pad_left(text, width, fill?)` and `pad_right`: filled out to that many characters, with spaces unless a fill is
/// given; a text already that long is as it was.
fn pad(args: &[Value], left: bool) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let text = arg(args, 0).to_text();
    let width = whole(arg(args, 1), "the width")?;
    if width > MAX_TEXT {
        return Err(format!("a width of {width}: at most {MAX_TEXT}"));
    }
    let fill = match arg(args, 2) {
        Value::Null => " ".to_owned(),
        f => f.to_text(),
    };
    let short = width.saturating_sub(text.chars().count());
    if short == 0 || fill.is_empty() {
        return text_of(text);
    }
    let filler: String = fill.chars().cycle().take(short).collect();
    text_of(if left { filler + &text } else { text + &filler })
}

/// `join(list, separator?)`: the items as one text; blanks add nothing.
fn join(args: &[Value]) -> Result<Value, String> {
    let between = joinable(arg(args, 1));
    let parts: Vec<String> = items(arg(args, 0))
        .iter()
        .filter(|v| !v.is_null())
        .map(joinable)
        .collect();
    text_of(parts.join(&between))
}

/// `fixed(number, places)`: as text with exactly that many decimals, rounded half away from zero.
fn fixed(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let number = needs_number(arg(args, 0))?;
    let places = whole(arg(args, 1), "the number of decimals")?;
    let places = u32::try_from(places)
        .ok()
        .filter(|p| *p <= 20)
        .ok_or("at most 20 decimals")?;
    let mut rounded = number.round_dp_with_strategy(places, RoundingStrategy::MidpointAwayFromZero);
    rounded.rescale(places);
    text_of(rounded.to_string())
}

fn on_number(args: &[Value], make: impl Fn(Decimal) -> Decimal) -> Result<Value, String> {
    match arg(args, 0) {
        Value::Null => Ok(Value::Null),
        other => Ok(Value::number(make(needs_number(other)?))),
    }
}

// ---------------------------------------------------------------------------------------------- patterns

/// `regex_match(text, pattern)`: whether the pattern matches anywhere in the text (`^` and `$` anchor it).
fn regex_match(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Bool(false));
    }
    Ok(Value::Bool(
        pattern_of(&joinable(arg(args, 1)), false)?.is_match(&arg(args, 0).to_text()),
    ))
}

/// `regex_extract(text, pattern, group?)`: the first match, or a group of it (by number or name); null when none.
fn regex_extract(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let compiled = pattern_of(&joinable(arg(args, 1)), false)?;
    let text = arg(args, 0).to_text();
    let Some(found) = compiled.captures(&text) else {
        return Ok(Value::Null);
    };
    let part = match arg(args, 2) {
        Value::Null => found.get(0),
        Value::Number(_) => found.get(whole(arg(args, 2), "the group")?),
        group => found.name(&group.to_text()),
    };
    Ok(part.map_or(Value::Null, |m| Value::text(m.as_str())))
}

/// `regex_replace(text, pattern, with)`: every match replaced; `$1` (or `${1}`) is a group's part.
fn regex_replace(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let compiled = pattern_of(&joinable(arg(args, 1)), false)?;
    let with = joinable(arg(args, 2));
    text_of(
        compiled
            .replace_all(&arg(args, 0).to_text(), with.as_str())
            .into_owned(),
    )
}

// ---------------------------------------------------------------------------------------------- records and lists

/// `get(record, name, default?)`: a field by a name worked out as it runs; of a list, an item by its place from 0
/// (from the end when negative). The default when there is none, or it is blank.
fn get(args: &[Value]) -> Result<Value, String> {
    let found = match (arg(args, 0), arg(args, 1)) {
        (Value::Record(r), key) => r.get(&joinable(key)).cloned(),
        (Value::List(list), Value::Number(n)) => {
            let at = n.trunc().to_i64().unwrap_or(i64::MAX);
            let at = if at < 0 {
                i64::try_from(list.len()).unwrap_or(0) + at
            } else {
                at
            };
            usize::try_from(at).ok().and_then(|i| list.get(i)).cloned()
        }
        _ => None,
    };
    Ok(match found {
        Some(v) if !v.is_null() => v,
        _ => arg(args, 2).clone(),
    })
}

/// The names given, one by one or in a list.
fn names_in(args: &[Value]) -> Vec<String> {
    let mut out = Vec::new();
    for a in args {
        match a {
            Value::List(list) => out.extend(list.iter().map(joinable)),
            Value::Null => {}
            other => out.push(joinable(other)),
        }
    }
    out
}

/// `pick(record, name, ...)`: only those fields, in the record's order; `omit`: every field but those.
fn choose(args: &[Value], keep: bool) -> Result<Value, String> {
    let record = match arg(args, 0) {
        Value::Null => return Ok(Value::Null),
        Value::Record(r) => r,
        other => return Err(format!("{} is not a record", other.describe())),
    };
    let names = names_in(args.get(1..).unwrap_or_default());
    let mut out = Record::new();
    for (k, v) in record.iter() {
        if names.iter().any(|n| n == k) == keep {
            out.insert(k.clone(), v.clone());
        }
    }
    Ok(Value::record(out))
}

/// `merge(record, ...)`: one record; a later record's field wins. Blanks are passed over.
fn merge(args: &[Value]) -> Result<Value, String> {
    let mut out = Record::new();
    for a in args {
        match a {
            Value::Null => {}
            Value::Record(r) => {
                for (k, v) in r.iter() {
                    out.insert(k.clone(), v.clone());
                }
            }
            other => return Err(format!("{} is not a record", other.describe())),
        }
    }
    Ok(Value::record(out))
}

fn fields(args: &[Value], names: bool) -> Result<Value, String> {
    match arg(args, 0) {
        Value::Null => Ok(Value::Null),
        Value::Record(r) => list_of(if names {
            r.keys().map(|k| Value::text(k.as_str())).collect()
        } else {
            r.values().cloned().collect()
        }),
        other => Err(format!("{} is not a record", other.describe())),
    }
}

fn reverse(args: &[Value]) -> Result<Value, String> {
    match arg(args, 0) {
        Value::Null => Ok(Value::Null),
        Value::List(list) => list_of(list.iter().rev().cloned().collect()),
        Value::Text(t) => text_of(t.chars().rev().collect()),
        other => Err(format!("{} is not a list", other.describe())),
    }
}

// ---------------------------------------------------------------------------------------------- digests

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut out, b| {
            let _ = write!(out, "{b:02x}");
            out
        })
}

/// `hmac_sha256(text, key)`: the keyed SHA-256 signature (RFC 2104), as hex.
fn hmac_sha256(args: &[Value]) -> Result<Value, String> {
    const BLOCK: usize = 64;
    let (text, key) = (joinable(arg(args, 0)), joinable(arg(args, 1)));
    let mut padded = if key.len() > BLOCK {
        Sha256::digest(key.as_bytes()).to_vec()
    } else {
        key.into_bytes()
    };
    padded.resize(BLOCK, 0);
    let mut inner = Sha256::new();
    inner.update(padded.iter().map(|b| b ^ 0x36).collect::<Vec<u8>>());
    inner.update(text.as_bytes());
    let mut outer = Sha256::new();
    outer.update(padded.iter().map(|b| b ^ 0x5c).collect::<Vec<u8>>());
    outer.update(inner.finalize());
    text_of(hex(&outer.finalize()))
}

/// `uuid()`: a new random identifier (version 4).
fn uuid() -> Result<Value, String> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random identifier could be made: {e}"))?;
    if let Some(b) = bytes.get_mut(6) {
        *b = (*b & 0x0f) | 0x40;
    }
    if let Some(b) = bytes.get_mut(8) {
        *b = (*b & 0x3f) | 0x80;
    }
    let all = hex(&bytes);
    let part = |from: usize, to: usize| all.get(from..to).unwrap_or_default().to_owned();
    text_of(format!(
        "{}-{}-{}-{}-{}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    ))
}

// ---------------------------------------------------------------------------------------------- compressed text

/// `compress(text)`: gzipped, as base64.
fn compress(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    packer
        .write_all(arg(args, 0).to_text().as_bytes())
        .map_err(|e| format!("the text could not be compressed: {e}"))?;
    let packed = packer
        .finish()
        .map_err(|e| format!("the text could not be compressed: {e}"))?;
    text_of(base64(&packed))
}

/// `decompress(text)`: the text `compress` made, given back; never more than a text may hold, whatever the
/// compressed text claims.
fn decompress(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let refused = || "this is not text that compress made".to_owned();
    let packed = base64_bytes(arg(args, 0).to_text().trim()).map_err(|_| refused())?;
    let mut out = String::new();
    let limit = u64::try_from(MAX_TEXT).unwrap_or(u64::MAX).saturating_add(1);
    flate2::read::GzDecoder::new(packed.as_slice())
        .take(limit)
        .read_to_string(&mut out)
        .map_err(|_| refused())?;
    text_of(out)
}
