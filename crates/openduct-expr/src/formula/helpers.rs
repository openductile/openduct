// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What OpenDuct adds to its CEL so a formula answers there as it does everywhere: the rules of a formula's own
//! operators (a blank adds nothing to text, and makes a sum blank; `=` never holds between values of two kinds; a
//! row's field, or the name outside the row) and the functions CEL has not (`Mid`, `Proper`, `Coalesce`).
//!
//! Each is a function of the name `fx_<name>`, reached only through a formula: [`super::to_cel`] writes the calls.
//! Every text one makes is at most [`MAX_TEXT`] long and every list at most [`MAX_LIST`] items.

use std::cmp::Ordering;

use cel::extractors::Arguments;
use cel::{Context, ExecutionError, FunctionContext};
use openduct_value::{Record, Value, parse_iso_time, parse_number};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};

use crate::convert;

/// The longest text a helper makes, in bytes.
pub(crate) const MAX_TEXT: usize = 1024 * 1024;
/// The longest list a helper makes.
pub(crate) const MAX_LIST: usize = 100_000;

pub(super) type Run = fn(&[Value]) -> Result<Value, String>;

/// A function a formula may call by name.
pub(crate) struct Helper {
    /// As a formula names it, in lower case.
    pub name: &'static str,
    /// As CEL names it.
    pub cel: &'static str,
    pub least: usize,
    pub most: usize,
    run: Run,
}

pub(super) const ANY: usize = 64;

/// What the translator's own writing needs: the operators' rules.
const INNER: &[(&str, Run)] = &[
    ("fx_field", field),
    ("fx_path", path),
    ("fx_index", index),
    ("fx_true", truth),
    ("fx_list", list),
    ("fx_sum", sum),
    ("fx_avg", avg),
    ("fx_count", count),
    ("fx_add", |a| folded(a, '+')),
    ("fx_subtract", |a| arithmetic(a, '-')),
    ("fx_multiply", |a| folded(a, '*')),
    ("fx_divide", |a| arithmetic(a, '/')),
    ("fx_remainder", |a| arithmetic(a, '%')),
    ("fx_equal", |a| Ok(Value::Bool(equal(arg(a, 0), arg(a, 1))))),
    ("fx_less", less),
    ("fx_join", |a| text_of(a.iter().map(joinable).collect())),
    ("fx_in", within),
    ("fx_sort_by", super::more::sort_by),
    ("fx_missing", super::more::missing),
    ("fx_join_all", join_all),
    ("fx_record", super::tables::record),
    ("fx_rows", super::tables::rows),
    ("fx_with_column", super::tables::with_column),
];

