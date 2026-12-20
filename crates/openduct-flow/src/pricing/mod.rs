// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `price` step: a cart priced exactly by a business's own rules, with a breakdown, and the quote kept so that
//! what a customer was told at two o'clock is what they are charged at eight.
//!
//! The rules live in a data table people edit ([`rules`]), not in `if` steps: a new promotion is a new row.
//!
//! **The order.** Each line's own rules first (take 3 pay 2, a percentage or an amount off each unit, a fixed price,
//! quantity breaks); then the cart's (off the whole cart); then the way of paying (Pix -5%); then delivery (by
//! postcode or band, free over an amount); then the minimum order is held against the goods.
//!
//! **Which rules.** At each place, of the rules that do not stack, the one best for the customer applies - the
//! largest discount, the lowest fee; a tie goes to the higher `priority`, then to the name first in the alphabet.
//! Then every rule that `stacks`, by priority (highest first), each on what the ones before left.
//!
//! **Money** is exact decimals. A line's amount (unit price times quantity) and each discount are rounded to the
//! currency's smallest unit, a half away from zero, as they are worked out, so the lines add up to the total to
//! the cent. A discount never takes a line or the cart below zero.

pub mod money;
pub mod quote;
pub mod rules;
#[cfg(test)]
mod tests;

use chrono::{DateTime, Utc};
use openduct_expr::{Record, Value};
use rust_decimal::Decimal;

pub use money::Money;
use rules::{AppliesTo, Kind, Rule, Stage, number, text_of};

use crate::model::Tree;
use crate::template::Template;

/// The most lines a cart has.
pub const MAX_ITEMS: usize = 500;

/// A `price` step, as written.
#[derive(Debug, Clone)]
pub struct PriceStep {
    /// The cart's lines: `[{sku, qty, unit_price, name?, category?, tags?}]`.
    pub items: Tree,
    pub rules: RulesFrom,
    pub payment: Option<Template>,
    /// A postcode, or `{postcode, band}`.
    pub delivery: Option<Tree>,
    /// A group's name, or `{group}`: never who the customer is.
    pub customer: Option<Tree>,
    pub money: Money,
    pub zone: chrono_tz::Tz,
    /// The moment it is priced for; now, unless it says.
    pub at: Option<Template>,
    pub quote: Option<quote::Settings>,
}

/// Where a step's rules are.
#[derive(Debug, Clone)]
pub enum RulesFrom {
    /// The rows of a data table.
    Table(String),
    /// A list written in the workflow.
    Written(Tree),
}

/// One line of the cart.
#[derive(Debug, Clone)]
struct Line {
    sku: String,
    name: String,
    qty: Decimal,
    unit: Decimal,
    category: String,
    tags: Vec<String>,
}

/// What a cart is priced for.
#[derive(Debug, Clone, Default)]
pub struct For {
    pub payment: Option<String>,
    pub postcode: Option<String>,
    pub band: Option<String>,
    /// Whether delivery was asked for at all: a cart collected at the counter has none.
    pub delivery: bool,
    pub customer_group: Option<String>,
}

impl For {
    /// Reads the delivery (`"01310-100"`, or `{postcode, band}`) and the customer (`"club"`, or `{group}`).
    pub fn read(payment: Option<String>, delivery: Option<&Value>, customer: Option<&Value>) -> Self {
        let part = |of: Option<&Value>, name: &str| match of {
            Some(Value::Record(fields)) => fields.get(name).and_then(text_of).filter(|t| !t.is_empty()),
            _ => None,
        };
        let alone = |of: Option<&Value>| match of {
            Some(v @ (Value::Text(_) | Value::Number(_))) => text_of(v).filter(|t| !t.is_empty()),
            _ => None,
        };
        let postcode = part(delivery, "postcode").or_else(|| alone(delivery));
        let band = part(delivery, "band");
        Self {
            payment: payment.map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()),
            delivery: postcode.is_some() || band.is_some(),
            postcode,
            band: band.map(|b| b.to_lowercase()),
            customer_group: part(customer, "group")
                .or_else(|| alone(customer))
                .map(|g| g.to_lowercase()),
        }
    }
}

