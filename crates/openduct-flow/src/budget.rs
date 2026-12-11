// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Money caps on what a workflow's models cost, worked out by the installation's price list ([`crate::prices`]): an
//! agent's own (`max_cost`), and the workflow's `budget` - for each run (`per_run`) and for each day, UTC
//! (`per_day`). A day's spend is kept by the studio where every node of a cluster reads and adds to it ([`Ledger`]).
//!
//! Every request to a model goes past [`before`], and its answer past [`after`] ([`crate::masking::send`],
//! [`crate::chat::ask_streaming`]). Before: a model with no price is not asked, and a run, or a day, at its most asks
//! no model again. After: what the answer's tokens cost is added to the run's and the day's spend. A call under way is
//! not cut off, so a run or a day can end a little over its most - by what the calls under way when it was reached
//! cost. The day's spend is read before each step, and added to after each one: runs going at once on other nodes are
//! seen at their next step.
//!
//! A test run asks no model, and is held to nothing.

use std::str::FromStr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use openduct_expr::Value;
pub use rust_decimal::Decimal;
use serde_json::Value as Json;

use crate::prices::{PriceList, money};
use crate::run::{Effects, HttpRequest};

type Pending<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// The most a cap may be: a million in the list's currency.
const MOST: u64 = 1_000_000;
/// How long a day's spend, once read, is taken as it is before it is read again.
const FRESH: Duration = Duration::from_secs(1);

/// A workflow's `budget`: the most its model calls may cost in one run, and in one day (UTC), in the price list's
/// currency.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Budget {
    pub per_run: Option<Decimal>,
    pub per_day: Option<Decimal>,
}

/// Reads `budget: {per_run: 0.50, per_day: 20}`.
pub fn read(setting: Option<&Json>) -> Result<Option<Budget>, String> {
    let fields = match setting {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Object(fields)) => fields,
        Some(_) => {
            return Err(
                "budget: the most the workflow's model calls may cost, in the price list's currency - \
                        per_run, per_day or both, as {per_run: 0.50, per_day: 20}"
                    .to_owned(),
            );
        }
    };
    if let Some(k) = fields
        .keys()
        .find(|k| !["per_run", "per_day"].contains(&k.as_str()))
    {
        return Err(format!("budget.{k}: not part of a budget (per_run, per_day)"));
    }
    let budget = Budget {
        per_run: cap(fields.get("per_run"), "budget.per_run")?,
        per_day: cap(fields.get("per_day"), "budget.per_day")?,
    };
    if budget.per_run.is_none() && budget.per_day.is_none() {
        return Err("budget: per_run, per_day or both".to_owned());
    }
    Ok(Some(budget))
}

/// A cap: a number above 0, at most a million.
pub(crate) fn cap(source: Option<&Json>, at: &str) -> Result<Option<Decimal>, String> {
    let text = match source {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Number(n)) => n.to_string(),
        Some(Json::String(s)) => s.trim().to_owned(),
        Some(_) => String::new(),
    };
    Decimal::from_str(&text)
        .or_else(|_| Decimal::from_scientific(&text))
        .ok()
        .filter(|d| *d > Decimal::ZERO && *d <= Decimal::from(MOST))
        .map(Some)
        .ok_or_else(|| {
            format!(
                "{at}: an amount in the price list's currency, as 0.50 - a number above 0, at most {MOST}"
            )
        })
}

/// Where a workspace's runs read the price list and keep each workflow's spend for the day: the studio's, the same
/// on every node.
pub trait Ledger: Send + Sync + std::fmt::Debug {
    /// The installation's price list now: empty until its admin sets one.
    fn prices<'a>(&'a self) -> Pending<'a, PriceList>;
    /// What workflow `workflow`'s model calls cost on `day` (`2026-12-08`, UTC), in `currency`: 0 when none is kept.
    fn spent<'a>(&'a self, workflow: &'a str, day: &'a str, currency: &'a str) -> Pending<'a, Decimal>;
    /// Adds `amount` to it, with every other node's adding kept apart; answers the day's spend after.
    fn spend<'a>(
        &'a self,
        workflow: &'a str,
        day: &'a str,
        currency: &'a str,
        amount: Decimal,
    ) -> Pending<'a, Decimal>;
}

/// A ledger held in this process: tests', and a node on its own.
#[derive(Debug, Default)]
pub struct MemoryLedger {
    pub prices: Mutex<PriceList>,
    days: Mutex<std::collections::HashMap<(String, String, String), Decimal>>,
}

impl MemoryLedger {
    /// A ledger with `prices`, and no spend.
    pub fn with_prices(prices: PriceList) -> Self {
        Self {
            prices: Mutex::new(prices),
            days: Mutex::default(),
        }
    }
}

