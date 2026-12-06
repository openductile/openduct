// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The work of a merge step: lists appended, records' fields made one, records joined on a key, items paired by
//! place or in every combination, two lists' records matched on fields, or the one input that has something. Each is
//! worked out from the run's names alone, reaching nothing outside.

use std::collections::{BTreeMap, HashMap};

use openduct_expr::{Env, Record, Value};

use super::more::{kind_of, list_of};
use crate::model::{Join, Merge, MergeMode, Prefer};

/// The most items a merge makes.
const MAX: usize = crate::run::MAX_ITEMS;

pub(super) fn merge(m: &Merge, env: &Env<'_>) -> Result<Value, String> {
    let mut parts = Vec::with_capacity(m.of.len());
    for (i, expr) in m.of.iter().enumerate() {
        parts.push(expr.evaluate(env).map_err(|e| format!("of[{i}]: {e}"))?);
    }
    match m.mode {
        MergeMode::Append => Ok(append(parts)),
        MergeMode::Fields => fields(parts),
        MergeMode::Key => by_key(parts, m.key.as_deref().unwrap_or("id")),
        MergeMode::Position => position(parts, m.prefer, m.keep_unpaired),
        MergeMode::Combinations => combinations(parts, m.prefer),
        MergeMode::Match => matched(parts, m),
        MergeMode::Choose => Ok(choose(parts, m.take)),
    }
}

fn append(parts: Vec<Value>) -> Value {
    let mut out = Vec::new();
    for part in parts {
        match part {
            Value::List(items) => out.extend(items.iter().cloned()),
            Value::Null => {}
            // A record (a branch's result, say) is one more item.
            other => out.push(other),
        }
    }
    out.truncate(MAX);
    Value::list(out)
}

fn fields(parts: Vec<Value>) -> Result<Value, String> {
    let mut out = Record::new();
    for (i, part) in parts.into_iter().enumerate() {
        match part {
            Value::Record(fields) => {
                for (k, v) in fields.iter() {
                    out.insert(k.clone(), v.clone());
                }
            }
            Value::Null => {}
            other => return Err(format!("of[{i}]: a record to merge, not {}", kind_of(&other))),
        }
    }
    Ok(Value::record(out))
}

fn by_key(parts: Vec<Value>, key: &str) -> Result<Value, String> {
    let mut order: Vec<String> = Vec::new();
    let mut joined: BTreeMap<String, Record> = BTreeMap::new();
    for (i, part) in parts.into_iter().enumerate() {
        for item in list_of(part, &format!("of[{i}]"))? {
            let Value::Record(fields) = item else {
                return Err(format!("of[{i}]: records to join, each with {key}"));
            };
            let id = fields.get(key).map_or_else(|| "null".to_owned(), Value::to_json);
            let into = joined.entry(id.clone()).or_insert_with(|| {
                order.push(id);
                Record::new()
            });
            for (k, v) in fields.iter() {
                into.insert(k.clone(), v.clone());
            }
        }
    }
    Ok(Value::list(
        order
            .into_iter()
            .filter_map(|id| joined.remove(&id))
            .take(MAX)
            .map(Value::record)
            .collect(),
    ))
}

/// Each part as a list of records.
fn record_lists(parts: Vec<Value>, what: &str) -> Result<Vec<Vec<Value>>, String> {
    let mut lists = Vec::with_capacity(parts.len());
    for (i, part) in parts.into_iter().enumerate() {
        let items = list_of(part, &format!("of[{i}]"))?;
        if let Some(other) = items.iter().find(|v| !matches!(v, Value::Record(_))) {
            return Err(format!("of[{i}]: records to {what}, not {}", kind_of(other)));
        }
        lists.push(items);
    }
    Ok(lists)
}

