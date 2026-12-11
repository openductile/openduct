// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a run cost, in money: the tokens its AI steps used, times a price list the installation's admin sets. The
//! list is empty until it is set - OpenDuct comes with no prices of any service - and each price carries the day
//! it was set, said beside every figure worked out from it: "about 0.4 cents (prices set 2026-12-06)".
//!
//! Money is worked out when a run is read and never kept with it: a run keeps its token counts and the models that
//! used them, so a price put right later puts every figure right, and a run read with no price list shows tokens
//! only.
//!
//! ```yaml
//! currency: USD
//! prices:                      # for a million tokens
//!   - { model: small-1, input: 0.15, output: 0.60 }
//!   - { model: large-1, input: 3, output: 15, cache_read: 0.3, cache_write: 3.75 }
//! ```
//!
//! `cache_read` and `cache_write`, when a price has them, price the tokens in that a service read from its cache and
//! wrote to it (a run's steps say how many: `cache_read_tokens`, `cache_write_tokens`); without them those tokens are
//! priced as `input`, as they were before.
//!
//! A price is found by the model's name as the run recorded it: the same name, or else the longest name in the list
//! the model's name begins with (a service often answers with a dated name, `small-1-2026-10-01` for `small-1`).

use rust_decimal::Decimal;
use serde_json::{Map, Value as Json, json};

/// The most prices a list holds, and the highest price for a million tokens.
pub const MAX_PRICES: usize = 500;
const MAX_PRICE: u32 = 1_000_000;
/// Tokens a price is for.
const A_MILLION: u32 = 1_000_000;

/// One model's price for a million tokens in and out, and the day it was set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    pub model: String,
    pub input: Decimal,
    pub output: Decimal,
    /// What a million tokens read from a service's cache cost, and a million written to it; `input` when not given.
    pub cache_read: Option<Decimal>,
    pub cache_write: Option<Decimal>,
    /// The day it was set, as `2026-12-06`.
    pub set: String,
}

/// The installation's prices.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PriceList {
    /// The currency every price is in: three letters, as `USD`.
    pub currency: String,
    pub prices: Vec<Price>,
}

/// A model's name as a run records it and a list names it: short, and of the characters such names have.
pub fn model_name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 120
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '@' | '-'))
}

fn day_ok(day: &str) -> bool {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok()
}

fn number(v: Option<&Json>) -> Option<Decimal> {
    let text = match v? {
        Json::Number(n) => n.to_string(),
        Json::String(s) => s.trim().to_owned(),
        _ => return None,
    };
    match openduct_expr::Value::parse_json(&text).ok()? {
        openduct_expr::Value::Number(n) => Some(n),
        _ => None,
    }
}