/// The functions a formula calls by name.
const HELPERS: &[Helper] = &[
    h("trim", "fx_trim", 1, 1, |a| {
        on_text(a, |t| t.split_whitespace().collect::<Vec<_>>().join(" "))
    }),
    // The spaces at its ends only: those inside stay as they are.
    h("trimends", "fx_trimends", 1, 1, |a| {
        on_text(a, |t| t.trim().to_owned())
    }),
    h("lower", "fx_lower", 1, 1, |a| on_text(a, |t| t.to_lowercase())),
    h("upper", "fx_upper", 1, 1, |a| on_text(a, |t| t.to_uppercase())),
    h("proper", "fx_proper", 1, 1, |a| on_text(a, proper)),
    h("length", "fx_length", 1, 1, length),
    h("left", "fx_left", 2, 2, |a| part(a, Part::Left)),
    h("right", "fx_right", 2, 2, |a| part(a, Part::Right)),
    h("mid", "fx_mid", 2, 3, |a| part(a, Part::Mid)),
    h("substitute", "fx_substitute", 3, 3, substitute),
    h("rept", "fx_rept", 2, 2, rept),
    h("concat", "fx_concat", 1, ANY, concat),
    h("coalesce", "fx_coalesce", 1, ANY, |a| {
        Ok(a.iter().find(|v| !blank(v)).cloned().unwrap_or(Value::Null))
    }),
    h("isblank", "fx_isblank", 1, 1, |a| {
        Ok(Value::Bool(blank(arg(a, 0))))
    }),
    h("is_empty", "fx_is_empty", 1, 1, |a| {
        Ok(Value::Bool(empty(arg(a, 0))))
    }),
    h("blank", "fx_blank", 0, 0, |_| Ok(Value::Null)),
    h("value", "fx_value", 1, 2, |a| {
        // With a style, the number as a document writes it (`openduct_value::written`).
        if a.len() > 1 {
            return match arg(a, 0) {
                Value::Null => Ok(Value::Null),
                Value::Text(t) if t.trim().is_empty() => Ok(Value::Null),
                other => openduct_value::written::read_number(&other.to_text(), &joinable(arg(a, 1)))
                    .map(Value::number),
            };
        }
        Ok(match arg(a, 0) {
            // A time as a number is its seconds since 1970, as clocks count.
            Value::Time(t) => Value::number(Decimal::from(t.timestamp())),
            other => number_of(other).map_or(Value::Null, Value::number),
        })
    }),
    h("round", "fx_round", 1, 2, |a| {
        rounded(a, RoundingStrategy::MidpointAwayFromZero)
    }),
    h("roundup", "fx_roundup", 1, 2, |a| {
        rounded(a, RoundingStrategy::AwayFromZero)
    }),
    h("rounddown", "fx_rounddown", 1, 2, |a| {
        rounded(a, RoundingStrategy::ToZero)
    }),
    h("trunc", "fx_trunc", 1, 2, |a| {
        rounded(a, RoundingStrategy::ToZero)
    }),
    h("int", "fx_int", 1, 1, |a| on_number(a, |n| Some(n.floor()))),
    h("abs", "fx_abs", 1, 1, |a| on_number(a, |n| Some(n.abs()))),
    h("sign", "fx_sign", 1, 1, |a| {
        on_number(a, |n| {
            Some(Decimal::from(
                i8::from(n.is_sign_positive() && !n.is_zero())
                    - i8::from(n.is_sign_negative() && !n.is_zero()),
            ))
        })
    }),
    h("mod", "fx_mod", 2, 2, modulo),
    h("min", "fx_min", 1, ANY, |a| extreme(a, Ordering::Less)),
    h("max", "fx_max", 1, ANY, |a| extreme(a, Ordering::Greater)),
    h("sum", "fx_sum", 1, ANY, sum),
    h("avg", "fx_avg", 1, ANY, avg),
    h("count_rows", "fx_count", 1, 1, count),
    h("split", "fx_split", 2, 2, split),
    h("startswith", "fx_startswith", 2, 2, |a| starts_or_ends(a, true)),
    h("endswith", "fx_endswith", 2, 2, |a| starts_or_ends(a, false)),
    h("first", "fx_first", 1, 1, |a| {
        Ok(items(arg(a, 0)).first().cloned().unwrap_or(Value::Null))
    }),
    h("last", "fx_last", 1, 1, |a| {
        Ok(items(arg(a, 0)).last().cloned().unwrap_or(Value::Null))
    }),
    h("firstn", "fx_firstn", 2, 2, |a| ends(a, true)),
    h("lastn", "fx_lastn", 2, 2, |a| ends(a, false)),
    h("index", "fx_nth", 2, 2, nth),
    h("flatten", "fx_flatten", 1, 1, flatten),
    h("distinct", "fx_distinct", 1, 1, distinct),
    h("sequence", "fx_sequence", 1, 3, sequence),
    h("istext", "fx_istext", 1, 1, |a| {
        Ok(Value::Bool(matches!(arg(a, 0), Value::Text(_))))
    }),
    h("isnumeric", "fx_isnumeric", 1, 1, |a| {
        Ok(Value::Bool(number_of(arg(a, 0)).is_some()))
    }),
    h("isrecord", "fx_isrecord", 1, 1, |a| {
        Ok(Value::Bool(matches!(arg(a, 0), Value::Record(_))))
    }),
    h("istable", "fx_istable", 1, 1, |a| {
        Ok(Value::Bool(matches!(arg(a, 0), Value::List(_))))
    }),
];

pub(super) const fn h(name: &'static str, cel: &'static str, least: usize, most: usize, run: Run) -> Helper {
    Helper {
        name,
        cel,
        least,
        most,
        run,
    }
}

