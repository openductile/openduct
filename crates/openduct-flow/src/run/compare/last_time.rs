// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Against last time: a list compared with what the step kept of it on its last run, item by item by key. Each run
//! is told what is new, what changed (field by field, before and after), what is missing and what is gone (missing
//! `gone_after` runs in a row), and which items could not be read - whose kept copy stays as it was. The first run
//! keeps the list quietly, as what the next one compares with.
//!
//! What is kept of an item is its key fields and the fields compared, how many runs in a row it has been missing
//! from, its earlier versions (what changed, and when), and what it was before the run that last changed it: that
//! run, repeated after a crash with the same event, compares with what it compared with the first time, so it is
//! told the same and the steps after it are not left without the changes they may not have finished with.
//!
//! An item compared alike keeps its kept copy as it was, not the new one: a colour that drifts a little each run is
//! compared each time with the one last reported, so a drift past `within` is told.

use std::collections::{HashMap, HashSet};

use openduct_expr::{Record, Value};
use rust_decimal::Decimal;

use super::rules::{Change, How, said};
use crate::data::LastTime;

/// One item of this run's list, worked out before the list kept is read.
#[derive(Debug, Clone)]
pub(super) struct Item {
    /// What tells it apart, and that as the step shows it; none when a field `on` names is blank.
    pub key: Option<(String, Value)>,
    pub item: Value,
    /// What is kept of it: its key fields and the fields compared.
    pub kept: Record,
    /// Why it could not be read, when `failed` says it could not.
    pub failed: Option<String>,
}

/// What it was before the run that last changed it.
#[derive(Debug, Clone)]
pub(super) struct Before {
    /// The run's mark: its event's, the same when a crash repeats it.
    pub run: String,
    /// The run added it.
    pub absent: bool,
    /// What it was, when the run changed it.
    pub item: Option<Record>,
    pub missing: u32,
}

/// What is kept of one item between runs.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub item: Record,
    /// How many runs in a row it has been missing from.
    pub missing: u32,
    /// Told as gone: forgotten by the next run.
    pub gone: bool,
    /// Its earlier versions, oldest first: each `{at, mark, changes}`.
    pub history: Vec<Value>,
    pub before: Option<Before>,
}

fn record_at(r: &Record, name: &str) -> Option<Record> {
    match r.get(name) {
        Some(Value::Record(x)) => Some(x.as_ref().clone()),
        _ => None,
    }
}

fn count_at(r: &Record, name: &str) -> u32 {
    match r.get(name) {
        Some(Value::Number(n)) => n.trunc().to_string().parse().unwrap_or_default(),
        _ => 0,
    }
}

fn count(n: impl Into<Decimal>) -> Value {
    Value::number(n.into())
}

impl Entry {
    /// An entry as it was kept; none for a value not written here.
    pub(super) fn read(v: &Value) -> Option<Self> {
        let Value::Record(r) = v else { return None };
        let before = record_at(r, "before").and_then(|b| {
            Some(Before {
                run: match b.get("mark") {
                    Some(Value::Text(t)) => t.to_string(),
                    _ => return None,
                },
                absent: matches!(b.get("absent"), Some(Value::Bool(true))),
                item: record_at(&b, "item"),
                missing: count_at(&b, "missing"),
            })
        });
        Some(Self {
            item: record_at(r, "item")?,
            missing: count_at(r, "missing"),
            gone: matches!(r.get("gone"), Some(Value::Bool(true))),
            history: match r.get("history") {
                Some(Value::List(l)) => l.as_ref().clone(),
                _ => Vec::new(),
            },
            before,
        })
    }

    pub(super) fn value(&self) -> Value {
        let mut r = Record::new();
        r.insert("item".to_owned(), Value::record(self.item.clone()));
        if self.missing > 0 {
            r.insert("missing".to_owned(), count(self.missing));
        }
        if self.gone {
            r.insert("gone".to_owned(), Value::Bool(true));
        }
        if !self.history.is_empty() {
            r.insert("history".to_owned(), Value::list(self.history.clone()));
        }
        if let Some(b) = &self.before {
            let mut before = Record::new();
            before.insert("mark".to_owned(), Value::text(b.run.as_str()));
            if b.absent {
                before.insert("absent".to_owned(), Value::Bool(true));
            }
            if let Some(item) = &b.item {
                before.insert("item".to_owned(), Value::record(item.clone()));
            }
            if b.missing > 0 {
                before.insert("missing".to_owned(), count(b.missing));
            }
            r.insert("before".to_owned(), Value::record(before));
        }
        Value::record(r)
    }
}

