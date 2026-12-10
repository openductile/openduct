// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use bson::{Bson, doc};
use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};

use super::*;
use crate::template::{Format, Template};

fn template(source: &Json, at: &str) -> Result<Template, String> {
    match source {
        Json::String(s) => {
            Template::read(s, openduct_expr::DEFAULT, Format::Formulas).map_err(|e| format!("{at}: {e}"))
        }
        other => Ok(Template::text(&other.to_string())),
    }
}

fn read(body: Json) -> Result<MongoStep, String> {
    parse(&body, "steps[0].mongodb", &template)
}

fn sent(body: Json, value: Json) -> Result<Document, String> {
    let step = read(body)?;
    let value = Value::from_json(&value);
    command(&step, &Env::of(&value)).map(|(c, _)| c)
}

#[test]
fn each_action_takes_its_own_settings() {
    let find = read(json!({ "credential": "m", "collection": "shop.orders", "action": "find", "filter": { "a": 1 }, "limit": 5 })).unwrap();
    assert_eq!(
        (find.database.as_str(), find.collection.as_str(), find.limit),
        ("shop", "orders", 5)
    );
    assert!(!find.writes());
    let why = read(json!({ "credential": "m", "collection": "shop.orders", "action": "find", "update": {} }))
        .unwrap_err();
    assert!(
        why.contains("steps[0].mongodb.update: not a setting of mongodb's find"),
        "{why}"
    );
    let why = read(json!({ "credential": "m", "collection": "shop.orders", "action": "drop" })).unwrap_err();
    assert!(why.contains("find, insert, update, delete, aggregate"), "{why}");
    assert!(
        read(json!({ "collection": "shop.orders", "action": "find" }))
            .unwrap_err()
            .contains("credential")
    );
    for wrong in [
        "orders",
        "shop.",
        ".orders",
        "sh op.orders",
        "shop.system.users",
        "shop.$cmd",
        "a$b.c",
    ] {
        let why = read(json!({ "credential": "m", "collection": wrong, "action": "find" })).unwrap_err();
        assert!(why.contains("database.collection"), "{wrong}: {why}");
    }
    assert_eq!(
        read(json!({ "credential": "m", "collection": "shop.eu.orders", "action": "find" }))
            .unwrap()
            .collection,
        "eu.orders"
    );
}

#[test]
fn limits_hold() {
    let base = json!({ "credential": "m", "collection": "a.b", "action": "find" });
    assert_eq!(read(base.clone()).unwrap().limit, LIMIT);
    let mut over = base.clone();
    over["limit"] = json!(MAX_LIMIT + 1);
    assert!(read(over).unwrap_err().contains("0 to 10000"));
    let mut skip = base;
    skip["skip"] = json!(-1);
    assert!(read(skip).is_err());
    let many: Vec<Json> = (0..=MAX_INSERT).map(|i| json!({ "n": i })).collect();
    let why = sent(json!({ "credential": "m", "collection": "a.b", "action": "insert", "documents": "{{ value.rows }}" }), json!({ "rows": many })).unwrap_err();
    assert!(why.contains("1 to 1000 at once"), "{why}");
    let why = sent(json!({ "credential": "m", "collection": "a.b", "action": "insert", "documents": "{{ value.rows }}" }), json!({ "rows": [] })).unwrap_err();
    assert!(why.contains("1 to 1000"), "{why}");
}

#[test]
fn a_find_is_one_bounded_batch() {
    let c = sent(
        json!({ "credential": "m", "collection": "shop.orders", "action": "find", "filter": { "status": "open", "total": { "$gt": "{{ value.min }}" } }, "sort": { "total": -1 }, "projection": { "_id": 0 }, "limit": 20, "skip": 40 }),
        json!({ "min": 100 }),
    )
    .unwrap();
    assert_eq!(c.get_str("find").unwrap(), "orders");
    assert_eq!(
        c.get_document("filter").unwrap(),
        &doc! { "status": "open", "total": { "$gt": 100 } }
    );
    assert_eq!(
        c.get_i64("limit").unwrap(),
        21,
        "one more, to know there were more"
    );
    assert_eq!(c.get_i64("batchSize").unwrap(), 21);
    assert!(c.get_bool("singleBatch").unwrap());
    assert_eq!(c.get_i64("skip").unwrap(), 40);
    assert_eq!(c.get_i64("maxTimeMS").unwrap(), 55_000);
}

