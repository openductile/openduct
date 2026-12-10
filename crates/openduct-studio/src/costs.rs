// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What runs cost, in money: the installation's price list - set by its admin, empty until then - and each run's
//! cost worked out from it as the run is read ([`openduct_flow::prices`]). Nothing of it is kept with a run: a run
//! keeps its token counts and the models that used them, so a price put right puts every figure right.
//!
//! - `GET /api/installation/prices`: the list, with who set it and when (anyone signed in).
//! - `PUT /api/installation/prices` `{currency, prices: [{model, input, output}]}`: the list from now on - prices for
//!   a million tokens; a price that did not change keeps the day it was set (the installation's admin, or an Admin
//!   token its admin made). The request is in the audit log, as every change is.

use std::collections::BTreeMap;

use hyper::{Method, StatusCode};
use openduct_flow::prices::{Cost, Count, PriceList, counted};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::api::{changing, signed_in};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, User, now};

/// The topic the list is kept in.
pub(crate) const PRICES: &str = "__openduct.model.prices";
const KEY: &str = "installation";

/// The list as it is kept: as written, with who set it and when.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Prices {
    pub list: Value,
    pub by: String,
    pub at: u64,
}

/// The installation's price list now: empty until its admin sets one.
pub(crate) async fn list(state: &State) -> PriceList {
    list_in(&state.model).await
}

async fn list_in(model: &crate::model::Model) -> PriceList {
    let Some(kept) = model.prices.get(KEY).await else {
        return PriceList::default();
    };
    PriceList::read(&kept.list, "", None).unwrap_or_default()
}

/// What a workspace's runs read the price list from, and keep each workflow's spend for the day in, for the caps on
/// what their models cost ([`openduct_flow::budget`]): the same on every node. A day's spend is kept with the data
/// tables, so an installation that keeps nothing keeps none (a workflow with `budget.per_day` is refused there).
#[derive(Debug)]
pub(crate) struct Ledger {
    pub model: std::sync::Arc<crate::model::Model>,
    pub tables: std::sync::Arc<crate::tables::Store>,
    pub workspace: String,
}

type Pending<'a, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

impl openduct_flow::budget::Ledger for Ledger {
    fn prices<'a>(&'a self) -> Pending<'a, PriceList> {
        Box::pin(async move { Ok(list_in(&self.model).await) })
    }

    fn spent<'a>(&'a self, workflow: &'a str, day: &'a str, currency: &'a str) -> Pending<'a, Count> {
        Box::pin(async move {
            openduct_flow::keep_values::needed_for("budget.per_day")?; // Keep nothing
            self.tables.spent(&self.workspace, workflow, day, currency).await
        })
    }

    fn spend<'a>(
        &'a self,
        workflow: &'a str,
        day: &'a str,
        currency: &'a str,
        amount: Count,
    ) -> Pending<'a, Count> {
        Box::pin(async move {
            openduct_flow::keep_values::needed_for("budget.per_day")?; // Keep nothing
            self.tables
                .spend(&self.workspace, workflow, day, currency, amount)
                .await
        })
    }
}

fn today() -> String {
    openduct_flow::runner::iso(crate::workflows::now_ms())
        .chars()
        .take(10)
        .collect()
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    if call.path != "/api/installation/prices" {
        return None;
    }
    Some(match call.method {
        Method::GET => match person(state, call, false).await {
            Ok(_) => json(StatusCode::OK, &shown(state).await),
            Err(answer) => answer,
        },
        Method::PUT => change(state, call).await,
        _ => problem(StatusCode::METHOD_NOT_ALLOWED, "GET or PUT"),
    })
}

async fn shown(state: &State) -> Value {
    let mut shown = list(state).await.to_json();
    if let (Some(fields), Some(kept)) = (shown.as_object_mut(), state.model.prices.get(KEY).await) {
        fields.insert("by".to_owned(), json!(kept.by));
        fields.insert("at".to_owned(), json!(kept.at));
    }
    shown
}

