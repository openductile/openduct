// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! More formula functions, with their checks (`tests/formulas/more.json`): angles, hexadecimal, spread, counting,
//! months and times, and tables shaped and searched. See [`super::helpers`] for the rules they share.

use std::cmp::Ordering;

use chrono::{Datelike, Months, TimeZone, Timelike, Utc};
use openduct_value::{Record, Value, parse_iso_time};
use rust_decimal::Decimal;
use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use sha2::{Digest, Sha256};

use super::helpers::{
    ANY, Helper, arg, compare, h, items, joinable, needs_number, number_of, text_of, whole,
};

pub(super) const BOTH: &[Helper] = &[
    h("sin", "fx_sin", 1, 1, |a| angle(a, "Sin", f64::sin)),
    h("cos", "fx_cos", 1, 1, |a| angle(a, "Cos", f64::cos)),
    h("tan", "fx_tan", 1, 1, |a| angle(a, "Tan", f64::tan)),
    h("cot", "fx_cot", 1, 1, cot),
    h("asin", "fx_asin", 1, 1, |a| unit(a, "Asin", f64::asin)),
    h("acos", "fx_acos", 1, 1, |a| unit(a, "Acos", f64::acos)),
    h("atan", "fx_atan", 1, 1, |a| angle(a, "Atan", f64::atan)),
    h("acot", "fx_acot", 1, 1, |a| {
        angle(a, "Acot", |x| std::f64::consts::FRAC_PI_2 - x.atan())
    }),
    h("atan2", "fx_atan2", 2, 2, atan2),
    h("degrees", "fx_degrees", 1, 1, |a| {
        angle(a, "Degrees", f64::to_degrees)
    }),
    h("radians", "fx_radians", 1, 1, |a| {
        angle(a, "Radians", f64::to_radians)
    }),
    h("dec2hex", "fx_dec2hex", 1, 2, dec2hex),
    h("hex2dec", "fx_hex2dec", 1, 1, hex2dec),
    h("stdevp", "fx_stdevp", 1, ANY, |a| spread(a, "StdevP", true)),
    h("varp", "fx_varp", 1, ANY, |a| spread(a, "VarP", false)),
    h("count", "fx_count_numbers", 1, ANY, |a| count_of(a, true)),
    h("counta", "fx_counta", 1, ANY, |a| count_of(a, false)),
    h("edate", "fx_edate", 2, 2, edate),
    h("isoweeknum", "fx_isoweeknum", 1, 1, |a| {
        Ok(time_of(arg(a, 0))?.map_or(Value::Null, |t| Value::number(Decimal::from(t.iso_week().week()))))
    }),
    h("istoday", "fx_istoday", 1, 1, |a| {
        Ok(Value::Bool(
            time_of(arg(a, 0))?.is_some_and(|t| t.date_naive() == Utc::now().date_naive()),
        ))
    }),
    h("time", "fx_time", 2, 4, time),
    h("timevalue", "fx_timevalue", 1, 1, time_value),
    // Times here are UTC: there is no local time to be minutes from.
    h("timezoneoffset", "fx_timezoneoffset", 0, 1, |_| {
        Ok(Value::number(Decimal::ZERO))
    }),
    h("date", "fx_date", 3, 3, date),
    h("error", "fx_error", 1, 1, |a| Err(joinable(arg(a, 0)))),
    h("table", "fx_table", 0, ANY, table),
    h("groupby", "fx_groupby", 2, 3, group_by),
    h("ungroup", "fx_ungroup", 2, 2, ungroup),
    h("sortbycolumns", "fx_sortbycolumns", 2, ANY, sort_by_columns),
    h("search", "fx_search", 3, ANY, search),
    h("shuffle", "fx_shuffle", 1, 1, shuffle),
];

fn real(answer: f64, name: &str) -> Result<Value, String> {
    if !answer.is_finite() {
        return Err(format!("{name} has no answer there"));
    }
    Decimal::from_f64(answer)
        .map(|d| Value::number(d.round_dp(12)))
        .ok_or_else(|| "the answer is too large a number".to_owned())
}