/// Records made one, in their inputs' order: where two have a field, the preferred one's value stays - unless it is
/// blank and the other's is not.
fn joined<'a>(records: impl IntoIterator<Item = &'a Value>, prefer: Prefer) -> Value {
    let mut out = Record::new();
    for record in records {
        let Value::Record(fields) = record else { continue };
        for (k, v) in fields.iter() {
            match out.get(k) {
                None => {
                    out.insert(k.clone(), v.clone());
                }
                Some(Value::Null) if !v.is_null() => {
                    out.insert(k.clone(), v.clone());
                }
                Some(_) if prefer == Prefer::Last && !v.is_null() => {
                    out.insert(k.clone(), v.clone());
                }
                Some(_) => {}
            }
        }
    }
    Value::record(out)
}

fn too_many(n: usize) -> String {
    format!("the merge would make {n} items: at most {MAX}")
}

fn position(parts: Vec<Value>, prefer: Prefer, keep_unpaired: bool) -> Result<Value, String> {
    let lists = record_lists(parts, "pair")?;
    let lengths = lists.iter().map(Vec::len);
    let n = if keep_unpaired {
        lengths.max().unwrap_or(0)
    } else {
        lengths.min().unwrap_or(0)
    };
    if n > MAX {
        return Err(too_many(n));
    }
    Ok(Value::list(
        (0..n)
            .map(|i| joined(lists.iter().filter_map(|l| l.get(i)), prefer))
            .collect(),
    ))
}

fn combinations(parts: Vec<Value>, prefer: Prefer) -> Result<Value, String> {
    let lists = record_lists(parts, "combine")?;
    let mut n: usize = 1;
    for l in &lists {
        n = n.checked_mul(l.len()).ok_or_else(|| too_many(usize::MAX))?;
    }
    if n > MAX {
        return Err(too_many(n));
    }
    let mut out = Vec::with_capacity(n);
    // Counting through the combinations, the last list's item changing fastest.
    let mut at = vec![0usize; lists.len()];
    for _ in 0..n {
        out.push(joined(
            lists.iter().zip(&at).filter_map(|(l, i)| l.get(*i)),
            prefer,
        ));
        for (place, list) in at.iter_mut().zip(&lists).rev() {
            *place += 1;
            if *place < list.len() {
                break;
            }
            *place = 0;
        }
    }
    Ok(Value::list(out))
}

/// What a record matches by: its fields' values as text, or none when one is missing or blank (it matches nothing).
pub(super) fn match_key(record: &Value, fields: &[&str]) -> Option<String> {
    let Value::Record(r) = record else { return None };
    let mut key = String::new();
    for (i, field) in fields.iter().enumerate() {
        let value = r.get(*field).filter(|v| !v.is_null())?;
        if i > 0 {
            key.push('\u{1f}');
        }
        key.push_str(&crate::template::as_text(value));
    }
    Some(key)
}