impl PriceList {
    /// Reads a list as it is written. A price with no day of its own is dated `today` - unless `before` holds the
    /// same price for the same model, whose day it keeps.
    pub fn read(source: &Json, today: &str, before: Option<&Self>) -> Result<Self, String> {
        let s = source
            .as_object()
            .ok_or("a price list: currency, and prices - each a model with its input and output price")?;
        if let Some(k) = s.keys().find(|k| !["currency", "prices"].contains(&k.as_str())) {
            return Err(format!("{k}: not part of a price list (currency, prices)"));
        }
        let listed: &[Json] = match s.get("prices") {
            None | Some(Json::Null) => &[],
            Some(Json::Array(list)) => list,
            Some(_) => return Err("prices: a list, each a model with its input and output price".to_owned()),
        };
        if listed.len() > MAX_PRICES {
            return Err(format!("prices: at most {MAX_PRICES}"));
        }
        let currency = s
            .get("currency")
            .and_then(Json::as_str)
            .map(|c| c.trim().to_uppercase())
            .unwrap_or_default();
        if listed.is_empty() && currency.is_empty() {
            return Ok(Self::default());
        }
        if currency.len() != 3 || !currency.chars().all(|c| c.is_ascii_uppercase()) {
            return Err("currency: the three letters of the currency the prices are in, as USD".to_owned());
        }
        let mut prices: Vec<Price> = Vec::new();
        for (n, one) in listed.iter().enumerate() {
            let at = format!("prices[{n}]");
            let p = one
                .as_object()
                .ok_or_else(|| format!("{at}: a model with its input and output price"))?;
            if let Some(k) = p.keys().find(|k| {
                !["model", "input", "output", "cache_read", "cache_write", "set"].contains(&k.as_str())
            }) {
                return Err(format!(
                    "{at}.{k}: not part of a price (model, input, output, cache_read, cache_write, set)"
                ));
            }
            let model = p.get("model").and_then(Json::as_str).unwrap_or_default().trim();
            if !model_name_ok(model) {
                return Err(format!(
                    "{at}.model: the model's name as its service knows it (letters, digits and . _ : / @ -)"
                ));
            }
            if prices.iter().any(|q| q.model == model) {
                return Err(format!("{at}.model: {model} has a price already"));
            }
            let price = |name: &str| {
                number(p.get(name))
                    .filter(|n| !n.is_sign_negative() && *n <= Decimal::from(MAX_PRICE))
                    .ok_or_else(|| {
                        format!("{at}.{name}: the price of a million tokens, a number from 0 to {MAX_PRICE}")
                    })
            };
            let (input, output) = (price("input")?, price("output")?);
            let cached = |name: &str| match p.get(name) {
                None | Some(Json::Null) => Ok(None),
                Some(_) => price(name).map(Some),
            };
            let (cache_read, cache_write) = (cached("cache_read")?, cached("cache_write")?);
            let set = match p.get("set").and_then(Json::as_str).map(str::trim) {
                Some(day) if day_ok(day) => day.to_owned(),
                Some(_) => return Err(format!("{at}.set: the day the price was set, as 2026-12-06")),
                None => before
                    .and_then(|b| b.prices.iter().find(|q| q.model == model))
                    .filter(|q| {
                        q.input == input
                            && q.output == output
                            && q.cache_read == cache_read
                            && q.cache_write == cache_write
                            && before.is_some_and(|b| b.currency == currency)
                    })
                    .map_or_else(|| today.to_owned(), |q| q.set.clone()),
            };
            prices.push(Price {
                model: model.to_owned(),
                input,
                output,
                cache_read,
                cache_write,
                set,
            });
        }
        Ok(Self { currency, prices })
    }

    pub fn is_empty(&self) -> bool {
        self.prices.is_empty()
    }

    pub fn to_json(&self) -> Json {
        let number =
            |n: Decimal| serde_json::from_str::<Json>(&n.normalize().to_string()).unwrap_or(Json::Null);
        json!({
            "currency": self.currency,
            "prices": self.prices.iter().map(|p| {
                let mut price = json!({ "model": p.model, "input": number(p.input), "output": number(p.output) });
                for (name, cached) in [("cache_read", p.cache_read), ("cache_write", p.cache_write)] {
                    if let Some(n) = cached {
                        crate::apps::put(&mut price, name, number(n));
                    }
                }
                crate::apps::put(&mut price, "set", json!(p.set));
                price
            }).collect::<Vec<_>>(),
        })
    }

    /// The price of `model`: its own, or that of the longest name in the list its name begins with.
    pub fn price_of(&self, model: &str) -> Option<&Price> {
        self.prices.iter().find(|p| p.model == model).or_else(|| {
            self.prices
                .iter()
                .filter(|p| {
                    model
                        .strip_prefix(p.model.as_str())
                        .is_some_and(|rest| rest.starts_with(['-', ':', '@', '.', '/']))
                })
                .max_by_key(|p| p.model.len())
        })
    }

    /// What `used` cost by `model`'s price; none when the list has no price for it.
    pub fn amount(&self, model: &str, used: &Used) -> Option<Decimal> {
        self.price_of(model).map(|p| p.amount(used))
    }

    /// What `run` (as its history keeps it, whole or as an outline) cost; none when it used no AI tokens, or the list
    /// is empty.
    pub fn cost_of(&self, run: &Json) -> Option<Cost> {
        if self.is_empty() {
            return None;
        }
        let mut cost = Cost {
            amount: Decimal::ZERO,
            currency: self.currency.clone(),
            tokens_in: 0,
            tokens_out: 0,
            unpriced: 0,
            set: String::new(),
        };
        for used in tokens_of(run) {
            cost.tokens_in += used.tokens_in;
            cost.tokens_out += used.tokens_out;
            match used.model.as_deref().and_then(|m| self.price_of(m)) {
                Some(price) => {
                    cost.amount += price.amount(&used);
                    if price.set > cost.set {
                        cost.set.clone_from(&price.set);
                    }
                }
                None => cost.unpriced += used.tokens_in + used.tokens_out,
            }
        }
        (cost.tokens_in + cost.tokens_out > 0).then_some(cost)
    }
}