#[test]
fn a_value_cannot_turn_into_an_operator() {
    // Someone sends {"$ne": null} as an email, to match every customer: refused, not sent.
    let why = sent(
        json!({ "credential": "m", "collection": "shop.customers", "action": "delete", "filter": { "email": "{{ value.email }}" } }),
        json!({ "email": { "$ne": null } }),
    )
    .unwrap_err();
    assert!(why.contains("operators are written in the step"), "{why}");
    // A whole filter from the run is data: equality alone.
    let c = sent(
        json!({ "credential": "m", "collection": "shop.customers", "action": "find", "filter": "{{ value.match }}" }),
        json!({ "match": { "country": "NL", "vip": true } }),
    )
    .unwrap();
    assert_eq!(
        c.get_document("filter").unwrap(),
        &doc! { "country": "NL", "vip": true }
    );
    // An update's change is written in the step; a run gives only its values.
    let why = read(json!({ "credential": "m", "collection": "a.b", "action": "update", "filter": {}, "update": "{{ value.change }}" })).unwrap_err();
    assert!(why.contains("update: the change"), "{why}");
    let why = sent(
        json!({ "credential": "m", "collection": "a.b", "action": "update", "filter": { "n": 1 }, "update": { "status": "paid" } }),
        json!({}),
    )
    .unwrap_err();
    assert!(why.contains("operators, or a pipeline"), "{why}");
}

#[test]
fn every_document_only_when_said() {
    let all =
        json!({ "credential": "m", "collection": "a.b", "action": "delete", "filter": {}, "many": true });
    let why = sent(all.clone(), json!({})).unwrap_err();
    assert!(why.contains("say all: true"), "{why}");
    let mut said = all;
    said["all"] = json!(true);
    let c = sent(said, json!({})).unwrap();
    assert_eq!(
        c.get_array("deletes").unwrap()[0]
            .as_document()
            .unwrap()
            .get_i32("limit")
            .unwrap(),
        0
    );
    // A filter worked out to nothing is caught too.
    let why = sent(
        json!({ "credential": "m", "collection": "a.b", "action": "update", "filter": "{{ value.f }}", "update": { "$set": { "x": 1 } }, "many": true }),
        json!({ "f": {} }),
    )
    .unwrap_err();
    assert!(why.contains("every document"), "{why}");
    assert!(
        read(json!({ "credential": "m", "collection": "a.b", "action": "delete" }))
            .unwrap_err()
            .contains("filter: which documents")
    );
    assert!(
        read(
            json!({ "credential": "m", "collection": "a.b", "action": "delete", "filter": {}, "all": true })
        )
        .unwrap_err()
        .contains("many: true")
    );
    let one = sent(
        json!({ "credential": "m", "collection": "a.b", "action": "delete", "filter": { "n": 1 } }),
        json!({}),
    )
    .unwrap();
    assert_eq!(
        one.get_array("deletes").unwrap()[0]
            .as_document()
            .unwrap()
            .get_i32("limit")
            .unwrap(),
        1
    );
}