fn float_of(value: &Value) -> Result<f64, String> {
    needs_number(value)?
        .to_f64()
        .ok_or_else(|| "not a number that can be worked with".to_owned())
}

fn angle(args: &[Value], name: &str, make: impl Fn(f64) -> f64) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    real(make(float_of(arg(args, 0))?), name)
}

fn unit(args: &[Value], name: &str, make: impl Fn(f64) -> f64) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let x = float_of(arg(args, 0))?;
    if !(-1.0..=1.0).contains(&x) {
        return Err(format!(
            "{name} has no answer for {}: it reads a number from -1 to 1",
            arg(args, 0).to_text()
        ));
    }
    real(make(x), name)
}

fn cot(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let tangent = float_of(arg(args, 0))?.tan();
    if tangent == 0.0 {
        return Err(format!(
            "Cot has no answer for {}: its tangent is zero",
            arg(args, 0).to_text()
        ));
    }
    real(1.0 / tangent, "Cot")
}

/// `Atan2(x, y)`: the angle of the point, x first.
fn atan2(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() || arg(args, 1).is_null() {
        return Ok(Value::Null);
    }
    let (x, y) = (float_of(arg(args, 0))?, float_of(arg(args, 1))?);
    if x == 0.0 && y == 0.0 {
        return Err("Atan2 has no answer for 0, 0: the point at the origin has no angle".to_owned());
    }
    real(y.atan2(x), "Atan2")
}

fn dec2hex(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let number = needs_number(arg(args, 0))?;
    let Some(n) = number
        .to_u128()
        .filter(|_| number.fract().is_zero() && !number.is_sign_negative())
    else {
        return Err(format!(
            "Dec2Hex reads a whole number that is not negative, not {number}"
        ));
    };
    let places = match args.get(1) {
        Some(p) if !p.is_null() => whole(p, "the places")?,
        _ => 0,
    };
    let hex = format!("{n:X}");
    if places > 0 && hex.len() > places {
        return Err(format!("Dec2Hex({number}) does not fit in {places} places"));
    }
    text_of(format!("{hex:0>places$}"))
}

fn hex2dec(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let text = arg(args, 0).to_text();
    let digits = text.trim();
    if digits.is_empty() || digits.len() > 24 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "Hex2Dec reads hexadecimal text (0-9 and A-F, at most 24 of them), not '{text}'"
        ));
    }
    u128::from_str_radix(digits, 16)
        .ok()
        .and_then(Decimal::from_u128)
        .map(Value::number)
        .ok_or_else(|| "the answer is too large a number".to_owned())
}

/// The values given: a list's items, or the values themselves.
fn given(args: &[Value]) -> Vec<&Value> {
    let mut out = Vec::new();
    for a in args {
        match a {
            Value::List(items) => out.extend(items.iter()),
            other => out.push(other),
        }
    }
    out
}

/// `StdevP`, `VarP`: of the whole set. One blank among the values makes it blank.
fn spread(args: &[Value], name: &str, root: bool) -> Result<Value, String> {
    let values = given(args);
    if values.is_empty() || values.iter().any(|v| v.is_null()) {
        return Ok(Value::Null);
    }
    let mut numbers = Vec::with_capacity(values.len());
    for v in values {
        let n = number_of(v).ok_or_else(|| format!("{name} reads numbers, not '{}'", v.to_text()))?;
        numbers.push(n.to_f64().unwrap_or(0.0));
    }
    #[allow(clippy::cast_precision_loss)] // a list is at most 100,000 items
    let count = numbers.len() as f64;
    let mean = numbers.iter().sum::<f64>() / count;
    let variance = numbers.iter().map(|n| (n - mean) * (n - mean)).sum::<f64>() / count;
    real(if root { variance.sqrt() } else { variance }, name)
}

