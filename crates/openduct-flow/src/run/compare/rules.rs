// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Two values compared, field by field and path by path: records deeply (`address.city`), each field as its rule
//! says - text with or without capitals, numbers within an amount or a share, lists as sets or in order, addresses
//! without what only tracks a visit, colours within a distance, JSON with lists too (`tags[2]`) - and every change
//! named by its path, with what it was and what it is.

use std::collections::BTreeSet;

use openduct_expr::{Record, Value};
use rust_decimal::Decimal;

use super::colour;
use crate::data::{As, Rule, Within};

/// The query fields an address may carry only to track a visit or to load a file afresh: left out when addresses
/// are compared as `url`.
const NOT_THE_PAGE: &[&str] = &[
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "fbclid",
    "msclkid",
    "yclid",
    "igshid",
    "mc_cid",
    "mc_eid",
    "_ga",
    "_gl",
    "ref_src",
    "v",
    "ver",
    "version",
    "cb",
    "cachebust",
    "cachebuster",
    "cache_bust",
    "nocache",
    "_",
    "_t",
    "ts",
    "timestamp",
];

/// How a step compares: its rules, the fields and paths it never compares, and whether loosely.
#[derive(Debug, Clone, Copy)]
pub(super) struct How<'a> {
    pub rules: &'a [(String, Rule)],
    pub ignore: &'a [String],
    pub loosely: bool,
}

/// What changed at a path: what it was, and what it is.
#[derive(Debug, Clone)]
pub(super) struct Change {
    pub path: String,
    pub before: Value,
    pub after: Value,
}

impl How<'_> {
    fn rule(&self, path: &str) -> Option<&Rule> {
        self.rules.iter().find(|(p, _)| p == path).map(|(_, r)| r)
    }

    fn ignored(&self, path: &str) -> bool {
        self.ignore.iter().any(|i| i == path)
    }

    /// Whether the field `name` of two records differs.
    pub(super) fn differs(&self, name: &str, before: Option<&Value>, after: Option<&Value>) -> bool {
        let mut out = Vec::new();
        self.changes(name, before, after, &mut out);
        !out.is_empty()
    }

    /// The changes from `before` to `after` at `path`, added to `out`: a record is compared field by field unless a
    /// rule says how; under `as: json`, lists are compared item by item too.
    pub(super) fn changes(
        &self,
        path: &str,
        before: Option<&Value>,
        after: Option<&Value>,
        out: &mut Vec<Change>,
    ) {
        self.walk(path, before, after, None, out);
    }

    fn walk(
        &self,
        path: &str,
        before: Option<&Value>,
        after: Option<&Value>,
        json: Option<&Rule>,
        out: &mut Vec<Change>,
    ) {
        if self.ignored(path) {
            return;
        }
        let rule = self.rule(path).or(json);
        let deep = rule.is_none_or(|r| r.kind == As::Json);
        let json = rule.filter(|r| r.kind == As::Json);
        match (before, after) {
            (Some(Value::Record(b)), Some(Value::Record(a))) if deep => {
                for name in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
                    self.walk(&format!("{path}.{name}"), b.get(name), a.get(name), json, out);
                }
            }
            (Some(Value::List(b)), Some(Value::List(a))) if json.is_some() => {
                for i in 0..a.len().max(b.len()) {
                    self.walk(&format!("{path}[{i}]"), b.get(i), a.get(i), json, out);
                }
            }
            _ => {
                let (b, a) = (before.unwrap_or(&Value::Null), after.unwrap_or(&Value::Null));
                if !alike(rule, self.loosely, b, a) {
                    out.push(Change {
                        path: path.to_owned(),
                        before: b.clone(),
                        after: a.clone(),
                    });
                }
            }
        }
    }
}

/// A value as it is compared without a rule: missing is blank; loosely, as trimmed text (`1` is `"1"`, `""` is
/// blank).
fn compared(v: &Value, loosely: bool) -> Value {
    match v {
        Value::Null => Value::Null,
        v if loosely => {
            let text = crate::template::as_text(v);
            let text = text.trim();
            if text.is_empty() {
                Value::Null
            } else {
                Value::text(text)
            }
        }
        v => v.clone(),
    }
}

