// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a merge step: lists one after another, records' fields made one, records joined on a key, items paired by
//! their place or in every combination, records of two lists matched on fields (as an inner, left, right, outer or
//! anti join, or what did not match), and the one input that has something (the branch that ran).

use openduct_expr::Compiled;
use serde_json::{Map, Value as Json};

use super::{Kind, Reader, text};

/// The most lists a merge takes.
const MAX_OF: usize = 20;
/// The most fields records are matched on.
const MAX_ON: usize = 10;

/// A merge: what it makes one, and how.
#[derive(Debug, Clone)]
pub struct Merge {
    pub of: Vec<Compiled>,
    pub mode: MergeMode,
    /// `key`: the field records are joined on.
    pub key: Option<String>,
    /// `match`: each field of the first list's records and the field of the second's it matches.
    pub on: Vec<(String, String)>,
    pub join: Join,
    /// Where both records have a field, whose value it keeps.
    pub prefer: Prefer,
    /// `match`: only the first record of the other list that matches, not every one.
    pub first_match: bool,
    /// `position`: the items of the longer lists past the shortest's end are kept, not left out.
    pub keep_unpaired: bool,
    /// `choose`: the input to take, from 1; none takes the first that has something.
    pub take: Option<usize>,
}

/// How a merge makes one of several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMode {
    /// The lists one after another.
    Append,
    /// The records' fields in one record, a later one's winning.
    Fields,
    /// The lists' records joined on a key: records with the same key made one.
    Key,
    /// The first items of each list made one record, then the second ones, and so on.
    Position,
    /// Every combination of one item of each list, each made one record.
    Combinations,
    /// The records of two lists matched on fields, as `join` says.
    Match,
    /// One of the inputs as it is: the first that has something, or the one `take` names.
    Choose,
}

/// Which records a match keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// Only the records that match, each pair made one.
    Inner,
    /// Every record of the first list, with the fields of the ones it matches.
    Left,
    /// Every record of the second list, with the fields of the ones it matches.
    Right,
    /// Every record of both: the ones that match made one, the others as they are.
    Outer,
    /// Only the first list's records that match none of the second's.
    Anti,
    /// The records of either list that match none of the other's: the first's, then the second's.
    Unmatched,
}

/// Where two records both have a field, whose value stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prefer {
    /// A later input's, as `fields` does.
    Last,
    /// An earlier input's.
    First,
}

fn only(s: &Map<String, Json>, at: &str, allowed: &[&str]) -> Result<(), String> {
    match s.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!(
            "{at}.{k}: not one of its settings ({})",
            allowed.join(", ")
        )),
        None => Ok(()),
    }
}