/// What a run compares an item with: what was kept before it ran.
#[derive(Debug, Clone)]
struct Base {
    item: Record,
    missing: u32,
    history: Vec<Value>,
}

fn mark_of(version: &Value) -> Option<&str> {
    match version {
        Value::Record(r) => match r.get("mark") {
            Some(Value::Text(t)) => Some(t),
            _ => None,
        },
        _ => None,
    }
}

/// What run `mark` compares an entry with: what it was before this run first ran, when this run changed it; none
/// for one told as gone by an earlier run.
fn base_of(entry: &Entry, mark: &str) -> Option<Base> {
    let history: Vec<Value> = entry
        .history
        .iter()
        .filter(|v| mark_of(v) != Some(mark))
        .cloned()
        .collect();
    match &entry.before {
        Some(b) if b.run == mark => (!b.absent).then(|| Base {
            item: b.item.clone().unwrap_or_else(|| entry.item.clone()),
            missing: b.missing,
            history,
        }),
        _ if entry.gone => None,
        _ => Some(Base {
            item: entry.item.clone(),
            missing: entry.missing,
            history,
        }),
    }
}

/// An item's key from its fields `on` names: the text that tells it apart, and the key as shown - the one field's
/// value, or a record of them. None when one is blank.
pub(super) fn key_of(item: &Record, on: &[&str]) -> Option<(String, Value)> {
    let mut texts = Vec::new();
    let mut shown = Record::new();
    for field in on {
        let v = item.get(*field).filter(|v| !v.is_null())?;
        let text = crate::template::as_text(v);
        if text.trim().is_empty() {
            return None;
        }
        texts.push(Value::text(text));
        shown.insert((*field).to_owned(), v.clone());
    }
    match (texts.len(), shown.into_iter().next()) {
        (1, Some((_, one))) => Some((crate::template::as_text(&one), one)),
        _ => {
            let shown = on
                .iter()
                .filter_map(|f| item.get(*f).map(|v| ((*f).to_owned(), v.clone())))
                .collect();
            Some((Value::list(texts).to_json(), Value::record(shown)))
        }
    }
}

/// A key in words: the value, or the values of several joined by " / ".
fn key_words(key: &Value) -> String {
    match key {
        Value::Record(r) => r
            .values()
            .map(crate::template::as_text)
            .collect::<Vec<_>>()
            .join(" / "),
        other => crate::template::as_text(other),
    }
}

/// What an item is after the run, before what it was is set beside it.
struct Next {
    item: Record,
    missing: u32,
    gone: bool,
    history: Vec<Value>,
}

impl Next {
    fn same_as(&self, base: &Base) -> bool {
        !self.gone
            && self.missing == base.missing
            && self.history.len() == base.history.len()
            && Value::record(self.item.clone()).to_json() == Value::record(base.item.clone()).to_json()
    }
}

/// What run `mark` keeps of an item, from what it was before (`base`), what it is now (`next`) and what is kept now.
fn entry_of(next: Next, base: Option<&Base>, kept: Option<&Entry>, mark: &str) -> Entry {
    let ours = kept.and_then(|k| k.before.as_ref()).filter(|b| b.run == mark);
    let before = match base {
        // The run changed nothing: what is kept stays, an earlier run's mark with it.
        Some(b) if next.same_as(b) => match (kept, ours) {
            (Some(k), None) => return k.clone(),
            _ => None,
        },
        _ => Some(ours.cloned().unwrap_or_else(|| {
            Before {
                run: mark.to_owned(),
                absent: base.is_none(),
                item: base
                    .filter(|b| {
                        Value::record(b.item.clone()).to_json() != Value::record(next.item.clone()).to_json()
                    })
                    .map(|b| b.item.clone()),
                missing: base.map_or(0, |b| b.missing),
            }
        })),
    };
    Entry {
        item: next.item,
        missing: next.missing,
        gone: next.gone,
        history: next.history,
        before,
    }
}

/// What a run of a step against last time is told, and what it keeps.
#[derive(Debug)]
pub(super) struct Decided {
    pub result: Value,
    /// Each key's entry after the run, in the order kept, new ones last: none to forget it.
    pub next: Vec<(String, Option<Entry>)>,
}

