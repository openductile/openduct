// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;

use openduct_expr::{Record, Value};
use rust_decimal::Decimal;

use super::*;
use crate::tables::{Changes, Column, ColumnType, Row, TableData, check_changes, coerce};

fn list(numbers: &[f64]) -> Value {
    Value::from_json(&serde_json::json!(numbers))
}

fn table(kind: ColumnType, vectors: &[Option<&[f64]>]) -> TableData {
    let mut data = TableData {
        name: "notes".to_owned(),
        columns: vec![
            Column {
                name: "text".to_owned(),
                kind: ColumnType::Text,
            },
            Column {
                name: "embedding".to_owned(),
                kind,
            },
        ],
        next_id: 1,
        ..TableData::default()
    };
    for (i, v) in vectors.iter().enumerate() {
        let id = i as u64 + 1;
        data.rows.insert(id, row(id, *v));
        data.next_id = id + 1;
    }
    data
}

fn row(id: u64, vector: Option<&[f64]>) -> Row {
    let mut values = Record::new();
    values.insert("text".to_owned(), Value::text(format!("note {id}")));
    if let Some(v) = vector {
        values.insert("embedding".to_owned(), list(v));
    }
    Row {
        id,
        values: Arc::new(values),
        created: 0,
        updated: 0,
    }
}

fn ids(found: &[Value]) -> Vec<String> {
    found
        .iter()
        .map(|r| match r {
            Value::Record(r) => r.get("id").map(Value::to_json).unwrap_or_default(),
            _ => String::new(),
        })
        .collect()
}

fn field(found: &Value, name: &str) -> Value {
    match found {
        Value::Record(r) => r.get(name).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn ask<'a>(to: &'a Value, limit: usize, min_score: Option<f64>) -> Asked<'a> {
    Asked {
        column: "embedding",
        to,
        limit,
        min_score,
        vectors: false,
    }
}

fn all(data: &TableData) -> Vec<(&Row, Value)> {
    data.rows.values().map(|r| (r, r.shown(&data.columns))).collect()
}

#[test]
fn a_vector_is_a_list_of_numbers_of_the_column_s_length() {
    let kept = coerce(ColumnType::Vector(Some(3)), &list(&[0.5, -1.0, 2.0])).unwrap();
    assert_eq!(kept.to_json(), "[0.5,-1,2]");
    // Text holding a list, as a CSV cell does.
    let from_text = coerce(ColumnType::Vector(None), &Value::text(" [0.25, 0.5] ")).unwrap();
    assert_eq!(from_text.to_json(), "[0.25,0.5]");
    let wrong = coerce(ColumnType::Vector(Some(3)), &list(&[0.5, 1.0])).unwrap_err();
    assert!(wrong.contains("a vector of 2 numbers, not 3"), "{wrong}");
    let not_numbers = coerce(
        ColumnType::Vector(None),
        &Value::from_json(&serde_json::json!([0.5, "high", 1])),
    )
    .unwrap_err();
    assert!(
        not_numbers.contains("number 2 of the vector") && not_numbers.contains("not a number"),
        "{not_numbers}"
    );
    let empty_item = coerce(
        ColumnType::Vector(None),
        &Value::from_json(&serde_json::json!([0.5, null])),
    )
    .unwrap_err();
    assert!(
        empty_item.contains("number 2") && empty_item.contains("empty"),
        "{empty_item}"
    );
    assert!(
        coerce(ColumnType::Vector(None), &list(&[]))
            .unwrap_err()
            .contains("empty list")
    );
    assert!(
        coerce(ColumnType::Vector(None), &Value::text("not a list"))
            .unwrap_err()
            .contains("not a vector")
    );
    assert!(
        coerce(
            ColumnType::Vector(None),
            &Value::from_json(&serde_json::json!({ "a": 1 }))
        )
        .unwrap_err()
        .contains("not a vector")
    );
    let long = list(&vec![0.1; usize::from(MAX_DIMENSIONS) + 1]);
    assert!(
        coerce(ColumnType::Vector(None), &long)
            .unwrap_err()
            .contains("at most 4096")
    );
    // Null, and empty text, is an empty cell, as in every column that is not text.
    assert!(
        coerce(ColumnType::Vector(Some(3)), &Value::Null)
            .unwrap()
            .is_null()
    );
    assert!(
        coerce(ColumnType::Vector(Some(3)), &Value::text("  "))
            .unwrap()
            .is_null()
    );
    let huge = Value::from_json(&serde_json::from_str::<serde_json::Value>("[1e39]").unwrap());
    assert!(
        coerce(ColumnType::Vector(None), &huge)
            .unwrap_err()
            .contains("too large")
    );
}

