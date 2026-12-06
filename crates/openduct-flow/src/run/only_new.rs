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

use std::collections::HashSet;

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
fn mark_of(run: &Run<'_>) -> String {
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

/// The history after this run, and the items it passes.
fn chosen(
    entry: &Record,
    items: Vec<Value>,
    keys: &Keys,
    mark: &str,
    step: &OnlyNewStep,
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
            let seen_text = text_at(entry, "seen");
            let seen: HashSet<&str> = prints(seen_text).collect();
            let again_text = match &again {
                Some(Value::Text(t)) => t.to_string(),
                _ => String::new(),
            };
            let again: HashSet<&str> = prints(&again_text).collect();
            let (mut this_run, mut added, mut passed_prints) = (HashSet::new(), String::new(), String::new());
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
            next.insert("seen".to_owned(), Value::text(all));
            runs.insert(mark.to_owned(), Value::text(passed_prints));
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
    while runs.len() > RUNS_KEPT
        || (!runs.is_empty() && Value::record(runs.clone()).size() + text_at(&next, "seen").len() > MOST_HELD)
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
    let mark = mark_of(run);
    let plan: StatePlan<'_> = Box::new(move |current: &Record| {
        let entry = match current.get(&name) {
            Some(Value::Record(r)) => r.as_ref().clone(),
            _ => Record::new(),
        };
        let (history, passed) = chosen(&entry, items, &keys, &mark, step);
        let mut next = current.clone();
        next.insert(name.clone(), Value::record(history));
        crate::tables::check_state(&next)?;
        Ok((Some(next), Value::list(passed)))
    });
    match access {
        Access::Write(t) => Ok((t.change_state(run.workflow, plan).await?, None)),
        Access::Read(t) => {
            let current = t.state(run.workflow).await?;
            Ok((plan(&current)?.1, Some(not_kept.to_owned())))
        }
        Access::None => Ok((plan(&Record::new())?.1, Some(not_kept.to_owned()))),
    }
}
