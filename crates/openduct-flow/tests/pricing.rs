// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `price` step end to end, on tables kept in memory: a cart priced by the rules of a data table people edit,
//! the quote kept and given back as it was after a rule has changed, an expired quote priced afresh, another
//! conversation's quote not given, and a test run that keeps no quote.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::sync::Arc;

use openduct_expr::{Record, Value};
use openduct_flow::tables::{Changes, Column, ColumnType, MemoryTables, Row, Tables, now_ms};
use openduct_flow::{DryRun, Effects, Event, Live, Workflow, run};
use serde_json::{Value as Json, json};

fn column(name: &str, kind: ColumnType) -> Column {
    Column {
        name: name.to_owned(),
        kind,
    }
}

/// A shop's tables: its price rules, and its quotes.
fn shop() -> Arc<MemoryTables> {
    let tables = MemoryTables::new();
    tables
        .create(
            "price_rules",
            vec![
                column("name", ColumnType::Text),
                column("active", ColumnType::Boolean),
                column("applies_to", ColumnType::Text),
                column("when", ColumnType::Json),
                column("kind", ColumnType::Text),
                column("value", ColumnType::Json),
                column("stacks", ColumnType::Boolean),
                column("priority", ColumnType::Number),
            ],
        )
        .unwrap();
    tables
        .create(
            "quotes",
            vec![
                column("quote_id", ColumnType::Text),
                column("snapshot", ColumnType::Json),
                column("expires", ColumnType::DateTime),
            ],
        )
        .unwrap();
    Arc::new(tables)
}

/// Writes a row of `table`: a new one, or - with `id` - the row of that id again.
async fn put(tables: &Arc<MemoryTables>, table: &str, id: Option<u64>, values: Json) -> u64 {
    let Value::Record(values) = Value::from_json(&values) else {
        panic!("a row is a record");
    };
    let values: Record = (*values).clone();
    let written = tables
        .change(
            table,
            Box::new(move |data| {
                let row = id.unwrap_or(data.next_id);
                let now = now_ms();
                Ok((
                    Changes {
                        put: vec![Row {
                            id: row,
                            values: Arc::new(values),
                            created: now,
                            updated: now,
                        }],
                        delete: Vec::new(),
                        next_id: data.next_id.max(row + 1),
                    },
                    Value::from_json(&json!(row)),
                ))
            }),
        )
        .await
        .unwrap();
    serde_json::from_str::<Json>(&written.to_json())
        .unwrap()
        .as_u64()
        .unwrap()
}

const SHOP: &str = r#"
name: quote a cart
format: 2
steps:
  - name: priced
    price:
      items: "{{ value.items }}"
      rules: { table: price_rules }
      payment: "{{ value.payment }}"
      delivery: "{{ value.cep }}"
      money: "R$ 1.234,56"
      timezone: America/Sao_Paulo
      quote: { table: quotes, keep: 2h, key: "{{ value.from }}", id: "{{ value.quote_id }}" }
"#;

async fn priced(effects: &dyn Effects, value: Json) -> Json {
    let workflow = Workflow::parse(SHOP).unwrap();
    let event = Event {
        value: Value::from_json(&value),
        details: Value::from_json(&json!({ "trigger": "manual" })),
    };
    let record = run(&workflow, &event, effects).await.to_json();
    assert_eq!(record["status"], "done", "{record:#}");
    record["steps"][0].clone()
}

fn live(tables: &Arc<MemoryTables>) -> Live {
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_tables(Arc::clone(tables) as Arc<dyn Tables>)
}

fn asks(from: &str, quote_id: Option<&str>) -> Json {
    json!({ "from": from, "payment": "pix", "cep": "01310-100", "quote_id": quote_id,
            "items": [{ "sku": "DIP-500", "name": "Dipirona 500mg", "qty": 3, "unit_price": "12.90" }] })
}

