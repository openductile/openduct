// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `only_new` step: a list's items passed on only when no earlier run of the workflow passed them. Their keys are
//! kept with the workflow's state - in the cluster, through restarts - each as a short fingerprint (9 bytes of its
//! SHA-256, 12 characters of Base64url), the oldest forgotten first; or, for `keep: higher` and `later`, only the
//! highest one. The state is changed in one turn, so two runs at once never both pass an item.
//!
//! A run repeated after a crash (the same event, its value and details alike) passes again what it passed the first
//! time: each history keeps, for its last few runs, what each passed (or the highest key before it), so the steps
//! after it get the items they may not have finished with.
//!
//! With `forget_after`, each fingerprint has beside it the minute its key was last seen - passed, or offered again
//! while still remembered - and a key not seen for that long is forgotten, so its item passes again: a job ad taken
//! down and listed again a month later, a customer who comes back. Seen means offered, not only passed: an ad that
//! stays listed for weeks is seen by every run, so it is not passed again every 30 days while it stays up. The
//! history is then kept in the order keys were last seen, so `remember` forgets first the one seen longest ago, not
//! one still in the list.

use std::collections::HashSet;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use openduct_expr::{Env, Record, Value};
use rust_decimal::Decimal;

use super::more::list_of;
use super::{MAX_ITEMS, Run};
use crate::data::{Keep, OnlyNewStep};
use crate::tables::{Access, MAX_STATE_BYTES, StatePlan, parse_time};

/// A fingerprint's length, in characters.
const PRINT: usize = 12;
/// How many runs' passed items a history keeps, for a run repeated after a crash.
const RUNS_KEPT: usize = 8;
/// What a history may hold of the workflow's state, so its other values keep room.
const MOST_HELD: usize = MAX_STATE_BYTES * 3 / 4;

fn print_of(text: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, text.as_bytes());
    B64URL.encode(digest.as_ref().get(..9).unwrap_or_default())
}

/// The fingerprints a text holds, one each 12 characters.
fn prints(text: &str) -> impl Iterator<Item = &str> {
    (0..text.len() / PRINT).filter_map(move |i| text.get(i * PRINT..(i + 1) * PRINT))
}

/// A time's length, in characters: with `forget_after`, the minute a key was last seen, counted from 1970 (UTC) and
/// written in 30 bits with the fingerprints' own alphabet - enough until the year 4011, and 17 characters a key in
/// all, so 10,000 keys still leave room in a workflow's state.
const TIME: usize = 5;
/// The fingerprints' alphabet (Base64url), for the times written beside them.
const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
/// The last minute a time can hold.
const LAST_MINUTE: u32 = (1 << 30) - 1;

/// The minute a time in milliseconds since 1970 falls in.
fn minute_at(ms: i64) -> u32 {
    u32::try_from(ms.max(0) / 60_000)
        .unwrap_or(LAST_MINUTE)
        .min(LAST_MINUTE)
}

/// A `forget_after` in minutes: rounded up, so a key is never forgotten sooner than it says.
fn minutes(span: Duration) -> u32 {
    u32::try_from(span.as_secs().div_ceil(60)).unwrap_or(u32::MAX)
}

fn push_time(minute: u32, into: &mut String) {
    for shift in [24, 18, 12, 6, 0] {
        let digit = DIGITS
            .get(usize::try_from((minute >> shift) & 63).unwrap_or_default())
            .copied()
            .unwrap_or(b'A');
        into.push(char::from(digit));
    }
}

/// The minutes a text holds, one each 5 characters; `None` when one is not a time (a text not written here).
fn times(text: &str) -> Option<Vec<u32>> {
    if !text.len().is_multiple_of(TIME) {
        return None;
    }
    text.as_bytes()
        .chunks(TIME)
        .map(|time| {
            time.iter().try_fold(0_u32, |minute, b| {
                let digit = DIGITS.iter().position(|d| d == b)?;
                Some(minute << 6 | u32::try_from(digit).ok()?)
            })
        })
        .collect()
}