/// `Count`: how many are numbers. `CountA`: how many are not blank.
fn count_of(args: &[Value], numbers_only: bool) -> Result<Value, String> {
    let count = given(args)
        .into_iter()
        .filter(|v| {
            if numbers_only {
                matches!(v, Value::Number(_))
            } else {
                !v.is_null()
            }
        })
        .count();
    Ok(Value::number(Decimal::from(count)))
}

fn time_of(value: &Value) -> Result<Option<chrono::DateTime<Utc>>, String> {
    match value {
        Value::Null => Ok(None),
        Value::Time(t) => Ok(Some(*t)),
        Value::Text(t) => parse_iso_time(t.trim())
            .or_else(|| {
                chrono::NaiveDate::parse_from_str(t.trim(), "%Y-%m-%d")
                    .ok()
                    .and_then(|d| d.and_hms_opt(0, 0, 0))
                    .map(|at| Utc.from_utc_datetime(&at))
            })
            .map(Some)
            .ok_or_else(|| format!("{} is not a date", value.describe())),
        other => Err(format!("{} is not a date", other.describe())),
    }
}

/// `EDate(date, months)`: that many months on, the day kept where the month has it.
fn edate(args: &[Value]) -> Result<Value, String> {
    let Some(time) = time_of(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    if arg(args, 1).is_null() {
        return Ok(Value::Null);
    }
    let n = needs_number(arg(args, 1))?
        .trunc()
        .to_i64()
        .ok_or("too many months")?;
    let by = Months::new(u32::try_from(n.unsigned_abs()).map_err(|_| "too many months")?);
    let moved = if n >= 0 {
        time.checked_add_months(by)
    } else {
        time.checked_sub_months(by)
    };
    moved
        .map(Value::Time)
        .ok_or_else(|| "that date is out of range".to_owned())
}

/// `Date(year, month, day)`, at midnight.
fn date(args: &[Value]) -> Result<Value, String> {
    if args.iter().any(Value::is_null) {
        return Ok(Value::Null);
    }
    let part = |i: usize| needs_number(arg(args, i)).map(|n| n.trunc().to_i64().unwrap_or(0));
    let (y, m, d) = (part(0)?, part(1)?, part(2)?);
    i32::try_from(y)
        .ok()
        .zip(u32::try_from(m).ok())
        .zip(u32::try_from(d).ok())
        .and_then(|((y, m), d)| chrono::NaiveDate::from_ymd_opt(y, m, d))
        .and_then(|day| day.and_hms_opt(0, 0, 0))
        .map(|at| Value::Time(Utc.from_utc_datetime(&at)))
        .ok_or_else(|| format!("there is no date {y}-{m}-{d}"))
}

fn time_text(hour: u32, minute: u32, second: u32, milli: u32) -> Result<Value, String> {
    if hour > 23 || minute > 59 || second > 59 || milli > 999 {
        return Err(format!(
            "there is no time {hour}:{minute:02}:{second:02}.{milli:03}"
        ));
    }
    text_of(format!("{hour:02}:{minute:02}:{second:02}.{milli:03}"))
}

/// `Time(hour, minute, second, thousandths)`: a time of day, written `15:42:10.000`.
fn time(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() || arg(args, 1).is_null() {
        return Ok(Value::Null);
    }
    let part = |i: usize| -> Result<u32, String> {
        match args.get(i) {
            Some(v) if !v.is_null() => Ok(u32::try_from(whole(v, "a part of the time")?).unwrap_or(u32::MAX)),
            _ => Ok(0),
        }
    };
    time_text(part(0)?, part(1)?, part(2)?, part(3)?)
}

/// `TimeValue(text)`: `15:42`, `15:42:10`, `15:42:10.250` or `3:42 PM` as a time of day.
fn time_value(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    if let Value::Time(t) = arg(args, 0) {
        return time_text(t.hour(), t.minute(), t.second(), t.timestamp_subsec_millis());
    }
    let text = arg(args, 0).to_text();
    let refuse = || {
        let shown: String = text.chars().take(60).collect();
        format!("TimeValue reads a time such as 15:42, 15:42:10 or 3:42 PM, not '{shown}'")
    };
    let lower = text.trim().to_lowercase();
    let (clock, half) = match lower.strip_suffix("am").or_else(|| lower.strip_suffix("pm")) {
        Some(rest) => (rest.trim(), Some(lower.ends_with("pm"))),
        None => (lower.as_str(), None),
    };
    // The parts of a second, when they are written: one to three digits after a point.
    let (clock, milli) = match clock.split_once('.') {
        Some((clock, parts))
            if (1..=3).contains(&parts.len()) && parts.bytes().all(|b| b.is_ascii_digit()) =>
        {
            let thousandths = format!("{parts:0<3}").parse().map_err(|_| refuse())?;
            (clock, thousandths)
        }
        Some(_) => return Err(refuse()),
        None => (clock, 0),
    };
    let mut parts = clock.split(':');
    let mut next = |needed: bool| -> Result<u32, String> {
        match parts.next() {
            Some(p) if !p.is_empty() && p.len() <= 2 && p.bytes().all(|b| b.is_ascii_digit()) => {
                p.parse().map_err(|_| refuse())
            }
            None if !needed => Ok(0),
            _ => Err(refuse()),
        }
    };
    let (mut hour, minute, second) = (next(true)?, next(true)?, next(false)?);
    if parts.next().is_some() {
        return Err(refuse());
    }
    if let Some(pm) = half {
        if !(1..=12).contains(&hour) {
            return Err(refuse());
        }
        hour = hour % 12 + if pm { 12 } else { 0 };
    }
    time_text(hour, minute, second, milli).map_err(|_| refuse())
}

// ---------------------------------------------------------------------------------------------- tables

/// `Table(record, ...)`: the records as rows; a table given is set out row by row; a blank adds none.
fn table(args: &[Value]) -> Result<Value, String> {
    Ok(Value::list(
        given(args)
            .into_iter()
            .filter(|v| !v.is_null())
            .cloned()
            .collect(),
    ))
}

fn column<'v>(row: &'v Value, name: &str) -> &'v Value {
    match row {
        Value::Record(fields) => fields.get(name).unwrap_or(&Value::Null),
        other => other,
    }
}

