// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A business's price rules, read from the rows of a data table people edit - or from a list written in the
//! workflow: promotions, payment and delivery rules. Each rule has a `name`, a `kind` with its `value`, and may say
//! when it holds (`active`, `from`, `until`), what it is for (`applies_to`), the cart it needs (`when`), whether it
//! combines with others (`stacks`) and its `priority`.
//!
//! A rule that cannot be read is refused by its name, with what is wrong, before anything is priced: a promotion
//! half-understood must never set a price. [`warnings`] says what reads but looks like a slip: two delivery rules
//! whose postcode ranges overlap.

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use openduct_expr::{Record, Value};
use rust_decimal::Decimal;

/// What a rule is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppliesTo {
    All,
    Skus(Vec<String>),
    Categories(Vec<String>),
    Tags(Vec<String>),
}

/// A stretch of postcodes: numeric (`01000-000` to `05999-999`: CEP, ZIP, PIN - only the digits are compared), or
/// those that start with some letters and digits (`SW1`, `M5V`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Postcodes {
    Range(u64, u64),
    Prefix(String),
}

impl Postcodes {
    pub(super) fn holds(&self, postcode: &str) -> bool {
        match self {
            Self::Range(from, to) => digits(postcode).is_some_and(|n| (*from..=*to).contains(&n)),
            Self::Prefix(prefix) => squeezed(postcode).starts_with(prefix),
        }
    }
}

/// A postcode's digits as a number; none when it has no digit.
fn digits(postcode: &str) -> Option<u64> {
    let only: String = postcode.chars().filter(char::is_ascii_digit).collect();
    only.parse().ok()
}

/// A postcode without its spaces and dashes, in capitals.
fn squeezed(postcode: &str) -> String {
    postcode
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// The cart a rule needs: each given part must hold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct When {
    pub payment: Vec<String>,
    pub postcodes: Vec<Postcodes>,
    pub band: Vec<String>,
    pub customer_group: Vec<String>,
    pub cart_total_min: Option<Decimal>,
    pub quantity_min: Option<Decimal>,
}

/// A quantity break of a `tiered` rule: from `min_qty`, a percentage off or a price each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tier {
    pub min_qty: Decimal,
    pub percent: Option<Decimal>,
    pub price: Option<Decimal>,
}

/// What a rule does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Take `x`, pay `y`.
    BuyXPayY {
        x: Decimal,
        y: Decimal,
    },
    /// A percentage off each unit it is for, or off the cart.
    PercentOff {
        percent: Decimal,
        cart: bool,
    },
    /// An amount off each unit it is for, or off the cart.
    AmountOff {
        amount: Decimal,
        cart: bool,
    },
    /// Each unit at this price.
    FixedPrice {
        price: Decimal,
    },
    Tiered(Vec<Tier>),
    /// A percentage on the goods for a way of paying: below zero a discount, above it a surcharge.
    PaymentAdjust {
        percent: Decimal,
    },
    /// What delivery costs; nothing from `free_over` of goods.
    DeliveryFee {
        fee: Decimal,
        free_over: Option<Decimal>,
    },
    /// The least the goods must come to.
    MinimumOrder {
        amount: Decimal,
    },
}

/// Where in the order of pricing a rule is applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Item,
    Cart,
    Payment,
    Delivery,
    Minimum,
}

impl Kind {
    pub fn stage(&self) -> Stage {
        match self {
            Self::BuyXPayY { .. } | Self::FixedPrice { .. } | Self::Tiered(_) => Stage::Item,
            Self::PercentOff { cart, .. } | Self::AmountOff { cart, .. } => {
                if *cart {
                    Stage::Cart
                } else {
                    Stage::Item
                }
            }
            Self::PaymentAdjust { .. } => Stage::Payment,
            Self::DeliveryFee { .. } => Stage::Delivery,
            Self::MinimumOrder { .. } => Stage::Minimum,
        }
    }
}

/// One rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub name: String,
    pub active: bool,
    pub from: Option<DateTime<Utc>>,
    pub until: Option<DateTime<Utc>>,
    pub applies_to: AppliesTo,
    pub when: When,
    pub kind: Kind,
    pub stacks: bool,
    pub priority: Decimal,
    /// What tells one writing of the rule from the next: when its row was last changed. None for a rule written
    /// in the workflow.
    pub version: Option<i64>,
}