/// `on`: one field both lists' records have, a list of such fields, or each first-list field with the second-list
/// field it matches (`{customer_id: id}`).
pub(super) fn fields_on(given: Option<&Json>, at: &str) -> Result<Vec<(String, String)>, String> {
    let named = |v: &Json| {
        v.as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let pairs: Vec<(String, String)> = match given {
        Some(one @ Json::String(_)) => named(one).map(|f| vec![(f.clone(), f)]).unwrap_or_default(),
        Some(Json::Array(list)) => list
            .iter()
            .map(|v| named(v).map(|f| (f.clone(), f)))
            .collect::<Option<_>>()
            .ok_or_else(|| format!("{at}.on: field names, as [id, email]"))?,
        Some(Json::Object(m)) => m
            .iter()
            .map(|(k, v)| named(v).map(|f| (k.trim().to_owned(), f)))
            .collect::<Option<_>>()
            .ok_or_else(|| {
                format!("{at}.on: each first-list field with the second's, as {{customer_id: id}}")
            })?,
        _ => Vec::new(),
    };
    if pairs.is_empty() || pairs.iter().any(|(a, _)| a.is_empty()) {
        return Err(format!(
            "{at}.on: the fields records match on: id, [id, email], or {{customer_id: id}} when they differ"
        ));
    }
    if pairs.len() > MAX_ON {
        return Err(format!("{at}.on: at most {MAX_ON} fields"));
    }
    Ok(pairs)
}

impl Reader {
    pub(super) fn merge(&self, body: &Json, at: &str) -> Result<Kind, String> {
        let s = body
            .as_object()
            .ok_or_else(|| format!("{at}: a set of settings"))?;
        only(
            s,
            at,
            &[
                "of", "mode", "key", "on", "join", "prefer", "matches", "unpaired", "take",
            ],
        )?;
        let Some(Json::Array(list)) = s.get("of") else {
            return Err(format!(
                "{at}.of: the lists (or records) to merge, each an expression"
            ));
        };
        if list.is_empty() || list.len() > MAX_OF {
            return Err(format!("{at}.of: 1 to {MAX_OF} of them"));
        }
        let of: Vec<Compiled> = list
            .iter()
            .enumerate()
            .map(|(i, v)| self.expression(v, &format!("{at}.of[{i}]")))
            .collect::<Result<_, _>>()?;
        let mode = match text(s.get("mode")).unwrap_or("append") {
            "append" => MergeMode::Append,
            "fields" => MergeMode::Fields,
            "key" => MergeMode::Key,
            "position" => MergeMode::Position,
            "combinations" => MergeMode::Combinations,
            "match" => MergeMode::Match,
            "choose" => MergeMode::Choose,
            other => {
                return Err(format!(
                    "{at}.mode: append, fields, key, position, combinations, match or choose, not {other:?}"
                ));
            }
        };
        // Each setting belongs to the modes that read it: one given to another mode is a mistake said now.
        let belongs: &[(&str, &[MergeMode])] = &[
            ("key", &[MergeMode::Key]),
            ("on", &[MergeMode::Match]),
            ("join", &[MergeMode::Match]),
            ("matches", &[MergeMode::Match]),
            ("unpaired", &[MergeMode::Position]),
            ("take", &[MergeMode::Choose]),
            (
                "prefer",
                &[MergeMode::Position, MergeMode::Combinations, MergeMode::Match],
            ),
        ];
        for (name, modes) in belongs {
            if s.contains_key(*name) && !modes.contains(&mode) {
                return Err(format!(
                    "{at}.{name}: not a setting of mode {}",
                    text(s.get("mode")).unwrap_or("append")
                ));
            }
        }
        let key = text(s.get("key")).map(str::to_owned);
        if mode == MergeMode::Key && key.as_deref().is_none_or(|k| k.trim().is_empty()) {
            return Err(format!("{at}.key: the field records are joined on, as id"));
        }
        let on = if mode == MergeMode::Match {
            if of.len() != 2 {
                return Err(format!(
                    "{at}.of: a match takes two lists, the first and the second"
                ));
            }
            fields_on(s.get("on"), at)?
        } else {
            Vec::new()
        };
        let join = match text(s.get("join")).unwrap_or("inner") {
            "inner" => Join::Inner,
            "left" => Join::Left,
            "right" => Join::Right,
            "outer" => Join::Outer,
            "anti" => Join::Anti,
            "unmatched" => Join::Unmatched,
            other => {
                return Err(format!(
                    "{at}.join: inner, left, right, outer, anti or unmatched, not {other:?}"
                ));
            }
        };
        let prefer = match text(s.get("prefer")).unwrap_or("last") {
            "last" => Prefer::Last,
            "first" => Prefer::First,
            other => return Err(format!("{at}.prefer: last or first, not {other:?}")),
        };
        let first_match = match text(s.get("matches")).unwrap_or("all") {
            "all" => false,
            "first" => true,
            other => return Err(format!("{at}.matches: all or first, not {other:?}")),
        };
        let keep_unpaired = match text(s.get("unpaired")).unwrap_or("drop") {
            "drop" => false,
            "keep" => true,
            other => return Err(format!("{at}.unpaired: drop or keep, not {other:?}")),
        };
        let take = match s.get("take") {
            None | Some(Json::Null) => None,
            Some(v) => Some(
                v.as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| (1..=of.len()).contains(n))
                    .ok_or_else(|| format!("{at}.take: which input to take, 1 to {}", of.len()))?,
            ),
        };
        Ok(Kind::Merge(Box::new(Merge {
            of,
            mode,
            key,
            on,
            join,
            prefer,
            first_match,
            keep_unpaired,
            take,
        })))
    }
}