fn all() -> impl Iterator<Item = &'static Helper> {
    HELPERS
        .iter()
        .chain(super::more::MORE.iter())
        .chain(super::both::BOTH.iter())
        .chain(super::shared::SHARED.iter())
        .chain(super::xml::XML.iter())
        .chain(super::crypto::CRYPTO.iter())
        .chain(super::tables::TABLES.iter())
        .chain(super::layout::LAYOUT.iter())
}

/// The helper a formula's function (in lower case, by its usual name) is.
pub(crate) fn named(name: &str) -> Option<&'static Helper> {
    all().find(|h| h.name == name)
}

/// Every function a formula may call by name, as it is written in lower case.
pub fn names() -> impl Iterator<Item = &'static str> {
    all().map(|h| h.name)
}

/// Whether CEL has a function of this name from here.
pub(crate) fn exists(name: &str) -> bool {
    INNER.iter().any(|(n, _)| *n == name) || all().any(|h| h.cel == name)
}

/// Adds them to a root context.
pub(crate) fn add(ctx: &mut Context<'_, '_>) -> Result<(), cel::DeclarationError> {
    let all = INNER
        .iter()
        .map(|(name, run)| (*name, *run))
        .chain(all().map(|h| (h.cel, h.run)));
    let mut added = std::collections::BTreeSet::new();
    for (name, run) in all {
        // `fx_sum`, `fx_avg` and `fx_count` are both an operator's and a function's: once is enough.
        if !added.insert(name) {
            continue;
        }
        ctx.add_function(
            name,
            move |ftx: &FunctionContext, Arguments(args): Arguments| -> Result<cel::Value, ExecutionError> {
                if let Some(answer) = at_once(name, &args) {
                    return Ok(answer);
                }
                let mut given = Vec::with_capacity(args.len());
                for a in args.iter() {
                    given.push(convert::from_cel(a.clone()).map_err(|e| ftx.error(e))?);
                }
                run(&given).map(|v| convert::to_cel(&v)).map_err(|e| ftx.error(e))
            },
        )?;
    }
    Ok(())
}

/// What the rules a formula uses for every row answer without the row being made a message's value and back: a
/// field of a record is the field as CEL holds it, a list is itself, true is true. Each answers exactly as its rule
/// below does; anything else is left to the rule.
fn at_once(name: &str, args: &[cel::Value]) -> Option<cel::Value> {
    use cel::Value as Cel;
    use cel::objects::Key;
    /// Whether a value is plainly a record, or plainly not one; `None` for what only its rule can tell.
    fn plain(value: &Cel) -> Option<&'static str> {
        match value {
            Cel::Map(_) => Some("record"),
            Cel::Null => Some("null"),
            Cel::List(_) => Some("list"),
            Cel::Bool(_)
            | Cel::Int(_)
            | Cel::UInt(_)
            | Cel::Float(_)
            | Cel::String(_)
            | Cel::Timestamp(_) => Some("other"),
            _ => None,
        }
    }
    match (name, args) {
        ("fx_field", [Cel::Map(record), Cel::String(field), otherwise]) => Some(
            record
                .map
                .get(&Key::String(std::sync::Arc::clone(field)))
                .cloned()
                .unwrap_or_else(|| otherwise.clone()),
        ),
        ("fx_list", [list @ Cel::List(_)]) => Some(list.clone()),
        ("fx_true", [truth @ Cel::Bool(_)]) => Some(truth.clone()),
        ("fx_isrecord", [value]) => plain(value).map(|kind| Cel::Bool(kind == "record")),
        ("fx_istable", [value]) => plain(value).map(|kind| Cel::Bool(kind == "list")),
        ("fx_is_null", [value]) => plain(value).map(|kind| Cel::Bool(kind == "null")),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------- the rules

pub(super) fn arg(args: &[Value], at: usize) -> &Value {
    args.get(at).unwrap_or(&Value::Null)
}

pub(super) fn text_of(text: String) -> Result<Value, String> {
    if text.len() > MAX_TEXT {
        return Err(format!("a text of {} bytes: at most {MAX_TEXT}", text.len()));
    }
    Ok(Value::text(text))
}

pub(super) fn list_of(items: Vec<Value>) -> Result<Value, String> {
    if items.len() > MAX_LIST {
        return Err(format!("a list of {} items: at most {MAX_LIST}", items.len()));
    }
    Ok(Value::list(items))
}

/// A value as `&` joins it, and as text with `{{ }}` in it holds it; what is missing adds nothing.
pub fn joinable(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        other => other.to_text(),
    }
}

fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Text(t) => t.is_empty(),
        _ => false,
    }
}

fn empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Text(t) => t.is_empty(),
        Value::List(l) => l.is_empty(),
        Value::Record(r) => r.is_empty(),
        _ => false,
    }
}

pub(super) fn number_of(value: &Value) -> Option<Decimal> {
    match value {
        Value::Number(n) => Some(*n),
        Value::Text(t) => parse_number(t),
        _ => None,
    }
}

pub(super) fn needs_number(value: &Value) -> Result<Decimal, String> {
    number_of(value).ok_or_else(|| format!("{} is not a number", value.describe()))
}

pub(super) fn whole(value: &Value, what: &str) -> Result<usize, String> {
    needs_number(value)?
        .trunc()
        .to_usize()
        .ok_or_else(|| format!("{what} is a whole number that is not negative"))
}

pub(super) fn items(value: &Value) -> &[Value] {
    match value {
        Value::List(l) => l.as_slice(),
        _ => &[],
    }
}

/// `==`: values of different kinds are never equal (`3 = "3"` is false); records compare field by field.
pub(super) fn equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(a), Value::Bool(b)) => a == b,
        (Value::Number(a), Value::Number(b)) => a == b,
        (Value::BigNumber(a), Value::BigNumber(b)) | (Value::Text(a), Value::Text(b)) => a == b,
        (Value::Time(a), Value::Time(b)) => a == b,
        (Value::List(a), Value::List(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| equal(x, y))
        }
        (Value::Record(a), Value::Record(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| equal(v, w)))
        }
        _ => false,
    }
}

/// The ordering `<` uses: numbers by value (text holding a number counts as one), text alphabetically, times by
/// time.
pub(super) fn compare(left: &Value, right: &Value) -> Result<Ordering, String> {
    match (left, right) {
        (Value::Text(a), Value::Text(b)) => match (parse_number(a), parse_number(b)) {
            (Some(x), Some(y)) => Ok(x.cmp(&y)),
            _ => Ok(a.cmp(b)),
        },
        (Value::Time(a), Value::Time(b)) => Ok(a.cmp(b)),
        (Value::Time(a), Value::Text(b)) => parse_iso_time(b)
            .map(|b| a.cmp(&b))
            .ok_or_else(|| format!("{} is not a time", right.describe())),
        (Value::Text(a), Value::Time(b)) => parse_iso_time(a)
            .map(|a| a.cmp(b))
            .ok_or_else(|| format!("{} is not a time", left.describe())),
        (Value::Bool(a), Value::Bool(b)) => Ok(a.cmp(b)),
        _ => match (number_of(left), number_of(right)) {
            (Some(a), Some(b)) => Ok(a.cmp(&b)),
            _ => Err(format!(
                "{} and {} cannot be put in order",
                left.describe(),
                right.describe()
            )),
        },
    }
}

fn field(args: &[Value]) -> Result<Value, String> {
    let name = joinable(arg(args, 1));
    Ok(match arg(args, 0) {
        Value::Record(fields) => fields.get(&name).cloned().unwrap_or_else(|| arg(args, 2).clone()),
        _ => arg(args, 2).clone(),
    })
}

/// A path read from a value, a name after a name: blank from where a name is not there.
fn path(args: &[Value]) -> Result<Value, String> {
    let mut at = arg(args, 0);
    for name in items(arg(args, 1)) {
        at = match at {
            Value::Record(fields) => match fields.get(&joinable(name)) {
                Some(next) => next,
                None => return Ok(Value::Null),
            },
            _ => return Ok(Value::Null),
        };
    }
    Ok(at.clone())
}