impl Ledger for MemoryLedger {
    fn prices<'a>(&'a self) -> Pending<'a, PriceList> {
        Box::pin(async move { Ok(self.prices.lock().map(|p| p.clone()).unwrap_or_default()) })
    }

    fn spent<'a>(&'a self, workflow: &'a str, day: &'a str, currency: &'a str) -> Pending<'a, Decimal> {
        Box::pin(async move {
            let key = (workflow.to_owned(), day.to_owned(), currency.to_owned());
            Ok(self
                .days
                .lock()
                .ok()
                .and_then(|d| d.get(&key).copied())
                .unwrap_or_default())
        })
    }

    fn spend<'a>(
        &'a self,
        workflow: &'a str,
        day: &'a str,
        currency: &'a str,
        amount: Decimal,
    ) -> Pending<'a, Decimal> {
        Box::pin(async move {
            let key = (workflow.to_owned(), day.to_owned(), currency.to_owned());
            let mut days = self
                .days
                .lock()
                .map_err(|_| "the ledger is unavailable".to_owned())?;
            let total = days.entry(key).or_default();
            *total += amount;
            Ok(*total)
        })
    }
}

/// What a run is held to, and what it has spent.
#[derive(Debug)]
struct Held {
    prices: PriceList,
    budget: Budget,
    workflow: String,
    /// What this run's model calls cost: before a wait too.
    run: Decimal,
    /// What its calls cost that the day's spend does not hold yet.
    unsettled: Decimal,
    /// The day's spend as last read, and the day.
    day: Decimal,
    today: String,
    read: Option<Instant>,
}

/// A run's caps and spend, shared by its steps.
#[derive(Debug, Clone)]
pub(crate) struct Scope(Arc<Mutex<Held>>);

tokio::task_local! {
    static SCOPE: Scope;
}

/// Whether the workflow is held to any cap: a budget, or an agent's `max_cost`.
fn capped(workflow: &crate::model::Workflow) -> Option<&'static str> {
    if workflow.runs.budget.is_some() {
        return Some("budget");
    }
    let mut found = None;
    crate::tables::wanted::walk(&workflow.steps, 0, &mut |step| {
        if let crate::model::Kind::Agent(agent) = &step.kind
            && agent.max_cost.is_some()
        {
            found = Some("max_cost");
        }
    });
    found
}

/// The caps a run of `workflow` is held to, with what its steps taken from before a wait (`earlier`) cost; none when
/// it has none, or asks no model (a test run). Refused when there are caps but no prices to hold the run to them.
pub(crate) async fn open(
    workflow: &crate::model::Workflow,
    effects: &dyn Effects,
    earlier: &[&Value],
) -> Result<Option<Scope>, String> {
    let Some(setting) = capped(workflow) else {
        return Ok(None);
    };
    if effects.samples() {
        return Ok(None);
    }
    let Some(ledger) = effects.ledger() else {
        return Err(format!(
            "{setting}: this run has no price list to hold it to - a workflow with a budget, or an agent with \
             max_cost, runs in openduct start, by the installation's prices"
        ));
    };
    let prices = ledger.prices().await?;
    if prices.is_empty() {
        return Err(format!(
            "{setting}: the installation's price list is empty, so what the workflow's models cost cannot be held \
             to it - its admin sets prices under Settings, Prices"
        ));
    }
    let steps: Vec<Json> = earlier
        .iter()
        .map(|result| serde_json::json!({ "result": crate::ai_steps::as_json(result) }))
        .collect();
    let run = prices
        .cost_of(&serde_json::json!({ "steps": steps }))
        .map_or(Decimal::ZERO, |c| c.amount);
    Ok(Some(Scope(Arc::new(Mutex::new(Held {
        prices,
        budget: workflow.runs.budget.clone().unwrap_or_default(),
        workflow: workflow.id.clone(),
        run,
        unsettled: Decimal::ZERO,
        day: Decimal::ZERO,
        today: today(),
        read: None,
    })))))
}

/// Runs `work` - a run's steps - held to `scope`.
pub(crate) async fn within<F: Future>(scope: Scope, work: F) -> F::Output {
    SCOPE.scope(scope, work).await
}

fn today() -> String {
    chrono::Utc::now().date_naive().to_string()
}

/// A cap as it was set, in the list's currency.
fn said(cap: Decimal, currency: &str) -> String {
    format!("{} {currency}", cap.normalize())
}

