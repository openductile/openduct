// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `price` step: the cart's lines, where its rules are, what it is priced for, how money is written,
//! and the quote it keeps.

use serde_json::{Map, Value as Json};

use super::super::{Reader, duration, text};
use super::only;
use crate::pricing::{Money, PriceStep, RulesFrom, quote};

impl Reader {
    pub(super) fn price_step(&self, s: &Map<String, Json>, at: &str) -> Result<PriceStep, String> {
        only(
            s,
            at,
            &[
                "items", "rules", "payment", "delivery", "customer", "money", "timezone", "at", "quote",
            ],
        )?;
        let given = |name: &str| s.get(name).filter(|v| !v.is_null());
        let items = given("items")
            .ok_or_else(|| format!("{at}.items: the cart's lines, each {{sku, qty, unit_price}}"))?;
        let rules = match given("rules") {
            Some(Json::Object(from)) if from.len() == 1 && from.contains_key("table") => {
                let table = text(from.get("table"))
                    .filter(|t| crate::tables::name_problem(t).is_none())
                    .ok_or_else(|| format!("{at}.rules.table: the data table that holds the rules"))?;
                RulesFrom::Table(table.to_owned())
            }
            Some(list @ Json::Array(_)) => RulesFrom::Written(self.tree(list, &format!("{at}.rules"))?),
            Some(formula @ Json::String(_)) => {
                RulesFrom::Written(self.tree(formula, &format!("{at}.rules"))?)
            }
            _ => {
                return Err(format!(
                    "{at}.rules: {{table: price_rules}} - the data table that holds them - or a list of rules"
                ));
            }
        };
        let template = |name: &str| {
            given(name)
                .map(|v| self.template(v, &format!("{at}.{name}")))
                .transpose()
        };
        let tree = |name: &str| {
            given(name)
                .map(|v| self.tree(v, &format!("{at}.{name}")))
                .transpose()
        };
        let money = match given("money") {
            None => Money::default(),
            Some(Json::String(example)) => Money::read(example).map_err(|e| format!("{at}.money: {e}"))?,
            Some(_) => {
                return Err(format!(
                    "{at}.money: an example of how 1234.56 is written, as \"R$ 1.234,56\""
                ));
            }
        };
        let zone = match given("timezone") {
            None => chrono_tz::UTC,
            Some(named) => text(Some(named))
                .and_then(|z| z.parse().ok())
                .ok_or_else(|| format!("{at}.timezone: a time zone, as America/Sao_Paulo"))?,
        };
        let quote = match given("quote") {
            None => None,
            Some(Json::Object(q)) => {
                let at = format!("{at}.quote");
                only(q, &at, &["table", "keep", "key", "id"])?;
                let table = text(q.get("table"))
                    .filter(|t| crate::tables::name_problem(t).is_none())
                    .ok_or_else(|| format!("{at}.table: the data table quotes are kept in"))?;
                let keep = match q.get("keep").filter(|v| !v.is_null()) {
                    None => quote::KEPT,
                    Some(given) => text(Some(given))
                        .and_then(duration)
                        .filter(|d| (quote::LEAST_KEPT..=quote::MOST_KEPT).contains(d))
                        .ok_or_else(|| {
                            format!("{at}.keep: how long a quote holds, as 2h or 1d: 1 minute to 90 days")
                        })?,
                };
                let part = |name: &str| {
                    q.get(name)
                        .filter(|v| !v.is_null())
                        .map(|v| self.template(v, &format!("{at}.{name}")))
                        .transpose()
                };
                Some(quote::Settings {
                    table: table.to_owned(),
                    keep,
                    key: part("key")?,
                    id: part("id")?,
                })
            }
            Some(_) => return Err(format!("{at}.quote: {{table: quotes, keep: 24h}}")),
        };
        Ok(PriceStep {
            items: self.tree(items, &format!("{at}.items"))?,
            rules,
            payment: template("payment")?,
            delivery: tree("delivery")?,
            customer: tree("customer")?,
            money,
            zone,
            at: template("at")?,
            quote,
        })
    }
}