fn matched(parts: Vec<Value>, m: &Merge) -> Result<Value, String> {
    let mut lists = record_lists(parts, "match").map(Vec::into_iter)?;
    let (first, second) = (lists.next().unwrap_or_default(), lists.next().unwrap_or_default());
    let left: Vec<&str> = m.on.iter().map(|(a, _)| a.as_str()).collect();
    let right: Vec<&str> = m.on.iter().map(|(_, b)| b.as_str()).collect();
    // The second list's records by what they match on, in their order.
    let mut index: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, r) in second.iter().enumerate() {
        if let Some(k) = match_key(r, &right) {
            index.entry(k).or_default().push(i);
        }
    }
    let mut second_matched = vec![false; second.len()];
    let mut out = Vec::new();
    let push = |out: &mut Vec<Value>, v: Value| {
        if out.len() >= MAX {
            return Err(too_many(out.len() + 1));
        }
        out.push(v);
        Ok(())
    };
    let mut first_unmatched = Vec::new();
    for a in &first {
        let mut found: &[usize] = match_key(a, &left)
            .and_then(|k| index.get(&k))
            .map_or(&[], Vec::as_slice);
        if m.first_match {
            found = found.get(..1).unwrap_or_default();
        }
        if found.is_empty() {
            first_unmatched.push(a);
            if matches!(m.join, Join::Left | Join::Outer) {
                push(&mut out, a.clone())?;
            }
            continue;
        }
        for &j in found {
            if let Some(flag) = second_matched.get_mut(j) {
                *flag = true;
            }
            if matches!(m.join, Join::Inner | Join::Left | Join::Outer)
                && let Some(b) = second.get(j)
            {
                push(&mut out, joined([a, b], m.prefer))?;
            }
        }
    }
    match m.join {
        Join::Inner | Join::Left => {}
        Join::Anti => {
            for a in first_unmatched {
                push(&mut out, a.clone())?;
            }
        }
        Join::Outer => {
            for (b, _) in second.iter().zip(&second_matched).filter(|(_, m)| !**m) {
                push(&mut out, b.clone())?;
            }
        }
        Join::Unmatched => {
            for a in first_unmatched {
                push(&mut out, a.clone())?;
            }
            for (b, _) in second.iter().zip(&second_matched).filter(|(_, m)| !**m) {
                push(&mut out, b.clone())?;
            }
        }
        Join::Right => {
            // Every record of the second list, in its order, with the first list's records it matches.
            let mut by_first: HashMap<String, Vec<usize>> = HashMap::new();
            for (i, a) in first.iter().enumerate() {
                if let Some(k) = match_key(a, &left) {
                    by_first.entry(k).or_default().push(i);
                }
            }
            for b in &second {
                let mut found: &[usize] = match_key(b, &right)
                    .and_then(|k| by_first.get(&k))
                    .map_or(&[], Vec::as_slice);
                if m.first_match {
                    found = found.get(..1).unwrap_or_default();
                }
                if found.is_empty() {
                    push(&mut out, b.clone())?;
                }
                for a in found.iter().filter_map(|&i| first.get(i)) {
                    push(&mut out, joined([a, b], m.prefer))?;
                }
            }
        }
    }
    Ok(Value::list(out))
}

/// Whether a value has something in it: not nothing, empty text, an empty list or an empty record.
fn has_something(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Text(t) => !t.is_empty(),
        Value::List(l) => !l.is_empty(),
        Value::Record(r) => !r.is_empty(),
        _ => true,
    }
}

