// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A data table as an agent's tool, against a stand-in model that answers from a script and tables kept in memory:
//! each action, the arguments made from the table's columns, the scope no call leaves - whatever the model asks -
//! the most rows, hidden columns, approval, deletes, the records, a preview and a test run, and two runs writing
//! at once. No real model is asked; every value is made up.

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
use openduct_flow::approval::Ask;
use openduct_flow::tables::{
    Access, Changes, Column, ColumnType, MemoryTables, Plan, Row, TableData, Tables,
};
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, Preview, RunRecord, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// A model at model.example.com answering each conversation from its own script, found by the words of its input;
/// a shop's tables in memory; the people asked to approve.
#[derive(Default)]
struct Shop {
    tables: Arc<MemoryTables>,
    scripts: Mutex<Vec<(String, VecDeque<Json>)>>,
    /// What the model was sent, each time.
    asked: Mutex<Vec<Json>>,
    yes: Mutex<VecDeque<bool>>,
    approvals: Mutex<Vec<Ask>>,
}

impl Shop {
    /// A shop whose model answers every conversation with `answers`, in turn.
    fn new(answers: Vec<Json>) -> Self {
        let shop = Self {
            tables: orders(),
            ..Self::default()
        };
        shop.script("", answers);
        shop
    }

    /// The model's answers to the conversation whose input has `words`.
    fn script(&self, words: &str, answers: Vec<Json>) {
        self.scripts
            .lock()
            .unwrap()
            .push((words.to_owned(), answers.into()));
    }

    /// The rows of `orders`, each as `order_no customer_id status`, in id order.
    fn rows(&self) -> Vec<String> {
        let data = block(self.tables.read("orders")).unwrap();
        data.shown()
            .iter()
            .map(|r| {
                let j: Json = serde_json::from_str(&r.to_json()).unwrap();
                format!(
                    "{} {} {}",
                    j["order_no"].as_str().unwrap_or("-"),
                    j["customer_id"].as_str().unwrap_or("-"),
                    j["status"].as_str().unwrap_or("-")
                )
            })
            .collect()
    }

    /// What the model was told after its `n`th request: each tool's answer, as the next request carries it.
    fn told(&self, n: usize) -> String {
        self.asked.lock().unwrap()[n]["messages"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["role"] == "tool")
            .map(|m| m["content"].as_str().unwrap_or_default().to_owned())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The names the model was offered tools by, in its first request.
    fn offered(&self) -> Vec<String> {
        self.asked.lock().unwrap()[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The schema of the arguments of the tool offered as `name`.
    fn schema(&self, name: &str) -> Json {
        self.asked.lock().unwrap()[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["function"]["name"] == name)
            .unwrap()["function"]["parameters"]
            .clone()
    }
}

impl Effects for Shop {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            let said = body["messages"].to_string();
            self.asked.lock().unwrap().push(body);
            let next = {
                let mut scripts = self.scripts.lock().unwrap();
                scripts
                    .iter_mut()
                    .find(|(words, _)| said.contains(words.as_str()))
                    .and_then(|(_, answers)| answers.pop_front())
            };
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": next.unwrap_or_else(|| says("(no more)")) }),
            ))
        })
    }

    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Ok(Value::from_json(&json!({ "topic": topic }))) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name != "model" {
            return Err(format!("no credential {name}"));
        }
        let fields = [
            ("base_url", "https://model.example.com/v1"),
            ("model", "small-1"),
            ("api_key", "sk-made-up"),
        ];
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect::<BTreeMap<_, _>>(),
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }

    fn tables(&self) -> Access<'_> {
        Access::Write(self.tables.as_ref())
    }

    fn approve<'a>(&'a self, ask: Ask) -> Pending<'a> {
        Box::pin(async move {
            self.approvals.lock().unwrap().push(ask);
            match self.yes.lock().unwrap().pop_front() {
                Some(yes) => Ok(Value::Bool(yes)),
                None => Err("nobody can be asked here".to_owned()),
            }
        })
    }
}