/// Who asks: anyone signed in (or with a token) to read; the installation's admin to change.
async fn person(state: &State, call: &Call, admin: bool) -> Result<User, Answer> {
    let need = if admin { Role::Admin } else { Role::Viewer };
    let user = if let Some(by_token) = crate::api_tokens::access(state, call, need).await {
        let access = by_token?;
        crate::api_tokens::person_of(state, &access)
            .await
            .ok_or_else(|| problem(StatusCode::FORBIDDEN, "the token's maker is no longer here"))?
    } else if admin {
        changing(state, call).await?.0
    } else {
        signed_in(state, call).await?.0
    };
    if admin && !user.admin {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "only the installation's admin sets its prices",
        ));
    }
    Ok(user)
}

async fn change(state: &State, call: &Call) -> Answer {
    let user = match person(state, call, true).await {
        Ok(u) => u,
        Err(answer) => return answer,
    };
    let before = list(state).await;
    let list = match PriceList::read(&call.body, &today(), Some(&before)) {
        Ok(l) => l,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let record = Prices {
        list: list.to_json(),
        by: user.email.clone(),
        at: now(),
    };
    if let Err(e) = state.model.prices.put(KEY, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    tracing::info!(prices = list.prices.len(), by = %user.email, "the installation's prices changed");
    json(StatusCode::OK, &shown(state).await)
}

/// `run` as it is shown, with what it cost by `prices`: its tokens in and out and, where its models have a price,
/// the sum in words. A run that asked no model, and any run while the list is empty, is as it was.
pub(crate) fn with_cost(mut run: Value, prices: &PriceList) -> Value {
    let Some(cost) = prices.cost_of(&run) else {
        return run;
    };
    let mut shown = cost.to_json();
    // The cost of one of what the goal counted, when it is a count.
    if let (Some(each), Some(fields)) = (counted(&run).and_then(|n| cost.each(n)), shown.as_object_mut()) {
        let unit = run.pointer("/goal/unit").cloned().unwrap_or(Value::Null);
        fields.insert("each".to_owned(), json!({ "says": each, "unit": unit }));
    }
    if let Some(fields) = run.as_object_mut() {
        fields.insert("cost".to_owned(), shown);
    }
    run
}

/// One period's tokens and cost.
#[derive(Debug, Default)]
struct Period {
    runs: u64,
    tokens_in: u64,
    tokens_out: u64,
    cost: Option<Cost>,
    counted: Count,
    /// Whether every run with a cost counted whole units: else there is no cost of one.
    all_counted: bool,
}

impl Period {
    fn add(&mut self, run: &Value, prices: &PriceList) {
        let used = openduct_flow::prices::tokens_of(run);
        if used.is_empty() {
            return;
        }
        if self.runs == 0 {
            self.all_counted = true;
        }
        self.runs += 1;
        self.tokens_in += used.iter().map(|u| u.tokens_in).sum::<u64>();
        self.tokens_out += used.iter().map(|u| u.tokens_out).sum::<u64>();
        if let Some(cost) = prices.cost_of(run) {
            match &mut self.cost {
                Some(all) => all.add(&cost),
                None => self.cost = Some(cost),
            }
        }
        match counted(run) {
            Some(n) => self.counted += n,
            None => self.all_counted = false,
        }
    }

    fn to_json(&self, unit: &Value) -> serde_json::Map<String, Value> {
        let mut out = serde_json::Map::new();
        out.insert("runs".to_owned(), json!(self.runs));
        out.insert("tokens_in".to_owned(), json!(self.tokens_in));
        out.insert("tokens_out".to_owned(), json!(self.tokens_out));
        if let Some(cost) = &self.cost {
            for (name, value) in cost.to_json().as_object().into_iter().flatten() {
                out.insert(name.clone(), value.clone());
            }
            if let (true, Some(each)) = (self.all_counted, cost.each(self.counted)) {
                out.insert("each".to_owned(), json!({ "says": each, "unit": unit }));
            }
        }
        out
    }
}

/// What `runs` (newest first) used and cost: the tokens of the runs that asked a model, in all and for each day,
/// with the sum by `prices` where there are any. Null when no run asked a model.
pub(crate) fn measure(runs: &[Value], prices: &PriceList) -> Value {
    let mut all = Period::default();
    let mut days: BTreeMap<String, Period> = BTreeMap::new();
    let mut unit = Value::Null;
    for run in runs {
        if unit.is_null() {
            unit = run.pointer("/goal/unit").cloned().unwrap_or(Value::Null);
        }
        all.add(run, prices);
        days.entry(crate::goals::day_of(run))
            .or_default()
            .add(run, prices);
    }
    if all.runs == 0 {
        return Value::Null;
    }
    let mut out = all.to_json(&unit);
    out.insert("priced".to_owned(), json!(!prices.is_empty()));
    let by_day: Vec<Value> = days
        .into_iter()
        .rev()
        .filter(|(_, period)| period.runs > 0)
        .map(|(day, period)| {
            let mut one = period.to_json(&unit);
            one.insert("day".to_owned(), json!(day));
            Value::Object(one)
        })
        .collect();
    out.insert("by_day".to_owned(), Value::Array(by_day));
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prices() -> PriceList {
        PriceList::read(
            &json!({ "currency": "USD", "prices": [{ "model": "small-1", "input": 1, "output": 2 }] }),
            "2026-12-06",
            None,
        )
        .unwrap_or_default()
    }

    fn run(at: i64, tokens: u64, counted: Value) -> Value {
        json!({ "status": "done", "at": at, "goal": { "status": "met", "value": counted, "unit": "tickets answered" }, "steps": [
            { "name": "reply", "result": { "model": "small-1", "usage": { "prompt_tokens": tokens, "completion_tokens": tokens / 10 } } },
        ] })
    }

    #[test]
    fn a_run_is_shown_with_its_cost_only_when_there_are_prices_and_it_asked_a_model() {
        let asked = run(1_796_000_000_000, 10_000, json!(4));
        let shown = with_cost(asked.clone(), &prices());
        // 10,000 in at 1 and 1,000 out at 2, for a million: 0.012.
        assert_eq!(shown["cost"]["amount"], 0.012);
        assert_eq!(shown["cost"]["says"], "about 1.2 cents (prices set 2026-12-06)");
        assert_eq!(
            shown["cost"]["each"],
            json!({ "says": "about 0.3 cents each", "unit": "tickets answered" })
        );
        assert_eq!(
            (
                shown["cost"]["tokens_in"].as_u64(),
                shown["cost"]["tokens_out"].as_u64()
            ),
            (Some(10_000), Some(1_000))
        );
        // No prices: the run as it was - its tokens are in its steps.
        assert_eq!(with_cost(asked.clone(), &PriceList::default()), asked);
        // A share is not a count: no cost of one.
        let share = with_cost(run(1, 10_000, json!(99.5)), &prices());
        assert!(shown["cost"].get("each").is_some() && share["cost"].get("each").is_none());
        // A run that asked no model has no cost.
        let plain = json!({ "status": "done", "steps": [{ "name": "a", "result": { "n": 1 } }] });
        assert_eq!(with_cost(plain.clone(), &prices()), plain);
    }

    #[test]
    fn tokens_and_cost_are_added_up_in_all_and_by_day() {
        let day = 86_400_000_i64;
        let runs = vec![
            run(1_796_000_000_000 + day, 10_000, json!(4)),
            run(1_796_000_000_000 + day, 20_000, json!(6)),
            run(1_796_000_000_000, 5_000, json!(1)),
            json!({ "status": "done", "at": 1_796_000_000_000_i64, "steps": [] }),
        ];
        let m = measure(&runs, &prices());
        assert_eq!(m["runs"], 3, "the runs that asked a model");
        assert_eq!(
            (m["tokens_in"].as_u64(), m["tokens_out"].as_u64()),
            (Some(35_000), Some(3_500))
        );
        assert_eq!(m["amount"], 0.042);
        assert_eq!(m["says"], "about 4.2 cents (prices set 2026-12-06)");
        assert_eq!(m["each"]["says"], "about 0.38 cents each");
        assert_eq!(m["by_day"][0]["day"], "2026-12-01");
        assert_eq!(m["by_day"][0]["says"], "about 3.6 cents (prices set 2026-12-06)");
        assert_eq!(m["by_day"][1]["runs"], 1);
        // With no prices: tokens only, by day too.
        let tokens = measure(&runs, &PriceList::default());
        assert_eq!(tokens["priced"], false);
        assert_eq!(tokens["by_day"][0]["tokens_in"], 30_000);
        assert!(tokens.get("says").is_none() && tokens.get("amount").is_none());
        assert_eq!(
            measure(&[json!({ "status": "done", "steps": [] })], &prices()),
            Value::Null
        );
    }
}
