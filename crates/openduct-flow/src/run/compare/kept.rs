// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where a step against last time keeps its list: the workflow's state - under `compare.<step>`, each item by its
//! key - or a data table with a row for each item, its key in `key` and what is kept of it in `snapshot`. Either is
//! changed in one turn, so two runs at once never both take one change for new. A test run and a preview read what is
//! kept and keep nothing.

use std::collections::HashMap;
use std::sync::Arc;

use openduct_expr::{Env, Record, Value};
use rust_decimal::Decimal;

use super::last_time::{Decided, Entry, Item, Run as Compared, decide, key_of};
use super::records;
use super::rules::How;
use crate::data::{CompareStep, LastTime, Store};
use crate::run::Run;
use crate::tables::{
    Access, Changes, ColumnType, MAX_ROW_BYTES, MAX_STATE_BYTES, Plan, Row, StatePlan, TableData,
    check_changes, check_state, now_ms,
};

/// What the list may hold of the workflow's state, so its other values keep room.
const MOST_HELD: usize = MAX_STATE_BYTES * 3 / 4;
const NOT_KEPT: &str = "not kept: a test run or a preview keeps nothing";

/// Each item's key, what is kept of it, and whether `failed` says it could not be read.
fn items(step: &CompareStep, last: &LastTime, list: Vec<Value>, env: &Env<'_>) -> Result<Vec<Item>, String> {
    let on: Vec<&str> = step.on.iter().map(|(x, _)| x.as_str()).collect();
    list.into_iter()
        .enumerate()
        .map(|(i, item)| {
            let Value::Record(r) = &item else {
                return Err(format!("a[{i}]: a record"));
            };
            let failed = match &last.failed {
                None => None,
                Some(t) => {
                    let mut names = env.names.to_vec();
                    names.push(("item".to_owned(), item.clone()));
                    names.push(("index".to_owned(), Value::number(Decimal::from(i))));
                    let said = t
                        .value(&Env {
                            names: &names,
                            ..*env
                        })
                        .map_err(|e| format!("failed: {e}"))?;
                    match said {
                        Value::Null | Value::Bool(false) => None,
                        Value::Text(t) if t.trim().is_empty() => None,
                        Value::Bool(true) => Some(match r.get("error") {
                            Some(Value::Text(e)) if !e.trim().is_empty() => e.to_string(),
                            _ => "could not be read".to_owned(),
                        }),
                        Value::Text(t) => Some(t.trim().to_owned()),
                        other => {
                            return Err(format!(
                                "failed: true, false, or a text saying why - not {}",
                                other.describe()
                            ));
                        }
                    }
                }
            };
            let kept: Record = r
                .iter()
                .filter(|(name, _)| {
                    on.contains(&name.as_str())
                        || match &step.fields {
                            Some(only) => only.contains(name),
                            None => !step.ignore.contains(name),
                        }
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            Ok(Item {
                key: key_of(r, &on),
                item,
                kept,
                failed,
            })
        })
        .collect()
}

/// The list as the state keeps it: each key with its entry, in order.
fn from_state(state: &Record, name: &str) -> Vec<(String, Entry)> {
    match state.get(name) {
        Some(Value::Record(r)) => r
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), Entry::read(v)?)))
            .collect(),
        _ => Vec::new(),
    }
}

/// The entries as the state keeps them, earlier versions left out - oldest first, from the items with the most -
/// until they fit in what the list may hold; or why they cannot fit.
fn fitted(next: Vec<(String, Option<Entry>)>) -> Result<Record, String> {
    let mut entries: Vec<(String, Entry)> = next.into_iter().filter_map(|(k, e)| Some((k, e?))).collect();
    let size = |entries: &[(String, Entry)]| -> usize {
        entries.iter().map(|(k, e)| k.len() + 4 + e.value().size()).sum()
    };
    let mut held = size(&entries);
    let mut longest = entries
        .iter()
        .map(|(_, e)| e.history.len())
        .max()
        .unwrap_or_default();
    while held > MOST_HELD && longest > 0 {
        for (_, e) in entries.iter_mut().filter(|(_, e)| e.history.len() == longest) {
            let dropped = e.history.remove(0);
            held = held.saturating_sub(dropped.size() + 1);
        }
        longest -= 1;
    }
    if size(&entries) > MOST_HELD {
        return Err(format!(
            "the list kept would take more than {} KiB of the workflow's state: keep it in a data table \
             (keep: {{ table: snapshots }}), or compare fewer fields",
            MOST_HELD / 1024
        ));
    }
    Ok(entries.into_iter().map(|(k, e)| (k, e.value())).collect())
}

fn state_plan<'a>(name: String, items: Vec<Item>, compared: Compared<'a>) -> StatePlan<'a> {
    Box::new(move |current: &Record| {
        let Decided { result, next } = decide(items, &from_state(current, &name), &compared);
        let mut state = current.clone();
        state.insert(name, Value::record(fitted(next)?));
        check_state(&state)?;
        Ok((Some(state), result))
    })
}

/// The table's columns, as a step against last time needs them.
fn table_problem(table: &TableData) -> Option<String> {
    if table.stand_in {
        return None;
    }
    let has = |name: &str, kind: ColumnType| table.column(name).is_ok_and(|k| k == kind);
    (!has("key", ColumnType::Text) || !has("snapshot", ColumnType::Json)).then(|| {
        format!(
            "{}: a table with the columns key (text) and snapshot (JSON) keeps what a compare step compares with",
            table.name
        )
    })
}