/// Whether two values are the same: numbers by size, records field by field (missing is blank), lists item by item.
pub(super) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y,
        (Value::Text(x), Value::Text(y)) => x == y,
        (Value::Time(x), Value::Time(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        (Value::List(x), Value::List(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| same(p, q))
        }
        (Value::Record(x), Value::Record(y)) => {
            let field = |r: &Record, k: &str| r.get(k).cloned().unwrap_or(Value::Null);
            x.keys().chain(y.keys()).all(|k| same(&field(x, k), &field(y, k)))
        }
        _ => a.to_json() == b.to_json(),
    }
}

fn number(v: &Value) -> Option<Decimal> {
    match v {
        Value::Number(n) => Some(*n),
        Value::Text(t) => t.trim().parse().ok(),
        _ => None,
    }
}

fn numbers(before: &Value, after: &Value, within: Option<Within>) -> bool {
    let (Some(b), Some(a)) = (number(before), number(after)) else {
        return same(&compared(before, true), &compared(after, true));
    };
    let apart = (a - b).abs();
    match within {
        None => apart.is_zero(),
        Some(Within::Amount(most)) => apart <= most,
        Some(Within::Share(share)) => apart <= share * b.abs(),
    }
}

/// A list as a set: each item once, numbers by size.
fn set_of(v: &Value) -> Option<BTreeSet<String>> {
    let Value::List(items) = v else { return None };
    Some(
        items
            .iter()
            .map(|item| match item {
                Value::Number(n) => n.normalize().to_string(),
                other => other.to_json(),
            })
            .collect(),
    )
}

/// An address as it is compared: scheme and host in small letters, no `#part`, and its query without what only
/// tracks a visit or busts a cache, in order. A text that is not an address is compared trimmed.
pub(super) fn url_of(v: &Value) -> String {
    let text = crate::template::as_text(v);
    let text = text.trim();
    let Ok(mut url) = reqwest::Url::parse(text) else {
        return text.to_owned();
    };
    url.set_fragment(None);
    let mut kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| {
            let k = k.to_ascii_lowercase();
            !k.starts_with("utm_") && !NOT_THE_PAGE.contains(&k.as_str())
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    kept.sort();
    if kept.is_empty() {
        url.set_query(None);
    } else {
        url.query_pairs_mut().clear().extend_pairs(kept);
    }
    url.to_string()
}

/// Whether two leaves are alike, as their rule says.
fn alike(rule: Option<&Rule>, loosely: bool, before: &Value, after: &Value) -> bool {
    let Some(rule) = rule else {
        return same(&compared(before, loosely), &compared(after, loosely));
    };
    match rule.kind {
        As::Text => {
            let text = |v: &Value| {
                let t = crate::template::as_text(v).trim().to_owned();
                if rule.case { t } else { t.to_lowercase() }
            };
            text(before) == text(after)
        }
        As::Number => numbers(before, after, rule.within),
        As::Set => match (set_of(before), set_of(after)) {
            (Some(b), Some(a)) => a == b,
            _ => same(before, after),
        },
        As::List | As::Json => same(before, after),
        As::Url => url_of(before) == url_of(after),
        As::Colour => colour::alike(before, after, rule.within),
    }
}

/// A value in a few words, for a summary: blank, a text as it is, anything else as JSON, cut at 80 characters.
fn shown(v: &Value) -> String {
    let text = match v {
        Value::Null => return "(blank)".to_owned(),
        Value::Text(t) if t.trim().is_empty() => return "(blank)".to_owned(),
        Value::Text(t) => t.to_string(),
        other => other.to_json(),
    };
    if text.chars().count() > 80 {
        format!("{}…", text.chars().take(79).collect::<String>())
    } else {
        text
    }
}

/// The changes in plain words: "primary colour #0B5FBF → #1A73E8; heading font Inter → Roboto".
pub(super) fn said(changes: &[Change]) -> String {
    changes
        .iter()
        .map(|c| {
            format!(
                "{} {} → {}",
                c.path.replace('_', " "),
                shown(&c.before),
                shown(&c.after)
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}