fn index(args: &[Value]) -> Result<Value, String> {
    Ok(match (arg(args, 0), arg(args, 1)) {
        (Value::List(items), Value::Number(n)) => {
            if !n.fract().is_zero() {
                return Err(format!("a list is indexed by a whole number, not {n}"));
            }
            let length = i64::try_from(items.len()).unwrap_or(i64::MAX);
            let Some(i) = n.to_i64() else {
                return Ok(Value::Null);
            };
            let i = if i < 0 { length + i } else { i };
            usize::try_from(i)
                .ok()
                .and_then(|i| items.get(i))
                .cloned()
                .unwrap_or(Value::Null)
        }
        (Value::Record(fields), Value::Text(name)) => {
            fields.get(name.as_ref()).cloned().unwrap_or(Value::Null)
        }
        _ => Value::Null,
    })
}

fn truth(args: &[Value]) -> Result<Value, String> {
    match arg(args, 0) {
        Value::Bool(b) => Ok(Value::Bool(*b)),
        Value::Null => Ok(Value::Bool(false)),
        Value::Text(t) if t.eq_ignore_ascii_case("true") => Ok(Value::Bool(true)),
        Value::Text(t) if t.eq_ignore_ascii_case("false") => Ok(Value::Bool(false)),
        other => Err(format!("{} is not true or false", other.describe())),
    }
}

fn list(args: &[Value]) -> Result<Value, String> {
    match arg(args, 0) {
        Value::List(_) => Ok(arg(args, 0).clone()),
        Value::Null => Ok(Value::list(Vec::new())),
        // A record gone through is its fields' names, one after the other.
        Value::Record(fields) => Ok(Value::list(
            fields.keys().map(|k| Value::text(k.as_str())).collect(),
        )),
        other => Err(format!("{} is not a list", other.describe())),
    }
}

/// The numbers given: a list's items, or the values themselves; blanks are passed over.
fn numbers(args: &[Value]) -> Result<Vec<Decimal>, String> {
    let given: &[Value] = match args {
        [Value::List(items)] => items.as_slice(),
        [Value::Null] => &[],
        other => other,
    };
    given.iter().filter(|v| !v.is_null()).map(needs_number).collect()
}

fn sum(args: &[Value]) -> Result<Value, String> {
    let mut total = Decimal::ZERO;
    for n in numbers(args)? {
        total = total.checked_add(n).ok_or("the answer is too large a number")?;
    }
    Ok(Value::number(total))
}

fn avg(args: &[Value]) -> Result<Value, String> {
    let all = numbers(args)?;
    if all.is_empty() {
        return Ok(Value::Null);
    }
    let Value::Number(total) = sum(args)? else {
        return Ok(Value::Null);
    };
    Ok(total
        .checked_div(Decimal::from(all.len()))
        .map_or(Value::Null, Value::number))
}

fn count(args: &[Value]) -> Result<Value, String> {
    Ok(Value::number(Decimal::from(items(arg(args, 0)).len())))
}

/// A run of one sign, worked out left to right: `a + b + c`.
fn folded(args: &[Value], op: char) -> Result<Value, String> {
    let mut values = args.iter();
    let mut so_far = values.next().cloned().unwrap_or(Value::Null);
    for next in values {
        so_far = arithmetic(&[so_far, next.clone()], op)?;
    }
    Ok(so_far)
}

fn arithmetic(args: &[Value], op: char) -> Result<Value, String> {
    let (l, r) = (arg(args, 0), arg(args, 1));
    if l.is_null() || r.is_null() {
        return Ok(Value::Null);
    }
    // Two lists added are one list: the first's items, then the second's.
    if let (Value::List(first), Value::List(second), '+') = (l, r, op) {
        return list_of(first.iter().chain(second.iter()).cloned().collect());
    }
    let (a, b) = (needs_number(l)?, needs_number(r)?);
    let answer = match op {
        '+' => a.checked_add(b),
        '-' => a.checked_sub(b),
        '*' => a.checked_mul(b),
        _ if b.is_zero() => return Err("a number cannot be divided by zero".to_owned()),
        '/' => a.checked_div(b),
        _ => a.checked_rem(b),
    };
    answer
        .map(Value::number)
        .ok_or_else(|| "the answer is too large a number".to_owned())
}

