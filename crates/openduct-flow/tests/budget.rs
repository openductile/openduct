// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The caps on what a workflow's models cost: an agent's own `max_cost`, and the workflow's `budget` for each run and
//! each day, by the installation's price list. The model is a script of answers; the price list and the day's spend
//! are held in a ledger every run of a test shares, as every node of a cluster shares the studio's.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::budget::{Decimal, Ledger, MemoryLedger};
use openduct_flow::prices::PriceList;
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// Effects with a scripted model and a shared ledger.
#[derive(Default)]
struct Scripted {
    answers: Mutex<VecDeque<Json>>,
    /// How many requests the model was sent.
    asked: Mutex<usize>,
    /// Every other request's address.
    called: Mutex<Vec<String>>,
    ledger: Option<Arc<MemoryLedger>>,
}

impl Scripted {
    fn new(ledger: &Arc<MemoryLedger>, answers: Vec<Json>) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            ledger: Some(Arc::clone(ledger)),
            ..Self::default()
        }
    }

    fn asked(&self) -> usize {
        *self.asked.lock().unwrap()
    }
}

impl Effects for Scripted {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            if r.url.ends_with("/chat/completions") {
                *self.asked.lock().unwrap() += 1;
                let body = self
                    .answers
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("the script has an answer");
                return Ok(Value::from_json(
                    &json!({ "status": 200, "headers": {}, "body": body }),
                ));
            }
            self.called.lock().unwrap().push(r.url.clone());
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": { "status": "shipped" } }),
            ))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn ledger(&self) -> Option<&dyn Ledger> {
        self.ledger.as_deref().map(|l| l as &dyn Ledger)
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        let model = if name == "dear" { "large-1" } else { "small-1" };
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: BTreeMap::from([
                ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                ("api_key".to_owned(), "sk-secret-key".to_owned()),
                ("model".to_owned(), model.to_owned()),
            ]),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
}

/// small-1 at 1 a million in and 2 out; large-1 at 10 and 20.
fn prices() -> PriceList {
    PriceList::read(
        &json!({ "currency": "USD", "prices": [
            { "model": "small-1", "input": 1, "output": 2 },
            { "model": "large-1", "input": 10, "output": 20 },
        ] }),
        "2026-12-08",
        None,
    )
    .unwrap()
}

fn ledger() -> Arc<MemoryLedger> {
    Arc::new(MemoryLedger::with_prices(prices()))
}

/// An answer of `model`'s that used `tokens_in` and `tokens_out`.
fn answer(model: &str, tokens_in: u64, tokens_out: u64) -> Json {
    json!({
        "model": model,
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": "Done." } }],
        "usage": { "prompt_tokens": tokens_in, "completion_tokens": tokens_out },
    })
}

/// A turn of an agent's that calls the shop's tool.
fn calls(tokens_in: u64) -> Json {
    json!({
        "model": "large-1",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": [
            { "id": "c1", "type": "function", "function": { "name": "order_status", "arguments": "{\"id\":\"A-1\"}" } },
        ] } }],
        "usage": { "prompt_tokens": tokens_in, "completion_tokens": 0 },
    })
}

fn go(yaml: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "text": "Where is A-1?" })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn failed(record: &RunRecord) -> (String, String) {
    match &record.outcome {
        Outcome::Failed { at, error } => (at.clone(), error.clone()),
        other => panic!("{other:?}"),
    }
}

/// Two AI steps, then a step that asks no model.
fn two_asks(budget: &str) -> String {
    format!(
        "name: Sorter\n{budget}steps:\n  - name: first\n    ai: {{ credential: model, prompt: Sort it }}\n  - name: \
         second\n    ai: {{ credential: model, prompt: Sort it again }}\n  - name: after\n    set: {{ done: true }}\n"
    )
}

#[test]
fn a_run_at_its_most_asks_no_model_again_and_says_so() {
    let ledger = ledger();
    // The first ask costs 0.6 (100,000 in, 250,000 out on small-1): the run's most, 0.5, is passed.
    let effects = Scripted::new(
        &ledger,
        vec![answer("small-1", 100_000, 250_000), answer("small-1", 1, 1)],
    );
    let record = go(&two_asks("budget: { per_run: 0.5 }\n"), &effects);
    let (at, error) = failed(&record);
    assert_eq!(at, "second");
    assert_eq!(
        error,
        "budget.per_run: this run's model calls came to about 60 cents, its most is 0.5 USD - it was stopped before \
         asking a model again"
    );
    assert_eq!(effects.asked(), 1, "the second step asked nothing");
    // Under its most, the run goes on as before.
    let effects = Scripted::new(
        &ledger,
        vec![answer("small-1", 1000, 1000), answer("small-1", 1000, 1000)],
    );
    assert_eq!(
        go(&two_asks("budget: { per_run: 0.5 }\n"), &effects).outcome,
        Outcome::Done
    );
}

#[test]
fn a_days_spend_is_shared_by_every_run_and_holds_each_to_the_days_most() {
    let ledger = ledger();
    let yaml = two_asks("budget: { per_day: 1 }\n");
    // Each run spends 0.6, 0.3 an ask: the first two go - the second ends at 1.2, its last ask made at 0.9.
    for _ in 0..2 {
        let effects = Scripted::new(
            &ledger,
            vec![
                answer("small-1", 200_000, 50_000),
                answer("small-1", 200_000, 50_000),
            ],
        );
        assert_eq!(go(&yaml, &effects).outcome, Outcome::Done);
    }
    let day = chrono::Utc::now().date_naive().to_string();
    let spent = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(ledger.spent("sorter", &day, "USD"))
        .unwrap();
    assert_eq!(spent, Decimal::new(12, 1), "the day holds every call made");
    // The third is refused before it asks.
    let effects = Scripted::new(&ledger, vec![]);
    let (at, error) = failed(&go(&yaml, &effects));
    assert_eq!(at, "first");
    assert_eq!(
        error,
        "budget.per_day: the workflow's model calls today (UTC) came to about 1.20 USD, its most is 1 USD - its runs \
         ask no model again until tomorrow"
    );
    assert_eq!(effects.asked(), 0);
}