/// How a run compares: its list's key fields and how fields are compared, its settings, its mark, and the time.
#[derive(Debug, Clone, Copy)]
pub(super) struct Run<'a> {
    pub on: &'a [&'a str],
    pub how: How<'a>,
    pub settings: &'a LastTime,
    pub mark: &'a str,
    pub now: &'a str,
}

fn field(name: &str, v: Value) -> (String, Value) {
    (name.to_owned(), v)
}

fn changed_fields(run: &Run<'_>, before: &Record, after: &Record) -> Vec<Change> {
    let mut out = Vec::new();
    for name in after
        .keys()
        .chain(before.keys().filter(|k| !after.contains_key(*k)))
    {
        if !run.on.contains(&name.as_str()) {
            run.how.changes(name, before.get(name), after.get(name), &mut out);
        }
    }
    out
}

fn changes_value(changes: &[Change]) -> Value {
    Value::list(
        changes
            .iter()
            .map(|c| {
                Value::record(Record::from_iter([
                    field("field", Value::text(c.path.as_str())),
                    field("before", c.before.clone()),
                    field("after", c.after.clone()),
                ]))
            })
            .collect(),
    )
}

/// The names of the fields a change is in: `address`, for `address.city`.
fn top_fields(changes: &[Change]) -> Vec<Value> {
    let mut seen = Vec::<String>::new();
    for c in changes {
        let top = c.path.split(['.', '[']).next().unwrap_or_default().to_owned();
        if !seen.contains(&top) {
            seen.push(top);
        }
    }
    seen.into_iter().map(Value::text).collect()
}

/// A list of keys in words, cut at 20.
fn listed(keys: &[String]) -> String {
    let mut out = keys.iter().take(20).cloned().collect::<Vec<_>>().join(", ");
    if keys.len() > 20 {
        out.push_str(&format!(" and {} more", keys.len() - 20));
    }
    out
}

