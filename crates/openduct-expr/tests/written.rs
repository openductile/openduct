// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Numbers and dates read the way a document writes them: `value(text, style)`, `number_style`, `date_order`,
//! `amounts_in`, and `datevalue` with an order. The same cases run in both formula engines.

// A test file: a failed step should stop the test where it failed.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use openduct_expr::{Env, Value, compile_formula};

const PAGE: &str = "Rechnung vom 03.04.2026, zahlbar bis 25.04.2026. 2 x Lager 625,00 = 1.250,00; MwSt 237,50; Gesamt 1.487,50 EUR";

fn answer(formula: &str) -> Result<String, String> {
    let message = Value::parse_json(&format!(r#"{{ "page": "{PAGE}", "nothing": null }}"#)).unwrap();
    compile_formula(formula)?
        .evaluate(&Env::of(&message))
        .map(|v| v.to_json())
}

#[test]
fn numbers_and_dates_are_read_as_the_document_writes_them() {
    for (formula, want) in [
        (r#"value("1.250,00", "1.234,56")"#, "1250"),
        (r#"value("1.250", "1,234.56")"#, "1.25"),
        (r#"value("1.250", "1.234,56")"#, "1250"),
        (r#"value("€ 1.250,00", "de-DE")"#, "1250"),
        (r#"value("1 250,00 kr", "1 234,56")"#, "1250"),
        (r#"value("CHF 1'250.50", "1'234.56")"#, "1250.5"),
        (r#"value("(120.00)", "1,234.56")"#, "-120"),
        (r#"value("120.00-", "en-US")"#, "-120"),
        (r#"value("1,23,456.78", "1,234.56")"#, "123456.78"),
        (r#"value(nothing, "1.234,56")"#, "null"),
        (r#"value("", "1.234,56")"#, "null"),
        // Without a style it reads as it always did.
        (r#"value("129.45")"#, "129.45"),
        (r#"number_style(page).style"#, r#""1.234,56""#),
        (r#"number_style(page).sure"#, "true"),
        (
            r#"number_style("Total 1,250.00 and 99.50").style"#,
            r#""1,234.56""#,
        ),
        (r#"number_style("no amounts here").sure"#, "false"),
        (
            r#"number_style("1.250,00 or 1,250.00")"#,
            r#"{"style":null,"sure":false,"examples":["1.250,00","1,250.00"]}"#,
        ),
        (r#"value("1.487,50", number_style(page).style)"#, "1487.5"),
        (r#"date_order(page).order"#, r#""day_first""#),
        (
            r#"date_order(page)"#,
            r#"{"order":"day_first","sure":true,"examples":["25.04.2026"]}"#,
        ),
        (r#"date_order("issued 03/04/2026").order"#, r#""unknown""#),
        (r#"date_order("issued 04/25/2026").order"#, r#""month_first""#),
        (
            r#"datevalue("03/04/2026", "day_first")"#,
            r#""2026-04-03T00:00:00Z""#,
        ),
        (
            r#"datevalue("03/04/2026", "month_first")"#,
            r#""2026-03-04T00:00:00Z""#,
        ),
        (
            r#"datevalue("03.04.2026", date_order(page).order)"#,
            r#""2026-04-03T00:00:00Z""#,
        ),
        (r#"datevalue("", "day_first")"#, "null"),
        (
            r#"amounts_in("Netto 1.250,00 MwSt 237,50", "1.234,56")"#,
            "[1250,237.5]",
        ),
        (r#"amounts_in(nothing, "1.234,56")"#, "[]"),
        (r#"contains(amounts_in(page, "1.234,56"), 1250)"#, "true"),
        (r#"contains(amounts_in(page, "1.234,56"), 1.25)"#, "false"),
    ] {
        let want = Value::parse_json(want).unwrap().to_json();
        assert_eq!(answer(formula).unwrap(), want, "{formula}");
    }
}

#[test]
fn what_does_not_fit_is_refused() {
    for (formula, says) in [
        (
            r#"value("1.250,00", "1,234.56")"#,
            "is not a number written as 1,234.56",
        ),
        (r#"value("1,25", "1,234.56")"#, "is not a number written as"),
        (r#"value("1", "sideways")"#, "is not a number style"),
        (r#"amounts_in("1", "sideways")"#, "is not a number style"),
        (r#"datevalue("25/03/2026", "month_first")"#, "month first"),
        (r#"datevalue("2026-03-25", "day_first")"#, "written in numbers"),
    ] {
        let e = answer(formula).unwrap_err();
        assert!(e.contains(says), "{formula}: {e}");
    }
}

#[test]
fn a_slip_of_a_thousand_is_not_among_the_documents_amounts() {
    // The page says 1.250,00: read as 1.25, or as 1,250,000, it is not a number the page holds.
    let found = answer(r#"amounts_in(page, number_style(page).style)"#).unwrap();
    let all: Vec<String> = Value::parse_json(&found)
        .unwrap()
        .to_json()
        .trim_matches(['[', ']'])
        .split(',')
        .map(str::to_owned)
        .collect();
    assert!(all.contains(&"1250".to_owned()), "{all:?}");
    assert!(all.contains(&"1487.5".to_owned()), "{all:?}");
    assert!(
        !all.contains(&"1.25".to_owned()) && !all.contains(&"1250000".to_owned()),
        "{all:?}"
    );
}