#[test]
fn a_model_with_no_price_is_not_asked_and_an_empty_list_refuses_the_run_at_its_start() {
    let ledger = ledger();
    let yaml = "name: Sorter\nbudget: { per_run: 5 }\nsteps:\n  - name: first\n    ai: { credential: model, model: \
                other-9, prompt: Sort it }\n";
    let effects = Scripted::new(&ledger, vec![]);
    let (at, error) = failed(&go(yaml, &effects));
    assert_eq!(at, "first");
    assert!(
        error.contains("the price list has no price for the model \"other-9\""),
        "{error}"
    );
    assert!(
        error.contains("an admin sets one under Settings, Prices"),
        "{error}"
    );
    assert_eq!(effects.asked(), 0);
    // A model that answers under a name of its own is priced as the model asked.
    let effects = Scripted::new(
        &ledger,
        vec![answer("small-1-2026-12-01", 10, 10), answer("mystery-2", 10, 10)],
    );
    assert_eq!(
        go(&two_asks("budget: { per_run: 5 }\n"), &effects).outcome,
        Outcome::Done
    );
    // No prices at all: refused before any step runs.
    let empty = Arc::new(MemoryLedger::default());
    let effects = Scripted::new(&empty, vec![]);
    let (at, error) = failed(&go(&two_asks("budget: { per_run: 5 }\n"), &effects));
    assert_eq!(at, "first");
    assert_eq!(
        error,
        "budget: the installation's price list is empty, so what the workflow's models cost cannot be held to it - \
         its admin sets prices under Settings, Prices"
    );
    // Effects with no price list at all (outside a studio) refuse it too.
    let nowhere = Scripted::default();
    let (_, error) = failed(&go(&two_asks("budget: { per_run: 5 }\n"), &nowhere));
    assert!(
        error.starts_with("budget: this run has no price list to hold it to"),
        "{error}"
    );
    // A workflow with no caps is not held to prices.
    let free = Scripted {
        answers: Mutex::new(vec![answer("other-9", 1, 1), answer("other-9", 1, 1)].into()),
        ..Scripted::default()
    };
    assert_eq!(go(&two_asks(""), &free).outcome, Outcome::Done);
}

const SHOP: &str = r#"
name: Shop helper
steps:
  - name: helper
    agent:
      credential: dear
      input: "{{ value.text }}"
      max_cost: 0.25
      tools:
        - name: order_status
          description: An order's status, by its id.
          parameters: { type: object, properties: { id: { type: string } }, required: [id] }
          http: { url: "https://shop.example.com/orders/{{ args.id }}" }
"#;

#[test]
fn an_agent_at_its_most_stops_before_its_next_turn() {
    let ledger = ledger();
    // 10,000 tokens in on large-1 cost 0.1 a turn: after three turns, 0.3 is past its 0.25.
    let effects = Scripted::new(
        &ledger,
        vec![
            calls(10_000),
            calls(10_000),
            calls(10_000),
            answer("large-1", 1, 1),
        ],
    );
    let record = go(SHOP, &effects);
    let (at, error) = failed(&record);
    assert_eq!(at, "helper");
    assert_eq!(
        error,
        "the agent's model calls came to about 30 cents, its most is 0.25 USD (max_cost)"
    );
    assert_eq!(effects.asked(), 3);
    // Its record keeps what it did, as for any limit it reached.
    let found = record.steps.iter().find(|s| s.name == "helper").unwrap();
    let kept: Json = serde_json::from_str(&found.result.to_json()).unwrap();
    assert_eq!(kept["turns"].as_array().unwrap().len(), 3);
    // Under its most, it answers.
    let effects = Scripted::new(&ledger, vec![calls(1000), answer("large-1", 1000, 100)]);
    assert_eq!(go(SHOP, &effects).outcome, Outcome::Done);
    // An agent whose model has no price is not asked.
    let unpriced = SHOP.replace("credential: dear", "credential: dear\n      model: other-9");
    let effects = Scripted::new(&ledger, vec![]);
    let (_, error) = failed(&go(&unpriced, &effects));
    assert!(
        error.starts_with("max_cost: the price list has no price for the model \"other-9\""),
        "{error}"
    );
    assert_eq!(effects.asked(), 0);
}

#[test]
fn caps_are_read_as_amounts_and_said_when_wrong() {
    for (yaml, says) in [
        (
            "name: x\nbudget: { per_run: 0 }\nsteps:\n  - name: a\n    set: { a: 1 }\n",
            "budget.per_run: an amount",
        ),
        (
            "name: x\nbudget: { per_hour: 1 }\nsteps:\n  - name: a\n    set: { a: 1 }\n",
            "budget.per_hour: not part of a budget",
        ),
        (
            &SHOP.replace("max_cost: 0.25", "max_cost: free"),
            "max_cost: an amount in the price list's currency",
        ),
    ] {
        let e = Workflow::parse(yaml).unwrap_err();
        assert!(e.contains(says), "{e}");
    }
    // A test run asks no model and is held to nothing: no prices needed.
    let workflow = Workflow::parse(&two_asks("budget: { per_day: 1 }\n")).unwrap();
    assert!(workflow.runs.budget.as_ref().unwrap().per_day.is_some());
}