/// Whether a request to a model may go: its model has a price, and the run and the day are under their most. The
/// model it names, to price its answer by.
pub(crate) fn before(request: &HttpRequest) -> Result<Option<String>, String> {
    let asked = request
        .body
        .as_ref()
        .and_then(|(_, bytes)| serde_json::from_slice::<Json>(bytes).ok())
        .and_then(|b| b.get("model").and_then(Json::as_str).map(str::to_owned));
    let Ok(scope) = SCOPE.try_with(Clone::clone) else {
        return Ok(asked);
    };
    let held = scope
        .0
        .lock()
        .map_err(|_| "the run's budget is unavailable".to_owned())?;
    if let Some(model) = &asked
        && held.prices.price_of(model).is_none()
    {
        return Err(no_price(model));
    }
    let currency = held.prices.currency.as_str();
    if let Some(most) = held.budget.per_run
        && held.run >= most
    {
        return Err(format!(
            "budget.per_run: this run's model calls came to {}, its most is {} - it was stopped before asking a \
             model again",
            money(held.run, currency),
            said(most, currency)
        ));
    }
    if let Some(most) = held.budget.per_day {
        let day = held.day + held.unsettled;
        if day >= most {
            return Err(format!(
                "budget.per_day: the workflow's model calls today (UTC) came to {}, its most is {} - its runs ask \
                 no model again until tomorrow",
                money(day, currency),
                said(most, currency)
            ));
        }
    }
    Ok(asked)
}

fn no_price(model: &str) -> String {
    format!(
        "the price list has no price for the model {model:?}, so what it costs cannot be held to the workflow's \
         budget or an agent's max_cost - an admin sets one under Settings, Prices"
    )
}

/// What a model's answer (`{status, headers, body}`) cost, added to the run's and the day's spend. An answer from a
/// model with no price stops the run.
pub(crate) fn after(asked: Option<&str>, answer: &Value) -> Result<(), String> {
    let Ok(scope) = SCOPE.try_with(Clone::clone) else {
        return Ok(());
    };
    let json = crate::ai_steps::as_json(answer);
    let Some(body) = json.get("body") else {
        return Ok(());
    };
    let Some(usage) = body.get("usage").filter(|u| u.is_object()) else {
        return Ok(());
    };
    let model = body
        .get("model")
        .and_then(Json::as_str)
        .or(asked)
        .unwrap_or_default();
    let used = used(model, usage);
    if used.tokens_in + used.tokens_out == 0 {
        return Ok(());
    }
    let mut held = scope
        .0
        .lock()
        .map_err(|_| "the run's budget is unavailable".to_owned())?;
    let amount = held
        .prices
        .amount(model, &used)
        .or_else(|| asked.and_then(|a| held.prices.amount(a, &used)))
        .ok_or_else(|| no_price(model))?;
    held.run += amount;
    held.unsettled += amount;
    Ok(())
}

/// The tokens an answer's usage says, in either API shape: tokens in hold what was read from and written to a cache.
fn used(model: &str, usage: &Json) -> crate::prices::Used {
    let count = |name: &str| usage.get(name).and_then(Json::as_u64);
    let (cache_read, cache_write) = crate::ai::cache_tokens(usage);
    crate::prices::Used {
        model: Some(model.to_owned()),
        tokens_in: count("prompt_tokens")
            .or_else(|| crate::ai::messages_tokens_in(usage))
            .unwrap_or(0),
        tokens_out: count("completion_tokens")
            .or_else(|| count("output_tokens"))
            .unwrap_or(0),
        cache_read,
        cache_write,
    }
}

/// What `used` cost by `model`'s price, when the run is held to a cap: `Some(None)` when the model has no price.
pub(crate) fn priced(model: &str, used: &crate::prices::Used) -> Option<Option<Decimal>> {
    let scope = SCOPE.try_with(Clone::clone).ok()?;
    let held = scope.0.lock().ok()?;
    Some(held.prices.amount(model, used))
}

/// Whether `model` has a price: what an agent with `max_cost` needs before it asks.
pub(crate) fn price_needed(model: &str) -> Result<(), String> {
    match SCOPE.try_with(Clone::clone) {
        Ok(scope) => {
            let held = scope
                .0
                .lock()
                .map_err(|_| "the run's budget is unavailable".to_owned())?;
            if held.prices.price_of(model).is_some() {
                Ok(())
            } else {
                Err(format!("max_cost: {}", no_price(model)))
            }
        }
        Err(_) => Err(
            "max_cost: this run has no price list to hold the agent to - it runs in openduct start, by the \
             installation's prices"
                .to_owned(),
        ),
    }
}

/// An amount as the price list's currency says it (`about 0.52 USD`), for an agent's own cap.
pub(crate) fn shown(amount: Decimal) -> String {
    let currency = SCOPE
        .try_with(|s| s.0.lock().map(|h| h.prices.currency.clone()).unwrap_or_default())
        .unwrap_or_default();
    money(amount, &currency)
}