/// What the run is told, and what it keeps: `kept` is what earlier runs kept, by key, in order.
pub(super) fn decide(items: Vec<Item>, kept: &[(String, Entry)], run: &Run<'_>) -> Decided {
    let mark = run.mark;
    let bases: HashMap<&str, Option<Base>> =
        kept.iter().map(|(k, e)| (k.as_str(), base_of(e, mark))).collect();
    // Nothing kept but what this run added the first time it ran: this is the first run.
    let first = kept
        .iter()
        .all(|(_, e)| e.before.as_ref().is_some_and(|b| b.run == mark && b.absent));
    let quiet = first && !run.settings.report_first;
    let mut nexts: HashMap<String, Next> = HashMap::new();
    let mut added: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let (mut new, mut changed, mut unchanged, mut failed) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut same, mut different) = (Vec::new(), Vec::new());
    let (mut said_changed, mut said_new, mut said_failed) = (Vec::new(), Vec::new(), Vec::new());
    for one in items {
        let fail = |error: String, key: Value, last: Value| {
            Value::record(Record::from_iter([
                field("key", key),
                field("item", one.item.clone()),
                field("error", Value::text(error)),
                field("last", last),
            ]))
        };
        let Some((id, shown)) = one.key.clone() else {
            failed.push(fail(
                format!("its {} is blank", run.on.join(", ")),
                Value::Null,
                Value::Null,
            ));
            continue;
        };
        if !seen.insert(id.clone()) {
            failed.push(fail(
                format!("the same {} as an item before it", run.on.join(", ")),
                shown,
                Value::Null,
            ));
            continue;
        }
        let base = bases.get(id.as_str()).cloned().flatten();
        if let Some(error) = one.failed.clone() {
            said_failed.push(format!("{} ({error})", key_words(&shown)));
            let last = base
                .as_ref()
                .map_or(Value::Null, |b| Value::record(b.item.clone()));
            failed.push(fail(error, shown, last));
            // Its kept copy stays as it was: present, but not read.
            if let Some(b) = base {
                nexts.insert(
                    id,
                    Next {
                        item: b.item,
                        missing: b.missing,
                        gone: false,
                        history: b.history,
                    },
                );
            }
            continue;
        }
        let Some(base) = base else {
            if !quiet {
                said_new.push(key_words(&shown));
                new.push(one.item.clone());
            }
            if !bases.contains_key(id.as_str()) {
                added.push(id.clone());
            }
            nexts.insert(
                id,
                Next {
                    item: one.kept,
                    missing: 0,
                    gone: false,
                    history: Vec::new(),
                },
            );
            continue;
        };
        let changes = changed_fields(run, &base.item, &one.kept);
        if changes.is_empty() {
            unchanged.push(shown);
            same.push(one.item.clone());
            nexts.insert(
                id,
                Next {
                    item: base.item,
                    missing: 0,
                    gone: false,
                    history: base.history,
                },
            );
            continue;
        }
        let summary = said(&changes);
        said_changed.push(format!("{}: {summary}", key_words(&shown)));
        changed.push(Value::record(Record::from_iter([
            field("key", shown),
            field("item", one.item.clone()),
            field("before", Value::record(base.item.clone())),
            field("changes", changes_value(&changes)),
            field("summary", Value::text(summary)),
        ])));
        different.push(Value::record(Record::from_iter([
            field("a", one.item.clone()),
            field("b", Value::record(base.item.clone())),
            field("fields", Value::list(top_fields(&changes))),
        ])));
        let mut history = base.history;
        if run.settings.history > 0 {
            history.push(Value::record(Record::from_iter([
                field("at", Value::text(run.now)),
                field("mark", Value::text(mark)),
                field("changes", changes_value(&changes)),
            ])));
            let extra = history.len().saturating_sub(run.settings.history);
            history.drain(..extra);
        } else {
            history.clear();
        }
        nexts.insert(
            id,
            Next {
                item: one.kept,
                missing: 0,
                gone: false,
                history,
            },
        );
    }
    let (mut missing, mut gone, mut said_gone) = (Vec::new(), Vec::new(), Vec::new());
    for (id, _) in kept {
        let Some(Some(base)) = bases.get(id.as_str()) else {
            continue;
        };
        if seen.contains(id) {
            continue;
        }
        let runs = base.missing.saturating_add(1);
        let shown = key_of(&base.item, run.on).map_or(Value::text(id.as_str()), |(_, s)| s);
        let is_gone = runs >= run.settings.gone_after;
        if is_gone {
            said_gone.push(key_words(&shown));
            gone.push(Value::record(base.item.clone()));
        } else {
            missing.push(Value::record(Record::from_iter([
                field("key", shown),
                field("item", Value::record(base.item.clone())),
                field("runs", count(runs)),
            ])));
        }
        nexts.insert(
            id.clone(),
            Next {
                item: base.item.clone(),
                missing: runs,
                gone: is_gone,
                history: base.history.clone(),
            },
        );
    }
    let entries: HashMap<&str, &Entry> = kept.iter().map(|(k, e)| (k.as_str(), e)).collect();
    let next = kept
        .iter()
        .map(|(id, _)| id.clone())
        .chain(added)
        .map(|id| {
            let base = bases.get(id.as_str()).and_then(Option::as_ref);
            let entry = nexts
                .remove(&id)
                .map(|n| entry_of(n, base, entries.get(id.as_str()).copied(), mark));
            (id, entry)
        })
        .collect();
    let mut lines = said_changed;
    if !said_new.is_empty() {
        lines.push(format!("New: {}.", listed(&said_new)));
    }
    if !said_gone.is_empty() {
        lines.push(format!("Gone: {}.", listed(&said_gone)));
    }
    if !said_failed.is_empty() {
        lines.push(format!("Could not read: {}.", listed(&said_failed)));
    }
    let counts = Value::record(Record::from_iter([
        field("new", count(u64::try_from(new.len()).unwrap_or_default())),
        field("changed", count(u64::try_from(changed.len()).unwrap_or_default())),
        field(
            "unchanged",
            count(u64::try_from(unchanged.len()).unwrap_or_default()),
        ),
        field("missing", count(u64::try_from(missing.len()).unwrap_or_default())),
        field("gone", count(u64::try_from(gone.len()).unwrap_or_default())),
        field("failed", count(u64::try_from(failed.len()).unwrap_or_default())),
    ]));
    let result = Record::from_iter([
        field("first_run", Value::Bool(first)),
        field("new", Value::list(new.clone())),
        field("changed", Value::list(changed)),
        field("unchanged", Value::list(unchanged)),
        field("missing", Value::list(missing)),
        field("gone", Value::list(gone.clone())),
        field("failed", Value::list(failed)),
        field("counts", counts),
        field("summary", Value::text(lines.join("\n"))),
        field("same", Value::list(same)),
        field("different", Value::list(different)),
        field("only_in_a", Value::list(new)),
        field("only_in_b", Value::list(gone)),
    ]);
    Decided {
        result: Value::record(result),
        next,
    }
}
