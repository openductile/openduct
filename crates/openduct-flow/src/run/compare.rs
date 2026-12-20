// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Two lists of records compared, matched on fields as a merge matches them: the records the same in both, those
//! in both that differ (with the fields that do), and those only in one. Two records of one list with the same key
//! are matched with the other's in their order. Or one list against what the step kept of it on its last run
//! ([`last_time`]). Either way each field is compared as its rule says ([`rules`]).

use std::collections::{HashMap, VecDeque};

use openduct_expr::{Record, Value};

use super::MAX_ITEMS;
use super::merge::match_key;
use super::more::{kind_of, list_of};
use crate::data::CompareStep;

mod colour; // colours compared, within a distance
mod kept; // where the list is kept between runs
mod last_time; // what is new, changed, missing, gone or failed
mod rules; // how fields are compared

pub(super) use kept::against_last_time; // used by the data steps
use rules::How;

fn records(value: Value, what: &str) -> Result<Vec<Value>, String> {
    let items = list_of(value, what)?;
    if items.len() > MAX_ITEMS {
        return Err(format!(
            "{what}: a list of {} items: at most {MAX_ITEMS}",
            items.len()
        ));
    }
    if let Some(other) = items.iter().find(|v| !matches!(v, Value::Record(_))) {
        return Err(format!("{what}: records to compare, not {}", kind_of(other)));
    }
    Ok(items)
}

/// The fields of `a` and `b` that differ, in `a`'s order then `b`'s.
fn differing(a: &Record, b: &Record, step: &CompareStep, keys: (&[&str], &[&str])) -> Vec<String> {
    let names: Vec<&String> = match &step.fields {
        Some(only) => only.iter().collect(),
        None => {
            let mut all: Vec<&String> = a.keys().collect();
            all.extend(b.keys().filter(|k| !a.contains_key(*k)));
            all.retain(|k| !keys.0.contains(&k.as_str()) && !keys.1.contains(&k.as_str()));
            all
        }
    };
    names
        .into_iter()
        .filter(|n| {
            let how = How {
                rules: &step.rules,
                ignore: &step.ignore,
                loosely: step.loosely,
            };
            how.differs(n, b.get(*n), a.get(*n))
        })
        .cloned()
        .collect()
}