/// `a < b`, or `a <= b` when the third value is true. A blank is less than nothing, and nothing is less than it.
fn less(args: &[Value]) -> Result<Value, String> {
    let (l, r) = (arg(args, 0), arg(args, 1));
    if l.is_null() || r.is_null() {
        return Ok(Value::Bool(false));
    }
    let or_equal = matches!(arg(args, 2), Value::Bool(true));
    let ordering = compare(l, r)?;
    Ok(Value::Bool(ordering.is_lt() || (or_equal && ordering.is_eq())))
}

/// `a in b`: among a list's items, or inside a text - whatever the letters' case, unless the third value is true.
fn within(args: &[Value]) -> Result<Value, String> {
    let (l, r) = (arg(args, 0), arg(args, 1));
    let exact = matches!(arg(args, 2), Value::Bool(true));
    let fold = |v: &Value| {
        if exact {
            v.to_text()
        } else {
            v.to_text().to_lowercase()
        }
    };
    Ok(Value::Bool(match r {
        Value::List(items) => items.iter().any(|item| match (l, item) {
            (Value::Text(_), Value::Text(_)) => fold(l) == fold(item),
            _ => equal(l, item),
        }),
        Value::Text(_) if !l.is_null() => fold(r).contains(&fold(l)),
        // Among a record's fields, by name.
        Value::Record(fields) if !l.is_null() => fields.keys().any(|k| {
            if exact {
                *k == l.to_text()
            } else {
                k.to_lowercase() == fold(l)
            }
        }),
        _ => false,
    }))
}

/// A list's items as one text, with the second value between them; a blank item adds nothing.
fn join_all(args: &[Value]) -> Result<Value, String> {
    let between = joinable(arg(args, 1));
    let parts: Vec<String> = items(arg(args, 0))
        .iter()
        .filter(|v| !v.is_null())
        .map(joinable)
        .collect();
    text_of(parts.join(&between))
}

// ---------------------------------------------------------------------------------------------- functions

pub(super) fn on_text(args: &[Value], make: impl Fn(&str) -> String) -> Result<Value, String> {
    match arg(args, 0) {
        Value::Null => Ok(Value::Null),
        other => text_of(make(&other.to_text())),
    }
}

fn on_number(args: &[Value], make: impl Fn(Decimal) -> Option<Decimal>) -> Result<Value, String> {
    match arg(args, 0) {
        Value::Null => Ok(Value::Null),
        other => make(needs_number(other)?)
            .map(Value::number)
            .ok_or_else(|| "the answer is too large a number".to_owned()),
    }
}

/// The first letter of each word a capital, the rest small.
fn proper(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut start = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

fn length(args: &[Value]) -> Result<Value, String> {
    Ok(match arg(args, 0) {
        Value::Null => Value::number(Decimal::ZERO),
        Value::List(l) => Value::number(Decimal::from(l.len())),
        other => Value::number(Decimal::from(other.to_text().chars().count())),
    })
}

enum Part {
    Left,
    Right,
    Mid,
}

/// `Left(text, n)`, `Right(text, n)`, `Mid(text, from, n)`: characters, counted from 1.
fn part(args: &[Value], which: Part) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let chars: Vec<char> = arg(args, 0).to_text().chars().collect();
    let taken: String = match which {
        Part::Left => chars
            .iter()
            .take(whole(arg(args, 1), "how many characters")?)
            .collect(),
        Part::Right => {
            let n = whole(arg(args, 1), "how many characters")?;
            chars.iter().skip(chars.len().saturating_sub(n)).collect()
        }
        Part::Mid => {
            let from = whole(arg(args, 1), "where to start")?.max(1) - 1;
            let n = match args.get(2) {
                Some(n) if !n.is_null() => whole(n, "how many characters")?,
                _ => chars.len(),
            };
            chars.iter().skip(from).take(n).collect()
        }
    };
    text_of(taken)
}

fn substitute(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let (text, old, new) = (
        arg(args, 0).to_text(),
        joinable(arg(args, 1)),
        joinable(arg(args, 2)),
    );
    if old.is_empty() {
        return text_of(text);
    }
    // How long it would be is known before it is made.
    let times = text.matches(&old).count();
    let length = text.len() + times * new.len().saturating_sub(old.len());
    if length > MAX_TEXT {
        return Err(format!("a text of {length} bytes: at most {MAX_TEXT}"));
    }
    text_of(text.replace(&old, &new))
}

