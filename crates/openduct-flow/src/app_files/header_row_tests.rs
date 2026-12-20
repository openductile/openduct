// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Rows by column names: a record put in a header's order (names exactly, then ignoring case and spaces), what is
//! refused, a header made, a row found by its key - and what a definition may and may not say.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::definition::AppDef;
use super::header_row::header;

fn app(header_row: &str, inputs: &str) -> Result<AppDef, String> {
    AppDef::parse(
        &format!(
            r#"
app: rows
name: Rows
hosts: [rows.example.com]
base_url: https://rows.example.com
sign_in:
  - {{ id: rows, label: A key, fields: [{{ name: key, label: The key, secret: true }}] }}
actions:
  add:
    label: Add a row
    write: true
    method: POST
    path: /rows
    inputs: {inputs}
    header_row: {header_row}
"#
        ),
        "rows.yaml",
    )
}

const ROW: &str =
    "[{ name: row, label: The row, kind: record, required: true }, { name: key_column, label: Key }]";

/// What the read found for `row` (and `key_column`) given the rows read.
fn found(row: Json, key: Option<&str>, rows: Json) -> Result<Json, String> {
    let read = if key.is_some() {
        "{ read: { method: GET, path: /rows }, key: key_column, found: { method: PUT, path: /rows/1 } }"
    } else {
        "{ read: { method: GET, path: /rows } }"
    };
    let app = app(read, ROW).unwrap();
    let h = app.actions[0].1.header_row.as_ref().unwrap();
    let inputs = Value::from_json(&json!({ "row": row, "key_column": key }));
    let got = header(h, &inputs, &Value::from_json(&rows))?;
    Ok(serde_json::from_str(&got.to_json()).unwrap())
}

#[test]
fn a_record_is_put_in_the_header_order_and_a_column_it_does_not_name_is_null() {
    let got = found(
        json!({ "Email": "ada@example.com", "Name": "Ada", "Category": "partnership" }),
        None,
        json!([["Submitted", "Name", "Email", "Company", "Category"]]),
    )
    .unwrap();
    assert_eq!(
        got["cells"],
        json!([null, "Ada", "ada@example.com", null, "partnership"])
    );
    assert_eq!(got["made"], json!(false));
    assert_eq!(
        got["columns"],
        json!(["Submitted", "Name", "Email", "Company", "Category"])
    );
    assert!(got.get("row_number").is_none(), "{got}");
}

#[test]
fn a_name_matches_exactly_first_then_ignoring_case_and_spaces() {
    let rows = json!([["Email", "email ", "Name"]]);
    // Exactly: the second column, though the first matches ignoring case.
    let got = found(json!({ "email ": "a" }), None, rows.clone()).unwrap();
    assert_eq!(got["cells"], json!([null, "a", null]));
    // Not exactly: the first that matches ignoring case and spaces.
    let got = found(json!({ " EMAIL": "b", "name": "c" }), None, rows).unwrap();
    assert_eq!(got["cells"], json!(["b", null, "c"]));
}

#[test]
fn a_name_the_header_does_not_have_is_refused_with_the_columns_there_are() {
    let err = found(
        json!({ "Name": "Ada", "Compnay": "Example Ltd" }),
        None,
        json!([["Name", "Email", "Company"]]),
    )
    .unwrap_err();
    assert_eq!(
        err,
        "row names a column the header row does not have: \"Compnay\" (its columns: Name, Email, Company)"
    );
}

#[test]
fn two_names_for_one_column_are_refused() {
    let err = found(
        json!({ "Email": "a@example.com", "email": "b@example.com" }),
        None,
        json!([["Email"]]),
    )
    .unwrap_err();
    assert_eq!(
        err,
        "row names the column Email twice: as \"Email\" and as \"email\""
    );
}

#[test]
fn an_empty_sheet_gets_a_header_of_the_record_names_in_its_order() {
    for rows in [json!([]), json!(null), json!([["", " "]])] {
        let got = found(json!({ "Zeta": 1, "Alpha": 2 }), None, rows).unwrap();
        assert_eq!(got["made"], json!(true));
        assert_eq!(got["columns"], json!(["Zeta", "Alpha"]));
        assert_eq!(got["cells"], json!([1, 2]));
    }
}