#[test]
fn a_number_of_more_than_nine_digits_is_kept_as_the_nearest_32_bit_float() {
    // As a model's service writes them: more digits than its 32-bit floats hold.
    let given = Value::from_json(
        &serde_json::from_str::<serde_json::Value>("[-0.006929283495992422, 0.123456789, 1e-40]").unwrap(),
    );
    let kept = coerce(ColumnType::Vector(None), &given).unwrap();
    assert_eq!(kept.to_json(), "[-0.0069292835,0.123456789,0]");
    // Kept again, it stays as it is.
    assert_eq!(
        coerce(ColumnType::Vector(None), &kept).unwrap().to_json(),
        kept.to_json()
    );
}

#[test]
fn a_column_that_says_no_length_holds_vectors_of_one_length() {
    let unset = ColumnType::Vector(None);
    let data = table(unset, &[None, Some(&[1.0, 0.0, 0.0])]);
    let put = |id: u64, v: &[f64]| Changes {
        put: vec![row(id, Some(v))],
        next_id: 4,
        ..Changes::default()
    };
    assert!(check_changes(&data, &put(3, &[0.0, 1.0, 0.0])).is_ok());
    let wrong = check_changes(&data, &put(3, &[0.0, 1.0])).unwrap_err();
    assert!(
        wrong.contains("row 3: embedding: a vector of 2 numbers, but the column's vectors have 3"),
        "{wrong}"
    );
    // The only vector changed to another length: no other row holds one, so the new length is the column's.
    assert!(check_changes(&data, &put(2, &[0.0, 1.0])).is_ok());
    // Deleted, it holds none: the next one sets the length.
    let after_delete = Changes {
        put: vec![row(3, Some(&[0.5; 5]))],
        delete: vec![2],
        next_id: 4,
    };
    assert!(check_changes(&data, &after_delete).is_ok());
    // Two rows written at once must agree with each other too.
    let empty = table(unset, &[]);
    let two = Changes {
        put: vec![row(1, Some(&[1.0, 2.0])), row(2, Some(&[1.0, 2.0, 3.0]))],
        next_id: 3,
        ..Changes::default()
    };
    assert!(check_changes(&empty, &two).unwrap_err().contains("row 2"));
    // A column that says its length checks each vector against it, whatever the others hold.
    let set = table(ColumnType::Vector(Some(3)), &[]);
    assert!(
        check_changes(&set, &put(1, &[1.0, 2.0]))
            .unwrap_err()
            .contains("not 3")
    );
}