impl Rule {
    /// Whether it holds at `at`: switched on, and within its dates (from its start, before its end).
    pub fn holds_at(&self, at: DateTime<Utc>) -> bool {
        self.active && self.from.is_none_or(|from| at >= from) && self.until.is_none_or(|until| at < until)
    }
}

fn field<'a>(record: &'a Record, name: &str) -> Option<&'a Value> {
    record.get(name).filter(|v| !matches!(v, Value::Null))
}

/// A number, written as one or as text (`"12.90"`).
pub(super) fn number(value: &Value) -> Option<Decimal> {
    match value {
        Value::Number(n) => Some(*n),
        Value::Text(t) => t.trim().parse().ok(),
        _ => None,
    }
}

pub(super) fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::Text(t) => Some(t.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Names written as one text (`a, b`), or as a list.
fn names(value: &Value) -> Vec<String> {
    match value {
        Value::List(items) => items
            .iter()
            .filter_map(text_of)
            .filter(|t| !t.is_empty())
            .collect(),
        Value::Text(t) => t
            .split(',')
            .map(|part| part.trim().to_owned())
            .filter(|part| !part.is_empty())
            .collect(),
        other => text_of(other).into_iter().collect(),
    }
}

/// A value kept as JSON in a table's text column reads as what it holds.
fn unwrapped(value: &Value) -> Value {
    match value {
        Value::Text(t) if t.trim_start().starts_with(['{', '[']) => serde_json::from_str(t)
            .map(|json| Value::from_json(&json))
            .unwrap_or_else(|_| value.clone()),
        other => other.clone(),
    }
}

fn applies_to(given: Option<&Value>) -> Result<AppliesTo, String> {
    let wanted = "applies_to: all, or skus, categories or tags with their names (as `sku: A1, B2`)";
    let Some(given) = given.map(unwrapped) else {
        return Ok(AppliesTo::All);
    };
    let of = |what: &str, named: Vec<String>| -> Result<AppliesTo, String> {
        if named.is_empty() {
            return Err(wanted.to_owned());
        }
        match what.trim().trim_end_matches('s') {
            "sku" => Ok(AppliesTo::Skus(named)),
            "categorie" | "category" => Ok(AppliesTo::Categories(named)),
            "tag" => Ok(AppliesTo::Tags(named)),
            _ => Err(wanted.to_owned()),
        }
    };
    match &given {
        Value::Text(t) if t.trim().is_empty() || t.trim().eq_ignore_ascii_case("all") => Ok(AppliesTo::All),
        Value::Text(t) => match t.split_once(':') {
            Some((what, named)) => of(&what.to_ascii_lowercase(), names(&Value::text(named))),
            None => Err(wanted.to_owned()),
        },
        Value::Record(fields) => match fields.iter().next() {
            Some((what, named)) if fields.len() == 1 => of(what, names(named)),
            _ => Err(wanted.to_owned()),
        },
        _ => Err(wanted.to_owned()),
    }
}

fn postcodes(given: &Value) -> Result<Vec<Postcodes>, String> {
    let wanted = "when.postcode: {from, to} (compared by their digits), {prefix}, or a list of these";
    let one = |v: &Value| -> Result<Postcodes, String> {
        let Value::Record(fields) = v else {
            return Err(wanted.to_owned());
        };
        if let Some(prefix) = field(fields, "prefix").and_then(text_of) {
            let prefix = squeezed(&prefix);
            return if prefix.is_empty() {
                Err(wanted.to_owned())
            } else {
                Ok(Postcodes::Prefix(prefix))
            };
        }
        let end = |name: &str| field(fields, name).and_then(text_of).and_then(|t| digits(&t));
        match (end("from"), end("to")) {
            (Some(from), Some(to)) if from <= to => Ok(Postcodes::Range(from, to)),
            (Some(_), Some(_)) => Err("when.postcode: from is after to".to_owned()),
            _ => Err(wanted.to_owned()),
        }
    };
    match given {
        Value::List(items) => items.iter().map(one).collect(),
        other => Ok(vec![one(other)?]),
    }
}

fn when(given: Option<&Value>) -> Result<When, String> {
    let Some(given) = given.map(unwrapped) else {
        return Ok(When::default());
    };
    let Value::Record(fields) = &given else {
        return Err(
            "when: the cart it needs, as {payment: pix} or {cart_total_min: 100, postcode: {from, to}}"
                .to_owned(),
        );
    };
    const KNOWN: &[&str] = &[
        "payment",
        "postcode",
        "band",
        "customer_group",
        "cart_total_min",
        "quantity_min",
    ];
    if let Some(other) = fields.keys().find(|k| !KNOWN.contains(&k.as_str())) {
        return Err(format!("when.{other}: not one of {}", KNOWN.join(", ")));
    }
    let lowered = |name: &str| -> Vec<String> {
        field(fields, name)
            .map(names)
            .unwrap_or_default()
            .into_iter()
            .map(|n| n.to_lowercase())
            .collect()
    };
    let amount = |name: &str| -> Result<Option<Decimal>, String> {
        match field(fields, name) {
            None => Ok(None),
            Some(v) => number(v)
                .filter(|n| !n.is_sign_negative())
                .map(Some)
                .ok_or_else(|| format!("when.{name}: a number, zero or more")),
        }
    };
    Ok(When {
        payment: lowered("payment"),
        postcodes: field(fields, "postcode")
            .map(postcodes)
            .transpose()?
            .unwrap_or_default(),
        band: lowered("band"),
        customer_group: lowered("customer_group"),
        cart_total_min: amount("cart_total_min")?,
        quantity_min: amount("quantity_min")?,
    })
}

fn kind(named: &str, given: Option<&Value>) -> Result<Kind, String> {
    let value = given.map(unwrapped).unwrap_or(Value::Null);
    let empty = Record::new();
    let fields = match &value {
        Value::Record(fields) => fields.as_ref(),
        _ => &empty,
    };
    let need = |name: &str| -> Result<Decimal, String> {
        field(fields, name)
            .and_then(number)
            .ok_or_else(|| format!("value.{name}: a number"))
    };
    let not_negative = |name: &str| -> Result<Decimal, String> {
        need(name).and_then(|n| {
            if n.is_sign_negative() {
                Err(format!("value.{name}: zero or more"))
            } else {
                Ok(n)
            }
        })
    };
    let per_cart = || -> Result<bool, String> {
        match field(fields, "per").and_then(text_of).as_deref() {
            None | Some("unit") => Ok(false),
            Some("cart") => Ok(true),
            Some(other) => Err(format!("value.per: unit or cart, not {other:?}")),
        }
    };
    let percent_off = |percent: Decimal| -> Result<Decimal, String> {
        if percent.is_sign_negative() || percent > Decimal::ONE_HUNDRED {
            Err("value.percent: 0 to 100".to_owned())
        } else {
            Ok(percent)
        }
    };
    Ok(match named {
        "buy_x_pay_y" => {
            let (x, y) = (need("x")?, need("y")?);
            if y < Decimal::ONE || x <= y || !x.fract().is_zero() || !y.fract().is_zero() {
                return Err(
                    "value: {x, y} in whole units, x more than y, y at least 1 (take 3, pay 2)".to_owned(),
                );
            }
            Kind::BuyXPayY { x, y }
        }
        "percent_off" => Kind::PercentOff {
            percent: percent_off(need("percent")?)?,
            cart: per_cart()?,
        },
        "amount_off" => Kind::AmountOff {
            amount: not_negative("amount")?,
            cart: per_cart()?,
        },
        "fixed_price" => Kind::FixedPrice {
            price: not_negative("price")?,
        },
        "tiered" => {
            let Some(Value::List(given)) = field(fields, "tiers") else {
                return Err("value.tiers: a list of {min_qty, percent} or {min_qty, price}".to_owned());
            };
            let mut tiers = Vec::new();
            for tier in given.iter() {
                let Value::Record(t) = tier else {
                    return Err(
                        "value.tiers: each a record {min_qty, percent} or {min_qty, price}".to_owned(),
                    );
                };
                let min_qty = field(t, "min_qty")
                    .and_then(number)
                    .filter(|n| *n > Decimal::ZERO)
                    .ok_or("value.tiers: min_qty, more than zero")?;
                let percent = field(t, "percent")
                    .and_then(number)
                    .map(percent_off)
                    .transpose()?;
                let price = field(t, "price")
                    .and_then(number)
                    .filter(|p| !p.is_sign_negative());
                if percent.is_some() == price.is_some() {
                    return Err("value.tiers: each with a percent or a price, not both".to_owned());
                }
                if tiers.last().is_some_and(|last: &Tier| last.min_qty >= min_qty) {
                    return Err(
                        "value.tiers: in the order of their min_qty, each more than the one before"
                            .to_owned(),
                    );
                }
                tiers.push(Tier {
                    min_qty,
                    percent,
                    price,
                });
            }
            if tiers.is_empty() {
                return Err("value.tiers: at least one".to_owned());
            }
            Kind::Tiered(tiers)
        }
        "payment_adjust" => {
            let percent = need("percent")?;
            if percent < -Decimal::ONE_HUNDRED || percent > Decimal::ONE_HUNDRED {
                return Err(
                    "value.percent: -100 to 100 (below zero a discount, above it a surcharge)".to_owned(),
                );
            }
            Kind::PaymentAdjust { percent }
        }
        "delivery_fee" => Kind::DeliveryFee {
            fee: not_negative("fee")?,
            free_over: match field(fields, "free_over") {
                None => None,
                Some(_) => Some(not_negative("free_over")?),
            },
        },
        "minimum_order" => Kind::MinimumOrder {
            amount: not_negative("amount")?,
        },
        other => {
            return Err(format!(
                "kind: {other:?} is not buy_x_pay_y, percent_off, amount_off, fixed_price, tiered, payment_adjust, \
                 delivery_fee or minimum_order"
            ));
        }
    })
}

/// A rule's start or end: with its own offset (`2026-12-01T18:00:00-03:00`), or as the clock of `zone` shows it
/// (`2026-12-01 18:00`, `2026-12-01`).
pub fn moment(value: &Value, zone: Tz) -> Option<DateTime<Utc>> {
    if let Value::Time(t) = value {
        return Some(*t);
    }
    let text = text_of(value)?;
    if let Ok(exact) = DateTime::parse_from_rfc3339(&text) {
        return Some(exact.with_timezone(&Utc));
    }
    let local = [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M",
    ]
    .iter()
    .find_map(|form| NaiveDateTime::parse_from_str(&text, form).ok())
    .or_else(|| {
        NaiveDate::parse_from_str(&text, "%Y-%m-%d")
            .ok()
            .and_then(|day| day.and_hms_opt(0, 0, 0))
    })?;
    // A time the clock shows twice is taken at its first; one it skips does not come.
    zone.from_local_datetime(&local)
        .earliest()
        .map(|t| t.with_timezone(&Utc))
}

/// One rule read from `given`; `version` tells this writing of it from the next.
fn rule(given: &Value, zone: Tz, version: Option<i64>) -> Result<Rule, String> {
    let Value::Record(fields) = given else {
        return Err("a rule is a record: name, kind, value".to_owned());
    };
    let name = field(fields, "name")
        .and_then(text_of)
        .filter(|n| !n.is_empty())
        .ok_or("name: the rule's name, as customers read it")?;
    let fail = |why: String| format!("rule {name:?}: {why}");
    let flag = |key: &str, unless: bool| -> Result<bool, String> {
        match field(fields, key) {
            None => Ok(unless),
            Some(Value::Bool(b)) => Ok(*b),
            Some(_) => Err(fail(format!("{key}: true or false"))),
        }
    };
    let time = |key: &str| -> Result<Option<DateTime<Utc>>, String> {
        match field(fields, key) {
            None => Ok(None),
            Some(v) => moment(v, zone).map(Some).ok_or_else(|| {
                fail(format!(
                    "{key}: a date and time, as 2026-12-01 18:00 or 2026-12-01T18:00:00-03:00"
                ))
            }),
        }
    };
    let named = field(fields, "kind")
        .and_then(text_of)
        .ok_or_else(|| fail("kind: what the rule does".to_owned()))?;
    let (from, until) = (time("from")?, time("until")?);
    if let (Some(from), Some(until)) = (from, until)
        && from >= until
    {
        return Err(fail("until: after from".to_owned()));
    }
    let kind = kind(&named, field(fields, "value")).map_err(&fail)?;
    let when = when(field(fields, "when")).map_err(&fail)?;
    if matches!(kind, Kind::PaymentAdjust { .. }) && when.payment.is_empty() {
        return Err(fail(
            "when.payment: the way of paying it is for, as pix".to_owned(),
        ));
    }
    Ok(Rule {
        applies_to: applies_to(field(fields, "applies_to")).map_err(&fail)?,
        active: flag("active", true)?,
        stacks: flag("stacks", false)?,
        priority: match field(fields, "priority") {
            None => Decimal::ZERO,
            Some(v) => number(v).ok_or_else(|| fail("priority: a number".to_owned()))?,
        },
        from,
        until,
        when,
        kind,
        version,
        name,
    })
}

/// The most rules a table or a list holds.
pub const MAX_RULES: usize = 500;

/// The rules of `given`, each a record; `versions` gives each one's, in the same order, when they are rows.
pub fn read(given: &[Value], zone: Tz, versions: &[i64]) -> Result<Vec<Rule>, String> {
    if given.len() > MAX_RULES {
        return Err(format!("at most {MAX_RULES} rules"));
    }
    let mut rules: Vec<Rule> = Vec::with_capacity(given.len());
    for (i, one) in given.iter().enumerate() {
        let read = rule(one, zone, versions.get(i).copied())?;
        if rules.iter().any(|r| r.name == read.name) {
            return Err(format!("two rules are called {:?}", read.name));
        }
        rules.push(read);
    }
    Ok(rules)
}

/// What reads but looks like a slip: two delivery rules, both on, whose postcodes overlap.
pub fn warnings(rules: &[Rule]) -> Vec<String> {
    let delivery: Vec<&Rule> = rules
        .iter()
        .filter(|r| r.active && matches!(r.kind, Kind::DeliveryFee { .. }))
        .collect();
    let overlap = |a: &Postcodes, b: &Postcodes| match (a, b) {
        (Postcodes::Range(a1, a2), Postcodes::Range(b1, b2)) => a1 <= b2 && b1 <= a2,
        (Postcodes::Prefix(a), Postcodes::Prefix(b)) => {
            a.starts_with(b.as_str()) || b.starts_with(a.as_str())
        }
        _ => false,
    };
    let mut out = Vec::new();
    for (i, a) in delivery.iter().enumerate() {
        for b in delivery.iter().skip(i + 1) {
            let both = a
                .when
                .postcodes
                .iter()
                .any(|x| b.when.postcodes.iter().any(|y| overlap(x, y)));
            if both {
                out.push(format!(
                    "the delivery rules {:?} and {:?} cover some of the same postcodes: the lower fee is charged",
                    a.name, b.name
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn one(rule: serde_json::Value) -> Result<Rule, String> {
        read(&[Value::from_json(&rule)], chrono_tz::UTC, &[]).map(|mut all| all.remove(0))
    }

    #[test]
    fn each_kind_reads_with_its_value() {
        for (kind, value) in [
            ("buy_x_pay_y", json!({ "x": 3, "y": 2 })),
            ("percent_off", json!({ "percent": 10 })),
            ("amount_off", json!({ "amount": "5.00", "per": "cart" })),
            ("fixed_price", json!({ "price": 9.9 })),
            (
                "tiered",
                json!({ "tiers": [{ "min_qty": 3, "percent": 5 }, { "min_qty": 10, "price": 8 }] }),
            ),
            ("delivery_fee", json!({ "fee": 8, "free_over": 100 })),
            ("minimum_order", json!({ "amount": 30 })),
        ] {
            let read = one(json!({ "name": kind, "kind": kind, "value": value }));
            assert!(read.is_ok(), "{kind}: {read:?}");
        }
        let pix = one(json!({ "name": "Pix", "kind": "payment_adjust", "value": { "percent": -5 }, "when": { "payment": "Pix" } }))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(pix.when.payment, ["pix"]);
        assert_eq!(pix.kind.stage(), Stage::Payment);
    }

    #[test]
    fn a_rule_that_cannot_be_read_is_refused_by_its_name() {
        for (rule, why) in [
            (json!({ "kind": "percent_off" }), "name: the rule's name"),
            (
                json!({ "name": "Big", "kind": "percent_off", "value": { "percent": 120 } }),
                "rule \"Big\": value.percent: 0 to 100",
            ),
            (
                json!({ "name": "L3P2", "kind": "buy_x_pay_y", "value": { "x": 2, "y": 3 } }),
                "x more than y",
            ),
            (
                json!({ "name": "Odd", "kind": "half_price" }),
                "kind: \"half_price\" is not",
            ),
            (
                json!({ "name": "Pix", "kind": "payment_adjust", "value": { "percent": -5 } }),
                "when.payment",
            ),
            (
                json!({ "name": "Zone", "kind": "delivery_fee", "value": { "fee": 5 }, "when": { "postcode": { "from": "09000", "to": "01000" } } }),
                "from is after to",
            ),
            (
                json!({ "name": "Late", "kind": "fixed_price", "value": { "price": 1 }, "from": "2026-12-02", "until": "2026-12-01" }),
                "until: after from",
            ),
            (
                json!({ "name": "T", "kind": "tiered", "value": { "tiers": [{ "min_qty": 5, "percent": 5 }, { "min_qty": 3, "percent": 9 }] } }),
                "in the order of their min_qty",
            ),
            (
                json!({ "name": "W", "kind": "percent_off", "value": { "percent": 5 }, "when": { "weather": "rain" } }),
                "when.weather: not one of",
            ),
        ] {
            let refused = one(rule.clone()).err().unwrap_or_default();
            assert!(refused.contains(why), "{rule}: {refused}");
        }
        let twice = json!({ "name": "A", "kind": "fixed_price", "value": { "price": 1 } });
        let both = [Value::from_json(&twice), Value::from_json(&twice)];
        assert_eq!(
            read(&both, chrono_tz::UTC, &[]).err().as_deref(),
            Some("two rules are called \"A\"")
        );
    }

    #[test]
    fn what_a_rule_is_for_and_a_tables_text_columns_read() {
        let rule = one(
            json!({ "name": "A", "kind": "percent_off", "value": "{\"percent\": 10}",
            "applies_to": "category: vitamins, baby", "when": "{\"customer_group\": [\"club\"]}" }),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            rule.applies_to,
            AppliesTo::Categories(vec!["vitamins".to_owned(), "baby".to_owned()])
        );
        assert_eq!(rule.when.customer_group, ["club"]);
        let skus = one(json!({ "name": "B", "kind": "fixed_price", "value": { "price": 1 }, "applies_to": { "skus": ["A1", "B2"] } }))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            skus.applies_to,
            AppliesTo::Skus(vec!["A1".to_owned(), "B2".to_owned()])
        );
    }

    #[test]
    fn a_rule_holds_from_its_start_until_its_end_on_its_zones_clock() {
        let zone: Tz = "America/Sao_Paulo".parse().unwrap_or(chrono_tz::UTC);
        let rule = read(
            &[Value::from_json(
                &json!({ "name": "Evening", "kind": "percent_off", "value": { "percent": 10 },
                "from": "2026-12-01 18:00", "until": "2026-12-02" }),
            )],
            zone,
            &[],
        )
        .unwrap_or_else(|e| panic!("{e}"))
        .remove(0);
        let at = |text: &str| {
            DateTime::parse_from_rfc3339(text)
                .map(|t| t.with_timezone(&Utc))
                .unwrap_or_default()
        };
        // 18:00 in São Paulo is 21:00 UTC.
        assert!(!rule.holds_at(at("2026-12-01T20:59:59Z")));
        assert!(rule.holds_at(at("2026-12-01T21:00:00Z")));
        assert!(rule.holds_at(at("2026-12-02T02:59:59Z")));
        assert!(!rule.holds_at(at("2026-12-02T03:00:00Z")));
    }

    #[test]
    fn postcodes_are_ranges_of_digits_or_prefixes() {
        let range = Postcodes::Range(1_000_000, 5_999_999);
        assert!(
            range.holds("01310-100")
                && range.holds("05999999")
                && !range.holds("06000-000")
                && !range.holds("SW1A")
        );
        let prefix = Postcodes::Prefix("SW1".to_owned());
        assert!(prefix.holds("sw1a 1aa") && !prefix.holds("W1A 1AA"));
    }

    #[test]
    fn delivery_rules_whose_postcodes_overlap_are_said() {
        let rules = read(
            &[
                Value::from_json(
                    &json!({ "name": "Centre", "kind": "delivery_fee", "value": { "fee": 5 },
                    "when": { "postcode": { "from": "01000-000", "to": "05999-999" } } }),
                ),
                Value::from_json(
                    &json!({ "name": "West", "kind": "delivery_fee", "value": { "fee": 9 },
                    "when": { "postcode": [{ "from": "05000-000", "to": "08999-999" }] } }),
                ),
                Value::from_json(
                    &json!({ "name": "North", "kind": "delivery_fee", "value": { "fee": 12 },
                    "when": { "postcode": { "from": "02000-000", "to": "02999-999" } }, "active": false }),
                ),
            ],
            chrono_tz::UTC,
            &[],
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            warnings(&rules),
            [
                "the delivery rules \"Centre\" and \"West\" cover some of the same postcodes: the lower fee is charged"
            ]
        );
    }
}