fn rept(args: &[Value]) -> Result<Value, String> {
    let (text, times) = (joinable(arg(args, 0)), whole(arg(args, 1), "how many times")?);
    if text.len().saturating_mul(times) > MAX_TEXT {
        return Err(format!(
            "a text of {} bytes: at most {MAX_TEXT}",
            text.len().saturating_mul(times)
        ));
    }
    text_of(text.repeat(times))
}

fn concat(args: &[Value]) -> Result<Value, String> {
    let mut out = String::new();
    for a in args {
        match a {
            Value::List(items) => items.iter().for_each(|i| out.push_str(&joinable(i))),
            other => out.push_str(&joinable(other)),
        }
        if out.len() > MAX_TEXT {
            return Err(format!("a text of more than {MAX_TEXT} bytes"));
        }
    }
    text_of(out)
}

fn rounded(args: &[Value], how: RoundingStrategy) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::Null);
    }
    let places = match args.get(1) {
        Some(p) if !p.is_null() => u32::try_from(whole(p, "the decimal places")?)
            .unwrap_or(28)
            .min(28),
        _ => 0,
    };
    Ok(Value::number(
        needs_number(arg(args, 0))?.round_dp_with_strategy(places, how),
    ))
}

fn modulo(args: &[Value]) -> Result<Value, String> {
    let (a, b) = (needs_number(arg(args, 0))?, needs_number(arg(args, 1))?);
    if b.is_zero() {
        return Err("a number cannot be divided by zero".to_owned());
    }
    // The sign of the divisor, as a spreadsheet's Mod.
    let r = a.checked_rem(b).ok_or("the answer is too large a number")?;
    Ok(Value::number(
        if !r.is_zero() && (r.is_sign_negative() != b.is_sign_negative()) {
            r + b
        } else {
            r
        },
    ))
}

fn extreme(args: &[Value], want: Ordering) -> Result<Value, String> {
    let given: &[Value] = match args {
        [Value::List(items)] => items.as_slice(),
        other => other,
    };
    let mut best: Option<&Value> = None;
    for v in given.iter().filter(|v| !v.is_null()) {
        best = match best {
            Some(b) if compare(v, b)? != want => Some(b),
            _ => Some(v),
        };
    }
    Ok(best.cloned().unwrap_or(Value::Null))
}

fn split(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() {
        return Ok(Value::list(Vec::new()));
    }
    let (text, by) = (arg(args, 0).to_text(), joinable(arg(args, 1)));
    let parts: Vec<Value> = if by.is_empty() {
        text.chars().map(|c| Value::text(c.to_string())).collect()
    } else {
        text.split(&by).map(Value::text).collect()
    };
    list_of(parts)
}

fn starts_or_ends(args: &[Value], starts: bool) -> Result<Value, String> {
    let (text, part) = (
        joinable(arg(args, 0)).to_lowercase(),
        joinable(arg(args, 1)).to_lowercase(),
    );
    Ok(Value::Bool(if starts {
        text.starts_with(&part)
    } else {
        text.ends_with(&part)
    }))
}

fn ends(args: &[Value], first: bool) -> Result<Value, String> {
    let (all, n) = (items(arg(args, 0)), whole(arg(args, 1), "how many")?);
    Ok(Value::list(if first {
        all.iter().take(n).cloned().collect()
    } else {
        all.iter().skip(all.len().saturating_sub(n)).cloned().collect()
    }))
}

/// `Index(list, n)`: the nth item, counted from 1.
fn nth(args: &[Value]) -> Result<Value, String> {
    let n = whole(arg(args, 1), "which item")?;
    Ok(n.checked_sub(1)
        .and_then(|i| items(arg(args, 0)).get(i))
        .cloned()
        .unwrap_or(Value::Null))
}

fn flatten(args: &[Value]) -> Result<Value, String> {
    let mut out = Vec::new();
    for item in items(arg(args, 0)) {
        match item {
            Value::List(inner) => out.extend(inner.iter().cloned()),
            other => out.push(other.clone()),
        }
        if out.len() > MAX_LIST {
            return Err(format!("a list of more than {MAX_LIST} items"));
        }
    }
    list_of(out)
}

