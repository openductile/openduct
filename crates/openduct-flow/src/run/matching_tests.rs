// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `match` read from a workflow as a person writes it, and run on a small product list: a typo, a missing accent,
//! a brand for a generic, a barcode, numbers that disagree, two rows too close to call, and nothing near.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use serde_json::{Value as Json, json};

use super::*;
use crate::data::DataStep;
use crate::model::{Kind, Workflow};

fn read_step(settings: Json) -> Result<MatchStep, String> {
    let workflow = Workflow::from_json(
        &json!({ "format": 2, "name": "Find", "trigger": "manual",
                 "steps": [{ "name": "found", "match": settings }] }),
        None,
    )?;
    match &workflow.steps[0].kind {
        Kind::Data(data) => match &**data {
            DataStep::Match(m) => Ok((**m).clone()),
            other => panic!("{other:?}"),
        },
        _ => panic!("not a data step"),
    }
}

fn products() -> Json {
    json!([
        { "sku": "DIP-500", "barcode": "7891000100103", "name": "Dipirona Sódica 500mg", "brand": "Novalgina",
          "synonyms": ["dipirona", "novalgina", "remedio de dor"] },
        { "sku": "DIP-1G", "barcode": "7891000100110", "name": "Dipirona Sódica 1g", "brand": "Novalgina",
          "synonyms": ["dipirona 1 g"] },
        { "sku": "PAR-750", "barcode": "7891000200209", "name": "Paracetamol 750mg", "brand": "Tylenol", "synonyms": [] },
        { "sku": "IBU-400", "barcode": "7891000300305", "name": "Ibuprofeno 400mg", "brand": "Advil", "synonyms": null },
        { "sku": "AGU-2L", "barcode": "7891000400401", "name": "Água mineral 2 litros", "brand": "Fonte", "synonyms": ["agua"] },
        "not a row",
    ])
}

fn find(typed: &str, more: Json) -> Json {
    let mut settings = json!({ "text": "{{ value.typed }}", "from": "{{ value.products }}",
        "fields": ["name", "brand", "synonyms"], "exact": ["sku", "barcode"] });
    for (k, v) in more.as_object().unwrap() {
        settings[k] = v.clone();
    }
    let step = read_step(settings).unwrap();
    let value = Value::from_json(&json!({ "typed": typed, "products": products() }));
    serde_json::from_str(&matched(&step, &Env::of(&value)).unwrap().to_json()).unwrap()
}