fn choose(parts: Vec<Value>, take: Option<usize>) -> Value {
    match take {
        Some(n) => parts.into_iter().nth(n.saturating_sub(1)).unwrap_or(Value::Null),
        None => parts.into_iter().find(has_something).unwrap_or(Value::Null),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use serde_json::{Value as Json, json};

    use super::*;

    fn list(json: &str) -> Value {
        Value::parse_json(json).unwrap()
    }

    fn merge_of(mode: MergeMode, parts: &[&str], set: impl FnOnce(&mut Merge)) -> Result<Json, String> {
        let mut m = Merge {
            of: parts
                .iter()
                .map(|p| openduct_expr::compile("cel", p).unwrap())
                .collect(),
            mode,
            key: None,
            on: vec![("id".to_owned(), "id".to_owned())],
            join: Join::Inner,
            prefer: Prefer::Last,
            first_match: false,
            keep_unpaired: false,
            take: None,
        };
        set(&mut m);
        let names = vec![
            (
                "a".to_owned(),
                list(r#"[{"id": 1, "name": "Ada"}, {"id": 2, "name": "Bo"}, {"id": 3, "name": "Cy"}]"#),
            ),
            (
                "b".to_owned(),
                list(
                    r#"[{"id": "2", "city": "Oslo"}, {"id": 3, "city": "Lima"}, {"id": 3, "city": "Rome"}, {"id": 9, "city": "Kiev"}]"#,
                ),
            ),
        ];
        let value = Value::Null;
        let env = Env {
            value: &value,
            message: &Value::Null,
            names: &names,
        };
        merge(&m, &env).map(|v| serde_json::from_str(&v.to_json()).unwrap())
    }

    #[test]
    fn position_pairs_to_the_shortest_or_keeps_the_rest() {
        let short = merge_of(MergeMode::Position, &["a", "b"], |_| {}).unwrap();
        assert_eq!(
            short,
            json!([
                {"id": "2", "name": "Ada", "city": "Oslo"},
                {"id": 3, "name": "Bo", "city": "Lima"},
                {"id": 3, "name": "Cy", "city": "Rome"},
            ])
        );
        let all = merge_of(MergeMode::Position, &["a", "b"], |m| {
            m.keep_unpaired = true;
            m.prefer = Prefer::First;
        })
        .unwrap();
        assert_eq!(all[0], json!({"id": 1, "name": "Ada", "city": "Oslo"}));
        assert_eq!(all[3], json!({"id": 9, "city": "Kiev"}));
        let refused = merge_of(MergeMode::Position, &["a", "[1, 2]"], |_| {}).unwrap_err();
        assert!(
            refused.contains("of[1]: records to pair, not a number"),
            "{refused}"
        );
    }

    #[test]
    fn combinations_make_every_pair_and_stop_at_the_limit() {
        let all = merge_of(
            MergeMode::Combinations,
            &["a", "[{'size': 'S'}, {'size': 'L'}]"],
            |_| {},
        )
        .unwrap();
        assert_eq!(all.as_array().unwrap().len(), 6);
        assert_eq!(all[0], json!({"id": 1, "name": "Ada", "size": "S"}));
        assert_eq!(all[1], json!({"id": 1, "name": "Ada", "size": "L"}));
        assert_eq!(all[5], json!({"id": 3, "name": "Cy", "size": "L"}));
        assert_eq!(
            merge_of(MergeMode::Combinations, &["a", "[]"], |_| {}).unwrap(),
            json!([])
        );
        // 101 x 101 is more than 10,000.
        let big = format!("[{}]", vec!["{'x': 1}"; 101].join(","));
        let refused = merge_of(MergeMode::Combinations, &[&big, &big], |_| {}).unwrap_err();
        assert!(refused.contains("10201 items: at most 10000"), "{refused}");
    }

    #[test]
    fn a_match_joins_as_asked_numbers_and_their_text_alike() {
        let inner = merge_of(MergeMode::Match, &["a", "b"], |_| {}).unwrap();
        assert_eq!(
            inner,
            json!([
                {"id": "2", "name": "Bo", "city": "Oslo"},
                {"id": 3, "name": "Cy", "city": "Lima"},
                {"id": 3, "name": "Cy", "city": "Rome"},
            ])
        );
        let first = merge_of(MergeMode::Match, &["a", "b"], |m| {
            m.first_match = true;
            m.prefer = Prefer::First;
        })
        .unwrap();
        assert_eq!(
            first,
            json!([{"id": 2, "name": "Bo", "city": "Oslo"}, {"id": 3, "name": "Cy", "city": "Lima"}])
        );
        let left = merge_of(MergeMode::Match, &["a", "b"], |m| m.join = Join::Left).unwrap();
        assert_eq!(left[0], json!({"id": 1, "name": "Ada"}));
        assert_eq!(left.as_array().unwrap().len(), 4);
        let right = merge_of(MergeMode::Match, &["a", "b"], |m| m.join = Join::Right).unwrap();
        assert_eq!(right[0], json!({"id": "2", "name": "Bo", "city": "Oslo"}));
        assert_eq!(right[3], json!({"id": 9, "city": "Kiev"}));
        assert_eq!(right.as_array().unwrap().len(), 4);
        let outer = merge_of(MergeMode::Match, &["a", "b"], |m| m.join = Join::Outer).unwrap();
        assert_eq!(outer.as_array().unwrap().len(), 5);
        assert_eq!(outer[0], json!({"id": 1, "name": "Ada"}));
        assert_eq!(outer[4], json!({"id": 9, "city": "Kiev"}));
        let anti = merge_of(MergeMode::Match, &["a", "b"], |m| m.join = Join::Anti).unwrap();
        assert_eq!(anti, json!([{"id": 1, "name": "Ada"}]));
        let unmatched = merge_of(MergeMode::Match, &["a", "b"], |m| m.join = Join::Unmatched).unwrap();
        assert_eq!(
            unmatched,
            json!([{"id": 1, "name": "Ada"}, {"id": 9, "city": "Kiev"}])
        );
    }

    #[test]
    fn a_match_on_fields_named_differently_and_blanks_never_match() {
        let out = merge_of(
            MergeMode::Match,
            &[
                "[{'customer': 'c1', 'total': 5}, {'customer': null, 'total': 7}, {'total': 9}]",
                "[{'id': 'c1', 'email': 'c1@example.com'}, {'id': null, 'email': 'x@example.com'}]",
            ],
            |m| {
                m.on = vec![("customer".to_owned(), "id".to_owned())];
                m.join = Join::Left;
            },
        )
        .unwrap();
        assert_eq!(
            out,
            json!([
                {"customer": "c1", "total": 5, "id": "c1", "email": "c1@example.com"},
                {"customer": null, "total": 7},
                {"total": 9},
            ])
        );
        let two = merge_of(
            MergeMode::Match,
            &[
                "[{'a': 1, 'b': 2, 'x': 'yes'}, {'a': 1, 'b': 3}]",
                "[{'a': 1, 'b': 2, 'y': 'too'}]",
            ],
            |m| m.on = vec![("a".to_owned(), "a".to_owned()), ("b".to_owned(), "b".to_owned())],
        )
        .unwrap();
        assert_eq!(two, json!([{"a": 1, "b": 2, "x": "yes", "y": "too"}]));
        // A blank never wins over a value, whichever is preferred.
        let blank = merge_of(
            MergeMode::Match,
            &["[{'id': 1, 'note': 'kept'}]", "[{'id': 1, 'note': null}]"],
            |_| {},
        )
        .unwrap();
        assert_eq!(blank, json!([{"id": 1, "note": "kept"}]));
        assert!(
            merge_of(MergeMode::Match, &["a", "'text'"], |_| {})
                .unwrap_err()
                .contains("a list")
        );
        // Matches past the limit are refused, not cut short.
        let many = format!("[{}]", vec!["{'id': 1}"; 101].join(","));
        let refused = merge_of(MergeMode::Match, &[&many, &many], |_| {}).unwrap_err();
        assert!(refused.contains("at most 10000"), "{refused}");
    }

    #[test]
    fn choose_takes_the_input_that_has_something_or_the_one_named() {
        assert_eq!(
            merge_of(
                MergeMode::Choose,
                &["null", "[]", "''", "{'went': 'else'}", "a"],
                |_| {}
            )
            .unwrap(),
            json!({"went": "else"})
        );
        assert_eq!(
            merge_of(MergeMode::Choose, &["null", "[]"], |_| {}).unwrap(),
            Json::Null
        );
        assert_eq!(
            merge_of(MergeMode::Choose, &["a", "[]"], |m| m.take = Some(2)).unwrap(),
            json!([])
        );
    }

    #[test]
    fn the_older_modes_are_as_they_were() {
        assert_eq!(
            merge_of(MergeMode::Append, &["[1]", "null", "{'a': 1}"], |_| {}).unwrap(),
            json!([1, {"a": 1}])
        );
        assert_eq!(
            merge_of(MergeMode::Fields, &["{'a': 1, 'b': 1}", "{'b': 2}"], |_| {}).unwrap(),
            json!({"a": 1, "b": 2})
        );
        let joined = merge_of(
            MergeMode::Key,
            &["[{'id': 1, 'a': 1}]", "[{'id': 1, 'b': 2}, {'id': 2}]"],
            |m| {
                m.key = Some("id".to_owned());
            },
        )
        .unwrap();
        assert_eq!(joined, json!([{"id": 1, "a": 1, "b": 2}, {"id": 2}]));
    }
}