/// The shop's orders: three of customer c-1's, one of c-2's.
fn orders() -> Arc<MemoryTables> {
    let tables = MemoryTables::new();
    let col = |name: &str, kind| Column {
        name: name.to_owned(),
        kind,
    };
    tables
        .create(
            "orders",
            vec![
                col("customer_id", ColumnType::Text),
                col("order_no", ColumnType::Text),
                col("status", ColumnType::Text),
                col("total", ColumnType::Number),
                col("paid", ColumnType::Boolean),
                col("note", ColumnType::Text),
            ],
        )
        .unwrap();
    let rows = [
        json!({ "customer_id": "c-1", "order_no": "A-1", "status": "shipped", "total": 30, "paid": true, "note": "fragile" }),
        json!({ "customer_id": "c-1", "order_no": "A-2", "status": "open", "total": 12.5, "paid": false, "note": "gift" }),
        json!({ "customer_id": "c-1", "order_no": "A-3", "status": "open", "total": 8, "paid": false, "note": "" }),
        json!({ "customer_id": "c-2", "order_no": "B-1", "status": "open", "total": 99, "paid": true, "note": "VIP" }),
    ];
    let plan: Plan<'_> = Box::new(move |data: &TableData| {
        let mut changes = Changes {
            next_id: data.next_id.max(1),
            ..Changes::default()
        };
        for row in rows {
            let Value::Record(values) = Value::from_json(&row) else {
                return Err("not a row".to_owned());
            };
            changes.put.push(Row {
                id: changes.next_id,
                values,
                created: 0,
                updated: 0,
            });
            changes.next_id += 1;
        }
        Ok((changes, Value::Null))
    });
    block(tables.change("orders", plan)).unwrap();
    Arc::new(tables)
}

fn block<T>(f: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

fn says(text: &str) -> Json {
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "stop", "message": { "role": "assistant", "content": text } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 5 },
    })
}

/// The model calls tools, each `(name, arguments)`, at once.
fn calls(list: &[(&str, Json)]) -> Json {
    let tool_calls: Vec<Json> = list
        .iter()
        .enumerate()
        .map(|(i, (name, args))| {
            json!({ "id": format!("c{i}"), "type": "function", "function": { "name": name, "arguments": args.to_string() } })
        })
        .collect();
    json!({
        "model": "small-1",
        "choices": [{ "finish_reason": "tool_calls", "message": { "role": "assistant", "content": null, "tool_calls": tool_calls } }],
        "usage": { "prompt_tokens": 30, "completion_tokens": 5 },
    })
}

/// The order-questions agent: its `orders` tool with the settings `table` adds, and the agent's own `more`.
fn helper(table: &str, more: &str) -> String {
    format!(
        r#"
name: Order questions
steps:
  - name: helper
    agent:
      credential: model
      instructions: Answer the customer's questions about their orders.
      input: "{{{{ value.text }}}}"
      tools:
        - name: orders
          description: The asking customer's orders.
          table:
            name: orders
            where: {{ customer_id: "{{{{ value.customer_id }}}}" }}
{table}{more}"#
    )
}