fn skus(out: &Json) -> Vec<&str> {
    out["matches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["row"]["sku"].as_str().unwrap())
        .collect()
}

#[test]
fn a_typo_and_a_missing_accent_still_find_the_row() {
    let out = find("paracetmol 750", json!({}));
    assert_eq!(skus(&out), ["PAR-750"]);
    assert_eq!(out["best"]["field"], "name");
    assert_eq!(out["none"], false);
    // Found, but with a letter missing it is not sure enough to act on unasked: under 0.6.
    let score = out["best"]["score"].as_f64().unwrap();
    assert!((0.4..0.6).contains(&score), "{score}");
    assert_eq!(out["clear"], false);
    assert_eq!(find("paracetamol 750", json!({}))["clear"], true);
    let out = find("agua mineral 2 litros", json!({}));
    assert_eq!(out["best"]["row"]["sku"], "AGU-2L");
    assert_eq!(out["best"]["score"], json!(1));
    assert_eq!(out["clear"], true);
}

#[test]
fn a_brand_or_another_name_finds_the_generic() {
    let out = find("tylenol", json!({}));
    assert_eq!(skus(&out), ["PAR-750"]);
    assert_eq!(out["best"]["field"], "brand");
    let out = find("remédio de dor", json!({}));
    assert_eq!(out["best"]["row"]["sku"], "DIP-500");
    assert_eq!(out["best"]["field"], "synonyms");
}

#[test]
fn a_code_or_a_barcode_typed_wins_outright() {
    let out = find("7891000300305", json!({}));
    assert_eq!(skus(&out), ["IBU-400"]);
    assert_eq!(out["best"]["score"], json!(1));
    assert_eq!(out["best"]["field"], "barcode");
    // A code among other words, whatever its case.
    let out = find("quero o dip-1g por favor", json!({}));
    assert_eq!(out["best"]["row"]["sku"], "DIP-1G");
    assert_eq!(out["best"]["field"], "sku");
}

#[test]
fn numbers_typed_must_be_the_rows() {
    // 500 is never the 1 g one, however alike the names.
    let out = find("dipirona 500", json!({}));
    assert_eq!(skus(&out), ["DIP-500"]);
    assert_eq!(out["clear"], true);
    let out = find("dipirona sodica 1g", json!({}));
    assert_eq!(skus(&out), ["DIP-1G"]);
    // A strength no row has: nothing, not the nearest name.
    let out = find("paracetamol 500", json!({}));
    assert_eq!(out["none"], true);
    assert_eq!(out["best"], Json::Null);
    assert_eq!(out["clear"], false);
    assert_eq!(
        numbers("1,50 g, 0500mg e 2.0l").into_iter().collect::<Vec<_>>(),
        ["1.5", "2", "500"]
    );
}

#[test]
fn two_rows_too_close_are_given_but_not_called_clear() {
    // Both brands' rows answer to the brand: the person is asked which.
    let out = find("novalgina", json!({}));
    assert_eq!(skus(&out), ["DIP-500", "DIP-1G"]);
    assert_eq!(out["clear"], false);
    assert_eq!(out["none"], false);
    // How far ahead the best must be is the workflow's to say; so is how many are given.
    let out = find(
        "novalgina",
        json!({ "clear": { "least": 0.5, "ahead": 0 }, "limit": 1 }),
    );
    assert_eq!(skus(&out), ["DIP-500"]);
    assert_eq!(out["clear"], true);
}

#[test]
fn nothing_near_is_said_plainly() {
    for typed in ["bicicleta", "", "   ", "?!"] {
        let out = find(typed, json!({}));
        assert_eq!(out["none"], true, "{typed}");
        assert_eq!(out["matches"], json!([]), "{typed}");
    }
    // A lower bar lets weaker matches through.
    assert_eq!(find("ibuprofen", json!({ "least": 0.9 }))["none"], true);
    assert_eq!(
        find("ibuprofen", json!({ "least": 0.3 }))["best"]["row"]["sku"],
        "IBU-400"
    );
}

#[test]
fn settings_that_cannot_be_and_too_many_rows_are_refused() {
    let from = "{{ value.products }}";
    for (settings, said) in [
        (json!({ "from": from, "fields": "name" }), "text: what was typed"),
        (json!({ "text": "x", "fields": "name" }), "from: the rows"),
        (
            json!({ "text": "x", "from": from }),
            "fields: the fields what was typed is compared with",
        ),
        (
            json!({ "text": "x", "from": from, "fields": [1] }),
            "fields: field names",
        ),
        (
            json!({ "text": "x", "from": from, "fields": "name", "limit": 0 }),
            "limit: how many matches",
        ),
        (
            json!({ "text": "x", "from": from, "fields": "name", "least": 2 }),
            "least: a number from 0 to 1",
        ),
        (
            json!({ "text": "x", "from": from, "fields": "name", "clear": { "by": 1 } }),
            "clear.by: not one of its settings",
        ),
        (
            json!({ "text": "x", "from": from, "fields": "name", "model": "m" }),
            "model: not one of its settings",
        ),
    ] {
        let e = read_step(settings.clone()).unwrap_err();
        assert!(e.contains(said), "{settings}: {e}");
    }
    let step = read_step(json!({ "text": "x", "from": "{{ value }}", "fields": "name" })).unwrap();
    let rows = Value::list(vec![Value::Null; MAX_ROWS + 1]);
    let e = matched(&step, &Env::of(&rows)).unwrap_err();
    assert!(
        e.starts_with("from: a list of 100001 rows: at most 100000"),
        "{e}"
    );
    // Twenty thousand rows are gone through (a list a formula gives is at most 1 MiB).
    let step = read_step(json!({ "text": "7", "from": "{{ value }}", "fields": "n", "limit": 2 })).unwrap();
    let many: Vec<Json> = (0..20_000)
        .map(|n| json!({ "n": if n == 70 { 7 } else { 1 } }))
        .collect();
    let value = Value::from_json(&json!(many));
    let out: Json = serde_json::from_str(&matched(&step, &Env::of(&value)).unwrap().to_json()).unwrap();
    assert_eq!(
        out["matches"],
        json!([{ "row": { "n": 7 }, "score": 1, "field": "n" }])
    );
}
