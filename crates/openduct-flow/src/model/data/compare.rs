// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `compare` step's `rules`, and its `against: last_time` settings: `keep`, `gone_after`, `failed` and
//! `report_first`.

use rust_decimal::Decimal;
use serde_json::{Map, Value as Json};

use super::super::{Reader, text};
use super::MAX_NAMED;
use crate::data::{As, LastTime, Rule, Store, Within};

/// The furthest a colour's `within` may be: a distance of 100 is black from white.
const MOST_COLOUR_DISTANCE: u32 = 100;

/// A path into a record, as rules and `ignore` name one: field names joined by `.`.
fn path_problem(path: &str) -> bool {
    path.is_empty() || path.len() > 200 || path.split('.').any(|part| part.trim().is_empty())
}

/// A number given as a number or as its text.
fn decimal(v: &Json) -> Option<Decimal> {
    match v {
        Json::Number(n) => n.to_string().parse().ok(),
        Json::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn within(given: &Json, kind: As, at: &str) -> Result<Within, String> {
    match kind {
        As::Number => {
            let share = given.as_str().map(str::trim).and_then(|s| s.strip_suffix('%'));
            let parsed = match share {
                Some(n) => n.trim().parse::<Decimal>().ok().map(|n| Within::Share(n / Decimal::ONE_HUNDRED)),
                None => decimal(given).map(Within::Amount),
            };
            match parsed {
                Some(Within::Share(n) | Within::Amount(n)) if n.is_sign_negative() => None,
                Some(Within::Share(n)) if n > Decimal::TEN => None,
                other => other,
            }
            .ok_or_else(|| format!("{at}.within: how far apart two numbers may be, as 0.5 or 1%"))
        }
        As::Colour => decimal(given)
            .filter(|n| !n.is_sign_negative() && *n <= Decimal::from(MOST_COLOUR_DISTANCE))
            .map(Within::Amount)
            .ok_or_else(|| {
                format!(
                    "{at}.within: how far apart two colours may be, 0 to {MOST_COLOUR_DISTANCE} (2 is hard to see)"
                )
            }),
        _ => Err(format!("{at}.within: only for as: number or as: colour")),
    }
}

fn rule(given: &Json, at: &str) -> Result<Rule, String> {
    let kind_of = |name: Option<&str>| {
        name.and_then(As::of)
            .ok_or_else(|| format!("{at}.as: {}", As::NAMES))
    };
    match given {
        Json::String(name) => Ok(Rule {
            kind: kind_of(Some(name.trim()))?,
            within: None,
            case: true,
        }),
        Json::Object(r) => {
            if let Some(k) = r.keys().find(|k| !matches!(k.as_str(), "as" | "within" | "case")) {
                return Err(format!("{at}.{k}: not one of its settings (as, within, case)"));
            }
            let kind = kind_of(text(r.get("as")))?;
            let within = r
                .get("within")
                .filter(|v| !v.is_null())
                .map(|v| within(v, kind, at))
                .transpose()?;
            let case = match r.get("case") {
                None => true,
                Some(Json::Bool(b)) if kind == As::Text => *b,
                Some(Json::Bool(_)) => return Err(format!("{at}.case: only for as: text")),
                Some(_) => return Err(format!("{at}.case: false, for capitals not to count")),
            };
            Ok(Rule { kind, within, case })
        }
        _ => Err(format!(
            "{at}: how the field is compared, as set or {{ as: number, within: 1% }}"
        )),
    }
}

/// `rules`: each field, or path into one, with how it is compared.
pub(super) fn rules(given: Option<&Json>, at: &str) -> Result<Vec<(String, Rule)>, String> {
    let Some(given) = given.filter(|v| !v.is_null()) else {
        return Ok(Vec::new());
    };
    let Json::Object(all) = given else {
        return Err(format!(
            "{at}.rules: each field with how it is compared, as {{ palette: set, price: {{ as: number, within: 1% }} }}"
        ));
    };
    if all.len() > MAX_NAMED {
        return Err(format!("{at}.rules: at most {MAX_NAMED} fields"));
    }
    all.iter()
        .map(|(path, r)| {
            let path = path.trim();
            if path_problem(path) {
                return Err(format!(
                    "{at}.rules: {path:?} is not a field, or a path as address.city"
                ));
            }
            Ok((path.to_owned(), rule(r, &format!("{at}.rules.{path}"))?))
        })
        .collect()
}

/// Whether `ignore` names a field or path well.
pub(super) fn ignored_problem(names: &[String], at: &str) -> Result<(), String> {
    match names.iter().find(|n| path_problem(n)) {
        Some(bad) => Err(format!(
            "{at}.ignore: {bad:?} is not a field, or a path as address.updated_at"
        )),
        None => Ok(()),
    }
}

fn store(given: Option<&Json>, at: &str) -> Result<(Store, usize), String> {
    let wrong = || {
        format!(
            "{at}.keep: where the list is kept, as {{ in: state, history: 10 }} or {{ table: snapshots, history: 30 }}"
        )
    };
    let Some(given) = given.filter(|v| !v.is_null()) else {
        return Ok((Store::State, LastTime::HISTORY));
    };
    let Json::Object(k) = given else {
        return Err(wrong());
    };
    if let Some(bad) = k
        .keys()
        .find(|k| !matches!(k.as_str(), "in" | "table" | "history"))
    {
        return Err(format!(
            "{at}.keep.{bad}: not one of its settings (in, table, history)"
        ));
    }
    let store = match (text(k.get("in")), text(k.get("table"))) {
        (None | Some("state"), None) => Store::State,
        (None | Some("table"), Some(table)) => {
            if let Some(why) = crate::tables::name_problem(table.trim()) {
                return Err(format!("{at}.keep.table: {why}"));
            }
            Store::Table(table.trim().to_owned())
        }
        (Some("table"), None) => return Err(format!("{at}.keep.table: the data table's name")),
        _ => return Err(wrong()),
    };
    let history = match k.get("history") {
        None | Some(Json::Null) => LastTime::HISTORY,
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= LastTime::MOST_HISTORY)
            .ok_or_else(|| {
                format!(
                    "{at}.keep.history: how many earlier versions of each item are kept, 0 to {}",
                    LastTime::MOST_HISTORY
                )
            })?,
    };
    Ok((store, history))
}

impl Reader {
    /// `against: last_time` and what goes with it; none for two lists, refusing what only goes with it.
    pub(super) fn last_time(
        &self,
        s: &Map<String, Json>,
        name: &str,
        at: &str,
    ) -> Result<Option<LastTime>, String> {
        const ONLY: [&str; 4] = ["keep", "gone_after", "failed", "report_first"];
        match text(s.get("against")) {
            None if s.get("against").is_none_or(Json::is_null) => {
                if let Some(k) = ONLY.iter().find(|k| s.contains_key(**k)) {
                    return Err(format!(
                        "{at}.{k}: only with against: last_time, which compares the list with the one kept last run"
                    ));
                }
                return Ok(None);
            }
            Some("last_time") => {}
            _ => {
                return Err(format!(
                    "{at}.against: last_time - the list compared with what this step kept of it on its last run"
                ));
            }
        }
        if s.contains_key("b") {
            return Err(format!(
                "{at}.b: not with against: last_time, which compares a with the list kept on the last run"
            ));
        }
        let (store, history) = store(s.get("keep"), at)?;
        let gone_after = match s.get("gone_after") {
            None | Some(Json::Null) => 1,
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=LastTime::MOST_GONE_AFTER).contains(n))
                .ok_or_else(|| {
                    format!(
                        "{at}.gone_after: how many runs in a row an item is missing from before it is gone, 1 to {}",
                        LastTime::MOST_GONE_AFTER
                    )
                })?,
        };
        let failed = s
            .get("failed")
            .filter(|v| !v.is_null())
            .map(|v| self.template(v, &format!("{at}.failed")))
            .transpose()?;
        let report_first = match s.get("report_first") {
            None | Some(Json::Null) => false,
            Some(Json::Bool(b)) => *b,
            Some(_) => return Err(format!("{at}.report_first: true or false")),
        };
        Ok(Some(LastTime {
            name: name.to_owned(),
            store,
            history,
            gone_after,
            failed,
            report_first,
        }))
    }
}