#[test]
fn the_nearest_rows_come_first_with_their_scores_and_without_their_vectors() {
    let data = table(
        ColumnType::Vector(Some(2)),
        &[
            Some(&[1.0, 0.0]),  // 1: the same direction
            Some(&[0.0, 1.0]),  // 2: unrelated
            Some(&[-1.0, 0.0]), // 3: opposite
            Some(&[3.0, 3.0]),  // 4: half way
            None,               // 5: no vector yet
            Some(&[0.0, 0.0]),  // 6: points nowhere
        ],
    );
    let to = list(&[2.0, 0.0]);
    let found = nearest(&data, all(&data), ask(&to, 10, None)).unwrap();
    assert_eq!(ids(&found), ["1", "4", "2", "3"]);
    let scores: Vec<String> = found.iter().map(|r| field(r, SCORE).to_json()).collect();
    assert_eq!(scores, ["1", "0.7071", "0", "-1"]);
    assert!(field(&found[0], "embedding").is_null(), "the vector is left out");
    assert_eq!(field(&found[0], "text").to_json(), r#""note 1""#);
    // At most `limit`, each at least `min_score`.
    assert_eq!(
        ids(&nearest(&data, all(&data), ask(&to, 1, None)).unwrap()),
        ["1"]
    );
    assert_eq!(
        ids(&nearest(&data, all(&data), ask(&to, 10, Some(0.5))).unwrap()),
        ["1", "4"]
    );
    assert!(nearest(&data, all(&data), ask(&to, 10, Some(1.0))).unwrap().len() == 1);
    // Asked for, the vectors stay.
    let kept = Asked {
        vectors: true,
        ..ask(&to, 1, None)
    };
    assert_eq!(
        field(&nearest(&data, all(&data), kept).unwrap()[0], "embedding").to_json(),
        "[1,0]"
    );
}

#[test]
fn a_get_s_rows_leave_their_vectors_out_unless_asked_for() {
    let data = table(ColumnType::Vector(Some(2)), &[Some(&[1.0, 0.5])]);
    let shown = data.rows[&1].shown(&data.columns);
    let without = shown_with(&data, shown.clone(), false);
    assert!(field(&without, "embedding").is_null() && field(&without, "text").to_json() == r#""note 1""#);
    assert_eq!(
        field(&shown_with(&data, shown, true), "embedding").to_json(),
        "[1,0.5]"
    );
    // A table with no vector column gives its rows as they are.
    let plain = TableData {
        columns: vec![Column {
            name: "text".to_owned(),
            kind: ColumnType::Text,
        }],
        ..data.clone()
    };
    let shown = data.rows[&1].shown(&plain.columns);
    assert_eq!(
        shown_with(&plain, shown.clone(), false).to_json(),
        shown.to_json()
    );
}

#[test]
fn rows_as_near_as_each_other_keep_the_order_they_were_added_in() {
    let data = table(
        ColumnType::Vector(None),
        &[
            Some(&[0.0, 1.0]),
            Some(&[2.0, 0.0]),
            Some(&[1.0, 0.0]),
            Some(&[5.0, 0.0]),
        ],
    );
    // Three rows exactly as near (a score of 1 each), one unrelated.
    let to = list(&[1.0, 0.0]);
    let found = nearest(&data, all(&data), ask(&to, 10, None)).unwrap();
    assert_eq!(ids(&found), ["2", "3", "4", "1"]);
    let found = nearest(&data, all(&data), ask(&to, 2, None)).unwrap();
    assert_eq!(ids(&found), ["2", "3"]);
}

#[test]
fn nothing_to_search_finds_nothing_and_a_wrong_question_is_refused() {
    let to = list(&[1.0, 0.0]);
    let empty = table(ColumnType::Vector(Some(2)), &[]);
    assert!(
        nearest(&empty, all(&empty), ask(&to, 5, None))
            .unwrap()
            .is_empty()
    );
    // A filter that left no row.
    let data = table(ColumnType::Vector(Some(2)), &[Some(&[1.0, 0.0])]);
    assert!(nearest(&data, Vec::new(), ask(&to, 5, None)).unwrap().is_empty());
    // The vector asked with: of the column's length, of numbers, not of zeros.
    let short = list(&[1.0]);
    assert!(
        nearest(&data, all(&data), ask(&short, 5, None))
            .unwrap_err()
            .contains("nearest.to: a vector of 1 numbers, not 2")
    );
    let zeros = list(&[0.0, 0.0]);
    assert!(
        nearest(&data, all(&data), ask(&zeros, 5, None))
            .unwrap_err()
            .contains("points nowhere")
    );
    let text = Value::text("hello");
    assert!(
        nearest(&data, all(&data), ask(&text, 5, None))
            .unwrap_err()
            .contains("not a vector")
    );
    // A column that says no length: the vector asked with must be as long as those it holds.
    let unset = table(ColumnType::Vector(None), &[Some(&[1.0, 0.0, 0.0])]);
    let e = nearest(&unset, all(&unset), ask(&to, 5, None)).unwrap_err();
    assert!(
        e.contains("a vector of 2 numbers, but the vectors in embedding have 3"),
        "{e}"
    );
    // Only a vector column is searched.
    let mut texts = data.clone();
    texts.columns[1].kind = ColumnType::Json;
    assert!(
        nearest(&texts, all(&texts), ask(&to, 5, None))
            .unwrap_err()
            .contains("a json column, not a vector")
    );
    let missing = Asked {
        column: "nope",
        ..ask(&to, 5, None)
    };
    assert!(
        nearest(&data, all(&data), missing)
            .unwrap_err()
            .contains("has no column")
    );
    // A column called score would be hidden by the score: refused, saying so.
    let mut scored = data.clone();
    scored.columns.push(Column {
        name: "score".to_owned(),
        kind: ColumnType::Number,
    });
    assert!(
        nearest(&scored, all(&scored), ask(&to, 5, None))
            .unwrap_err()
            .contains("rename that column")
    );
    // A test run's stand-in takes any column, and has no rows.
    let stand_in = TableData::stand_in("notes");
    assert!(
        nearest(&stand_in, Vec::new(), ask(&to, 5, None))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_number_counts_as_long_as_it_is_written() {
    for text in [
        "0",
        "7",
        "-7",
        "12.5",
        "0.5",
        "-0.0069292835",
        "123456789",
        "0.000001",
        "1e-28",
        "-1000.25",
    ] {
        let n = Decimal::from_scientific(text)
            .or_else(|_| text.parse::<Decimal>())
            .unwrap();
        let value = Value::number(n);
        assert_eq!(super::super::number_length(&n), value.to_json().len(), "{text}");
    }
    // A row of 1,536 numbers counts about what it is kept as, not 30 bytes a number.
    let numbers: Vec<f64> = (0..1536).map(|i| (f64::from(i) - 768.0) / 9_999.0).collect();
    let kept = coerce(ColumnType::Vector(None), &list(&numbers)).unwrap();
    let mut values = Record::new();
    values.insert("embedding".to_owned(), kept.clone());
    let row = Row {
        id: 1,
        values: Arc::new(values),
        created: 0,
        updated: 0,
    };
    let json = kept.to_json().len();
    assert!(
        row.size() >= json && row.size() < json + 100,
        "{} for {json}",
        row.size()
    );
}