#[tokio::test]
async fn a_quote_is_kept_and_honoured_after_a_rule_has_changed() {
    let tables = shop();
    let promo = put(
        &tables,
        "price_rules",
        None,
        json!({ "name": "Leve 3 pague 2", "applies_to": "sku: DIP-500", "kind": "buy_x_pay_y", "value": { "x": 3, "y": 2 } }),
    )
    .await;
    put(
        &tables,
        "price_rules",
        None,
        json!({ "name": "Pix -5%", "kind": "payment_adjust", "value": { "percent": -5 }, "when": { "payment": "pix" } }),
    )
    .await;
    put(
        &tables,
        "price_rules",
        None,
        json!({ "name": "Entrega", "kind": "delivery_fee", "value": { "fee": 8, "free_over": 100 },
                "when": { "postcode": { "from": "01000-000", "to": "05999-999" } } }),
    )
    .await;
    let effects = live(&tables);

    // Two o'clock: 3 x 12.90, one free; Pix takes 5% of the 25.80; delivery 8.
    let first = priced(&effects, asks("+14155550123", None)).await["result"].clone();
    assert_eq!(first["total"], 32.51, "{first:#}");
    assert_eq!(first["total_text"], "R$ 32,51");
    assert_eq!(first["applied"], json!(["Leve 3 pague 2", "Pix -5%", "Entrega"]));
    assert_eq!(
        (first["from_quote"].clone(), first["expired"].clone()),
        (json!(false), json!(false))
    );
    let id = first["quote_id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("q_") && id.len() == 26, "{id}");
    // Each rule applied is kept with the time its row was last written: its version.
    assert!(first["applied_versions"]["Leve 3 pague 2"].as_i64().unwrap() > 0);

    // What is kept holds the conversation's key as a hash only.
    let kept = tables.read("quotes").await.unwrap();
    let row = kept.rows.values().next().unwrap();
    let text = Value::record((*row.values).clone()).to_json();
    assert!(!text.contains("4155550123"), "{text}");
    assert!(text.contains("key_hash") && text.contains(&id));
    assert!(matches!(row.values.get("expires"), Some(Value::Time(_))));

    // The promotion ends. A new cart costs more; the quote is given back as it was.
    put(
        &tables,
        "price_rules",
        Some(promo),
        json!({ "name": "Leve 3 pague 2", "active": false, "applies_to": "sku: DIP-500", "kind": "buy_x_pay_y", "value": { "x": 3, "y": 2 } }),
    )
    .await;
    let later = priced(&effects, asks("+14155550123", None)).await["result"].clone();
    assert_eq!(later["total"], 44.76, "{later:#}");
    assert_ne!(later["quote_id"], json!(id));
    let honoured = priced(&effects, asks("+14155550123", Some(&id))).await["result"].clone();
    assert_eq!(honoured["total"], 32.51);
    assert_eq!(honoured["quote_id"], json!(id));
    assert_eq!(
        (honoured["from_quote"].clone(), honoured["expired"].clone()),
        (json!(true), json!(false))
    );
    assert_eq!(honoured["breakdown"], first["breakdown"]);

    // Another conversation asking for this quote is priced afresh: the quote is not theirs.
    let other = priced(&effects, asks("+14155550199", Some(&id))).await["result"].clone();
    assert_eq!(other["total"], 44.76);
    assert_eq!(
        (other["from_quote"].clone(), other["expired"].clone()),
        (json!(false), json!(true))
    );

    // A quote that has expired: a fresh price, a new quote, and the word that the old one had expired.
    let old = openduct_flow::pricing::quote::snapshot(
        &Value::from_json(&json!({ "total": 1 })),
        "q_old",
        None,
        0,
        1,
    );
    put(
        &tables,
        "quotes",
        None,
        json!({ "quote_id": "q_old", "snapshot": serde_json::from_str::<Json>(&old.to_json()).unwrap() }),
    )
    .await;
    let after = priced(&effects, asks("+14155550123", Some("q_old"))).await["result"].clone();
    assert_eq!(after["total"], 44.76);
    assert_eq!(after["expired"], true);
    assert!(after["quote_id"].as_str().unwrap().starts_with("q_") && after["quote_id"] != "q_old");
    // Every quote made is still there: the table is the log of what was quoted.
    assert_eq!(tables.read("quotes").await.unwrap().rows.len(), 5);
}

#[tokio::test]
async fn a_test_run_prices_and_keeps_no_quote() {
    let tables = shop();
    put(
        &tables,
        "price_rules",
        None,
        json!({ "name": "Ten", "kind": "percent_off", "value": { "percent": 10 } }),
    )
    .await;
    let test = DryRun {
        tables: Some(Arc::clone(&tables) as Arc<dyn Tables>),
        ..DryRun::default()
    };
    let step = priced(&test, asks("+14155550123", None)).await;
    assert_eq!(step["result"]["total"], 34.83, "{step:#}");
    assert_eq!(step["result"]["quote_id"], Json::Null);
    assert_eq!(
        step["note"],
        "quote not kept: a test run or a preview keeps nothing"
    );
    assert!(tables.read("quotes").await.unwrap().rows.is_empty());
}

#[tokio::test]
async fn rules_and_tables_that_do_not_read_fail_the_run_in_plain_words() {
    let tables = shop();
    put(
        &tables,
        "price_rules",
        None,
        json!({ "name": "Too much", "kind": "percent_off", "value": { "percent": 130 } }),
    )
    .await;
    let workflow = Workflow::parse(SHOP).unwrap();
    let event = Event {
        value: Value::from_json(&asks("+14155550123", None)),
        details: Value::from_json(&json!({ "trigger": "manual" })),
    };
    let record = run(&workflow, &event, &live(&tables)).await.to_json();
    assert_eq!(record["status"], "failed");
    assert_eq!(
        record["error"],
        "rules (the table price_rules): rule \"Too much\": value.percent: 0 to 100"
    );
    // Settings the step does not take are refused when the workflow is read.
    for (yaml, why) in [
        (
            "price: { items: '{{ value.items }}' }",
            "rules: {table: price_rules}",
        ),
        (
            "price: { rules: [], items: '{{ value.items }}', money: '12.50' }",
            "money: \"12.50\": an example",
        ),
        (
            "price: { rules: [], items: '{{ value.items }}', quote: { table: quotes, keep: 2s } }",
            "quote.keep",
        ),
        (
            "price: { rules: [], items: '{{ value.items }}', coupon: X }",
            "coupon: not one of its settings",
        ),
    ] {
        let refused =
            Workflow::parse(&format!("name: p\nformat: 2\nsteps:\n  - name: p\n    {yaml}\n")).unwrap_err();
        assert!(refused.contains(why), "{yaml}: {refused}");
    }
    // Rules written in the workflow need no table.
    let written = Workflow::parse(
        "name: p\nformat: 2\nsteps:\n  - name: p\n    price:\n      items: '{{ value.items }}'\n      rules:\n        - { name: Ten, \
         kind: percent_off, value: { percent: 10 } }\n",
    )
    .unwrap();
    let record = run(&written, &event, &DryRun::default()).await.to_json();
    assert_eq!(record["steps"][0]["result"]["total"], 34.83, "{record:#}");
    assert_eq!(openduct_flow::keep_values::needs::what_keeps(&written), None);
    assert!(openduct_flow::keep_values::needs::what_keeps(&workflow).is_some());
}