fn lines(items: &Value) -> Result<Vec<Line>, String> {
    let Value::List(given) = items else {
        return Err(format!(
            "items: a list of {{sku, qty, unit_price}}, not {}",
            items.describe()
        ));
    };
    if given.len() > MAX_ITEMS {
        return Err(format!("items: at most {MAX_ITEMS} lines"));
    }
    given
        .iter()
        .enumerate()
        .map(|(i, item)| {
            let at = format!("items[{i}]");
            let Value::Record(fields) = item else {
                return Err(format!("{at}: a record {{sku, qty, unit_price}}"));
            };
            let text = |name: &str| fields.get(name).and_then(text_of).unwrap_or_default();
            let amount = |name: &str| {
                fields
                    .get(name)
                    .and_then(number)
                    .filter(|n| !n.is_sign_negative())
                    .ok_or_else(|| format!("{at}.{name}: a number, zero or more"))
            };
            let sku = text("sku");
            if sku.is_empty() {
                return Err(format!("{at}.sku: what the line is"));
            }
            Ok(Line {
                name: Some(text("name"))
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| sku.clone()),
                sku,
                qty: amount("qty")?,
                unit: amount("unit_price")?,
                category: text("category").to_lowercase(),
                tags: match fields.get("tags") {
                    Some(Value::List(tags)) => tags
                        .iter()
                        .filter_map(text_of)
                        .map(|t| t.to_lowercase())
                        .collect(),
                    Some(other) => text_of(other)
                        .map(|t| t.split(',').map(|p| p.trim().to_lowercase()).collect())
                        .unwrap_or_default(),
                    None => Vec::new(),
                },
            })
        })
        .collect()
}

/// A discount a rule gave, by the rule's name.
#[derive(Debug, Clone)]
struct Off {
    rule: String,
    amount: Decimal,
}

fn applies(rule: &Rule, line: &Line) -> bool {
    let has = |named: &[String], what: &str| named.iter().any(|n| n.eq_ignore_ascii_case(what));
    match &rule.applies_to {
        AppliesTo::All => true,
        AppliesTo::Skus(skus) => has(skus, &line.sku),
        AppliesTo::Categories(categories) => !line.category.is_empty() && has(categories, &line.category),
        AppliesTo::Tags(tags) => line.tags.iter().any(|t| has(tags, t)),
    }
}

/// Whether the cart is one `rule` needs: `total` is the goods so far, `qty` the quantity it is held against.
fn needed(rule: &Rule, cart: &For, total: Decimal, qty: Decimal) -> bool {
    let when = &rule.when;
    let one_of = |wanted: &[String], given: &Option<String>| {
        wanted.is_empty() || given.as_ref().is_some_and(|g| wanted.contains(g))
    };
    one_of(&when.payment, &cart.payment)
        && one_of(&when.band, &cart.band)
        && one_of(&when.customer_group, &cart.customer_group)
        && (when.postcodes.is_empty()
            || cart
                .postcode
                .as_ref()
                .is_some_and(|p| when.postcodes.iter().any(|range| range.holds(p))))
        && when.cart_total_min.is_none_or(|least| total >= least)
        && when.quantity_min.is_none_or(|least| qty >= least)
}

/// What an item rule takes off a line that stands at `current`.
fn off_line(kind: &Kind, line: &Line, current: Decimal, money: &Money) -> Decimal {
    let at_price = |price: Decimal| current - money.round(price * line.qty);
    let off = match kind {
        Kind::BuyXPayY { x, y } => money.round((line.qty / x).floor() * (x - y) * line.unit),
        Kind::PercentOff { percent, .. } => money.round(current * percent / Decimal::ONE_HUNDRED),
        Kind::AmountOff { amount, .. } => money.round(amount * line.qty),
        Kind::FixedPrice { price } => at_price(*price),
        Kind::Tiered(tiers) => match tiers.iter().rev().find(|t| line.qty >= t.min_qty) {
            Some(tier) => match (tier.percent, tier.price) {
                (Some(percent), _) => money.round(current * percent / Decimal::ONE_HUNDRED),
                (None, Some(price)) => at_price(price),
                (None, None) => Decimal::ZERO,
            },
            None => Decimal::ZERO,
        },
        _ => Decimal::ZERO,
    };
    off.clamp(Decimal::ZERO, current)
}

/// What a cart rule takes off goods that stand at `current`.
fn off_cart(kind: &Kind, current: Decimal, money: &Money) -> Decimal {
    let off = match kind {
        Kind::PercentOff { percent, .. } => money.round(current * percent / Decimal::ONE_HUNDRED),
        Kind::AmountOff { amount, .. } => money.round(*amount),
        _ => Decimal::ZERO,
    };
    off.clamp(Decimal::ZERO, current)
}

/// The rules in the order ties are settled by: the higher priority first, then the name first in the alphabet.
fn in_order(mut rules: Vec<&Rule>) -> Vec<&Rule> {
    rules.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.name.cmp(&b.name)));
    rules
}