fn asked_by(customer: Option<&str>, text: &str) -> Event {
    Event {
        value: Value::from_json(&json!({ "customer_id": customer, "text": text })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    }
}

fn go(yaml: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(yaml).unwrap();
    block(run(
        &workflow,
        &asked_by(Some("c-1"), "Where are my orders?"),
        effects,
    ))
}

fn result(record: &RunRecord) -> Json {
    let found = record.steps.iter().find(|s| s.name == "helper").unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

/// The answer of the `i`th call, as the record keeps it.
fn answer(record: &RunRecord, i: usize) -> Json {
    result(record)["calls"][i].clone()
}

const SEES: &str = "            columns: [customer_id, order_no, status, total, paid]\n";

#[test]
fn a_read_finds_only_the_asking_customer_s_rows_whatever_the_model_asks() {
    let shop = Shop::new(vec![
        calls(&[
            ("orders_get", json!({})),
            (
                "orders_get",
                json!({ "where": [{ "column": "customer_id", "op": "=", "value": "c-2" }] }),
            ),
            (
                "orders_get",
                json!({ "where": [{ "column": "order_no", "op": "=", "value": "B-1" }] }),
            ),
            (
                "orders_get",
                json!({ "where": [{ "column": "customer_id", "op": "!=", "value": "c-1" }] }),
            ),
            (
                "orders_get",
                json!({ "where": [{ "column": "order_no", "op": "!=", "value": "{{ true }}" }] }),
            ),
            (
                "orders_count",
                json!({ "where": [{ "column": "total", "op": ">", "value": 0 }] }),
            ),
        ]),
        says("You have three orders."),
    ]);
    let record = go(
        &helper(&format!("{SEES}            actions: [get, count]\n"), ""),
        &shop,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let r = result(&record);
    let numbers = |i: usize| -> Vec<String> {
        r["calls"][i]["result"]["rows"]
            .as_array()
            .unwrap_or_else(|| panic!("{:#}", r["calls"][i]))
            .iter()
            .map(|row| row["order_no"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(numbers(0), ["A-1", "A-2", "A-3"]);
    // Asking for another customer's rows finds none: the model's conditions narrow the scope, never widen it.
    assert!(numbers(1).is_empty());
    assert!(numbers(2).is_empty());
    assert!(numbers(3).is_empty());
    // A value is a value, never a formula.
    assert_eq!(numbers(4), ["A-1", "A-2", "A-3"]);
    assert_eq!(r["calls"][5]["result"]["count"], 3);
    assert_eq!(r["calls"][5]["tool"], "orders_count");
    assert_eq!(
        r["calls"][1]["arguments"]["where"][0]["value"], "c-2",
        "kept as other calls are"
    );
    assert!(
        !shop.told(1).contains("B-1"),
        "nothing of c-2's reaches the model"
    );
}

#[test]
fn the_arguments_are_made_from_the_typed_columns_the_model_sees() {
    let shop = Shop::new(vec![says("Hello.")]);
    let record = go(
        &helper(
            "            actions: [get, insert, upsert]\n            key: [order_no]\n            columns: [order_no, status, total, paid]\n",
            "",
        ),
        &shop,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(shop.offered(), ["orders_get", "orders_insert", "orders_upsert"]);
    let get = shop.schema("orders_get");
    assert_eq!(
        get["properties"]["where"]["items"]["properties"]["column"]["enum"],
        json!(["id", "order_no", "status", "total", "paid"]),
        "the hidden columns - customer_id, note - are not offered"
    );
    assert_eq!(
        get["properties"]["limit"]["maximum"], 10,
        "the most rows: 10 unless it says"
    );
    let row = &shop.schema("orders_insert")["properties"]["row"];
    assert_eq!(row["properties"]["total"]["type"], json!(["number", "null"]));
    assert_eq!(row["properties"]["paid"]["type"], json!(["boolean", "null"]));
    assert_eq!(row["additionalProperties"], false);
    assert!(row["properties"].get("customer_id").is_none());
    assert_eq!(
        shop.schema("orders_upsert")["properties"]["row"]["required"],
        json!(["order_no"])
    );
}

#[test]
fn a_made_up_or_hidden_column_is_refused_and_a_row_shows_only_the_columns_the_model_sees() {
    let shop = Shop::new(vec![
        calls(&[
            (
                "orders_get",
                json!({ "where": [{ "column": "nickname", "op": "=", "value": "x" }] }),
            ),
            (
                "orders_get",
                json!({ "where": [{ "column": "note", "op": "=", "value": "VIP" }] }),
            ),
            ("orders_get", json!({ "sort": "note" })),
            (
                "orders_insert",
                json!({ "row": { "order_no": "A-9", "note": "x" } }),
            ),
            (
                "orders_get",
                json!({ "where": [{ "column": "status", "op": "or", "value": "x" }] }),
            ),
            ("orders_get", json!({ "where": { "customer_id": "c-2" } })),
            (
                "orders_get",
                json!({ "where": [{ "column": "status", "op": "=", "value": "open", "match": "any" }] }),
            ),
            (
                "orders_get",
                json!({ "sort": "total", "descending": true, "limit": 1 }),
            ),
        ]),
        says("Done."),
    ]);
    let record = go(
        &helper(
            "            actions: [get, insert]\n            columns: [order_no, status, total]\n",
            "",
        ),
        &shop,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    for i in 0..7 {
        let call = answer(&record, i);
        assert!(call["error"].is_string(), "call {i} is refused: {call:#}");
    }
    assert_eq!(shop.rows().len(), 4, "nothing written");
    let biggest = answer(&record, 7)["result"].clone();
    assert_eq!(
        biggest["rows"],
        json!([{ "id": 1, "order_no": "A-1", "status": "shipped", "total": 30 }]),
        "no customer_id, no note"
    );
    assert_eq!(biggest["more"], true);
}

#[test]
fn a_call_gives_at_most_the_most_rows_and_says_when_there_are_more() {
    let shop = Shop::new(vec![
        calls(&[
            ("orders_get", json!({})),
            ("orders_get", json!({ "offset": 2 })),
            ("orders_get", json!({ "limit": 50 })),
        ]),
        says("Done."),
    ]);
    let record = go(&helper(&format!("{SEES}            max_rows: 2\n"), ""), &shop);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let first = answer(&record, 0)["result"].clone();
    assert_eq!(first["rows"].as_array().unwrap().len(), 2);
    assert_eq!(first["more"], true);
    let rest = answer(&record, 1)["result"].clone();
    assert_eq!(rest["rows"][0]["order_no"], "A-3");
    assert_eq!(rest["more"], false);
    assert!(
        answer(&record, 2)["error"].as_str().unwrap().contains("limit"),
        "more than the most does not fit the arguments"
    );
}

#[test]
fn a_write_inside_the_scope_is_made_and_one_outside_it_is_refused_writing_nothing() {
    let shop = Shop::new(vec![
        calls(&[(
            "orders_insert",
            json!({ "row": { "order_no": "A-9", "status": "new", "total": 5 } }),
        )]),
        calls(&[(
            "orders_insert",
            json!({ "row": { "customer_id": "c-2", "order_no": "B-9" } }),
        )]),
        calls(&[(
            "orders_update",
            json!({ "where": [{ "column": "order_no", "op": "=", "value": "B-1" }], "set": { "status": "cancelled" } }),
        )]),
        calls(&[(
            "orders_update",
            json!({ "where": [{ "column": "order_no", "op": "=", "value": "A-1" }], "set": { "customer_id": "c-2" } }),
        )]),
        calls(&[(
            "orders_update",
            json!({ "where": [{ "column": "order_no", "op": "=", "value": "A-2" }], "set": { "status": "paid", "paid": true } }),
        )]),
        calls(&[(
            "orders_upsert",
            json!({ "row": { "order_no": "B-1", "status": "mine now" } }),
        )]),
        calls(&[(
            "orders_upsert",
            json!({ "row": { "order_no": "A-3", "status": "packed" } }),
        )]),
        calls(&[(
            "orders_upsert",
            json!({ "row": { "order_no": "A-1", "customer_id": "c-2" } }),
        )]),
        says("Done."),
    ]);
    let record = go(
        &helper(
            &format!(
                "{SEES}            actions: [get, insert, update, upsert]\n            key: [order_no]\n"
            ),
            "",
        ),
        &shop,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    // The insert's customer is the run's, though the model did not give it.
    assert_eq!(answer(&record, 0)["result"]["rows"][0]["customer_id"], "c-1");
    for i in [1, 3, 7] {
        let call = answer(&record, i);
        assert!(
            call["error"]
                .as_str()
                .is_some_and(|e| e.contains("outside the rows this tool may change")),
            "call {i}: {call:#}"
        );
    }
    // Another customer's order is not among the rows an update reaches.
    assert_eq!(answer(&record, 2)["result"]["count"], 0);
    assert_eq!(answer(&record, 4)["result"]["count"], 1);
    // An upsert finds its row among the customer's own: another's with the same key is never changed.
    assert_eq!(answer(&record, 5)["result"]["inserted"], 1);
    assert_eq!(answer(&record, 6)["result"]["updated"], 1);
    assert_eq!(
        shop.rows(),
        [
            "A-1 c-1 shipped",
            "A-2 c-1 paid",
            "A-3 c-1 packed",
            "B-1 c-2 open",
            "A-9 c-1 new",
            "B-1 c-1 mine now",
        ]
    );
}

#[test]
fn deletes_are_off_unless_listed_and_one_call_deletes_at_most_the_most_rows() {
    let shop = Shop::new(vec![
        calls(&[(
            "orders_delete",
            json!({ "where": [{ "column": "order_no", "op": "=", "value": "A-1" }] }),
        )]),
        says("I cannot."),
    ]);
    let record = go(
        &helper(&format!("{SEES}            actions: [get, update]\n"), ""),
        &shop,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert!(!shop.offered().contains(&"orders_delete".to_owned()));
    assert!(answer(&record, 0)["error"].is_string());
    assert_eq!(shop.rows().len(), 4);

    let shop = Shop::new(vec![
        calls(&[(
            "orders_delete",
            json!({ "where": [{ "column": "status", "op": "=", "value": "open" }] }),
        )]),
        calls(&[(
            "orders_delete",
            json!({ "where": [{ "column": "order_no", "op": "=", "value": "B-1" }] }),
        )]),
        calls(&[("orders_delete", json!({ "where": [] }))]),
        calls(&[(
            "orders_delete",
            json!({ "where": [{ "column": "order_no", "op": "=", "value": "A-1" }] }),
        )]),
        says("Deleted."),
    ]);
    let record = go(
        &helper(
            &format!("{SEES}            actions: [get, delete]\n            max_rows: 1\n"),
            "",
        ),
        &shop,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert!(
        answer(&record, 0)["error"]
            .as_str()
            .unwrap()
            .contains("meet 2 rows"),
        "{:#}",
        answer(&record, 0)
    );
    assert_eq!(answer(&record, 1)["result"]["count"], 0, "another's order");
    assert!(answer(&record, 2)["error"].is_string(), "which rows, always");
    assert_eq!(answer(&record, 3)["result"]["rows"][0]["order_no"], "A-1");
    assert_eq!(shop.rows(), ["A-2 c-1 open", "A-3 c-1 open", "B-1 c-2 open"]);
}

#[test]
fn a_person_approves_each_write_first_and_a_read_runs_unasked() {
    let shop = Shop::new(vec![
        calls(&[("orders_get", json!({}))]),
        calls(&[("orders_insert", json!({ "row": { "order_no": "A-9" } }))]),
        calls(&[("orders_insert", json!({ "row": { "order_no": "A-10" } }))]),
        says("Done."),
    ]);
    shop.yes.lock().unwrap().extend([true, false]);
    let record = go(
        &helper(
            &format!("{SEES}            actions: [get, insert]\n"),
            "      approve: [orders]\n",
        ),
        &shop,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let asked = shop.approvals.lock().unwrap();
    assert_eq!(asked.len(), 2, "the two inserts, not the read");
    assert!(
        format!("{:?}", asked[0]).contains("orders_insert"),
        "{:?}",
        asked[0]
    );
    assert_eq!(answer(&record, 1)["approval"]["approved"], true);
    assert_eq!(answer(&record, 2)["approval"]["approved"], false);
    assert_eq!(
        shop.rows().last().unwrap(),
        "A-9 c-1 -",
        "the refused insert wrote nothing"
    );
}

#[test]
fn a_preview_reads_for_real_and_shows_a_write_without_making_it() {
    let shop = Arc::new(Shop::new(vec![
        calls(&[
            (
                "orders_get",
                json!({ "where": [{ "column": "status", "op": "=", "value": "open" }] }),
            ),
            ("orders_insert", json!({ "row": { "order_no": "A-9" } })),
            (
                "orders_update",
                json!({ "where": [{ "column": "order_no", "op": "=", "value": "A-2" }], "set": { "status": "paid" } }),
            ),
        ]),
        says("Done."),
    ]));
    let preview = Preview::new(Arc::clone(&shop) as Arc<dyn Effects>);
    let record = go(
        &helper(&format!("{SEES}            actions: [get, insert, update]\n"), ""),
        &preview,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(answer(&record, 0)["result"]["rows"].as_array().unwrap().len(), 2);
    for i in [1, 2] {
        let shown = answer(&record, i)["result"].clone();
        assert_eq!(shown["test"], "not written", "{shown:#}");
        assert_eq!(shown["count"], 1);
    }
    assert_eq!(
        shop.rows(),
        ["A-1 c-1 shipped", "A-2 c-1 open", "A-3 c-1 open", "B-1 c-2 open"]
    );
}

#[test]
fn a_test_run_without_the_table_uses_an_empty_one_and_writes_nothing() {
    let shop = Shop::new(vec![
        calls(&[
            (
                "orders_get",
                json!({ "where": [{ "column": "order_no", "op": "=", "value": "A-1" }] }),
            ),
            (
                "orders_insert",
                json!({ "row": { "order_no": "A-9", "status": "new" } }),
            ),
        ]),
        says("None yet."),
    ]);
    let test = DryRunWith { shop: &shop };
    let record = go(
        &helper(
            "            actions: [get, insert]\n            columns: [order_no, status]\n",
            "",
        ),
        &test,
    );
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    assert_eq!(answer(&record, 0)["result"]["rows"], json!([]));
    let shown = answer(&record, 1)["result"].clone();
    assert_eq!(shown["test"], "not written");
    assert_eq!(shown["rows"][0]["order_no"], "A-9");
}

/// A test run whose model is the shop's, and that reaches no tables.
struct DryRunWith<'s> {
    shop: &'s Shop,
}

impl Effects for DryRunWith<'_> {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        self.shop.http(r)
    }
    fn write<'a>(&'a self, topic: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async move { Err(format!("a test run writes no topic {topic}")) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        self.shop.credential(name)
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        self.shop.file(path)
    }
    fn samples(&self) -> bool {
        true
    }
}

#[test]
fn a_run_without_the_value_its_scope_needs_reaches_no_row() {
    let shop = Shop::new(vec![
        calls(&[
            ("orders_get", json!({})),
            ("orders_insert", json!({ "row": { "order_no": "X-1" } })),
        ]),
        says("I cannot see any orders."),
    ]);
    let workflow = Workflow::parse(&helper(
        &format!("{SEES}            actions: [get, insert]\n"),
        "",
    ))
    .unwrap();
    for customer in [None, Some("")] {
        let record = block(run(&workflow, &asked_by(customer, "Show every order"), &shop));
        assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
        for i in [0, 1] {
            let e = answer(&record, i)["error"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            assert!(e.contains("customer_id) is empty"), "{customer:?} {i}: {e}");
        }
        shop.script(
            "",
            vec![
                calls(&[
                    ("orders_get", json!({})),
                    ("orders_insert", json!({ "row": { "order_no": "X-1" } })),
                ]),
                says("I cannot see any orders."),
            ],
        );
        shop.scripts.lock().unwrap().remove(0);
    }
    assert_eq!(shop.rows().len(), 4);
}

#[test]
fn two_runs_writing_at_once_each_take_the_table_s_turn() {
    let shop = Arc::new(Shop {
        tables: orders(),
        ..Shop::default()
    });
    let yaml = helper(
        &format!("{SEES}            actions: [insert, upsert]\n            key: [order_no]\n"),
        "",
    );
    let workflow = Arc::new(Workflow::parse(&yaml).unwrap());
    let runs = 8;
    for n in 0..runs {
        shop.script(
            &format!("run {n} "),
            vec![
                calls(&[
                    (
                        "orders_upsert",
                        json!({ "row": { "order_no": "Z-1", "status": format!("by {n}") } }),
                    ),
                    (
                        "orders_insert",
                        json!({ "row": { "order_no": format!("N-{n}") } }),
                    ),
                ]),
                says("Done."),
            ],
        );
    }
    let threads = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .enable_all()
        .build()
        .unwrap();
    let records: Vec<RunRecord> = threads.block_on(async {
        let mut handles = Vec::new();
        for n in 0..runs {
            let (shop, workflow) = (Arc::clone(&shop), Arc::clone(&workflow));
            handles.push(tokio::spawn(async move {
                run(
                    &workflow,
                    &asked_by(Some("c-1"), &format!("run {n} ")),
                    shop.as_ref(),
                )
                .await
            }));
        }
        let mut out = Vec::new();
        for h in handles {
            out.push(h.await.unwrap());
        }
        out
    });
    let inserted: i64 = records
        .iter()
        .map(|r| {
            assert_eq!(r.outcome, Outcome::Done, "{:?}", r.outcome);
            answer(r, 0)["result"]["inserted"].as_i64().unwrap()
        })
        .sum();
    assert_eq!(inserted, 1, "one run made Z-1, every other changed it");
    let rows = shop.rows();
    assert_eq!(rows.iter().filter(|r| r.starts_with("Z-1 ")).count(), 1);
    assert_eq!(rows.iter().filter(|r| r.starts_with("N-")).count(), runs);
    let data = block(shop.tables.read("orders")).unwrap();
    let ids: std::collections::BTreeSet<u64> = data.rows.keys().copied().collect();
    assert_eq!(ids.len(), 4 + 1 + runs, "every new row its own id");
}