#[test]
fn a_blank_header_cell_is_named_as_the_trigger_names_it() {
    let got = found(json!({ "column_2": "x" }), None, json!([["Name", "", "Email"]])).unwrap();
    assert_eq!(got["cells"], json!([null, "x", null]));
    assert_eq!(got["columns"], json!(["Name", "column_2", "Email"]));
}

#[test]
fn what_is_not_a_record_is_refused() {
    for row in [json!(null), json!(["a"]), json!({})] {
        assert!(found(row, None, json!([["A"]])).is_err());
    }
    assert!(found(json!({ "A": 1 }), None, json!("rows")).is_err());
}

#[test]
fn a_row_is_found_by_its_key_ignoring_case_and_spaces_the_first_of_several() {
    let rows = json!([
        ["Name", "Email"],
        ["Ada", "ada@example.com"],
        ["Bo", " BO@example.com"],
        [],
        ["Bo again", "bo@example.com"]
    ]);
    let got = found(
        json!({ "Email": "bo@example.com ", "Name": "Bo" }),
        Some("email"),
        rows.clone(),
    )
    .unwrap();
    assert_eq!(
        (got["row_number"].clone(), got["matches"].clone()),
        (json!(3), json!(2))
    );
    let none = found(json!({ "Email": "cy@example.com" }), Some("Email"), rows.clone()).unwrap();
    assert_eq!(
        (none["row_number"].clone(), none["matches"].clone()),
        (json!(null), json!(0))
    );
    // A key the header does not have; a record with no value for it; no key named.
    let err = found(json!({ "Email": "a" }), Some("Mail"), rows.clone()).unwrap_err();
    assert!(
        err.starts_with("key_column names a column the header row does not have: \"Mail\""),
        "{err}"
    );
    let err = found(json!({ "Name": "Ada" }), Some("Email"), rows.clone()).unwrap_err();
    assert_eq!(err, "row: has no value for Email, the column a row is found by");
    assert!(found(json!({ "Name": "Ada" }), Some(" "), rows).is_err());
}

#[test]
fn the_request_after_the_read_is_found_when_a_row_has_the_key() {
    let app = app(
        "{ read: { method: GET, path: /rows }, key: key_column, found: { method: PUT, path: /rows/1 } }",
        ROW,
    )
    .unwrap();
    let (_, action) = &app.actions[0];
    let h = action.header_row.as_ref().unwrap();
    let with = |row_number: Json| Value::from_json(&json!({ "header": { "row_number": row_number } }));
    assert_eq!(h.chosen(action, &with(json!(3))).method, "PUT");
    assert_eq!(h.chosen(action, &with(json!(null))).method, "POST");
    assert!(!h.read.write && h.found.as_ref().unwrap().write);
}

#[test]
fn a_definition_says_what_it_reads_and_where_the_record_is() {
    let refused = |header_row: &str, inputs: &str| app(header_row, inputs).unwrap_err();
    let read = "{ read: { method: GET, path: /rows } }";
    assert!(
        refused(read, "[{ name: row, label: Row }]")
            .contains("header_row.record: row is an input of kind record")
    );
    assert!(
        refused(read, "[{ name: data, label: Row, kind: record }]")
            .contains("header_row.record: row is an input of kind record")
    );
    assert!(
        app(
            "{ read: { method: GET, path: /rows }, record: data }",
            "[{ name: data, label: Row, kind: record }]"
        )
        .is_ok()
    );
    assert!(
        refused(
            read,
            "[{ name: row, label: Row, kind: record }, { name: header, label: Header }]"
        )
        .contains("no input is called header")
    );
    assert!(
        refused(
            "{ read: { method: GET, path: /rows }, found: { method: PUT, path: /rows/1 } }",
            ROW
        )
        .contains("found: sent when a row has the key, so it needs key")
    );
    assert!(
        refused("{ read: { method: GET, path: /rows }, key: nothing }", ROW)
            .contains("key: nothing is an input")
    );
    assert!(refused("{ read: { method: GET, path: /rows, label: x } }", ROW).contains("read.label"));
    assert!(refused("{ read: { method: GET, path: /rows }, other: 1 }", ROW).contains("unknown field"));
}
