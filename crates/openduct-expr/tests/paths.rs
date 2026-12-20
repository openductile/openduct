// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The field paths an expression reads (`Expression::paths`), for CEL and for formulas: nested fields and lists,
//! names an expression binds itself, keys taken from the data, and reads that only ask whether a field is there.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use openduct_expr::{compile, compile_formula};

/// Each path read, an optional one with `?` after it.
fn shown(paths: Vec<openduct_expr::PathRead>) -> Vec<String> {
    paths
        .into_iter()
        .map(|p| format!("{}{}", p.path, if p.optional { "?" } else { "" }))
        .collect()
}

fn cel(source: &str) -> Vec<String> {
    shown(
        compile("cel", source)
            .unwrap_or_else(|e| panic!("{source}: {e}"))
            .paths(),
    )
}

fn formula(source: &str) -> Vec<String> {
    shown(
        compile_formula(source)
            .unwrap_or_else(|e| panic!("{source}: {e}"))
            .paths(),
    )
}

#[test]
fn cel_reads_nested_fields_and_items_of_lists() {
    assert_eq!(cel("steps.bank.amount > 10"), ["steps.bank.amount"]);
    assert_eq!(
        cel("steps.bank.body.rows[0].amount"),
        ["steps.bank.body.rows[].amount"]
    );
    assert_eq!(cel("steps.bank.body.rows[0]"), ["steps.bank.body.rows"]);
    assert_eq!(cel("value.customer['e-mail']"), ["value.customer.e-mail"]);
    // The longest path is the read: one read, not one for each part.
    assert_eq!(cel("steps.a.b.c + steps.a.b.d"), ["steps.a.b.c", "steps.a.b.d"]);
}

#[test]
fn cel_follows_a_bound_name_to_where_it_comes_from() {
    assert_eq!(
        cel("value.lines.map(l, l.qty * l.price)"),
        ["value.lines", "value.lines[].price", "value.lines[].qty"]
    );
    assert_eq!(
        cel("steps.bank.rows.filter(r, r.amount > value.least).size()"),
        ["steps.bank.rows", "steps.bank.rows[].amount", "value.least"]
    );
    assert_eq!(
        cel("value.orders.all(o, o.lines.exists(l, l.sku == 'A'))"),
        [
            "value.orders",
            "value.orders[].lines",
            "value.orders[].lines[].sku"
        ]
    );
}

#[test]
fn cel_gives_the_path_up_to_a_key_taken_from_the_data() {
    assert_eq!(
        cel("steps.rates.body[value.currency]"),
        ["steps.rates.body", "value.currency"]
    );
    assert_eq!(
        cel("steps.rates.body[value.currency].rate"),
        ["steps.rates.body", "value.currency"]
    );
}

#[test]
fn cel_marks_a_read_that_only_asks_as_optional() {
    assert_eq!(cel("has(steps.bank.amount_eur)"), ["steps.bank.amount_eur?"]);
    assert_eq!(
        cel("type(steps.bank.amount) == string"),
        ["steps.bank.amount?", "string"]
    );
    assert_eq!(cel("steps.bank.note == null"), ["steps.bank.note?"]);
    assert_eq!(cel("null != steps.bank.note"), ["steps.bank.note?"]);
    // Asked for in one place and read outright in another: it is read.
    assert_eq!(
        cel("has(steps.bank.amount) ? steps.bank.amount : 0"),
        ["steps.bank.amount"]
    );
}

#[test]
fn formulas_read_the_same_paths() {
    assert_eq!(formula("steps.bank.amount > 10"), ["steps.bank.amount"]);
    assert_eq!(formula("customer.name"), ["customer.name"]);
    assert_eq!(
        formula("If(steps.bank.body.paid, steps.bank.body.total, 0)"),
        ["steps.bank.body.paid", "steps.bank.body.total"]
    );
    assert_eq!(formula("First(steps.found).id"), ["steps.found"]);
    assert_eq!(formula("Index(steps.bank.rows, 1).amount"), ["steps.bank.rows"]);
}

#[test]
fn a_formulas_list_functions_read_fields_of_the_items() {
    // A named item.
    assert_eq!(
        formula("ForAll(steps.bank.rows As row, row.amount)"),
        ["steps.bank.rows", "steps.bank.rows[].amount"]
    );
    // A row's field named directly is read from the row first; outside it only when the row has none.
    let read = formula("Sum(steps.bank.rows, amount)");
    assert!(read.contains(&"steps.bank.rows".to_owned()), "{read:?}");
    assert!(read.contains(&"steps.bank.rows[].amount".to_owned()), "{read:?}");
    let read = formula("Filter(value.lines, qty > 2)");
    assert!(read.contains(&"value.lines[].qty".to_owned()), "{read:?}");
}

#[test]
fn a_function_that_takes_a_field_reads_it() {
    assert_eq!(
        formula("Coalesce(steps.bank.amount, steps.bank.total)"),
        ["steps.bank.amount", "steps.bank.total"]
    );
    assert_eq!(formula("Upper(Trim(value.name))"), ["value.name"]);
    assert_eq!(cel("string(steps.bank.amount).size()"), ["steps.bank.amount"]);
}

#[test]
fn an_expression_with_no_reads_has_no_paths() {
    assert!(cel("1 + 2").is_empty());
    assert!(formula("\"steps.bank.amount\"").is_empty());
}