/// The list as a table keeps it: each key with its entry, in order; each key's row, as its id and when it was added;
/// and the rows of a key a later row has too.
struct FromTable {
    kept: Vec<(String, Entry)>,
    rows: HashMap<String, (u64, i64)>,
    extra: Vec<u64>,
}

/// The list as the table keeps it, and each key's row; of two rows with one key, the later.
fn from_table(table: &TableData) -> FromTable {
    let (mut kept, mut rows, mut extra) = (Vec::<(String, Entry)>::new(), HashMap::new(), Vec::new());
    for row in table.rows.values() {
        let (Some(Value::Text(key)), Some(entry)) = (
            row.values.get("key"),
            row.values.get("snapshot").and_then(Entry::read),
        ) else {
            continue;
        };
        let key = key.to_string();
        if let Some((earlier, _)) = rows.insert(key.clone(), (row.id, row.created)) {
            extra.push(earlier);
            kept.retain(|(k, _)| *k != key);
        }
        kept.push((key, entry));
    }
    FromTable { kept, rows, extra }
}

/// A row's entry, its earlier versions left out - oldest first - until it fits in a row.
fn row_of(key: &str, mut entry: Entry) -> Result<Record, String> {
    loop {
        let values = Record::from_iter([
            ("key".to_owned(), Value::text(key)),
            ("snapshot".to_owned(), entry.value()),
        ]);
        if values.iter().map(|(k, v)| k.len() + v.size()).sum::<usize>() + 128 <= MAX_ROW_BYTES {
            return Ok(values);
        }
        if entry.history.is_empty() {
            return Err(format!(
                "{key}: what is kept of it is larger than a row may hold ({} KiB): compare fewer fields",
                MAX_ROW_BYTES / 1024
            ));
        }
        entry.history.remove(0);
    }
}

fn table_changes(
    table: &TableData,
    next: Vec<(String, Option<Entry>)>,
    kept: &[(String, Entry)],
) -> Result<Changes, String> {
    let FromTable { rows, extra, .. } = from_table(table);
    let before: HashMap<&str, String> = kept
        .iter()
        .map(|(k, e)| (k.as_str(), e.value().to_json()))
        .collect();
    let now = now_ms();
    let mut changes = Changes {
        put: Vec::new(),
        delete: extra,
        next_id: table.next_id,
    };
    for (key, entry) in next {
        let row = rows.get(&key);
        match entry {
            None => changes.delete.extend(row.map(|(id, _)| *id)),
            Some(entry) if before.get(key.as_str()) == Some(&entry.value().to_json()) => {}
            Some(entry) => {
                let (id, created) = match row {
                    Some(&(id, created)) => (id, created),
                    None => {
                        changes.next_id += 1;
                        (changes.next_id - 1, now)
                    }
                };
                changes.put.push(Row {
                    id,
                    values: Arc::new(row_of(&key, entry)?),
                    created,
                    updated: now,
                });
            }
        }
    }
    Ok(changes)
}

fn table_plan<'a>(items: Vec<Item>, compared: Compared<'a>) -> Plan<'a> {
    Box::new(move |table: &TableData| {
        if let Some(why) = table_problem(table) {
            return Err(why);
        }
        let kept = from_table(table).kept;
        let Decided { result, next } = decide(items, &kept, &compared);
        let changes = table_changes(table, next, &kept)?;
        check_changes(table, &changes)?;
        Ok((changes, result))
    })
}

/// A `compare` step against last time: its list compared with the one kept, and kept for the next run.
pub(in crate::run) async fn against_last_time(
    run: &Run<'_>,
    step: &CompareStep,
    last: &LastTime,
    env: &Env<'_>,
) -> Result<(Value, Option<String>), String> {
    let list = records(step.a.value(env).map_err(|e| format!("a: {e}"))?, "a")?;
    let items = items(step, last, list, env)?;
    let on: Vec<&str> = step.on.iter().map(|(x, _)| x.as_str()).collect();
    let mark = super::super::only_new::mark_of(run);
    let now = crate::runner::iso(now_ms());
    let compared = Compared {
        on: &on,
        how: How {
            rules: &step.rules,
            ignore: &step.ignore,
            loosely: step.loosely,
        },
        settings: last,
        mark: &mark,
        now: &now,
    };
    let access = run.effects.tables();
    match &last.store {
        Store::State => {
            let name = format!("compare.{}", last.name);
            let plan = state_plan(name, items, compared);
            match access {
                Access::Write(t) => Ok((t.change_state(run.workflow, plan).await?, None)),
                Access::Read(t) => Ok((plan(&*t.state(run.workflow).await?)?.1, Some(NOT_KEPT.to_owned()))),
                Access::None => Ok((plan(&Record::new())?.1, Some(NOT_KEPT.to_owned()))),
            }
        }
        Store::Table(table) => {
            let plan = table_plan(items, compared);
            match access {
                Access::Write(t) => {
                    if !t.has(table).await? {
                        return Err(format!(
                            "{table}: no such data table - make one with the columns key (text) and snapshot (JSON)"
                        ));
                    }
                    Ok((t.change(table, plan).await?, None))
                }
                Access::Read(t) => {
                    let data = if t.has(table).await? {
                        t.read(table).await?
                    } else {
                        Arc::new(TableData::stand_in(table))
                    };
                    Ok((plan(&data)?.1, Some(NOT_KEPT.to_owned())))
                }
                Access::None => Ok((plan(&TableData::stand_in(table))?.1, Some(NOT_KEPT.to_owned()))),
            }
        }
    }
}
