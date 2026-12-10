// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Checks in code on what a step gave - an AI step's answer above all: it equals a value, holds a text, fits a
//! pattern, is a number near another, or one of its fields does. A check is a comparison a person wrote into the
//! case; no model is asked whether an answer is good.
//!
//! ```yaml
//! checks:
//!   sort: { contains: refund }                        # the answer's text
//!   kind: { field: category, equals: refund }         # a field of the step's result
//!   fields:
//!     - { field: json.order, pattern: "^[0-9]{4}$" }
//!     - { field: json.total, within: 0.5, of: 120 }   # a number at most 0.5 away from 120
//! ```
//!
//! With no `field`, the check reads the step's `text` when its result has one, else its whole result. A field not
//! found in the result is looked for in the answer's text read as JSON, so a model asked for JSON is checked by
//! field too.

use rust_decimal::Decimal;
use serde_json::Value as Json;

/// The longest pattern, in characters.
const MAX_PATTERN: usize = 500;

/// What a check holds its value to.
#[derive(Debug, Clone)]
pub enum Holds {
    Equals(Json),
    Contains(String),
    Pattern(regex::Regex),
    /// A number at most `within` away from `of`.
    Within {
        of: Decimal,
        within: Decimal,
    },
}

/// One check on a step's result.
#[derive(Debug, Clone)]
pub struct Check {
    /// The field checked, as a path (`json.order`); none: the answer's text, or the whole result.
    pub field: Option<String>,
    pub holds: Holds,
    /// As it was written.
    source: Json,
}

impl PartialEq for Check {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Eq for Check {}

fn decimal(v: &Json) -> Option<Decimal> {
    match v {
        Json::Number(n) => openduct_expr::Value::parse_json(&n.to_string()).ok(),
        Json::String(s) => openduct_expr::Value::parse_json(s.trim()).ok(),
        _ => None,
    }
    .and_then(|v| match v {
        openduct_expr::Value::Number(n) => Some(n),
        _ => None,
    })
}

/// A value as a check's message shows it: short.
pub(crate) fn shown(v: &Json) -> String {
    let text = match v {
        Json::String(s) => format!("{s:?}"),
        other => other.to_string(),
    };
    if text.chars().count() > 80 {
        format!("{}...", text.chars().take(80).collect::<String>())
    } else {
        text
    }
}

/// Whether two values are the same: numbers by what they are worth (1 and 1.0), anything else as written.
pub(crate) fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(_), Json::Number(_)) => decimal(a) == decimal(b) && decimal(a).is_some() || a == b,
        _ => a == b,
    }
}

impl Check {
    /// Reads one check, or a list of them, written at `at`.
    pub fn read_all(source: &Json, at: &str) -> Result<Vec<Self>, String> {
        match source {
            Json::Array(list) => list.iter().map(|one| Self::read(one, at)).collect(),
            one => Ok(vec![Self::read(one, at)?]),
        }
    }

