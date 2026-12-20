// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `match` step: what was typed, the rows, the fields compared, and how sure a match has to be.

use serde_json::{Map, Value as Json};

use super::super::Reader;
use super::only;
use crate::data::MatchStep;

/// The most fields compared, of each kind.
const MAX_FIELDS: usize = 10;
/// The most matches given.
const MOST_MATCHES: u64 = 50;
/// Unless said: five matches, of rows scoring at least 0.4; the best clear at 0.6 or more and 0.15 ahead.
const LIMIT: usize = 5;
const LEAST: u32 = 400_000;
const CLEAR: (u32, u32) = (600_000, 150_000);

/// Field names, given as one name or a list of them.
fn names(s: &Map<String, Json>, name: &str, at: &str) -> Result<Vec<String>, String> {
    let given = match s.get(name) {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::String(one)) => vec![one.clone()],
        Some(Json::Array(many)) => many
            .iter()
            .map(|n| n.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| format!("{at}.{name}: field names, as [name, brand]"))?,
        Some(_) => return Err(format!("{at}.{name}: field names, as [name, brand]")),
    };
    if given.len() > MAX_FIELDS || given.iter().any(|n| n.trim().is_empty()) {
        return Err(format!("{at}.{name}: up to {MAX_FIELDS} field names"));
    }
    Ok(given)
}

/// A share from 0 to 1, in millionths.
fn share(v: &Json, at: &str) -> Result<u32, String> {
    v.as_f64()
        .filter(|n| (0.0..=1.0).contains(n))
        // 0 to 1,000,000: inside a u32, and never negative.
        .map(|n| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            {
                (n * 1_000_000.0).round() as u32
            }
        })
        .ok_or_else(|| format!("{at}: a number from 0 to 1"))
}

impl Reader {
    pub(super) fn matching(&self, s: &Map<String, Json>, at: &str) -> Result<MatchStep, String> {
        only(
            s,
            at,
            &["text", "from", "fields", "exact", "limit", "least", "clear"],
        )?;
        let text = s
            .get("text")
            .ok_or_else(|| format!("{at}.text: what was typed, as {{{{ value.message }}}}"))?;
        let from = s
            .get("from")
            .ok_or_else(|| format!("{at}.from: the rows, as {{{{ steps.products.rows }}}}"))?;
        let fields = names(s, "fields", at)?;
        let exact = names(s, "exact", at)?;
        if fields.is_empty() && exact.is_empty() {
            return Err(format!(
                "{at}.fields: the fields what was typed is compared with, as [name, brand, synonyms]"
            ));
        }
        let limit = match s.get("limit").filter(|v| !v.is_null()) {
            None => LIMIT,
            Some(v) => v
                .as_u64()
                .filter(|n| (1..=MOST_MATCHES).contains(n))
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| format!("{at}.limit: how many matches are given, 1 to {MOST_MATCHES}"))?,
        };
        let least = match s.get("least").filter(|v| !v.is_null()) {
            None => LEAST,
            Some(v) => share(v, &format!("{at}.least"))?,
        };
        let clear = match s.get("clear").filter(|v| !v.is_null()) {
            None => CLEAR,
            Some(Json::Object(c)) => {
                let at = format!("{at}.clear");
                only(c, &at, &["least", "ahead"])?;
                let part = |name: &str, unless: u32| match c.get(name).filter(|v| !v.is_null()) {
                    None => Ok(unless),
                    Some(v) => share(v, &format!("{at}.{name}")),
                };
                (part("least", CLEAR.0)?, part("ahead", CLEAR.1)?)
            }
            Some(_) => {
                return Err(format!(
                    "{at}.clear: {{ least, ahead }}, as {{ least: 0.6, ahead: 0.15 }}"
                ));
            }
        };
        Ok(MatchStep {
            text: self.template(text, &format!("{at}.text"))?,
            from: self.template(from, &format!("{at}.from"))?,
            fields,
            exact,
            limit,
            least,
            clear,
        })
    }
}