/// A key as `keep: higher` or `later` compares it.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
enum Ordered {
    Number(Decimal),
    Time(chrono::DateTime<chrono::Utc>),
}

impl Ordered {
    fn of(v: &Value, keep: Keep) -> Option<Self> {
        match (keep, v) {
            (Keep::Higher, Value::Number(n)) => Some(Self::Number(*n)),
            (Keep::Higher, Value::Text(t)) => t.trim().parse().ok().map(Self::Number),
            (Keep::Later, Value::Time(t)) => Some(Self::Time(*t)),
            (Keep::Later, Value::Text(t)) => parse_time(t.trim()).map(Self::Time),
            _ => None,
        }
    }

    fn kept(&self) -> Value {
        match self {
            Self::Number(n) => Value::number(*n),
            Self::Time(t) => Value::text(t.to_rfc3339_opts(chrono::SecondsFormat::AutoSi, true)),
        }
    }
}

/// What tells each item apart: a fingerprint, or the number or time it is compared by.
enum Keys {
    Prints(Vec<String>),
    Ordered(Vec<Ordered>),
}

fn keys(step: &OnlyNewStep, items: &[Value], env: &Env<'_>) -> Result<Keys, String> {
    let mut prints = Vec::new();
    let mut ordered = Vec::new();
    for (i, item) in items.iter().enumerate() {
        let key = match &step.key {
            None => item.clone(),
            Some(t) => {
                let mut names = env.names.to_vec();
                names.push(("item".to_owned(), item.clone()));
                names.push(("index".to_owned(), Value::number(Decimal::from(i))));
                t.value(&Env {
                    names: &names,
                    ..*env
                })
                .map_err(|e| format!("key: {e}"))?
            }
        };
        if key.is_null() || matches!(&key, Value::Text(t) if t.trim().is_empty()) {
            return Err(format!("items[{i}]: its key is blank"));
        }
        match step.keep {
            Keep::New => prints.push(print_of(&key.to_json())),
            keep => ordered.push(Ordered::of(&key, keep).ok_or_else(|| {
                format!(
                    "items[{i}]: its key is not {}",
                    if keep == Keep::Higher {
                        "a number"
                    } else {
                        "a date or a time"
                    }
                )
            })?),
        }
    }
    Ok(match step.keep {
        Keep::New => Keys::Prints(prints),
        _ => Keys::Ordered(ordered),
    })
}

/// The run's mark: its event's value and details, alike when a crash repeats it.
pub(super) fn mark_of(run: &Run<'_>) -> String {
    print_of(&format!(
        "{}\u{1f}{}",
        run.event.value.to_json(),
        run.event.details.to_json()
    ))
}

fn text_at<'a>(r: &'a Record, name: &str) -> &'a str {
    match r.get(name) {
        Some(Value::Text(t)) => t,
        _ => "",
    }
}

/// What a run of a `keep: new` step passes, and what its history remembers after it.
struct Passing {
    passed: Vec<Value>,
    /// The fingerprints of what it passed, kept for a repeat.
    passed_prints: String,
    seen: String,
    /// With `forget_after`: the minute each of `seen` was last seen.
    seen_at: Option<String>,
}

/// Without `forget_after`: a key passed is remembered until `remember` newer ones push it out.
fn by_count(
    entry: &Record,
    items: Vec<Value>,
    prints_now: &[String],
    again: &HashSet<&str>,
    step: &OnlyNewStep,
) -> Passing {
    let seen_text = text_at(entry, "seen");
    let seen: HashSet<&str> = prints(seen_text).collect();
    let (mut this_run, mut added, mut passed_prints) = (HashSet::new(), String::new(), String::new());
    let mut passed = Vec::new();
    for (item, print) in items.into_iter().zip(prints_now) {
        if !this_run.insert(print.as_str()) {
            continue;
        }
        let new = !seen.contains(print.as_str());
        if new || again.contains(print.as_str()) {
            passed.push(item);
            passed_prints.push_str(print);
            if new {
                added.push_str(print);
            }
        }
    }
    let mut all = format!("{seen_text}{added}");
    let most = step.remember * PRINT;
    if all.len() > most {
        all = all.split_off(all.len() - most);
    }
    Passing {
        passed,
        passed_prints,
        seen: all,
        seen_at: None,
    }
}