/// The discounts `rules` give on an amount that starts at `gross`: of those that do not stack, the largest; then
/// each that stacks, on what is left. `off` works one rule's discount out on what the amount stands at.
fn discounts(rules: &[&Rule], gross: Decimal, off: &dyn Fn(&Kind, Decimal) -> Decimal) -> Vec<Off> {
    let ordered = in_order(rules.to_vec());
    let mut out = Vec::new();
    let mut current = gross;
    // The first of the largest: `ordered` has already put the tie-break's winner first.
    let mut best: Option<(&Rule, Decimal)> = None;
    for rule in ordered.iter().filter(|r| !r.stacks) {
        let amount = off(&rule.kind, gross);
        if best.is_none_or(|(_, most)| amount > most) {
            best = Some((rule, amount));
        }
    }
    let stacking = ordered.iter().filter(|r| r.stacks).map(|r| (*r, None));
    for (rule, known) in best.map(|(r, a)| (r, Some(a))).into_iter().chain(stacking) {
        let amount = known.unwrap_or_else(|| off(&rule.kind, current));
        if amount > Decimal::ZERO {
            current -= amount;
            out.push(Off {
                rule: rule.name.clone(),
                amount,
            });
        }
    }
    out
}

fn n(amount: Decimal) -> Value {
    Value::number(amount.normalize())
}

fn offs(all: &[Off]) -> Value {
    Value::list(
        all.iter()
            .map(|o| {
                Value::record(Record::from_iter([
                    ("rule".to_owned(), Value::text(o.rule.as_str())),
                    ("amount".to_owned(), n(o.amount)),
                ]))
            })
            .collect(),
    )
}