/// A cap as set, in the list's currency.
pub(crate) fn shown_cap(cap: Decimal) -> String {
    let currency = SCOPE
        .try_with(|s| s.0.lock().map(|h| h.prices.currency.clone()).unwrap_or_default())
        .unwrap_or_default();
    said(cap, &currency)
}

/// What an agent's calls cost before its run waited: the run's spend holds it again, the day's already does.
pub(crate) fn earlier(amount: Decimal) {
    let _ = SCOPE.try_with(|s| {
        if let Ok(mut held) = s.0.lock() {
            held.run += amount;
        }
    });
}

/// The day's spend read again, when the workflow has a `per_day` and it was not read in the last second.
pub(crate) async fn refresh(effects: &dyn Effects) {
    let Ok(scope) = SCOPE.try_with(Clone::clone) else {
        return;
    };
    let (workflow, currency, day) = {
        let Ok(mut held) = scope.0.lock() else { return };
        if held.budget.per_day.is_none() || held.read.is_some_and(|r| r.elapsed() < FRESH) {
            return;
        }
        let day = today();
        if day != held.today {
            held.today.clone_from(&day);
            held.day = Decimal::ZERO;
        }
        (held.workflow.clone(), held.prices.currency.clone(), day)
    };
    let Some(ledger) = effects.ledger() else { return };
    match ledger.spent(&workflow, &day, &currency).await {
        Ok(spent) => {
            if let Ok(mut held) = scope.0.lock()
                && held.today == day
            {
                held.day = spent;
                held.read = Some(Instant::now());
            }
        }
        // The spend last read, and the run's own, are held to until it can be read again.
        Err(e) => tracing::warn!(workflow, error = e, "a workflow's spend today could not be read"),
    }
}

/// What the run's calls cost since the day's spend was last added to, added to it.
pub(crate) async fn settle(effects: &dyn Effects) {
    let Ok(scope) = SCOPE.try_with(Clone::clone) else {
        return;
    };
    let (workflow, currency, day, amount) = {
        let Ok(mut held) = scope.0.lock() else { return };
        if held.budget.per_day.is_none() || held.unsettled.is_zero() {
            return;
        }
        let amount = std::mem::take(&mut held.unsettled);
        (
            held.workflow.clone(),
            held.prices.currency.clone(),
            held.today.clone(),
            amount,
        )
    };
    let Some(ledger) = effects.ledger() else { return };
    let added = ledger.spend(&workflow, &day, &currency, amount).await;
    let Ok(mut held) = scope.0.lock() else { return };
    match added {
        Ok(total) if held.today == day => {
            held.day = total;
            held.read = Some(Instant::now());
        }
        Ok(_) => {}
        // Not added: held to as this run's own, and added after its next step.
        Err(e) => {
            held.unsettled += amount;
            tracing::warn!(
                workflow,
                error = e,
                "a workflow's spend today could not be added to"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    #[test]
    fn a_budget_says_what_is_wrong_with_it() {
        assert_eq!(read(None).unwrap(), None);
        let b = read(Some(&json!({ "per_run": 0.5, "per_day": "20" })))
            .unwrap()
            .unwrap();
        assert_eq!(b.per_run, Some(Decimal::from_str("0.5").unwrap()));
        assert_eq!(b.per_day, Some(Decimal::from(20)));
        for (wrong, says) in [
            (json!({}), "per_run, per_day or both"),
            (json!({ "per_week": 1 }), "budget.per_week: not part of a budget"),
            (json!({ "per_run": 0 }), "budget.per_run: an amount"),
            (json!({ "per_day": -1 }), "budget.per_day: an amount"),
            (json!({ "per_day": "lots" }), "budget.per_day: an amount"),
            (json!(5), "budget: the most"),
        ] {
            let e = read(Some(&wrong)).unwrap_err();
            assert!(e.contains(says), "{wrong}: {e}");
        }
    }

    #[test]
    fn usage_is_read_in_either_shape() {
        let messages = used(
            "m",
            &json!({ "input_tokens": 10, "cache_read_input_tokens": 90, "output_tokens": 5 }),
        );
        assert_eq!(
            (messages.tokens_in, messages.tokens_out, messages.cache_read),
            (100, 5, 90)
        );
        let chat = used(
            "m",
            &json!({ "prompt_tokens": 100, "completion_tokens": 5, "prompt_tokens_details": { "cached_tokens": 64 } }),
        );
        assert_eq!((chat.tokens_in, chat.tokens_out, chat.cache_read), (100, 5, 64));
    }
}