/// With `forget_after`: what the history remembers, each fingerprint with the minute it was last seen, those not seen
/// for `window` minutes left out as forgotten. A key kept before the setting was given has no time: it is read as
/// seen now, so a workflow given `forget_after` does not pass again at once everything it remembers - its keys are
/// forgotten that long after. A time ahead of the clock (another node's, a clock set back) is read as now.
fn remembered(entry: &Record, now: u32, window: u32) -> Vec<(&str, u32)> {
    let seen: Vec<&str> = prints(text_at(entry, "seen")).collect();
    let times = times(text_at(entry, "seen_at")).filter(|t| t.len() == seen.len());
    seen.into_iter()
        .enumerate()
        .map(|(i, print)| {
            let at = times
                .as_ref()
                .and_then(|t| t.get(i))
                .map_or(now, |&at| at.min(now));
            (print, at)
        })
        .filter(|(_, at)| now.saturating_sub(*at) < window)
        .collect()
}

/// With `forget_after`: a key is remembered until it has not been seen - passed, or offered again - for that long.
/// Each key offered is seen now, and moves to the end, so `remember` forgets first the key seen longest ago.
fn by_time(
    entry: &Record,
    items: Vec<Value>,
    prints_now: &[String],
    again: &HashSet<&str>,
    step: &OnlyNewStep,
    window: u32,
    now: u32,
) -> Passing {
    let kept = remembered(entry, now, window);
    let known: HashSet<&str> = kept.iter().map(|(print, _)| *print).collect();
    let (mut offered, mut this_run) = (HashSet::new(), Vec::new());
    let (mut passed, mut passed_prints) = (Vec::new(), String::new());
    for (item, print) in items.into_iter().zip(prints_now) {
        if !offered.insert(print.as_str()) {
            continue;
        }
        this_run.push(print.as_str());
        if !known.contains(print.as_str()) || again.contains(print.as_str()) {
            passed.push(item);
            passed_prints.push_str(print);
        }
    }
    let mut all: Vec<(&str, u32)> = kept
        .into_iter()
        .filter(|(print, _)| !offered.contains(print))
        .collect();
    all.extend(this_run.into_iter().map(|print| (print, now)));
    let (mut seen, mut seen_at) = (String::new(), String::new());
    for (print, at) in all
        .get(all.len().saturating_sub(step.remember)..)
        .unwrap_or_default()
    {
        seen.push_str(print);
        push_time(*at, &mut seen_at);
    }
    Passing {
        passed,
        passed_prints,
        seen,
        seen_at: Some(seen_at),
    }
}