/// Prices `items` by `rules` as they hold at `at`, for `cart`: the lines, the discounts each with its rule's name,
/// delivery, the payment's adjustment, the total, the rules applied and a breakdown in plain lines.
pub fn price(
    items: &Value,
    rules: &[Rule],
    cart: &For,
    at: DateTime<Utc>,
    money: &Money,
) -> Result<Value, String> {
    let lines = lines(items)?;
    let holding: Vec<&Rule> = rules.iter().filter(|r| r.holds_at(at)).collect();
    let of = |stage: Stage| holding.iter().copied().filter(move |r| r.kind.stage() == stage);
    let mut applied: Vec<(String, Option<i64>)> = Vec::new();
    let mut note = |name: &str| {
        if !applied.iter().any(|(had, _)| had == name) {
            let version = rules.iter().find(|r| r.name == name).and_then(|r| r.version);
            applied.push((name.to_owned(), version));
        }
    };
    let mut breakdown = Vec::new();
    let gross: Vec<Decimal> = lines.iter().map(|l| money.round(l.unit * l.qty)).collect();
    let before: Decimal = gross.iter().copied().sum();
    let mut shown = Vec::new();
    let mut subtotal = Decimal::ZERO;
    for (line, gross) in lines.iter().zip(&gross) {
        let for_line: Vec<&Rule> = of(Stage::Item)
            .filter(|r| applies(r, line) && needed(r, cart, before, line.qty))
            .collect();
        let taken = discounts(&for_line, *gross, &|kind, current| {
            off_line(kind, line, current, money)
        });
        let total = *gross - taken.iter().map(|o| o.amount).sum::<Decimal>();
        subtotal += total;
        breakdown.push(format!(
            "{} x {}: {}",
            line.qty.normalize(),
            line.name,
            money.written(*gross)
        ));
        for off in &taken {
            note(&off.rule);
            breakdown.push(format!("  {}: {}", off.rule, money.written(-off.amount)));
        }
        shown.push(Value::record(Record::from_iter([
            ("sku".to_owned(), Value::text(line.sku.as_str())),
            ("name".to_owned(), Value::text(line.name.as_str())),
            ("qty".to_owned(), n(line.qty)),
            ("unit_price".to_owned(), n(line.unit)),
            ("gross".to_owned(), n(*gross)),
            ("discounts".to_owned(), offs(&taken)),
            ("total".to_owned(), n(total)),
        ])));
    }
    let quantity: Decimal = lines.iter().map(|l| l.qty).sum();
    // The cart's own rules, off the goods.
    let for_cart: Vec<&Rule> = of(Stage::Cart)
        .filter(|r| needed(r, cart, subtotal, quantity))
        .collect();
    let cart_off = discounts(&for_cart, subtotal, &|kind, current| {
        off_cart(kind, current, money)
    });
    let goods = subtotal - cart_off.iter().map(|o| o.amount).sum::<Decimal>();
    for off in &cart_off {
        note(&off.rule);
        breakdown.push(format!("{}: {}", off.rule, money.written(-off.amount)));
    }
    // The way of paying: of the rules that do not stack, the lowest; then each that stacks.
    let mut paying = Vec::new();
    let for_payment = in_order(
        of(Stage::Payment)
            .filter(|r| needed(r, cart, goods, quantity))
            .collect(),
    );
    let adjust = |rule: &Rule| match rule.kind {
        Kind::PaymentAdjust { percent } => money.round(goods * percent / Decimal::ONE_HUNDRED),
        _ => Decimal::ZERO,
    };
    let mut lowest: Option<&Rule> = None;
    for rule in for_payment.iter().filter(|r| !r.stacks) {
        if lowest.is_none_or(|had| adjust(rule) < adjust(had)) {
            lowest = Some(rule);
        }
    }
    for rule in lowest
        .into_iter()
        .chain(for_payment.iter().copied().filter(|r| r.stacks))
    {
        let amount = adjust(rule);
        if !amount.is_zero() {
            note(&rule.name);
            breakdown.push(format!("{}: {}", rule.name, money.written(amount)));
            paying.push(Off {
                rule: rule.name.clone(),
                amount,
            });
        }
    }
    let payment_adjustment: Decimal = paying.iter().map(|o| o.amount).sum();
    // Delivery, when it was asked for: the lowest fee of the rules that cover it.
    let mut delivery = Record::new();
    let mut fee = Decimal::ZERO;
    if cart.delivery {
        let cheapest = in_order(
            of(Stage::Delivery)
                .filter(|r| needed(r, cart, goods, quantity))
                .collect(),
        )
        .into_iter()
        .filter_map(|rule| match rule.kind {
            Kind::DeliveryFee { fee, free_over } => {
                let free = free_over.is_some_and(|over| goods >= over);
                Some((rule, if free { Decimal::ZERO } else { money.round(fee) }))
            }
            _ => None,
        })
        .reduce(|best, next| if next.1 < best.1 { next } else { best });
        match cheapest {
            Some((rule, charged)) => {
                fee = charged;
                note(&rule.name);
                delivery.insert("fee".to_owned(), n(fee));
                delivery.insert("free".to_owned(), Value::Bool(fee.is_zero()));
                delivery.insert("rule".to_owned(), Value::text(rule.name.as_str()));
                breakdown.push(if fee.is_zero() {
                    format!("{}: free", rule.name)
                } else {
                    format!("{}: {}", rule.name, money.written(fee))
                });
            }
            // No rule covers where it goes: said, never guessed at zero.
            None => {
                delivery.insert("fee".to_owned(), Value::Null);
                delivery.insert("covered".to_owned(), Value::Bool(false));
            }
        }
    }
    let total = goods + payment_adjustment + fee;
    breakdown.push(format!("Total: {}", money.written(total)));
    let mut out = Record::from_iter([
        ("lines".to_owned(), Value::list(shown)),
        ("subtotal".to_owned(), n(subtotal)),
        ("cart_discounts".to_owned(), offs(&cart_off)),
        ("goods".to_owned(), n(goods)),
        ("payment".to_owned(), {
            let mut payment = Record::new();
            if let Some(method) = &cart.payment {
                payment.insert("method".to_owned(), Value::text(method.as_str()));
            }
            payment.insert("adjustment".to_owned(), n(payment_adjustment));
            payment.insert("rules".to_owned(), offs(&paying));
            Value::record(payment)
        }),
    ]);
    if cart.delivery {
        out.insert("delivery".to_owned(), Value::record(delivery));
    }
    // The minimum order: the highest that holds, against the goods.
    let least = of(Stage::Minimum)
        .filter(|r| needed(r, cart, goods, quantity))
        .filter_map(|r| match r.kind {
            Kind::MinimumOrder { amount } => Some((r, amount)),
            _ => None,
        })
        .reduce(|most, next| if next.1 > most.1 { next } else { most });
    if let Some((rule, amount)) = least {
        let met = goods >= amount;
        out.insert(
            "minimum_order".to_owned(),
            Value::record(Record::from_iter([
                ("rule".to_owned(), Value::text(rule.name.as_str())),
                ("amount".to_owned(), n(amount)),
                ("met".to_owned(), Value::Bool(met)),
                (
                    "short_by".to_owned(),
                    n(if met { Decimal::ZERO } else { amount - goods }),
                ),
            ])),
        );
        if !met {
            breakdown.push(format!(
                "{}: {} more to order",
                rule.name,
                money.written(amount - goods)
            ));
        }
    }
    out.insert("total".to_owned(), n(total));
    out.insert("total_text".to_owned(), Value::text(money.written(total)));
    out.insert(
        "applied".to_owned(),
        Value::list(
            applied
                .iter()
                .map(|(name, _)| Value::text(name.as_str()))
                .collect(),
        ),
    );
    out.insert(
        "applied_versions".to_owned(),
        Value::record(
            applied
                .iter()
                .filter_map(|(name, version)| Some((name.clone(), Value::number(Decimal::from((*version)?)))))
                .collect(),
        ),
    );
    out.insert("breakdown".to_owned(), Value::text(breakdown.join("\n")));
    let warnings = rules::warnings(rules);
    if !warnings.is_empty() {
        out.insert(
            "rule_warnings".to_owned(),
            Value::list(warnings.into_iter().map(Value::text).collect()),
        );
    }
    Ok(Value::record(out))
}