impl Price {
    /// What `used` cost at this price: tokens read from a service's cache, and written to it, at their own prices
    /// when the price gives them - they are among the tokens in.
    pub fn amount(&self, used: &Used) -> Decimal {
        let part = |tokens: u64, price: Decimal| {
            Decimal::from(tokens)
                .checked_mul(price)
                .and_then(|p| p.checked_div(Decimal::from(A_MILLION)))
                .unwrap_or_default()
        };
        let afresh = used
            .tokens_in
            .saturating_sub(used.cache_read.saturating_add(used.cache_write));
        part(afresh, self.input)
            + part(used.cache_read, self.cache_read.unwrap_or(self.input))
            + part(used.cache_write, self.cache_write.unwrap_or(self.input))
            + part(used.tokens_out, self.output)
    }
}

/// A count of what a goal counted.
pub type Count = Decimal;

/// What a run's goal counted, when it is a count - a whole number above zero: what a cost of one is worked out by.
pub fn counted(run: &Json) -> Option<Count> {
    let count = number(run.pointer("/goal/value").filter(|v| v.is_number()))?;
    (count > Decimal::ZERO && count.fract().is_zero()).then_some(count)
}

/// The tokens one AI step of a run used, and the model that used them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Used {
    pub model: Option<String>,
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// Of the tokens in, those read from a service's cache and those written to it.
    pub cache_read: u64,
    pub cache_write: u64,
}

/// The tokens each AI step of `run` used.
pub fn tokens_of(run: &Json) -> Vec<Used> {
    run.get("steps")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|step| {
            let result = step.get("result")?;
            let usage = result.get("usage").filter(|u| u.is_object())?;
            let count = |names: [&str; 2]| {
                names
                    .iter()
                    .find_map(|n| usage.get(*n).and_then(Json::as_u64))
                    .unwrap_or(0)
            };
            let used = Used {
                model: result
                    .get("model")
                    .and_then(Json::as_str)
                    .filter(|m| model_name_ok(m))
                    .map(str::to_owned),
                tokens_in: count(["prompt_tokens", "input_tokens"]),
                tokens_out: count(["completion_tokens", "output_tokens"]),
                cache_read: usage.get("cache_read_tokens").and_then(Json::as_u64).unwrap_or(0),
                cache_write: usage
                    .get("cache_write_tokens")
                    .and_then(Json::as_u64)
                    .unwrap_or(0),
            };
            (used.tokens_in + used.tokens_out > 0).then_some(used)
        })
        .collect()
}

/// What a run, or many, cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cost {
    pub amount: Decimal,
    pub currency: String,
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// Tokens of models the list has no price for: not in `amount`.
    pub unpriced: u64,
    /// The latest day a price used was set; empty when no price was used.
    pub set: String,
}

/// The currencies whose hundredth has a name people use for small sums.
fn hundredth(currency: &str) -> Option<&'static str> {
    match currency {
        "USD" | "EUR" | "CAD" | "AUD" | "NZD" | "SGD" => Some("cents"),
        "GBP" => Some("pence"),
        _ => None,
    }
}

/// A sum to two figures that count - 0.0042 as 0.0042, 0.4179 as 0.42 - and no more than six decimals.
fn two_figures(n: Decimal) -> String {
    if n.is_zero() {
        return "0".to_owned();
    }
    let mut places = 0u32;
    let mut scaled = n.abs();
    while scaled < Decimal::TEN && places < 6 {
        scaled *= Decimal::TEN;
        places += 1;
    }
    n.round_dp(places).normalize().to_string()
}

