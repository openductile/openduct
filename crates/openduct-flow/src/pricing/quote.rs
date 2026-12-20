// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A quote kept: what a cart came to - every line, discount, fee and the total, with the rules applied and their
//! versions - under an id, until it expires. Asked for again by its id before then, it is given back as it was,
//! whatever prices and promotions have done since; after, the cart is priced afresh and the answer says the quote
//! had expired.
//!
//! Quotes are rows of a data table with the columns `quote_id` (text) and `snapshot` (JSON) - and `expires` (date
//! and time) when the table has one. A row is never changed and never taken away here: the table is the business's
//! own log of every price it quoted. It holds no phone number and no name: of the conversation's key, only a hash.

use std::time::Duration;

use openduct_expr::{Record, Value};
use rust_decimal::Decimal;

use crate::tables::{Changes, ColumnType, Plan, Row, TableData, check_changes};
use crate::template::Template;

/// The shortest and the longest a quote is kept for.
pub const LEAST_KEPT: Duration = Duration::from_secs(60);
pub const MOST_KEPT: Duration = Duration::from_secs(90 * 86_400);
/// How long a quote is kept unless its step says.
pub const KEPT: Duration = Duration::from_secs(86_400);

/// A step's `quote:`.
#[derive(Debug, Clone)]
pub struct Settings {
    pub table: String,
    pub keep: Duration,
    /// The conversation it is for: kept as a hash only, and asked of a quote given back.
    pub key: Option<Template>,
    /// The quote to give back, when it has not expired.
    pub id: Option<Template>,
}

/// A new quote's id: 96 random bits, so one cannot be guessed from another.
pub fn new_id() -> Result<String, String> {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0_u8; 12];
    ring::rand::SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "no randomness for a quote's id".to_owned())?;
    Ok(format!(
        "q_{}",
        bytes.iter().map(|b| format!("{b:02x}")).collect::<String>()
    ))
}

/// What is kept of a conversation's key: the first 16 bytes of its SHA-256, in hex. Never the key.
pub fn key_hash(key: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, key.trim().as_bytes())
        .as_ref()
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// What is wrong with `table` as a place for quotes, if anything.
fn table_problem(table: &TableData) -> Option<String> {
    if table.stand_in {
        return None;
    }
    let has = |name: &str, kind: ColumnType| table.column(name).is_ok_and(|k| k == kind);
    (!has("quote_id", ColumnType::Text) || !has("snapshot", ColumnType::Json)).then(|| {
        format!(
            "{}: a table with the columns quote_id (text) and snapshot (JSON) keeps quotes",
            table.name
        )
    })
}

/// `priced` as a quote: with its id, when it was made and when it expires, and the key's hash.
pub fn snapshot(priced: &Value, id: &str, key: Option<&str>, created: i64, expires: i64) -> Value {
    let mut fields = match priced {
        Value::Record(fields) => (**fields).clone(),
        _ => Record::new(),
    };
    fields.insert("quote_id".to_owned(), Value::text(id));
    fields.insert("created".to_owned(), Value::text(crate::runner::iso(created)));
    fields.insert("expires".to_owned(), Value::text(crate::runner::iso(expires)));
    fields.insert("expires_ms".to_owned(), Value::number(Decimal::from(expires)));
    if let Some(key) = key {
        fields.insert("key_hash".to_owned(), Value::text(key_hash(key)));
    }
    Value::record(fields)
}

/// The quote `id` as `table` keeps it, when it is there, is this conversation's (where the quote has a key's hash
/// and `key` is given) and has not expired at `now`.
pub fn kept(table: &TableData, id: &str, key: Option<&str>, now: i64) -> Result<Option<Value>, String> {
    if let Some(why) = table_problem(table) {
        return Err(why);
    }
    let found = table
        .rows
        .values()
        .rev()
        .find_map(|row| match row.values.get("quote_id") {
            Some(Value::Text(had)) if had.as_ref() == id => row.values.get("snapshot").cloned(),
            _ => None,
        });
    let Some(Value::Record(fields)) = &found else {
        return Ok(None);
    };
    let expires = match fields.get("expires_ms") {
        Some(Value::Number(ms)) => i64::try_from(ms.trunc().mantissa()).unwrap_or(0),
        _ => 0,
    };
    let own = match (fields.get("key_hash"), key) {
        (Some(Value::Text(had)), Some(key)) => had.as_ref() == key_hash(key),
        _ => true,
    };
    Ok(if own && now < expires { found } else { None })
}

/// Adds `quote` (a [`snapshot`]) to the table as a new row; the step's result is the quote.
pub fn keep<'a>(quote: Value, id: String, created: i64, expires: i64) -> Plan<'a> {
    Box::new(move |table: &TableData| {
        if let Some(why) = table_problem(table) {
            return Err(why);
        }
        let mut values = Record::from_iter([
            ("quote_id".to_owned(), Value::text(id)),
            ("snapshot".to_owned(), quote.clone()),
        ]);
        if table.column("expires").is_ok_and(|k| k == ColumnType::DateTime)
            && let Some(at) = chrono::DateTime::from_timestamp_millis(expires)
        {
            values.insert("expires".to_owned(), Value::Time(at));
        }
        let changes = Changes {
            put: vec![Row {
                id: table.next_id,
                values: std::sync::Arc::new(values),
                created,
                updated: created,
            }],
            delete: Vec::new(),
            next_id: table.next_id + 1,
        };
        check_changes(table, &changes)?;
        Ok((changes, quote))
    })
}
