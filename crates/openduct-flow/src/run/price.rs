// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `price` step's work ([`crate::pricing`]): its rules read - from their data table, or as written - the cart
//! priced, and the quote kept or given back. A test run and a preview price the cart and keep no quote.

use chrono::{DateTime, Utc};
use openduct_expr::{Env, Record, Value};

use super::{Run, tree};
use crate::pricing::rules::{self, Rule};
use crate::pricing::{For, PriceStep, RulesFrom, price, quote};
use crate::tables::{Access, TableData, now_ms};

const NOT_KEPT: &str = "quote not kept: a test run or a preview keeps nothing";

/// The step's rules: each row of its table with when it was last changed, or the list it writes.
async fn rules_of(run: &Run<'_>, step: &PriceStep, env: &Env<'_>) -> Result<Vec<Rule>, String> {
    match &step.rules {
        RulesFrom::Written(written) => match tree(written, env).map_err(|e| format!("rules: {e}"))? {
            Value::List(given) => rules::read(&given, step.zone, &[]),
            other => Err(format!("rules: a list of rules, not {}", other.describe())),
        },
        RulesFrom::Table(name) => {
            let table = match run.effects.tables() {
                Access::Write(t) | Access::Read(t) => {
                    if t.has(name).await? {
                        t.read(name).await?
                    } else {
                        return Err(format!("rules: there is no data table called {name}"));
                    }
                }
                // A test run with no tables: no rule holds, and it says so in what it gives.
                Access::None => std::sync::Arc::new(TableData::stand_in(name)),
            };
            let rows: Vec<Value> = table
                .rows
                .values()
                .map(|r| Value::record((*r.values).clone()))
                .collect();
            let versions: Vec<i64> = table.rows.values().map(|r| r.updated).collect();
            rules::read(&rows, step.zone, &versions).map_err(|e| format!("rules (the table {name}): {e}"))
        }
    }
}

fn text_of(
    template: Option<&crate::template::Template>,
    env: &Env<'_>,
    what: &str,
) -> Result<Option<String>, String> {
    match template {
        None => Ok(None),
        Some(t) => Ok(Some(t.render(env).map_err(|e| format!("{what}: {e}"))?)
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())),
    }
}

/// With `more` added to the record `to`.
fn with(to: Value, more: &[(&str, Value)]) -> Value {
    let mut fields = match to {
        Value::Record(fields) => (*fields).clone(),
        _ => Record::new(),
    };
    for (name, value) in more {
        fields.insert((*name).to_owned(), value.clone());
    }
    Value::record(fields)
}

pub(super) async fn priced(
    run: &Run<'_>,
    step: &PriceStep,
    env: &Env<'_>,
) -> Result<(Value, Option<String>), String> {
    let now = now_ms();
    let at: DateTime<Utc> = match text_of(step.at.as_ref(), env, "at")? {
        None => DateTime::from_timestamp_millis(now).unwrap_or_default(),
        Some(given) => rules::moment(&Value::text(given.as_str()), step.zone)
            .ok_or_else(|| format!("at: {given:?} is not a date and time, as 2026-12-01 18:00"))?,
    };
    let value_of = |t: Option<&crate::model::Tree>, what: &str| -> Result<Option<Value>, String> {
        t.map(|t| tree(t, env).map_err(|e| format!("{what}: {e}")))
            .transpose()
    };
    let key = match &step.quote {
        Some(q) => text_of(q.key.as_ref(), env, "quote.key")?,
        None => None,
    };
    let asked = match &step.quote {
        Some(q) => text_of(q.id.as_ref(), env, "quote.id")?,
        None => None,
    };
    let access = run.effects.tables();
    // A quote asked for again, and still good: given back as it was.
    if let (Some(q), Some(id)) = (&step.quote, &asked) {
        let table = match access {
            Access::Write(t) | Access::Read(t) if t.has(&q.table).await? => Some(t.read(&q.table).await?),
            _ => None,
        };
        if let Some(table) = table
            && let Some(found) = quote::kept(&table, id, key.as_deref(), now)?
        {
            let more = [("from_quote", Value::Bool(true)), ("expired", Value::Bool(false))];
            return Ok((with(found, &more), None));
        }
    }
    let items = tree(&step.items, env).map_err(|e| format!("items: {e}"))?;
    let cart = For::read(
        text_of(step.payment.as_ref(), env, "payment")?,
        value_of(step.delivery.as_ref(), "delivery")?.as_ref(),
        value_of(step.customer.as_ref(), "customer")?.as_ref(),
    );
    let rules = rules_of(run, step, env).await?;
    let fresh = price(&items, &rules, &cart, at, &step.money)?;
    let Some(q) = &step.quote else {
        return Ok((fresh, None));
    };
    // Priced afresh: a new quote - and, where one was asked for, the word that it had expired.
    let expired = [
        ("from_quote", Value::Bool(false)),
        ("expired", Value::Bool(asked.is_some())),
    ];
    let Access::Write(tables) = access else {
        let unkept = with(fresh, &[("quote_id", Value::Null)]);
        return Ok((with(unkept, &expired), Some(NOT_KEPT.to_owned())));
    };
    if !tables.has(&q.table).await? {
        return Err(format!(
            "quote: there is no data table called {} - make one with the columns quote_id (text) and snapshot (JSON)",
            q.table
        ));
    }
    let id = quote::new_id()?;
    let expires = now.saturating_add(i64::try_from(q.keep.as_millis()).unwrap_or(i64::MAX));
    let snapshot = quote::snapshot(&fresh, &id, key.as_deref(), now, expires);
    let kept = tables
        .change(&q.table, quote::keep(snapshot, id, now, expires))
        .await?;
    Ok((with(kept, &expired), None))
}