/// The history after this run, and the items it passes; `now` is the minute it is, for `forget_after`.
fn chosen(
    entry: &Record,
    items: Vec<Value>,
    keys: &Keys,
    mark: &str,
    step: &OnlyNewStep,
    now: u32,
) -> (Record, Vec<Value>) {
    let mut runs = match entry.get("runs") {
        Some(Value::Record(r)) => r.as_ref().clone(),
        _ => Record::new(),
    };
    let again = runs.shift_remove(mark);
    let mut next = Record::new();
    let mut passed = Vec::new();
    match keys {
        Keys::Prints(prints_now) => {
            let again_text = match &again {
                Some(Value::Text(t)) => t.to_string(),
                _ => String::new(),
            };
            let again: HashSet<&str> = prints(&again_text).collect();
            let passing = match step.forget_after {
                None => by_count(entry, items, prints_now, &again, step),
                Some(after) => by_time(entry, items, prints_now, &again, step, minutes(after), now),
            };
            passed = passing.passed;
            next.insert("seen".to_owned(), Value::text(passing.seen));
            if let Some(at) = passing.seen_at {
                next.insert("seen_at".to_owned(), Value::text(at));
            }
            runs.insert(mark.to_owned(), Value::text(passing.passed_prints));
        }
        Keys::Ordered(keys_now) => {
            let highest = entry.get("highest").and_then(|v| Ordered::of(v, step.keep));
            // A repeated run compares with what was highest before it ran the first time.
            let before = match &again {
                Some(v) if !v.is_null() => Ordered::of(v, step.keep),
                Some(_) => None,
                None => highest.clone(),
            };
            let mut top = highest;
            for (item, key) in items.into_iter().zip(keys_now) {
                if before.as_ref().is_none_or(|b| key > b) {
                    passed.push(item);
                }
                if top.as_ref().is_none_or(|t| key > t) {
                    top = Some(key.clone());
                }
            }
            next.insert("highest".to_owned(), top.map_or(Value::Null, |t| t.kept()));
            runs.insert(mark.to_owned(), before.map_or(Value::Null, |b| b.kept()));
        }
    }
    // The last few runs, the oldest forgotten first - and sooner when the history would take too much room: a run
    // that passed thousands of items may not be kept for a repeat at all.
    let held = text_at(&next, "seen").len() + text_at(&next, "seen_at").len();
    while runs.len() > RUNS_KEPT
        || (!runs.is_empty() && Value::record(runs.clone()).size() + held > MOST_HELD)
    {
        runs.shift_remove_index(0);
    }
    next.insert("runs".to_owned(), Value::record(runs));
    (next, passed)
}

/// The state's name for a history.
fn named(history: &str) -> String {
    format!("only_new.{history}")
}

/// The change of the workflow's state a run makes, worked out while its turn is held - so two runs at once never both
/// pass an item - with `now`, the minute the run began, for `forget_after`.
fn plan<'a>(
    name: String,
    items: Vec<Value>,
    keys: Keys,
    mark: String,
    step: &'a OnlyNewStep,
    now: u32,
) -> StatePlan<'a> {
    Box::new(move |current: &Record| {
        let entry = match current.get(&name) {
            Some(Value::Record(r)) => r.as_ref().clone(),
            _ => Record::new(),
        };
        let (history, passed) = chosen(&entry, items, &keys, &mark, step, now);
        let mut next = current.clone();
        next.insert(name, Value::record(history));
        crate::tables::check_state(&next)?;
        Ok((Some(next), Value::list(passed)))
    })
}

pub(super) async fn only_new(
    run: &Run<'_>,
    step: &OnlyNewStep,
    env: &Env<'_>,
) -> Result<(Value, Option<String>), String> {
    let access = run.effects.tables();
    let name = named(&step.history);
    let not_kept = "not remembered: a test run or a preview keeps nothing";
    if step.clear {
        let plan: StatePlan<'_> = Box::new(move |current: &Record| {
            let mut next = current.clone();
            let had = next.shift_remove(&name).is_some();
            let mut out = Record::new();
            out.insert("cleared".to_owned(), Value::Bool(had));
            Ok((Some(next), Value::record(out)))
        });
        return match access {
            Access::Write(t) => Ok((t.change_state(run.workflow, plan).await?, None)),
            Access::Read(_) | Access::None => Ok((plan(&Record::new())?.1, Some(not_kept.to_owned()))),
        };
    }
    let items = list_of(step.items.value(env).map_err(|e| format!("items: {e}"))?, "items")?;
    if items.len() > MAX_ITEMS {
        return Err(format!(
            "items: a list of {} items: at most {MAX_ITEMS}",
            items.len()
        ));
    }
    let keys = keys(step, &items, env)?;
    let plan = plan(
        name,
        items,
        keys,
        mark_of(run),
        step,
        minute_at(crate::tables::now_ms()),
    );
    match access {
        Access::Write(t) => Ok((t.change_state(run.workflow, plan).await?, None)),
        Access::Read(t) => {
            let current = t.state(run.workflow).await?;
            Ok((plan(&current)?.1, Some(not_kept.to_owned())))
        }
        Access::None => Ok((plan(&Record::new())?.1, Some(not_kept.to_owned()))),
    }
}

#[cfg(test)]
#[path = "only_new_tests.rs"]
mod tests;
