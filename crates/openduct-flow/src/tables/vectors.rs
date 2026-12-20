// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Vector columns: an embedding - the list of numbers a model makes of a text - kept in a data table, and the rows
//! nearest one by meaning.
//!
//! A vector column says how long its vectors are (`dimensions`), or says nothing: then every vector in it is as long
//! as those it holds already, so the first one written sets the length until the column holds none again. A number
//! with at most nine significant digits is kept as it is written; one with more is kept as the nearest 32-bit float,
//! the precision pgvector keeps a vector at. So a vector of 1,536 numbers takes about 20 KB.
//!
//! The rows nearest a vector are found by comparing it with every row's, after the step's `where` has chosen the
//! rows (an exact search: no index), by the cosine of the angle between the two vectors - 1 for the same direction,
//! 0 for unrelated, -1 for opposite.

use std::collections::HashSet;

use openduct_expr::{Record, Value};
use rust_decimal::Decimal;

use super::{Changes, ColumnType, Row, TableData};

/// The longest vector a column holds.
pub const MAX_DIMENSIONS: u16 = 4_096;
/// The name each row nearest a vector gives its score by.
pub const SCORE: &str = "score";
/// A number of fewer digits than this is kept as it is; one of more, as the nearest 32-bit float.
const KEPT_DIGITS: u128 = 1_000_000_000;
/// The powers of ten a number's point can stand at.
const POWERS: [f64; 29] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18,
    1e19, 1e20, 1e21, 1e22, 1e23, 1e24, 1e25, 1e26, 1e27, 1e28,
];