/// A sum in words: "about 0.4 cents", "about 1.27 USD".
pub fn money(amount: Decimal, currency: &str) -> String {
    match hundredth(currency) {
        Some(name) if amount < Decimal::ONE => {
            format!("about {} {name}", two_figures(amount * Decimal::ONE_HUNDRED))
        }
        _ if amount >= Decimal::ONE => format!("about {:.2} {currency}", amount.round_dp(2)),
        _ => format!("about {} {currency}", two_figures(amount)),
    }
}

impl Cost {
    /// Adds another run's cost to this one.
    pub fn add(&mut self, other: &Self) {
        self.amount += other.amount;
        self.tokens_in += other.tokens_in;
        self.tokens_out += other.tokens_out;
        self.unpriced += other.unpriced;
        if other.set > self.set {
            self.set.clone_from(&other.set);
        }
    }

    /// Whether any of it is priced: else there is no sum to say, only tokens.
    pub fn priced(&self) -> bool {
        !self.set.is_empty()
    }

    /// "about 0.4 cents (prices set 2026-12-06)"; with tokens the list has no price for, said too.
    pub fn says(&self) -> Option<String> {
        if !self.priced() {
            return None;
        }
        let mut says = format!("{} (prices set {}", money(self.amount, &self.currency), self.set);
        if self.unpriced > 0 {
            says.push_str(&format!(
                "; not counting {} tokens of models with no price",
                self.unpriced
            ));
        }
        says.push(')');
        Some(says)
    }

    /// The cost of one unit, when `count` units were counted: "about 0.001 cents each".
    pub fn each(&self, count: Decimal) -> Option<String> {
        if !self.priced() || count <= Decimal::ZERO || !count.fract().is_zero() {
            return None;
        }
        let one = self.amount.checked_div(count)?;
        Some(format!("{} each", money(one, &self.currency)))
    }