#[test]
fn inserts_get_ids_and_updates_say_upsert() {
    let step = read(json!({ "credential": "m", "collection": "a.b", "action": "insert", "document": { "number": "{{ value.n }}", "_id": "own-7" } })).unwrap();
    let value = Value::from_json(&json!({ "n": 7 }));
    let (c, ids) = command(&step, &Env::of(&value)).unwrap();
    assert_eq!(ids, vec![Bson::String("own-7".to_owned())]);
    assert_eq!(c.get_array("documents").unwrap().len(), 1);
    let step = read(json!({ "credential": "m", "collection": "a.b", "action": "insert", "documents": [{ "a": 1 }, { "a": 2 }] })).unwrap();
    let (_, ids) = command(&step, &Env::of(&Value::Null)).unwrap();
    assert!(ids.iter().all(|i| matches!(i, Bson::ObjectId(_))) && ids.len() == 2);
    assert!(read(json!({ "credential": "m", "collection": "a.b", "action": "insert", "document": {}, "documents": [] })).unwrap_err().contains("one of the two"));
    assert!(
        read(json!({ "credential": "m", "collection": "a.b", "action": "insert", "document": [1] }))
            .unwrap_err()
            .contains("a document")
    );

    let c = sent(
        json!({ "credential": "m", "collection": "a.b", "action": "update", "filter": { "_id": { "$oid": "{{ value.id }}" } }, "update": { "$set": { "status": "paid" } }, "upsert": true }),
        json!({ "id": "64b7f0c2a1b2c3d4e5f60718" }),
    )
    .unwrap();
    let u = c.get_array("updates").unwrap()[0].as_document().unwrap().clone();
    assert!(u.get_bool("upsert").unwrap() && !u.get_bool("multi").unwrap());
    assert!(matches!(
        u.get_document("q").unwrap().get("_id"),
        Some(Bson::ObjectId(_))
    ));

    let step = read(json!({ "credential": "m", "collection": "a.b", "action": "update", "filter": {}, "update": { "$set": { "a": 1 } } })).unwrap();
    let answer = doc! { "ok": 1.0, "n": 1, "nModified": 0, "upserted": [{ "index": 0, "_id": "x" }] };
    assert_eq!(
        serde_json::from_str::<Json>(&result(&step, &answer, Vec::new()).to_json()).unwrap(),
        json!({ "matched": 1, "modified": 0, "upserted": "x" })
    );
}

#[test]
fn an_aggregation_reads_unless_it_writes() {
    let read_only = read(json!({ "credential": "m", "collection": "a.b", "action": "aggregate", "pipeline": [{ "$match": { "a": "{{ value.a }}" } }, { "$count": "n" }] })).unwrap();
    assert!(!read_only.writes());
    let writes = read(json!({ "credential": "m", "collection": "a.b", "action": "aggregate", "pipeline": [{ "$match": {} }, { "$merge": { "into": "c" } }] })).unwrap();
    assert!(writes.writes());
    assert!(
        read(json!({ "credential": "m", "collection": "a.b", "action": "aggregate" }))
            .unwrap_err()
            .contains("pipeline: the stages")
    );
    assert!(read(json!({ "credential": "m", "collection": "a.b", "action": "aggregate", "pipeline": { "$match": {} } })).unwrap_err().contains("a list of stages"));
    assert!(read(json!({ "credential": "m", "collection": "a.b", "action": "aggregate", "pipeline": "{{ value.stages }}" })).unwrap_err().contains("written in the step"));
    let answer = doc! { "ok": 1.0, "cursor": { "id": 0_i64, "firstBatch": [{ "n": 3 }] } };
    assert_eq!(
        serde_json::from_str::<Json>(&result(&read_only, &answer, Vec::new()).to_json()).unwrap(),
        json!({ "count": 1, "documents": [{ "n": 3 }], "more": false })
    );
}

#[tokio::test]
async fn a_test_run_sends_nothing_and_shows_the_command() {
    let step = read(json!({ "credential": "m", "collection": "shop.orders", "action": "insert", "document": { "n": "{{ value.n }}" } })).unwrap();
    let value = Value::from_json(&json!({ "n": 7 }));
    let shown = run(&crate::DryRun::default(), &step, &Env::of(&value))
        .await
        .unwrap();
    let shown: Json = serde_json::from_str(&shown.to_json()).unwrap();
    assert_eq!(shown["test"], "not sent");
    assert_eq!(shown["collection"], "shop.orders");
    assert_eq!(shown["command"]["documents"][0]["n"], 7);
}

#[test]
fn more_is_said_when_there_were_more_than_the_limit() {
    let step = read(json!({ "credential": "m", "collection": "a.b", "action": "find", "limit": 2 })).unwrap();
    let three =
        doc! { "ok": 1.0, "cursor": { "id": 0_i64, "firstBatch": [{ "n": 1 }, { "n": 2 }, { "n": 3 }] } };
    let got: Json = serde_json::from_str(&result(&step, &three, Vec::new()).to_json()).unwrap();
    assert_eq!(
        got,
        json!({ "count": 2, "documents": [{ "n": 1 }, { "n": 2 }], "more": true })
    );
    let two = doc! { "ok": 1.0, "cursor": { "id": 0_i64, "firstBatch": [{ "n": 1 }, { "n": 2 }] } };
    let got: Json = serde_json::from_str(&result(&step, &two, Vec::new()).to_json()).unwrap();
    assert_eq!(got["more"], false);
}