pub(super) fn compare(step: &CompareStep, a: Value, b: Value) -> Result<Value, String> {
    let (a, b) = (records(a, "a")?, records(b, "b")?);
    let a_keys: Vec<&str> = step.on.iter().map(|(x, _)| x.as_str()).collect();
    let b_keys: Vec<&str> = step.on.iter().map(|(_, y)| y.as_str()).collect();
    let mut index: HashMap<String, VecDeque<usize>> = HashMap::new();
    for (i, r) in b.iter().enumerate() {
        if let Some(k) = match_key(r, &b_keys) {
            index.entry(k).or_default().push_back(i);
        }
    }
    let mut paired = vec![false; b.len()];
    let (mut same, mut different, mut only_a) = (Vec::new(), Vec::new(), Vec::new());
    for record in a {
        let found = match_key(&record, &a_keys).and_then(|k| index.get_mut(&k)?.pop_front());
        let Some(j) = found else {
            only_a.push(record);
            continue;
        };
        if let Some(p) = paired.get_mut(j) {
            *p = true;
        }
        let other = b.get(j).cloned().unwrap_or(Value::Null);
        let (Value::Record(ra), Value::Record(rb)) = (&record, &other) else {
            continue;
        };
        let fields = differing(ra, rb, step, (&a_keys, &b_keys));
        if fields.is_empty() {
            same.push(record);
        } else {
            let mut d = Record::new();
            d.insert("a".to_owned(), record.clone());
            d.insert("b".to_owned(), other.clone());
            d.insert(
                "fields".to_owned(),
                Value::list(fields.into_iter().map(Value::text).collect()),
            );
            different.push(Value::record(d));
        }
    }
    let only_b: Vec<Value> = b
        .into_iter()
        .zip(paired)
        .filter_map(|(r, p)| (!p).then_some(r))
        .collect();
    let mut out = Record::new();
    out.insert("same".to_owned(), Value::list(same));
    out.insert("different".to_owned(), Value::list(different));
    out.insert("only_in_a".to_owned(), Value::list(only_a));
    out.insert("only_in_b".to_owned(), Value::list(only_b));
    Ok(Value::record(out))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::{Value as Json, json};

    use super::*;

    fn step(on: &[(&str, &str)], fields: Option<&[&str]>, ignore: &[&str], loosely: bool) -> CompareStep {
        CompareStep {
            a: crate::template::Template::compile("{{ value.a }}", "cel").unwrap(),
            b: Some(crate::template::Template::compile("{{ value.b }}", "cel").unwrap()),
            on: on
                .iter()
                .map(|(x, y)| ((*x).to_owned(), (*y).to_owned()))
                .collect(),
            fields: fields.map(|f| f.iter().map(|s| (*s).to_owned()).collect()),
            ignore: ignore.iter().map(|s| (*s).to_owned()).collect(),
            loosely,
            rules: Vec::new(),
            last_time: None,
        }
    }

    fn run(s: &CompareStep, a: Json, b: Json) -> Json {
        let out = compare(s, Value::from_json(&a), Value::from_json(&b)).unwrap();
        serde_json::from_str(&out.to_json()).unwrap()
    }

    #[test]
    fn records_are_the_same_different_or_only_in_one() {
        let crm = json!([
            {"email": "ada@shop.example", "plan": "pro", "seats": 3},
            {"email": "bo@shop.example", "plan": "free", "seats": 1},
            {"email": "cy@shop.example", "plan": "pro", "seats": 5},
            {"plan": "pro"}
        ]);
        let sheet = json!([
            {"email": "cy@shop.example", "plan": "team", "seats": 5, "note": "upgraded"},
            {"email": "ada@shop.example", "plan": "pro", "seats": 3.0},
            {"email": "di@shop.example", "plan": "free", "seats": 1}
        ]);
        let out = run(&step(&[("email", "email")], None, &[], false), crm, sheet);
        assert_eq!(
            out["same"],
            json!([{"email": "ada@shop.example", "plan": "pro", "seats": 3}])
        );
        assert_eq!(out["different"][0]["fields"], json!(["plan", "note"]));
        assert_eq!(out["different"][0]["a"]["plan"], "pro");
        assert_eq!(out["different"][0]["b"]["plan"], "team");
        // A record with no key matches nothing.
        assert_eq!(
            out["only_in_a"],
            json!([{"email": "bo@shop.example", "plan": "free", "seats": 1}, {"plan": "pro"}])
        );
        assert_eq!(
            out["only_in_b"],
            json!([{"email": "di@shop.example", "plan": "free", "seats": 1}])
        );
    }

    #[test]
    fn fields_named_differently_some_fields_only_some_ignored_and_loosely() {
        let orders = json!([{"order_id": 41, "total": 12.5, "status": "paid", "synced_at": "2026-12-01"}]);
        let erp = json!([{"id": "41", "total": "12.50", "status": "paid", "synced_at": "2026-12-04"}]);
        let by_id = [("order_id", "id")];
        // The key matches as text: 41 and "41" are one. Strictly, the total's number and text differ.
        let strict = run(
            &step(&by_id, None, &["synced_at"], false),
            orders.clone(),
            erp.clone(),
        );
        assert_eq!(strict["different"][0]["fields"], json!(["total"]));
        // Loosely, as text: 12.5 is not "12.50" - text is text - but blank and missing are one.
        let loose = run(
            &step(&by_id, None, &["synced_at", "total"], true),
            orders.clone(),
            erp.clone(),
        );
        assert_eq!(loose["same"].as_array().unwrap().len(), 1);
        let only_status = run(&step(&by_id, Some(&["status"]), &[], false), orders, erp);
        assert_eq!(only_status["same"].as_array().unwrap().len(), 1);
        let blanks = run(
            &step(&[("id", "id")], None, &[], true),
            json!([{"id": 1, "note": ""}]),
            json!([{"id": 1, "note": null, "phone": " "}]),
        );
        assert_eq!(blanks["same"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn repeated_keys_pair_in_order_and_what_is_not_records_is_refused() {
        let out = run(
            &step(&[("sku", "sku")], None, &[], false),
            json!([{"sku": "hat", "qty": 1}, {"sku": "hat", "qty": 2}]),
            json!([{"sku": "hat", "qty": 1}]),
        );
        assert_eq!(out["same"], json!([{"sku": "hat", "qty": 1}]));
        assert_eq!(out["only_in_a"], json!([{"sku": "hat", "qty": 2}]));
        let s = step(&[("id", "id")], None, &[], false);
        let refused = compare(&s, Value::from_json(&json!([1, 2])), Value::Null).unwrap_err();
        assert_eq!(refused, "a: records to compare, not a number");
        let refused = compare(&s, Value::Null, Value::from_json(&json!("x"))).unwrap_err();
        assert_eq!(refused, "b: a list, not text");
        let many = Value::list(vec![Value::from_json(&json!({"id": 1})); MAX_ITEMS + 1]);
        assert!(
            compare(&s, many, Value::Null)
                .unwrap_err()
                .contains("at most 10000")
        );
        // Nothing on either side: nothing anywhere.
        assert_eq!(
            run(&s, Json::Null, json!([])),
            json!({"same": [], "different": [], "only_in_a": [], "only_in_b": []})
        );
    }
}

#[cfg(test)]
mod last_time_tests; // the rules, colours, and comparing against last time