fn same(a: &Value, b: &Value) -> bool {
    compare(a, b).is_ok_and(Ordering::is_eq) || (a.is_null() && b.is_null())
}

/// `GroupBy(rows, "column")`, `GroupBy(rows, "column", "Rows")`: a row for each different value, its rows under it.
fn group_by(args: &[Value]) -> Result<Value, String> {
    if arg(args, 1).is_null() {
        return Err("GroupBy needs the name of the column to group by".to_owned());
    }
    let name = joinable(arg(args, 1));
    let under = if arg(args, 2).is_null() {
        "Rows".to_owned()
    } else {
        joinable(arg(args, 2))
    };
    let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
    for row in items(arg(args, 0)) {
        let key = column(row, &name);
        match groups.iter_mut().find(|(seen, _)| same(seen, key)) {
            Some((_, rows)) => rows.push(row.clone()),
            None => groups.push((key.clone(), vec![row.clone()])),
        }
    }
    Ok(Value::list(
        groups
            .into_iter()
            .map(|(key, rows)| {
                let mut fields = Record::new();
                fields.insert(name.clone(), key);
                fields.insert(under.clone(), Value::list(rows));
                Value::record(fields)
            })
            .collect(),
    ))
}

/// `Ungroup(groups, "Rows")`: GroupBy undone - each row under the column, with its group's other columns.
fn ungroup(args: &[Value]) -> Result<Value, String> {
    if arg(args, 1).is_null() {
        return Err("Ungroup needs the name of the column the rows are under".to_owned());
    }
    let under = joinable(arg(args, 1));
    let mut out = Vec::new();
    for group in items(arg(args, 0)) {
        let Value::Record(fields) = group else {
            out.push(group.clone());
            continue;
        };
        for row in items(fields.get(&under).unwrap_or(&Value::Null)) {
            let mut flat: Record = fields
                .iter()
                .filter(|(k, _)| **k != under)
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            match row {
                Value::Record(inner) => flat.extend(inner.iter().map(|(k, v)| (k.clone(), v.clone()))),
                other => {
                    flat.insert("Value".to_owned(), other.clone());
                }
            }
            out.push(Value::record(flat));
        }
    }
    Ok(Value::list(out))
}