/// `value` as a vector column holds it, or why it cannot be: a list of 1 to [`MAX_DIMENSIONS`] numbers - or text
/// holding one as JSON, as a CSV cell does - `dimensions` long when the column says. A number with more than nine
/// significant digits is kept as the nearest 32-bit float.
pub fn coerce(dimensions: Option<u16>, value: &Value) -> Result<Value, String> {
    let read;
    let items: &[Value] = match value {
        Value::List(items) => items,
        Value::Text(t) => {
            read = serde_json::from_str::<serde_json::Value>(t.trim())
                .ok()
                .map(|j| Value::from_json(&j));
            match &read {
                Some(Value::List(items)) => items,
                _ => return Err(format!("{} is not a vector: a list of numbers", value.describe())),
            }
        }
        other => return Err(format!("{} is not a vector: a list of numbers", other.describe())),
    };
    if items.is_empty() {
        return Err("an empty list is not a vector: it needs numbers".to_owned());
    }
    if items.len() > usize::from(MAX_DIMENSIONS) {
        return Err(format!(
            "a vector of {} numbers: at most {MAX_DIMENSIONS}",
            items.len()
        ));
    }
    if let Some(d) = dimensions
        && items.len() != usize::from(d)
    {
        return Err(format!(
            "a vector of {} numbers, not {d}: make it with the model the column's vectors were made with",
            items.len()
        ));
    }
    let numbers = items
        .iter()
        .enumerate()
        .map(|(i, item)| kept(item).map_err(|e| format!("number {} of the vector: {e}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::list(numbers))
}

/// One number of a vector, as it is kept.
fn kept(item: &Value) -> Result<Value, String> {
    match item {
        Value::Number(n) if n.mantissa().unsigned_abs() < KEPT_DIGITS => Ok(item.clone()),
        Value::Number(n) => nearest_float(float_of(n)).map(Value::number),
        Value::BigNumber(raw) => raw
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .ok_or_else(|| format!("{raw} is too large for a vector"))
            .and_then(nearest_float)
            .map(Value::number),
        Value::Null => Err("empty, not a number".to_owned()),
        other => Err(format!("{}, not a number", other.describe())),
    }
}

/// The 32-bit float nearest `x`, as the fewest digits that read back as it.
fn nearest_float(x: f64) -> Result<Decimal, String> {
    // A float's own rounding is what is wanted here; one too large for 32 bits becomes infinite, and is refused.
    #[allow(clippy::cast_possible_truncation)]
    let f = x as f32;
    if !f.is_finite() {
        return Err(format!("{x} is too large for a vector"));
    }
    // A float too small for a decimal's 28 places is 0 to a vector.
    Ok(Decimal::from_scientific(&format!("{f:e}")).unwrap_or(Decimal::ZERO))
}

/// A number as a float: its digits over the power of ten its point stands at.
fn float_of(n: &Decimal) -> f64 {
    // A vector's numbers have at most nine significant digits, or were rounded to a 32-bit float: an f64 holds them.
    #[allow(clippy::cast_precision_loss)]
    let digits = n.mantissa() as f64;
    let scale = usize::try_from(n.scale()).unwrap_or(28);
    digits / POWERS.get(scale).copied().unwrap_or(1e28)
}

/// Whether, after `changes`, each vector column that says no length holds vectors of one length: as long as those
/// the rows left as they are hold, or - when they hold none - as the first of the rows written.
pub(super) fn lengths_agree(table: &TableData, changes: &Changes) -> Result<(), String> {
    let mut changed: Option<HashSet<u64>> = None;
    for column in table
        .columns
        .iter()
        .filter(|c| c.kind == ColumnType::Vector(None))
    {
        let length = |row: &Row| match row.values.get(&column.name) {
            Some(Value::List(items)) => Some(items.len()),
            _ => None,
        };
        let changed = changed.get_or_insert_with(|| {
            changes
                .put
                .iter()
                .map(|r| r.id)
                .chain(changes.delete.iter().copied())
                .collect()
        });
        let mut held = table
            .rows
            .values()
            .filter(|r| !changed.contains(&r.id))
            .find_map(length);
        for row in &changes.put {
            match (length(row), held) {
                (Some(n), None) => held = Some(n),
                (Some(n), Some(h)) if n != h => {
                    return Err(format!(
                        "row {}: {}: a vector of {n} numbers, but the column's vectors have {h}: make them all with \
                         the same model",
                        row.id, column.name
                    ));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// What a `get` asks of the rows nearest a vector: the vector column, the vector, how many at most, the least score,
/// and whether the rows keep their vectors.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    pub column: &'a str,
    pub to: &'a Value,
    pub limit: usize,
    pub min_score: Option<f64>,
    pub vectors: bool,
}

/// A row as a `get` gives it: without its vectors, unless `vectors` - each is hundreds of numbers, there to be
/// searched rather than read, and a step that hands rows on (to a model, say) should not hand those on unasked.
pub fn shown_with(data: &TableData, shown: Value, vectors: bool) -> Value {
    if vectors
        || !data
            .columns
            .iter()
            .any(|c| matches!(c.kind, ColumnType::Vector(_)))
    {
        return shown;
    }
    match shown {
        Value::Record(r) => {
            let mut record = r.as_ref().clone();
            for column in &data.columns {
                if matches!(column.kind, ColumnType::Vector(_)) {
                    record.shift_remove(&column.name);
                }
            }
            Value::record(record)
        }
        other => other,
    }
}

/// Of `rows` - each beside the record a step gives for it - the `limit` whose vector in `asked.column` is nearest
/// `asked.to`, nearest first (rows as near as each other in the order they were added), only those whose score is
/// at least `asked.min_score`: each record with its `score`, without its vectors unless `asked.vectors`. A row with no
/// vector in the column, or one of zeros, has no score and is left out.
pub fn nearest(data: &TableData, rows: Vec<(&Row, Value)>, asked: Asked<'_>) -> Result<Vec<Value>, String> {
    let dimensions = match data
        .column(asked.column)
        .map_err(|e| format!("nearest.column: {e}"))?
    {
        ColumnType::Vector(d) => d,
        // A test run's stand-in for a table not made yet takes any column.
        ColumnType::Json if data.stand_in => None,
        other => {
            return Err(format!(
                "nearest.column: {} is a {} column, not a vector: make it a vector column under Tables",
                asked.column,
                other.name()
            ));
        }
    };
    if data.columns.iter().any(|c| c.name == SCORE) {
        return Err(format!(
            "nearest gives each row's score as {SCORE}, and {} has a column called {SCORE}: rename that column",
            data.name
        ));
    }
    let to = coerce(dimensions, asked.to).map_err(|e| format!("nearest.to: {e}"))?;
    let query: Vec<f64> = match &to {
        Value::List(items) => items
            .iter()
            .map(|n| match n {
                Value::Number(n) => float_of(n),
                _ => 0.0,
            })
            .collect(),
        _ => Vec::new(),
    };
    let query_length = query.iter().map(|q| q * q).sum::<f64>().sqrt();
    if query_length == 0.0 {
        return Err(
            "nearest.to: every number of the vector is 0: it points nowhere, so no row is near it".to_owned(),
        );
    }
    let mut scored: Vec<(f64, usize)> = Vec::new();
    for (at, (row, _)) in rows.iter().enumerate() {
        let Some(Value::List(items)) = row.values.get(asked.column) else {
            continue;
        };
        if items.len() != query.len() {
            return Err(format!(
                "nearest.to: a vector of {} numbers, but the vectors in {} have {}: make both with the same model",
                query.len(),
                asked.column,
                items.len()
            ));
        }
        let Some(score) = cosine(items, &query, query_length) else {
            continue;
        };
        if asked.min_score.is_none_or(|least| score >= least) {
            scored.push((score, at));
        }
    }
    // A stable sort: rows as near as each other stay in the order they were added.
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored.truncate(asked.limit);
    let mut rows: Vec<Option<Value>> = rows.into_iter().map(|(_, shown)| Some(shown)).collect();
    Ok(scored
        .into_iter()
        .filter_map(|(score, at)| {
            let shown = rows.get_mut(at)?.take()?;
            Some(with_score(shown_with(data, shown, asked.vectors), score))
        })
        .collect())
}

/// The cosine of the angle between a row's vector and the query (whose length is `query_length`): none for a row's
/// vector of zeros, or one that holds what is not a number.
fn cosine(items: &[Value], query: &[f64], query_length: f64) -> Option<f64> {
    let (mut dot, mut length) = (0.0_f64, 0.0_f64);
    for (item, q) in items.iter().zip(query) {
        let Value::Number(n) = item else {
            return None;
        };
        let x = float_of(n);
        dot += x * q;
        length += x * x;
    }
    let length = length.sqrt();
    (length > 0.0).then(|| (dot / (length * query_length)).clamp(-1.0, 1.0))
}

/// A row's record with its score (to four places).
fn with_score(shown: Value, score: f64) -> Value {
    let mut record: Record = match shown {
        Value::Record(r) => r.as_ref().clone(),
        _ => Record::new(),
    };
    // A score is from -1 to 1: times 10,000 and rounded, it is a whole number well within an i64.
    #[allow(clippy::cast_possible_truncation)]
    let places = (score * 10_000.0).round() as i64;
    record.insert(SCORE.to_owned(), Value::number(Decimal::new(places, 4)));
    Value::record(record)
}

#[cfg(test)]
mod tests;