fn distinct(args: &[Value]) -> Result<Value, String> {
    let mut out: Vec<Value> = Vec::new();
    for item in items(arg(args, 0)) {
        if !out.iter().any(|seen| equal(seen, item)) {
            out.push(item.clone());
        }
    }
    list_of(out)
}

/// `Sequence(n)`, `Sequence(n, from)`, `Sequence(n, from, step)`: n numbers, from 1 and by 1 unless said.
fn sequence(args: &[Value]) -> Result<Value, String> {
    let n = whole(arg(args, 0), "how many")?;
    if n > MAX_LIST {
        return Err(format!("a list of {n} items: at most {MAX_LIST}"));
    }
    let from = args.get(1).map_or(Ok(Decimal::ONE), needs_number)?;
    let step = args.get(2).map_or(Ok(Decimal::ONE), needs_number)?;
    let mut out = Vec::with_capacity(n);
    let mut at = from;
    for _ in 0..n {
        out.push(Value::number(at));
        at = at.checked_add(step).ok_or("the answer is too large a number")?;
    }
    list_of(out)
}

#[allow(dead_code)]
fn record(fields: Vec<(String, Value)>) -> Value {
    Value::record(fields.into_iter().collect::<Record>())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is answered at once is what the rule would answer, for every kind of value.
    #[test]
    fn what_is_answered_at_once_is_what_the_rule_answers() {
        let values: Vec<Value> = [
            r#"{"b": {"z": 1, "a": [1, {"y": 2, "x": 3}]}, "a": 12.50, "id": 12345678901234567890, "t": "x", "n": null}"#,
            r#"[{"b": 1, "a": 2}, "loose", null]"#,
            "[]",
            "{}",
            "null",
            "true",
            "false",
            "\"true\"",
            "7.5",
            "\"b\"",
        ]
        .iter()
        .map(|json| Value::parse_json(json).unwrap_or(Value::Null))
        .chain([Value::Time(chrono::DateTime::UNIX_EPOCH)])
        .collect();
        let rules: [(&str, Run); 6] = [
            ("fx_field", field),
            ("fx_list", list),
            ("fx_true", truth),
            ("fx_isrecord", |a| {
                Ok(Value::Bool(matches!(arg(a, 0), Value::Record(_))))
            }),
            ("fx_istable", |a| {
                Ok(Value::Bool(matches!(arg(a, 0), Value::List(_))))
            }),
            ("fx_is_null", |a| Ok(Value::Bool(arg(a, 0).is_null()))),
        ];
        let mut answered = 0;
        for keep in [true, false] {
            convert::in_order(keep, || {
                for (name, rule) in rules {
                    for first in &values {
                        for second in &values {
                            let given = [first.clone(), second.clone(), Value::text("otherwise")];
                            let given = if name == "fx_field" {
                                &given[..]
                            } else {
                                &given[..1]
                            };
                            let as_cel: Vec<cel::Value> = given.iter().map(convert::to_cel).collect();
                            let Some(at_once) = at_once(name, &as_cel) else {
                                continue;
                            };
                            answered += 1;
                            let by_rule = rule(given).map(|v| convert::to_cel(&v));
                            assert_eq!(Ok(at_once), by_rule, "{name} of {given:?}");
                        }
                    }
                }
            });
        }
        assert!(answered > 300, "only {answered} answered at once");
    }

    /// A function whose CEL name another has already runs the other one: `join` once ran the joiner of `&`.
    #[test]
    fn every_function_has_names_of_its_own() {
        // An operator's and a function's on purpose.
        let both = ["fx_sum", "fx_avg", "fx_count"];
        let mut cel = std::collections::BTreeSet::new();
        for name in INNER.iter().map(|(n, _)| *n).chain(all().map(|h| h.cel)) {
            assert!(
                cel.insert(name) || both.contains(&name),
                "{name} is two functions' CEL name"
            );
        }
        let mut names = std::collections::BTreeSet::new();
        for h in all() {
            assert!(names.insert(h.name), "{} is two functions' name", h.name);
        }
    }
}