/// `SortByColumns(rows, "column" [, "asc" | "desc"] ...)`: by the first column named, then the next.
fn sort_by_columns(args: &[Value]) -> Result<Value, String> {
    let mut columns: Vec<(String, bool)> = Vec::new();
    let mut ordered = true;
    for given in args.iter().skip(1) {
        let text = joinable(given);
        let lower = text.to_lowercase();
        if matches!(lower.as_str(), "asc" | "ascending" | "desc" | "descending") && !ordered {
            if let Some(last) = columns.last_mut() {
                last.1 = lower.starts_with("desc");
            }
            ordered = true;
            continue;
        }
        if text.is_empty() {
            return Err("SortByColumns needs the name of each column to order by".to_owned());
        }
        columns.push((text, false));
        ordered = false;
    }
    let mut rows: Vec<Value> = items(arg(args, 0)).to_vec();
    let mut trouble = None;
    rows.sort_by(|left, right| {
        for (name, descending) in &columns {
            let (a, b) = (column(left, name), column(right, name));
            // Blanks last, whichever way the column is ordered.
            match (a.is_null(), b.is_null()) {
                (true, true) => continue,
                (true, false) => return Ordering::Greater,
                (false, true) => return Ordering::Less,
                (false, false) => {}
            }
            let compared = compare(a, b).unwrap_or_else(|e| {
                trouble.get_or_insert(e);
                Ordering::Equal
            });
            if compared != Ordering::Equal {
                return if *descending { compared.reverse() } else { compared };
            }
        }
        Ordering::Equal
    });
    trouble.map_or(Ok(Value::list(rows)), Err)
}

/// `Search(rows, text, "column" ...)`: the rows where one of the columns holds the text, in any case.
fn search(args: &[Value]) -> Result<Value, String> {
    let needle = joinable(arg(args, 1)).to_lowercase();
    let rows = items(arg(args, 0));
    if needle.is_empty() {
        return Ok(Value::list(rows.to_vec()));
    }
    let columns: Vec<String> = args
        .iter()
        .skip(2)
        .filter(|c| !c.is_null())
        .map(joinable)
        .collect();
    Ok(Value::list(
        rows.iter()
            .filter(|row| {
                matches!(row, Value::Record(_))
                    && columns.iter().any(|name| {
                        let value = column(row, name);
                        !value.is_null() && value.to_text().to_lowercase().contains(&needle)
                    })
            })
            .cloned()
            .collect(),
    ))
}

/// `Shuffle(rows)`: the same rows in an order nobody chose.
fn shuffle(args: &[Value]) -> Result<Value, String> {
    let mut rows: Vec<Value> = items(arg(args, 0)).to_vec();
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    // Each step's choice from a hash of the moment and the step: nothing to guess a next order from.
    for i in (1..rows.len()).rev() {
        let digest = Sha256::digest(format!("{seed}/{i}").as_bytes());
        let mut eight = [0u8; 8];
        for (to, from) in eight.iter_mut().zip(digest.iter()) {
            *to = *from;
        }
        let j = usize::try_from(u64::from_be_bytes(eight) % (u64::try_from(i).unwrap_or(u64::MAX) + 1))
            .unwrap_or(0);
        rows.swap(i, j);
    }
    Ok(Value::list(rows))
}
