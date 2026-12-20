// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `match` step: what someone typed, matched to the rows of a list. A code or barcode typed letter for letter
//! wins outright; otherwise rows are ranked by how alike their fields are to the text
//! ([`openduct_value::matching`]: three-letter pieces shared, accents and case aside), whole words counting extra,
//! and a row whose numbers disagree with the numbers typed is never a match - `dipirona 500` is not the 1 g one.

use std::collections::BTreeSet;

use openduct_expr::{Env, Record, Value};
use openduct_value::matching::{folded, shared, trigrams, words};
use rust_decimal::Decimal;

use super::more::list_of;
use crate::data::MatchStep;

/// The most rows gone through: past it, the database's own search is the place.
pub(crate) const MAX_ROWS: usize = 100_000;
/// What a field's words all being among the words typed, or the other way round, adds to its score: in millionths.
const WHOLE_WORDS: u32 = 200_000;
const ONE: u32 = 1_000_000;

/// The numbers a text holds, as they compare: `500mg` and `0500` give `500`, `1,5 g` and `1.50g` give `1.5`.
fn numbers(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if !chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
            continue;
        }
        let mut number = String::new();
        while let Some(c) = chars.get(i).filter(|c| c.is_ascii_digit()) {
            number.push(*c);
            i += 1;
        }
        // A decimal part: a point or a comma with digits right after it.
        if chars.get(i).is_some_and(|c| matches!(c, '.' | ','))
            && chars.get(i + 1).is_some_and(char::is_ascii_digit)
        {
            number.push('.');
            i += 1;
            while let Some(c) = chars.get(i).filter(|c| c.is_ascii_digit()) {
                number.push(*c);
                i += 1;
            }
            number = number.trim_end_matches('0').trim_end_matches('.').to_owned();
        }
        let number = number.trim_start_matches('0');
        found.insert(if number.is_empty() || number.starts_with('.') {
            format!("0{number}")
        } else {
            number.to_owned()
        });
    }
    found
}

/// A text's words with digits apart from letters: `500mg` is `500` and `mg`.
fn split_words(text: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for word in words(text) {
        let mut piece = String::new();
        for c in word.chars() {
            if piece
                .chars()
                .last()
                .is_some_and(|l| l.is_ascii_digit() != c.is_ascii_digit())
            {
                out.insert(std::mem::take(&mut piece));
            }
            piece.push(c);
        }
        if !piece.is_empty() {
            out.insert(piece);
        }
    }
    out
}

/// The texts a field holds: its text or number, or each of a list's.
fn texts(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::List(items)) => items.iter().flat_map(|i| texts(Some(i))).collect(),
        Some(v @ (Value::Text(_) | Value::Number(_) | Value::BigNumber(_))) => {
            let text = v.to_text();
            if text.trim().is_empty() {
                Vec::new()
            } else {
                vec![text]
            }
        }
        _ => Vec::new(),
    }
}

/// What was typed, made ready once to be compared with every row.
struct Typed {
    folded: String,
    tokens: BTreeSet<String>,
    pieces: BTreeSet<[char; 3]>,
    words: BTreeSet<String>,
    numbers: BTreeSet<String>,
}

impl Typed {
    fn of(text: &str) -> Self {
        let folded = folded(text).trim().to_owned();
        Self {
            tokens: folded.split_whitespace().map(str::to_owned).collect(),
            pieces: trigrams(text),
            words: split_words(text),
            numbers: numbers(&folded),
            folded,
        }
    }

    /// A row's score in millionths and the field that gave it; None when it is no match at all.
    fn score(&self, row: &Record, step: &MatchStep) -> Option<(u32, String)> {
        for field in &step.exact {
            for code in texts(row.get(field)) {
                let code = folded(&code).trim().to_owned();
                if code == self.folded || self.tokens.contains(&code) {
                    return Some((ONE, field.clone()));
                }
            }
        }
        let mut best: Option<(u32, &String)> = None;
        let mut row_numbers = BTreeSet::new();
        for field in &step.fields {
            for text in texts(row.get(field)) {
                row_numbers.extend(numbers(&folded(&text)));
                // A share of pieces, 0 to 1: its millionths are inside a u32 and never negative.
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let mut score = (shared(&self.pieces, &trigrams(&text)) * f64::from(ONE)).round() as u32;
                let its_words = split_words(&text);
                if !its_words.is_empty()
                    && !self.words.is_empty()
                    && (its_words.is_subset(&self.words) || self.words.is_subset(&its_words))
                {
                    score = (score + WHOLE_WORDS).min(ONE);
                }
                if best.is_none_or(|(most, _)| score > most) {
                    best = Some((score, field));
                }
            }
        }
        // The numbers typed must be the row's, when the row has numbers: a strength, a size, a count.
        if !row_numbers.is_empty() && !self.numbers.is_subset(&row_numbers) {
            return None;
        }
        best.filter(|(score, _)| *score >= step.least && *score > 0)
            .map(|(score, field)| (score, field.clone()))
    }
}

fn share(millionths: u32) -> Value {
    Value::number(Decimal::new(i64::from(millionths), 6).normalize())
}

pub(super) fn matched(step: &MatchStep, env: &Env<'_>) -> Result<Value, String> {
    let typed = step.text.render(env).map_err(|e| format!("text: {e}"))?;
    let rows = list_of(step.from.value(env).map_err(|e| format!("from: {e}"))?, "from")?;
    if rows.len() > MAX_ROWS {
        return Err(format!(
            "from: a list of {} rows: at most {MAX_ROWS} - search more in the database itself",
            rows.len()
        ));
    }
    if typed.len() > openduct_value::matching::MAX_COMPARED {
        return Err(format!(
            "text: {} bytes: at most {} are compared",
            typed.len(),
            openduct_value::matching::MAX_COMPARED
        ));
    }
    let typed = Typed::of(&typed);
    let mut found: Vec<(u32, String, &Value)> = Vec::new();
    if !typed.folded.is_empty() {
        for row in &rows {
            if let Value::Record(fields) = row
                && let Some((score, field)) = typed.score(fields, step)
            {
                found.push((score, field, row));
            }
        }
    }
    // The best first; rows that score alike stay in the list's order.
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    let clear = match (found.first(), found.get(1)) {
        (Some(best), second) => best.0 >= step.clear.0 && second.is_none_or(|s| best.0 - s.0 >= step.clear.1),
        _ => false,
    };
    let matches: Vec<Value> = found
        .into_iter()
        .take(step.limit)
        .map(|(score, field, row)| {
            let mut one = Record::new();
            one.insert("row".to_owned(), row.clone());
            one.insert("score".to_owned(), share(score));
            one.insert("field".to_owned(), Value::text(field));
            Value::record(one)
        })
        .collect();
    let mut out = Record::new();
    out.insert("best".to_owned(), matches.first().cloned().unwrap_or(Value::Null));
    out.insert("clear".to_owned(), Value::Bool(clear));
    out.insert("none".to_owned(), Value::Bool(matches.is_empty()));
    out.insert("matches".to_owned(), Value::list(matches));
    Ok(Value::record(out))
}

#[cfg(test)]
#[path = "matching_tests.rs"]
mod tests;