    fn read(source: &Json, at: &str) -> Result<Self, String> {
        let wrong = || {
            format!(
                "{at}: a check is one of equals, contains, pattern, or within with of - and a field when it reads one"
            )
        };
        let s = source.as_object().ok_or_else(wrong)?;
        if let Some(k) = s
            .keys()
            .find(|k| !["field", "equals", "contains", "pattern", "within", "of"].contains(&k.as_str()))
        {
            return Err(format!(
                "{at}: {k} is not part of a check (field, equals, contains, pattern, within, of)"
            ));
        }
        let field = match s.get("field") {
            None | Some(Json::Null) => None,
            Some(Json::String(f)) if !f.trim().is_empty() => Some(f.trim().to_owned()),
            Some(_) => return Err(format!("{at}: field: the field to check, as json.order")),
        };
        let text = |name: &str| -> Result<String, String> {
            s.get(name)
                .and_then(Json::as_str)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| format!("{at}: {name}: a text"))
        };
        let kinds: Vec<&str> = ["equals", "contains", "pattern", "within"]
            .into_iter()
            .filter(|k| s.contains_key(*k))
            .collect();
        let holds = match kinds.as_slice() {
            ["equals"] => Holds::Equals(s.get("equals").cloned().unwrap_or(Json::Null)),
            ["contains"] => Holds::Contains(text("contains")?),
            ["pattern"] => {
                let pattern = text("pattern")?;
                if pattern.chars().count() > MAX_PATTERN {
                    return Err(format!("{at}: pattern: at most {MAX_PATTERN} characters"));
                }
                Holds::Pattern(
                    regex::RegexBuilder::new(&pattern)
                        .size_limit(1 << 20)
                        .build()
                        .map_err(|e| format!("{at}: pattern: {e}"))?,
                )
            }
            ["within"] => {
                let number = |name: &str| {
                    s.get(name)
                        .and_then(decimal)
                        .ok_or_else(|| format!("{at}: {name}: a number, as within: 0.5 with of: 120"))
                };
                let within = number("within")?;
                if within.is_sign_negative() {
                    return Err(format!("{at}: within: how far the number may be, 0 or more"));
                }
                Holds::Within {
                    of: number("of")?,
                    within,
                }
            }
            _ => return Err(wrong()),
        };
        if s.contains_key("of") && !matches!(holds, Holds::Within { .. }) {
            return Err(format!("{at}: of: goes with within"));
        }
        Ok(Self {
            field,
            holds,
            source: source.clone(),
        })
    }

    /// The value it reads of a step's `result`.
    fn value_of(&self, result: &Json) -> Option<Json> {
        let Some(field) = &self.field else {
            return Some(
                result
                    .get("text")
                    .filter(|t| t.is_string())
                    .unwrap_or(result)
                    .clone(),
            );
        };
        let at = |from: &Json| {
            field
                .split('.')
                .try_fold(from, |v, part| match v {
                    Json::Array(list) => part.parse::<usize>().ok().and_then(|i| list.get(i)),
                    other => other.get(part),
                })
                .cloned()
        };
        at(result).or_else(|| {
            // An answer written as JSON in its text.
            let text = result.get("text").and_then(Json::as_str)?;
            let from = text.find(['{', '['])?;
            let parsed: Json =
                serde_json::from_str(text.get(from..)?.trim().trim_end_matches("```").trim()).ok()?;
            at(&parsed)
        })
    }

    /// Nothing when `result` passes; else what differed, in one line beginning with what was read.
    pub fn holds(&self, step: &str, result: &Json) -> Result<(), String> {
        let read = self
            .field
            .as_ref()
            .map_or_else(|| step.to_owned(), |f| format!("{step}.{f}"));
        let Some(got) = self.value_of(result) else {
            return Err(format!("{read}: the answer has no such field"));
        };
        let as_text = || match &got {
            Json::String(s) => s.clone(),
            other => other.to_string(),
        };
        match &self.holds {
            Holds::Equals(expected) => {
                let trimmed = match &got {
                    Json::String(s) => Json::String(s.trim().to_owned()),
                    other => other.clone(),
                };
                if same(expected, &trimmed)
                    || decimal(expected).is_some() && decimal(expected) == decimal(&trimmed)
                {
                    Ok(())
                } else {
                    Err(format!(
                        "{read}: expected {}, got {}",
                        shown(expected),
                        shown(&got)
                    ))
                }
            }
            Holds::Contains(part) => {
                if as_text().to_lowercase().contains(&part.to_lowercase()) {
                    Ok(())
                } else {
                    Err(format!(
                        "{read}: expected it to contain {part:?}, got {}",
                        shown(&got)
                    ))
                }
            }
            Holds::Pattern(pattern) => {
                if pattern.is_match(&as_text()) {
                    Ok(())
                } else {
                    Err(format!(
                        "{read}: expected it to fit the pattern {}, got {}",
                        pattern.as_str(),
                        shown(&got)
                    ))
                }
            }
            Holds::Within { of, within } => match decimal(&got) {
                Some(n) if (n - *of).abs() <= *within => Ok(()),
                Some(_) => Err(format!(
                    "{read}: expected a number within {} of {}, got {}",
                    within.normalize(),
                    of.normalize(),
                    shown(&got)
                )),
                None => Err(format!("{read}: expected a number, got {}", shown(&got))),
            },
        }
    }
}