    /// As the API gives it: never kept with the run, worked out as it is read.
    pub fn to_json(&self) -> Json {
        let mut out = Map::new();
        if self.priced() {
            let amount = serde_json::from_str::<Json>(&self.amount.round_dp(8).normalize().to_string());
            out.insert("amount".to_owned(), amount.unwrap_or(Json::Null));
            out.insert("currency".to_owned(), json!(self.currency));
            out.insert("prices_set".to_owned(), json!(self.set));
            out.insert("says".to_owned(), json!(self.says()));
        }
        out.insert("tokens_in".to_owned(), json!(self.tokens_in));
        out.insert("tokens_out".to_owned(), json!(self.tokens_out));
        if self.unpriced > 0 {
            out.insert("unpriced_tokens".to_owned(), json!(self.unpriced));
        }
        Json::Object(out)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn list() -> PriceList {
        PriceList::read(
            &json!({ "currency": "usd", "prices": [
                { "model": "small-1", "input": 0.15, "output": 0.6 },
                { "model": "small-1-mini", "input": "0.05", "output": 0.2 },
                { "model": "large-1", "input": 3, "output": 15, "set": "2026-11-01" },
            ] }),
            "2026-12-06",
            None,
        )
        .unwrap()
    }

    fn run(steps: Json) -> Json {
        json!({ "status": "done", "steps": steps })
    }

    #[test]
    fn a_run_costs_its_tokens_times_the_price_of_the_model_that_used_them() {
        let prices = list();
        // 2,000 in and 500 out on small-1: 2000 * 0.15 / 1e6 + 500 * 0.6 / 1e6 = 0.0006.
        let cost = prices
            .cost_of(&run(json!([
                { "name": "sort", "result": { "model": "small-1", "usage": { "prompt_tokens": 2000, "completion_tokens": 500 } } },
                { "name": "tally", "result": { "n": 1 } },
            ])))
            .unwrap();
        assert_eq!(cost.amount.normalize().to_string(), "0.0006");
        assert_eq!(cost.says().unwrap(), "about 0.06 cents (prices set 2026-12-06)");
        assert_eq!(cost.to_json()["tokens_in"], 2000);
        assert_eq!(cost.to_json()["amount"], 0.0006);
        // A dated name is priced as the name it begins with - the longest such name.
        let dated = prices
            .cost_of(&run(json!([
                { "name": "a", "result": { "model": "small-1-mini-2026-10-01", "usage": { "prompt_tokens": 1_000_000, "completion_tokens": 0 } } },
                { "name": "b", "result": { "model": "large-1:latest", "usage": { "input_tokens": 100_000, "output_tokens": 50_000 } } },
            ])))
            .unwrap();
        assert_eq!(dated.amount.normalize().to_string(), "1.1", "0.05 + 0.3 + 0.75");
        assert_eq!(dated.says().unwrap(), "about 1.10 USD (prices set 2026-12-06)");
        assert_eq!(
            prices.price_of("small-10").map(|p| p.model.as_str()),
            None,
            "another model's name"
        );
    }

    #[test]
    fn tokens_read_from_a_cache_and_written_to_it_have_their_own_price_when_the_list_gives_one() {
        let steps = run(json!([
            { "name": "helper", "result": { "model": "large-1", "usage": {
                "prompt_tokens": 1_000_000, "completion_tokens": 0,
                "cache_read_tokens": 600_000, "cache_write_tokens": 200_000,
            } } },
        ]));
        // Without cache prices, as before: every token in at the input price.
        assert_eq!(
            list().cost_of(&steps).unwrap().amount.normalize().to_string(),
            "3"
        );
        let priced = PriceList::read(
            &json!({ "currency": "USD", "prices": [
                { "model": "large-1", "input": 3, "output": 15, "cache_read": 0.3, "cache_write": 3.75 },
            ] }),
            "2026-12-06",
            None,
        )
        .unwrap();
        // 200,000 afresh at 3, 600,000 read at 0.3, 200,000 written at 3.75: 0.6 + 0.18 + 0.75.
        assert_eq!(
            priced.cost_of(&steps).unwrap().amount.normalize().to_string(),
            "1.53"
        );
        assert_eq!(priced.to_json()["prices"][0]["cache_read"], 0.3);
        // Read again unchanged, it keeps its day; a cache price changed is a changed price.
        let mut same = priced.to_json();
        same["prices"][0].as_object_mut().unwrap().remove("set");
        let again = PriceList::read(&same, "2026-12-09", Some(&priced)).unwrap();
        assert_eq!(again.prices[0].set, "2026-12-06");
        let mut changed = priced.to_json();
        changed["prices"][0]["cache_read"] = json!(0.25);
        changed["prices"][0].as_object_mut().unwrap().remove("set");
        assert_eq!(
            PriceList::read(&changed, "2026-12-09", Some(&priced))
                .unwrap()
                .prices[0]
                .set,
            "2026-12-09"
        );
        let wrong = PriceList::read(
            &json!({ "currency": "USD", "prices": [{ "model": "m", "input": 1, "output": 1, "cache_read": -1 }] }),
            "2026-12-06",
            None,
        );
        assert!(wrong.unwrap_err().contains("prices[0].cache_read"));
    }

    #[test]
    fn with_no_price_there_is_no_sum_only_tokens() {
        let unpriced = run(json!([
            { "name": "a", "result": { "model": "other-9", "usage": { "prompt_tokens": 1200, "completion_tokens": 40 } } },
        ]));
        assert!(
            PriceList::default().cost_of(&unpriced).is_none(),
            "no list: nothing is worked out"
        );
        let cost = list().cost_of(&unpriced).unwrap();
        assert_eq!(cost.says(), None);
        assert_eq!(
            cost.to_json(),
            json!({ "tokens_in": 1200, "tokens_out": 40, "unpriced_tokens": 1240 })
        );
        // Some priced, some not: the sum says what it leaves out.
        let mixed = list()
            .cost_of(&run(json!([
                { "name": "a", "result": { "model": "other-9", "usage": { "prompt_tokens": 1200, "completion_tokens": 40 } } },
                { "name": "b", "result": { "model": "large-1", "usage": { "prompt_tokens": 1000, "completion_tokens": 100 } } },
                { "name": "c", "result": { "usage": { "prompt_tokens": 10, "completion_tokens": 0 } } },
            ])))
            .unwrap();
        assert_eq!(
            mixed.says().unwrap(),
            "about 0.45 cents (prices set 2026-11-01; not counting 1250 tokens of models with no price)"
        );
        // A run that asked no model has no cost at all.
        assert!(
            list()
                .cost_of(&run(json!([{ "name": "t", "result": { "n": 1 } }])))
                .is_none()
        );
    }

    #[test]
    fn a_sum_is_said_as_a_person_would() {
        let d = |text: &str| number(Some(&json!(text))).unwrap();
        assert_eq!(money(d("0.004179"), "USD"), "about 0.42 cents");
        assert_eq!(money(d("0.00004"), "EUR"), "about 0.004 cents");
        assert_eq!(money(d("0.35"), "GBP"), "about 35 pence");
        assert_eq!(money(d("12.3456"), "USD"), "about 12.35 USD");
        assert_eq!(money(d("0.0042"), "SEK"), "about 0.0042 SEK");
        assert_eq!(money(d("0"), "USD"), "about 0 cents");
        let mut cost = list()
            .cost_of(&run(json!([{ "name": "a", "result": { "model": "large-1", "usage": { "prompt_tokens": 100_000, "completion_tokens": 0 } } }])))
            .unwrap();
        assert_eq!(cost.each(d("412")).unwrap(), "about 0.073 cents each");
        assert_eq!(cost.each(d("0")), None);
        assert_eq!(cost.each(d("99.5")), None, "a share is not a count");
        let again = cost.clone();
        cost.add(&again);
        assert_eq!(cost.says().unwrap(), "about 60 cents (prices set 2026-11-01)");
    }

    #[test]
    fn a_list_reads_keeps_the_day_of_a_price_that_did_not_change_and_says_what_is_wrong() {
        let first = list();
        assert_eq!(first.currency, "USD");
        assert_eq!(first.prices[0].set, "2026-12-06");
        assert_eq!(first.prices[2].set, "2026-11-01");
        // Saved again a month on with one price changed: only that one is dated anew.
        let mut changed = first.to_json();
        changed["prices"][1]["output"] = json!(0.25);
        for p in changed["prices"].as_array_mut().unwrap() {
            p.as_object_mut().unwrap().remove("set");
        }
        let second = PriceList::read(&changed, "2027-01-10", Some(&first)).unwrap();
        let days: Vec<&str> = second.prices.iter().map(|p| p.set.as_str()).collect();
        assert_eq!(days, ["2026-12-06", "2027-01-10", "2026-11-01"]);
        assert_eq!(
            PriceList::read(&second.to_json(), "2027-02-01", None).unwrap(),
            second
        );
        // Empty is a list too: the one OpenDuct starts with.
        assert!(
            PriceList::read(&json!({}), "2026-12-06", None)
                .unwrap()
                .is_empty()
        );
        assert!(
            PriceList::read(&json!({ "prices": [] }), "2026-12-06", None)
                .unwrap()
                .is_empty()
        );
        for (wrong, said) in [
            (json!([]), "a price list"),
            (
                json!({ "prices": [{ "model": "a", "input": 1, "output": 1 }] }),
                "currency: the three letters",
            ),
            (
                json!({ "currency": "dollars", "prices": [] }),
                "currency: the three letters",
            ),
            (
                json!({ "currency": "USD", "prices": [{ "model": "a b", "input": 1, "output": 1 }] }),
                "prices[0].model",
            ),
            (
                json!({ "currency": "USD", "prices": [{ "model": "a", "input": -1, "output": 1 }] }),
                "prices[0].input: the price of a million tokens",
            ),
            (
                json!({ "currency": "USD", "prices": [{ "model": "a", "input": 1 }] }),
                "prices[0].output",
            ),
            (
                json!({ "currency": "USD", "prices": [{ "model": "a", "input": 1, "output": 1, "set": "today" }] }),
                "prices[0].set",
            ),
            (
                json!({ "currency": "USD", "prices": [{ "model": "a", "input": 1, "output": 1 }, { "model": "a", "input": 2, "output": 2 }] }),
                "a has a price already",
            ),
            (
                json!({ "currency": "USD", "prices": [{ "model": "a", "input": 1, "output": 1, "per": 1000 }] }),
                "prices[0].per: not part of a price",
            ),
            (
                json!({ "currency": "USD", "vendor": "x" }),
                "vendor: not part of a price list",
            ),
        ] {
            let e = PriceList::read(&wrong, "2026-12-06", None).unwrap_err();
            assert!(e.contains(said), "{wrong}: {e}");
        }
    }
}
