// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Tables shaped by their columns, dates read and written by a layout, records in the order written, names in
//! quotes and numbers nobody chose - each through a whole formula, in every situation: blanks, edges, other
//! alphabets, and what is refused and why.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use openduct_expr::{Env, Value, compile, compile_formula};

fn input() -> Value {
    Value::parse_json(
        r##"{ "placed": "2026-09-14T15:42:10Z", "nothing": null, "cost-center": "CC-200", "état": "prêt",
             "customer": { "name": "Grace", "id": 7, "x-tier": "gold" },
             "lines": [ { "sku": "TOTE", "qty": 2, "price": 19.5 }, { "sku": "MUG", "qty": 1, "price": 12 } ],
             "mixed": [ { "sku": "A", "qty": 1 }, "loose", null, 7 ],
             "rates": [ { "state": "CA", "rate": 0.0725 }, { "state": "NY", "rate": 0.04 }, null ],
             "state": "TX", "rate": 99 }"##,
    )
    .unwrap()
}

fn run(formula: &str) -> Result<Value, String> {
    compile_formula(formula)?.evaluate(&Env::of(&input()))
}

/// Each formula gives the JSON beside it, written as it comes out: a record's fields in their order.
fn gives(cases: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (formula, want) in cases {
        let want = Value::parse_json(want).unwrap().to_json();
        match run(formula) {
            Ok(v) if v.to_json() == want => {}
            other => wrong.push(format!("{formula}\n    want: {want}\n    got:  {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn refuses(cases: &[(&str, &str)]) {
    for (formula, says) in cases {
        let refused = run(formula).expect_err(formula);
        assert!(refused.contains(says), "{formula}: {refused}");
    }
}

#[test]
fn columns_are_added_from_each_row() {
    gives(&[
        (
            r##"ForAll(AddColumns(lines, "total", qty * price), sku & " " & Text(total))"##,
            r##"["TOTE 39", "MUG 12"]"##,
        ),
        // A column added earlier is in reach of the next; a column of a name the row has takes its place.
        (
            r##"ForAll(AddColumns(lines, "total", qty * price, "taxed", Round(total * 1.1, 2), "qty", 0), [total, taxed, qty])"##,
            r##"[[39, 42.9, 0], [12, 13.2, 0]]"##,
        ),
        // The new column comes last.
        (
            r##"ColumnNames(AddColumns(ShowColumns(lines, "sku"), "b", 1, "a", 2))"##,
            r##"["sku", "b", "a"]"##,
        ),
        // The row itself, a name outside the row, and a name worked out.
        (
            r##"ForAll(AddColumns(lines, "all", CountRows(ColumnNames(ThisRecord)), "from", state), [all, from])"##,
            r##"[[3, "TX"], [3, "TX"]]"##,
        ),
        (
            r##"ForAll(AddColumns(lines, Lower("UP") & "per", Upper(sku)), upper)"##,
            r##"["TOTE", "MUG"]"##,
        ),
        // Rows that are not records are left as they are; no rows give none; no table is blank.
        (
            r##"AddColumns(mixed, "double", qty * 2)"##,
            r##"[{"sku": "A", "qty": 1, "double": 2}, "loose", null, 7]"##,
        ),
        (r##"AddColumns([], "x", 1)"##, "[]"),
        (r##"AddColumns(nothing, "x", 1)"##, "null"),
        (r##"AddColumns(customer.none, "x", 1)"##, "null"),
        // Inside another list function, each with its own row.
        (
            r##"ForAll(rates As r, CountRows(AddColumns(lines, "taxed", price * (1 + r.rate))))"##,
            "[2, 2, 2]",
        ),
        (r##"Sum(AddColumns(lines, "total", qty * price), total)"##, "51"),
        // Two lists gone through around it: the table's own pass is the third, however many columns are added.
        (
            r##"ForAll(rates As r, ForAll(lines As l, CountRows(AddColumns(lines, "a", 1, "b", a + 1, "c", b + 1))))"##,
            "[[2, 2], [2, 2], [2, 2]]",
        ),
    ]);
    refuses(&[
        (r##"AddColumns(lines)"##, "a column's name and its value"),
        (r##"AddColumns(lines, "total")"##, "a column's name and its value"),
        (
            r##"AddColumns(lines, "a", 1, "b")"##,
            "a column's name and its value",
        ),
        (r##"AddColumns("text", "a", 1)"##, "is not a table"),
        (r##"AddColumns(customer, "a", 1)"##, "is not a table"),
        (r##"AddColumns(lines, nothing, 1)"##, "is not a column's name"),
        (r##"AddColumns(lines, "", 1)"##, "is not a column's name"),
        (r##"AddColumns(lines, "bad", qty / 0)"##, "divided by zero"),
        (
            r##"AddColumns(lines, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1, "a", 1)"##,
            "at most 32 columns at once",
        ),
    ]);
}

#[test]
fn columns_are_renamed_kept_dropped_and_read() {
    gives(&[
        (
            r##"RenameColumns(ShowColumns(lines, "sku", "qty"), "qty", "quantity")"##,
            r##"[{"sku": "TOTE", "quantity": 2}, {"sku": "MUG", "quantity": 1}]"##,
        ),
        (
            r##"ShowColumns(lines, ["price", "sku"], "none")"##,
            r##"[{"price": 19.5, "sku": "TOTE"}, {"price": 12, "sku": "MUG"}]"##,
        ),
        (
            r##"DropColumns(lines, "price", "qty")"##,
            r##"[{"sku": "TOTE"}, {"sku": "MUG"}]"##,
        ),
        (
            r##"DropColumns(mixed, "qty")"##,
            r##"[{"sku": "A"}, "loose", null, 7]"##,
        ),
        (r##"ShowColumns(nothing, "sku")"##, "null"),
        (r##"Column(customer, "na" & "me")"##, r##""Grace""##),
        (r##"Column(customer, "x-tier")"##, r##""gold""##),
        (r##"Column(customer, "none")"##, "null"),
        (r##"Column(customer, nothing)"##, "null"),
        (r##"Column("id", "id")"##, "null"),
        (r##"Column(nothing, "id")"##, "null"),
        // The names of a message's own record are in the order they arrived in.
        (r##"ColumnNames(customer)"##, r##"["name", "id", "x-tier"]"##),
        (
            r##"ColumnNames({ zeta: 1, alpha: 2 })"##,
            r##"["zeta", "alpha"]"##,
        ),
        (r##"ColumnNames(lines)"##, r##"["sku", "qty", "price"]"##),
        (r##"ColumnNames([])"##, "[]"),
        (r##"ColumnNames(nothing)"##, "null"),
        (
            r##"ForAll(Filter(["id", "none", "name"], IsBlank(Column(customer, Value))), Value)"##,
            r##"["none"]"##,
        ),
        (
            r##"ForAll(ColumnNames(customer), Value & "=" & Text(Column(customer, Value)))"##,
            r##"["name=Grace", "id=7", "x-tier=gold"]"##,
        ),
    ]);
    refuses(&[
        (r##"RenameColumns(lines, "qty")"##, "takes 3 to 64 values"),
        (r##"RenameColumns(lines, "qty", "n", "price")"##, "its new name"),
        (r##"ShowColumns(lines)"##, "takes 2 to 64 values"),
        (r##"ShowColumns(7, "a")"##, "is not a table"),
        (r##"DropColumns(lines, nothing)"##, "is not a column's name"),
        (r##"Column(customer)"##, "takes 2 value(s)"),
    ]);
}

#[test]
fn lookup_gives_the_row_or_a_value_worked_out_for_it() {
    gives(&[
        (r##"Lookup(rates, state = "NY", rate)"##, "0.04"),
        (r##"Lookup(rates, state = "NY").rate"##, "0.04"),
        (r##"Lookup(rates As r, r.state = "CA", r.rate * 100)"##, "7.25"),
        // The row's own fields first, then the names outside it.
        (
            r##"Lookup(lines, sku = "MUG", sku & "/" & state & "/" & Text(rate))"##,
            r##""MUG/TX/99""##,
        ),
        (r##"Lookup(lines, sku = "MUG", ThisRecord.qty)"##, "1"),
        // The first row only, and nothing worked out when none is found.
        (r##"Lookup(lines, qty > 0, sku)"##, r##""TOTE""##),
        (r##"Lookup(lines, sku = "none", qty / 0)"##, "null"),
        (r##"Lookup(nothing, sku = "none", 1)"##, "null"),
        (r##"Lookup([], true, 1)"##, "null"),
        (r##"Lookup(lines, sku = "MUG", nothing)"##, "null"),
    ]);
    refuses(&[
        (r##"Lookup(lines)"##, "takes 2 to 3 values"),
        (r##"Lookup(lines, sku = "MUG", price, 4)"##, "takes 2 to 3 values"),
        (r##"Lookup(lines, sku = "MUG", qty / 0)"##, "divided by zero"),
    ]);
}

#[test]
fn a_record_written_keeps_the_order_written() {
    gives(&[
        (
            r##"JSON({ sku: "MUG", qty: 1 })"##,
            r##""{\"sku\":\"MUG\",\"qty\":1}""##,
        ),
        (
            r##"{ zeta: 1, alpha: { mid: 2, beta: [{ b: 1, a: 2 }] } }"##,
            r##"{"zeta": 1, "alpha": {"mid": 2, "beta": [{"b": 1, "a": 2}]}}"##,
        ),
        (r##"JSON({})"##, r##""{}""##),
        (
            r##"JSON({ "b c": 1, 'a-d': 2, é: 3 })"##,
            r##""{\"b c\":1,\"a-d\":2,\"é\":3}""##,
        ),
        // A name written twice: its first place, its last value.
        (r##"JSON({ b: 1, a: 2, b: 3 })"##, r##""{\"b\":3,\"a\":2}""##),
        (
            r##"ToXML({ order: { id: customer.id, city: "Austin", '@at': "x" } })"##,
            r##""<?xml version=\"1.0\" encoding=\"UTF-8\"?><order at=\"x\"><id>7</id><city>Austin</city></order>""##,
        ),
        // Through the functions that pass a record on, and the names it is gone through by.
        (
            r##"JSON(With({ r: { z: 1, a: 2 } }, Patch(r, { m: 3 })))"##,
            r##""{\"z\":1,\"a\":2,\"m\":3}""##,
        ),
        (r##"JSON(If(true, { z: 1, a: 2 }))"##, r##""{\"z\":1,\"a\":2}""##),
        (
            r##"JSON(ForAll(lines, { s: sku, q: qty }))"##,
            r##""[{\"s\":\"TOTE\",\"q\":2},{\"s\":\"MUG\",\"q\":1}]""##,
        ),
        (
            r##"ForAll({ zeta: 1, alpha: 2 }, Value)"##,
            r##"["zeta", "alpha"]"##,
        ),
        (
            r##"keys(merge({ z: 1 }, { a: 2 }, { z: 3 }))"##,
            r##"["z", "a"]"##,
        ),
        (r##"values({ z: 1, a: 2 })"##, "[1, 2]"),
        (r##"{ z: 1, a: 2 } = { a: 2, z: 1 }"##, "true"),
        (r##"CountRows(ColumnNames({ z: 1, a: 2 }))"##, "2"),
        (r##"IsMissing({ z: 1 }.a)"##, "true"),
        (r##""z" in { z: 1, a: 2 }"##, "true"),
        (r##"Len(JSON(ParseJSON("{""z"": 1, ""a"": 2}")))"##, "13"),
        // What the message itself holds keeps the order its fields arrived in.
        (
            r##"JSON(customer)"##,
            r##""{\"name\":\"Grace\",\"id\":7,\"x-tier\":\"gold\"}""##,
        ),
        (
            r##"JSON({ who: customer })"##,
            r##""{\"who\":{\"name\":\"Grace\",\"id\":7,\"x-tier\":\"gold\"}}""##,
        ),
    ]);
}

#[test]
fn an_expression_still_has_its_records_in_name_order() {
    let made = compile("cel", "{'zeta': 1, 'alpha': {'mid': 2, 'beta': 3}}")
        .unwrap()
        .evaluate(&Env::of(&input()))
        .unwrap();
    assert_eq!(made.to_json(), r##"{"alpha":{"beta":3,"mid":2},"zeta":1}"##);
    // One after a formula, on the same thread: the formula's order does not stay behind.
    run("{ z: 1, a: 2 }").unwrap();
    let after = compile("cel", "{'z': 1, 'a': 2}")
        .unwrap()
        .evaluate(&Env::of(&input()))
        .unwrap();
    assert_eq!(after.to_json(), r##"{"a":2,"z":1}"##);
    // The key a formula's order is carried under is a field like any other to an expression.
    let odd = compile("cel", "{18446744073709551615u: ['b'], 'b': 1}")
        .unwrap()
        .evaluate(&Env::of(&input()))
        .unwrap();
    assert_eq!(odd.to_json(), r##"{"18446744073709551615":["b"],"b":1}"##);
}

#[test]
fn names_in_quotes_are_read_from_the_message_and_from_a_row() {
    gives(&[
        (r##"'cost-center'"##, r##""CC-200""##),
        (
            r##"'cost-center' & "/" & customer.'x-tier'"##,
            r##""CC-200/gold""##,
        ),
        (r##"'état'"##, r##""prêt""##),
        (r##"état"##, r##""prêt""##),
        (r##"'no such-name'"##, "null"),
        (r##"IsMissing('cost-center')"##, "false"),
        (r##"IsMissing('no-such')"##, "true"),
        (r##"IsBlank('true')"##, "true"),
        // In a row: the row's field first, then the message's.
        (
            r##"ForAll(ParseXML("<r><i no=""1""/><i no=""2""/></r>").r.i, Value('@no') * 2)"##,
            "[2, 4]",
        ),
        (
            r##"ForAll(lines, 'cost-center' & ":" & sku)"##,
            r##"["CC-200:TOTE", "CC-200:MUG"]"##,
        ),
        (
            r##"ForAll([{ 'cost-center': "own" }], 'cost-center')"##,
            r##"["own"]"##,
        ),
        (r##"With({ 'a-b': 2 }, 'a-b' * 3)"##, "6"),
        (r##"Lookup([{ 'a-b': 2, c: 5 }], 'a-b' = 2, c)"##, "5"),
    ]);
    refuses(&[(r##"'unclosed"##, "no closing quote")]);
}

#[test]
fn text_writes_dates_by_letters_zones_and_languages() {
    gives(&[
        (
            r##"Text(DateTimeValue(placed), "MMM d, yyyy h:mm a")"##,
            r##""Sep 14, 2026 3:42 PM""##,
        ),
        (
            r##"Text(Date(2026, 12, 31), "EEEE, MMMM d")"##,
            r##""Thursday, December 31""##,
        ),
        (
            r##"Text(Date(2028, 2, 29), "EEE d 'a' MMM")"##,
            r##""Tue 29 a Feb""##,
        ),
        (
            r##"Text(DateTime(2026, 1, 1, 0, 5), "h:mm a")"##,
            r##""12:05 AM""##,
        ),
        (r##"Text(DateTime(2026, 1, 1, 12, 5), "hh a")"##, r##""12 PM""##),
        // `h` is the hour of a 12-hour clock, with or without AM or PM beside it; `H` the hour of the day.
        (r##"Text(DateTimeValue(placed), "hh:mm")"##, r##""03:42""##),
        (
            r##"Text(DateTimeValue(placed), "h:mm / H:mm / HH")"##,
            r##""3:42 / 15:42 / 15""##,
        ),
        (r##"Text(DateTime(2026, 1, 1, 0, 5), "hh:mm")"##, r##""12:05""##),
        (
            r##"Text(DateTime(2026, 1, 1, 7, 5), "h.mm / HH.mm")"##,
            r##""7.05 / 07.05""##,
        ),
        (
            r##"Text(DateTimeValue(placed), "yyyy-MM-dd HH:mm", { timeZone: "America/New_York" })"##,
            r##""2026-09-14 11:42""##,
        ),
        // A day earlier in one zone, a day later in another; a zone a quarter past the hour.
        (
            r##"Text(DateTime(2026, 9, 14, 2), "EEE d HH:mm", { timeZone: "America/Los_Angeles" })"##,
            r##""Sun 13 19:00""##,
        ),
        (
            r##"Text(DateTime(2026, 9, 14, 23), "EEE d HH:mm", { timeZone: "Asia/Kathmandu" })"##,
            r##""Tue 15 04:45""##,
        ),
        // Clocks go forward in New York on 2026-03-08 and back on 2026-11-01.
        (
            r##"Text(DateTime(2026, 3, 8, 6, 59), "HH:mm", { timeZone: "America/New_York" })"##,
            r##""01:59""##,
        ),
        (
            r##"Text(DateTime(2026, 3, 8, 7, 0), "HH:mm", { timeZone: "America/New_York" })"##,
            r##""03:00""##,
        ),
        (
            r##"Text(DateTime(2026, 11, 1, 5, 30), "HH:mm", { timeZone: "America/New_York" })"##,
            r##""01:30""##,
        ),
        (
            r##"Text(DateTime(2026, 11, 1, 6, 30), "HH:mm", { timeZone: "America/New_York" })"##,
            r##""01:30""##,
        ),
        (
            r##"Text(placed, "HH:mm", { timeZone: "Asia/Tokyo" })"##,
            r##""00:42""##,
        ),
        (r##"Text(DateTimeValue(placed), "HH:mm", {})"##, r##""15:42""##),
        (
            r##"Text(DateTimeValue(placed), "HH:mm", nothing)"##,
            r##""15:42""##,
        ),
        (r##"Text(1234.5, "#,##0.00", "de-DE")"##, r##""1.234,50""##),
        (
            r##"Text(-1234567.891, "#,##0.0", "pt_BR")"##,
            r##""-1.234.567,9""##,
        ),
        (
            r##"Text(1234.5, "$#,##0.00", { locale: "nl-NL" })"##,
            r##""$1.234,50""##,
        ),
        (r##"Text(1234.5, "#,##0.00", "en-US")"##, r##""1,234.50""##),
        (r##"Text(1234.5, "#,##0.00", "xx")"##, r##""1,234.50""##),
        (r##"Text("1234.5", "0.0", "de")"##, r##""1234,5""##),
        (r##"Text(nothing, "0.0", "de-DE")"##, "null"),
        (r##"Text(0.5, "0%", "de-DE")"##, r##""50%""##),
        (r##"Text(1234.5)"##, r##""1234.5""##),
    ]);
    refuses(&[
        (
            r##"Text(placed, "HH:mm", { timeZone: "Mars/Olympus" })"##,
            "is not a time zone",
        ),
        (r##"Text(1, "0", 7)"##, "is not a language"),
        (r##"Text(1, "0", "de", 4)"##, "takes 1 to 3 values"),
    ]);
}

#[test]
fn dates_are_read_by_a_layout_and_made_of_parts() {
    gives(&[
        (
            r##"Text(DateValue("09/14/2026", "MM/dd/yyyy"), "yyyy-MM-dd")"##,
            r##""2026-09-14""##,
        ),
        (
            r##"Text(DateValue(Mid("0001042HART 20260914", 13, 8), "yyyyMMdd"), "yyyy-MM-dd")"##,
            r##""2026-09-14""##,
        ),
        // A number is read by its digits; the time of day is left out of a date and kept in a date and time.
        (
            r##"DateValue(20260914, "yyyyMMdd")"##,
            r##""2026-09-14T00:00:00Z""##,
        ),
        (
            r##"DateValue("14.09.2026 15:42", "dd.MM.yyyy HH:mm")"##,
            r##""2026-09-14T00:00:00Z""##,
        ),
        (
            r##"DateTimeValue("14.09.2026 15:42", "dd.MM.yyyy HH:mm")"##,
            r##""2026-09-14T15:42:00Z""##,
        ),
        (
            r##"DateTimeValue("Sep 14, 2026 3:42 pm", "MMM d, yyyy h:mm a")"##,
            r##""2026-09-14T15:42:00Z""##,
        ),
        (
            r##"DateValue("29/02/2028", "dd/MM/yyyy")"##,
            r##""2028-02-29T00:00:00Z""##,
        ),
        (r##"DateValue(nothing, "yyyy")"##, "null"),
        (r##"DateValue("  ", "yyyy")"##, "null"),
        // A time already is one; no layout, or a blank one, reads as it always did.
        (
            r##"DateValue(DateTimeValue(placed), "dd/MM")"##,
            r##""2026-09-14T00:00:00Z""##,
        ),
        (
            r##"DateValue("2026-09-14", nothing)"##,
            r##""2026-09-14T00:00:00Z""##,
        ),
        (r##"DateValue("09/14/2026")"##, r##""2026-09-14T00:00:00Z""##),
        (
            r##"DateTime(2026, 9, 14, 8, 0, 0)"##,
            r##""2026-09-14T08:00:00Z""##,
        ),
        (r##"DateTime(2026, 9, 14)"##, r##""2026-09-14T00:00:00Z""##),
        (
            r##"DateTime("2026", "9", "14", "8")"##,
            r##""2026-09-14T08:00:00Z""##,
        ),
        (r##"DateTime(2026, 9, nothing)"##, "null"),
        (
            r##"DateDiff(DateTime(2026, 9, 14, 8), DateTimeValue(placed), "hours")"##,
            "7",
        ),
        (r##"Time(17, 30)"##, r##""17:30:00.000""##),
        (r##"Time(0, 0, 0, 0)"##, r##""00:00:00.000""##),
        (r##"Time(23, 59, 59, 999)"##, r##""23:59:59.999""##),
        (r##"Time(9, 5, nothing)"##, r##""09:05:00.000""##),
        (r##"Time(nothing, 5)"##, "null"),
        (r##"TimeValue("3:42 PM")"##, r##""15:42:00.000""##),
        (r##"TimeValue("15:42:10.25")"##, r##""15:42:10.250""##),
        (
            r##"TimeValue(Time(15, 42, 10, 7)) = Time(15, 42, 10, 7)"##,
            "true",
        ),
        (r##"TimeValue(DateTimeValue(placed))"##, r##""15:42:10.000""##),
    ]);
    refuses(&[
        (
            r##"DateValue("14/09/2026", "MM/dd/yyyy")"##,
            r##""14/09/2026" is not a date written as MM/dd/yyyy"##,
        ),
        (
            r##"DateValue("29/02/2026", "dd/MM/yyyy")"##,
            "is not a date written as",
        ),
        (
            r##"DateValue("2026-09-14", "yyyy/MM/dd")"##,
            "is not a date written as",
        ),
        (
            r##"DateValue("2026", "yyyy QQ")"##,
            "Q is not a letter of a date's layout",
        ),
        (r##"DateValue(true, "yyyy")"##, "is not a date"),
        (r##"DateValue("2026", "yyyy", "x")"##, "takes 1 to 2 values"),
        (r##"DateTime(2026, 9)"##, "takes 3 to 6 values"),
        // A date or a time there is none of is refused, and the part named: nothing carries over.
        (r##"DateTime(2026, 13, 1)"##, "month 13: a month is 1 to 12"),
        (
            r##"DateTime(2026, 2, 30)"##,
            "day 30: February 2026 has days 1 to 28",
        ),
        (
            r##"DateTime(2026, 9, 0)"##,
            "day 0: September 2026 has days 1 to 30",
        ),
        (r##"DateTime(2026, 9, 14, 24)"##, "hour 24: an hour is 0 to 23"),
        (
            r##"DateTime(2026, 9, 14, 8, 60)"##,
            "minute 60: a minute is 0 to 59",
        ),
        (
            r##"DateTime(2026, 9, 14, 8, 0, 60)"##,
            "second 60: a second is 0 to 59",
        ),
        (r##"DateTime(999999999, 1, 1)"##, "no date can be made in it"),
        (r##"DateTime(2026, 1, 99999999999999)"##, "has days 1 to 31"),
        (r##"Date(2026, 2, 30)"##, "there is no date 2026-2-30"),
        (r##"Date(2026, 13, 1)"##, "there is no date"),
        (
            r##"DateValue("30/02/2026", "dd/MM/yyyy")"##,
            "day 30: February 2026 has days 1 to 28",
        ),
        (
            r##"DateTimeValue("2026-09-14 24:00", "yyyy-MM-dd HH:mm")"##,
            "hour 24: an hour is 0 to 23",
        ),
        (
            r##"DateTimeValue("15:42", "h:mm")"##,
            "on a 12-hour clock an hour is 1 to 12",
        ),
        (r##"DateValue("2026-02-30")"##, "is not a date"),
        (r##"DateTime(2026, "Sep", 1)"##, "is not a number"),
        (r##"Time(24, 0)"##, "there is no time"),
        (r##"Time(1, 2, 3, 1000)"##, "there is no time"),
        (r##"Time(1, 2, 3, 4, 5)"##, "takes 2 to 4 values"),
        (r##"TimeValue("15:42:10.2500")"##, "TimeValue reads a time"),
        (r##"TimeValue("15:42:10.x")"##, "TimeValue reads a time"),
    ]);
}

#[test]
fn numbers_nobody_chose_are_in_their_range() {
    for _ in 0..50 {
        assert_eq!(
            run("And(RandBetween(1, 100) >= 1, RandBetween(1, 100) <= 100, Rand() >= 0, Rand() < 1)")
                .unwrap()
                .to_json(),
            "true"
        );
        assert_eq!(run("RandBetween(-3, -3)").unwrap().to_json(), "-3");
        assert_eq!(
            run("Int(RandBetween(0, 1)) = RandBetween(5, 5) - 5 or true")
                .unwrap()
                .to_json(),
            "true"
        );
    }
    gives(&[
        (r##"RandBetween(nothing, 5)"##, "null"),
        (r##"RandBetween("2", "2")"##, "2"),
    ]);
    refuses(&[
        (r##"RandBetween(5, 1)"##, "1 is below 5"),
        (r##"RandBetween("a", 1)"##, "is not a number"),
        (r##"RandBetween(1)"##, "takes 2 value(s)"),
        (r##"Rand(1)"##, "takes 0 value(s)"),
    ]);
}

#[test]
fn a_large_table_is_shaped_within_the_time_a_formula_has() {
    // 500 rows of 10 columns: each function goes through the table once.
    let rows: Vec<String> = (0..500)
        .map(|i| {
            let fields: Vec<String> = (0..10).map(|c| format!("\"c{c}\": {}", i * c)).collect();
            format!("{{{}}}", fields.join(","))
        })
        .collect();
    let message = Value::parse_json(&format!("{{\"rows\": [{}]}}", rows.join(","))).unwrap();
    for formula in [
        r##"CountRows(AddColumns(rows, "sum", c1 + c2))"##,
        r##"CountRows(DropColumns(RenameColumns(ShowColumns(rows, "c1", "c2", "c3"), "c1", "one"), "c3"))"##,
        r##"Lookup(rows, c1 = 499, c9)"##,
    ] {
        let compiled = compile_formula(formula).unwrap();
        let started = std::time::Instant::now();
        let answer = compiled
            .evaluate(&Env::of(&message))
            .unwrap_or_else(|e| panic!("{formula}: {e}"));
        assert!(
            started.elapsed() < openduct_expr::cel::TIME_LIMIT,
            "{formula} took {:?}",
            started.elapsed()
        );
        assert!(
            matches!(answer.to_json().as_str(), "500" | "4491"),
            "{formula}: {answer:?}"
        );
    }
    // More rows than a list may hold are refused, not made.
    let wide = compile_formula(r##"AddColumns(Sequence(100000) + Sequence(1), "x", 1)"##).unwrap();
    assert!(wide.evaluate(&Env::of(&message)).is_err());
}

#[test]
fn what_arrives_keeps_the_order_it_arrived_in() {
    // Names that read as numbers are not moved, nor are capitals or other alphabets: plain arrival order.
    let arrived = r#"{"zeta": 1, "10": "ten", "2": "two", "Alpha": {"m": 1, "b": [{"y": 1, "x": 2}]}, "étage": 3, "-1": 0}"#;
    let message = Value::parse_json(&format!(r#"{{"order": {arrived}, "rows": [{arrived}]}}"#)).unwrap();
    let run = |formula: &str| {
        compile_formula(formula)
            .unwrap()
            .evaluate(&Env::of(&message))
            .unwrap()
    };
    let compact = Value::parse_json(arrived).unwrap().to_json();
    assert_eq!(run("JSON(order)").to_text(), compact);
    assert_eq!(run("to_json(value.order)").to_text(), compact);
    assert_eq!(run("order").to_json(), compact);
    assert_eq!(run("First(rows)").to_json(), compact);
    assert_eq!(run("If(true, order)").to_json(), compact);
    assert_eq!(run("ParseJSON(JSON(order))").to_json(), compact);
    let names = r#"["zeta","10","2","Alpha","étage","-1"]"#;
    for formula in [
        "keys(order)",
        "ColumnNames(order)",
        "ColumnNames(rows)",
        "ForAll(order, Value)",
    ] {
        assert_eq!(run(formula).to_json(), names, "{formula}");
    }
    assert_eq!(run("values(order.Alpha)").to_json(), r#"[1,[{"y":1,"x":2}]]"#);
    assert_eq!(
        run("ToXML({ o: order.Alpha.b[0] })").to_text(),
        r#"<?xml version="1.0" encoding="UTF-8"?><o><y>1</y><x>2</x></o>"#
    );
    // Shaped, a record keeps the places of the fields it had; what is added comes last.
    assert_eq!(
        run(r#"keys(Patch(order.Alpha, { z: 0, m: 9 }))"#).to_json(),
        r#"["m","b","z"]"#
    );
    assert_eq!(
        run(r#"keys(merge({ first: 1 }, order.Alpha))"#).to_json(),
        r#"["first","m","b"]"#
    );
    assert_eq!(
        run(r#"keys(omit(order, "10", "Alpha"))"#).to_json(),
        r#"["zeta","2","étage","-1"]"#
    );
    assert_eq!(
        run(r#"ColumnNames(AddColumns(RenameColumns(rows, "2", "two"), "last", 1))"#).to_json(),
        r#"["zeta","10","two","Alpha","étage","-1","last"]"#
    );
    // Two records of the same fields in another order are still equal.
    assert_eq!(run(r#"order.Alpha.b[0] = { x: 2, y: 1 }"#).to_json(), "true");
    // An expression goes through a record in the order of its names, as it always did.
    let expression = compile("cel", "order.map(k, k)")
        .unwrap()
        .evaluate(&Env::of(&message))
        .unwrap();
    assert_eq!(expression.to_json(), r#"["-1","10","2","Alpha","zeta","étage"]"#);
}

#[test]
fn a_name_that_arrives_twice_keeps_its_first_place_and_its_last_value() {
    let message =
        Value::parse_json(r#"{"a": 1, "b": 2, "a": 3, "c": {"x": 1, "x": {"deep": true}}}"#).unwrap();
    let run = |formula: &str| {
        compile_formula(formula)
            .unwrap()
            .evaluate(&Env::of(&message))
            .unwrap()
    };
    assert_eq!(
        run("JSON(value)").to_text(),
        r#"{"a":3,"b":2,"c":{"x":{"deep":true}}}"#
    );
    assert_eq!(run("a").to_json(), "3");
    assert_eq!(
        run(r#"ParseJSON("{""k"": 1, ""j"": 2, ""k"": 9}")"#).to_json(),
        r#"{"k":9,"j":2}"#
    );
}

#[test]
fn a_canonical_text_does_not_depend_on_the_order_of_arrival() {
    let one = Value::parse_json(r#"{"id": 7, "total": 12.50, "lines": [{"sku": "A", "qty": 1}], "at": "x"}"#)
        .unwrap();
    let other =
        Value::parse_json(r#"{"at": "x", "lines": [{"qty": 1.0, "sku": "A"}], "total": 12.5, "id": 7}"#)
            .unwrap();
    let run = |formula: &str, on: &Value| {
        compile_formula(formula)
            .unwrap()
            .evaluate(&Env::of(on))
            .unwrap()
            .to_text()
    };
    let text = r#"{"at":"x","id":7,"lines":[{"qty":1,"sku":"A"}],"total":12.5}"#;
    for name in [
        "CanonicalJSON(value)",
        "canonical_json(value)",
        "CANONICALJSON(value)",
    ] {
        assert_eq!(run(name, &one), text, "{name}");
        assert_eq!(run(name, &other), text, "{name}");
    }
    // The digest of it is one key for both; the digest of the text as it arrived is two.
    assert_eq!(
        run("sha256(canonical_json(value))", &one),
        run("sha256(canonical_json(value))", &other)
    );
    assert_ne!(
        run("sha256(to_json(value))", &one),
        run("sha256(to_json(value))", &other)
    );
    // The same text an expression writes, and the text formulas wrote before a record kept its order.
    let expression = compile("cel", "json.encode(value)")
        .unwrap()
        .evaluate(&Env::of(&one))
        .unwrap();
    assert_eq!(expression.to_text(), text);
    gives(&[
        (
            r##"CanonicalJSON({ b: 1, a: [{ d: 1, c: 2 }], 'é': nothing })"##,
            r##""{\"a\":[{\"c\":2,\"d\":1}],\"b\":1,\"é\":null}""##,
        ),
        (r##"CanonicalJSON(nothing)"##, r##""null""##),
        (r##"CanonicalJSON("text")"##, r##""\"text\"""##),
        (r##"CanonicalJSON([3, 1, 2])"##, r##""[3,1,2]""##),
        (
            r##"CanonicalJSON(DateTimeValue(placed))"##,
            r##""\"2026-09-14T15:42:10Z\"""##,
        ),
        (r##"ParseJSON(CanonicalJSON(customer)) = customer"##, "true"),
    ]);
    refuses(&[
        (r##"CanonicalJSON()"##, "takes 1 value(s)"),
        (r##"CanonicalJSON(1, 2)"##, "takes 1 value(s)"),
    ]);
}

#[test]
fn months_and_years_added_stay_in_the_month_they_land_in() {
    gives(&[
        // The last day the month has, when it has not the day: nothing spills into the month after.
        (
            r##"Text(DateAdd(Date(2026, 1, 31), 1, "months"), "yyyy-MM-dd")"##,
            r##""2026-02-28""##,
        ),
        (
            r##"Text(DateAdd(Date(2028, 1, 31), 1, "months"), "yyyy-MM-dd")"##,
            r##""2028-02-29""##,
        ),
        (
            r##"Text(DateAdd(Date(2026, 3, 31), -1, "months"), "yyyy-MM-dd")"##,
            r##""2026-02-28""##,
        ),
        (
            r##"Text(DateAdd(Date(2026, 5, 31), 1, "months"), "yyyy-MM-dd")"##,
            r##""2026-06-30""##,
        ),
        (
            r##"Text(DateAdd(Date(2026, 1, 31), 13, "months"), "yyyy-MM-dd")"##,
            r##""2027-02-28""##,
        ),
        (
            r##"Text(DateAdd(Date(2028, 2, 29), 1, "years"), "yyyy-MM-dd")"##,
            r##""2029-02-28""##,
        ),
        (
            r##"Text(DateAdd(Date(2028, 2, 29), -4, "years"), "yyyy-MM-dd")"##,
            r##""2024-02-29""##,
        ),
        (
            r##"Text(DateAdd(Date(2028, 2, 29), 4, "years"), "yyyy-MM-dd")"##,
            r##""2032-02-29""##,
        ),
        (
            r##"Text(DateAdd(Date(2026, 11, 30), 1, "quarters"), "yyyy-MM-dd")"##,
            r##""2027-02-28""##,
        ),
        // A day every month has stays that day, and the time of day is kept.
        (
            r##"Text(DateAdd(DateTime(2026, 1, 15, 8, 30), 1, "months"), "yyyy-MM-dd HH:mm")"##,
            r##""2026-02-15 08:30""##,
        ),
        (
            r##"Text(DateAdd(DateTime(2026, 1, 31, 23, 59, 59), 1, "months"), "yyyy-MM-dd HH:mm:ss")"##,
            r##""2026-02-28 23:59:59""##,
        ),
        // There and back is not always where it started: 31 January, a month on, a month back, is 28 January.
        (
            r##"Text(DateAdd(DateAdd(Date(2026, 1, 31), 1, "months"), -1, "months"), "yyyy-MM-dd")"##,
            r##""2026-01-28""##,
        ),
        // The other functions that move a date by months agree.
        (
            r##"Text(EDate(Date(2026, 1, 31), 1), "yyyy-MM-dd")"##,
            r##""2026-02-28""##,
        ),
        (
            r##"Text(EDate(Date(2028, 2, 29), 12), "yyyy-MM-dd")"##,
            r##""2029-02-28""##,
        ),
        (
            r##"Text(EDate(Date(2026, 3, 31), -1), "yyyy-MM-dd")"##,
            r##""2026-02-28""##,
        ),
        (
            r##"format_time(add_time("2026-01-31T10:00:00Z", 1, "months"))"##,
            r##""2026-02-28T10:00:00Z""##,
        ),
        (
            r##"format_time(add_time("2028-02-29T10:00:00Z", 1, "years"))"##,
            r##""2029-02-28T10:00:00Z""##,
        ),
        (
            r##"format_time(add_time("2026-03-31T10:00:00Z", -1, "months"))"##,
            r##""2026-02-28T10:00:00Z""##,
        ),
        // Days and weeks are counted, never clamped.
        (
            r##"Text(DateAdd(Date(2026, 1, 31), 30, "days"), "yyyy-MM-dd")"##,
            r##""2026-03-02""##,
        ),
        (
            r##"Text(DateAdd(Date(2028, 2, 29), 52, "weeks"), "yyyy-MM-dd")"##,
            r##""2029-02-27""##,
        ),
    ]);
}

#[test]
fn a_large_record_keeps_its_order_within_the_time_a_formula_has() {
    // 2,000 fields, arriving in an order that is not their names', and 500 rows of 10 fields each.
    let fields: Vec<String> = (0..2000).rev().map(|i| format!("\"f{i}\": {i}")).collect();
    let rows: Vec<String> = (0..500)
        .map(|i| {
            let fields: Vec<String> = (0..10).rev().map(|c| format!("\"c{c}\": {}", i * c)).collect();
            format!("{{{}}}", fields.join(","))
        })
        .collect();
    let message = Value::parse_json(&format!(
        "{{\"wide\": {{{}}}, \"rows\": [{}]}}",
        fields.join(","),
        rows.join(",")
    ))
    .unwrap();
    for (formula, want) in [
        ("First(keys(wide)) & \"/\" & Last(keys(wide))", "f1999/f0"),
        ("Left(JSON(wide), 20)", "{\"f1999\":1999,\"f1998"),
        ("Left(CanonicalJSON(wide), 20)", "{\"f0\":0,\"f1\":1,\"f10\""),
        ("Left(JSON(Last(rows)), 16)", "{\"c9\":4491,\"c8\":"),
        ("First(ColumnNames(Filter(rows, c1 > 490)))", "c9"),
    ] {
        let compiled = compile_formula(formula).unwrap();
        let started = std::time::Instant::now();
        let answer = compiled
            .evaluate(&Env::of(&message))
            .unwrap_or_else(|e| panic!("{formula}: {e}"));
        assert!(
            started.elapsed() < openduct_expr::cel::TIME_LIMIT,
            "{formula} took {:?}",
            started.elapsed()
        );
        assert_eq!(answer.to_text(), want, "{formula}");
    }
}
