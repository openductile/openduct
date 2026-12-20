// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `invoice_check` on records written by hand, no model: a clean invoice, and each trap the rules are there for.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use serde_json::{Value as Json, json};

use super::*;

/// A clean invoice: two lines, one tax rate, everything in its place.
fn clean() -> Json {
    json!({
        "supplier": "ACME Lager GmbH", "supplier_tax_id": "DE 811 907 980", "number": "00417",
        "date": "2026-04-03", "due": "2026-04-25", "currency": "EUR",
        "lines": [
            { "description": "Kugellager 6204", "qty": 2, "rate": 625, "amount": 1250 },
            { "description": "Versand", "qty": 1, "rate": 19.9, "amount": 19.9 },
        ],
        "subtotal": 1269.9,
        "tax_lines": [{ "rate": 19, "base": 1269.9, "amount": 241.28 }],
        "total": 1511.18,
    })
}

struct With {
    text: Option<&'static str>,
    sources: Json,
    calculated: Vec<String>,
    own: Vec<String>,
    currencies: Json,
    order: Option<&'static str>,
    rounding: Rounding,
}

impl Default for With {
    fn default() -> Self {
        Self {
            text: None,
            sources: Json::Null,
            calculated: Vec::new(),
            own: Vec::new(),
            currencies: Json::Null,
            order: None,
            rounding: Rounding::Either,
        }
    }
}

fn checked(invoice: &Json, with: &With) -> Json {
    check(&Given {
        invoice,
        text: with.text,
        sources: &with.sources,
        calculated: &with.calculated,
        own_companies: &with.own,
        supplier_currencies: &with.currencies,
        date_order: with.order,
        rounding: with.rounding,
        tolerance: Decimal::ZERO,
    })
    .unwrap()
}

fn rules(result: &Json) -> Vec<(String, String)> {
    result["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["rule"].as_str().unwrap().to_owned(),
                p["field"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn fails(invoice: &Json, with: &With, rule: &str, field: &str) -> Json {
    let result = checked(invoice, with);
    assert_eq!(rules(&result), [(rule.to_owned(), field.to_owned())], "{result}");
    assert_eq!(result["ok"], false);
    result
}

fn change(mut invoice: Json, pointer: &str, value: Json) -> Json {
    *invoice.pointer_mut(pointer).unwrap() = value;
    invoice
}

#[test]
fn a_clean_invoice_passes_and_gets_its_key() {
    let result = checked(&clean(), &With::default());
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["problems"], json!([]));
    assert_eq!(result["document_type"], "invoice");
    assert_eq!(result["currency"], "EUR");
    assert_eq!(
        (&result["date"], &result["due"]),
        (&json!("2026-04-03"), &json!("2026-04-25"))
    );
    // The tax id without its spaces, and the number with its leading zeros.
    assert_eq!(result["key"], "DE811907980|00417");
}

#[test]
fn sums_are_held_to_the_cent() {
    // The total off by 2 cents.
    let r = fails(
        &change(clean(), "/total", json!(1511.2)),
        &With::default(),
        "total_sum",
        "total",
    );
    assert_eq!(
        r["problems"][0]["message"],
        "1269.9 + tax 241.28 is 1511.18, not 1511.2"
    );
    // A row off by 2 cents: its own sum fails, and so does the lines' sum.
    let r = checked(
        &change(clean(), "/lines/0/amount", json!(1250.02)),
        &With::default(),
    );
    assert_eq!(
        rules(&r),
        [
            ("line_math".to_owned(), "lines[0].amount".to_owned()),
            ("lines_sum".to_owned(), "subtotal".to_owned())
        ]
    );
    assert_eq!(
        r["problems"][0]["message"],
        "line 1: 2 x 625 is 1250, not 1250.02"
    );
    // A tax amount that is not its rate of its base.
    let r = fails(
        &change(
            change(clean(), "/tax_lines/0/amount", json!(241.38)),
            "/total",
            json!(1511.28),
        ),
        &With::default(),
        "tax_lines",
        "tax_lines[0].amount",
    );
    assert_eq!(r["problems"][0]["message"], "19% of 1269.9 is 241.28, not 241.38");
}

#[test]
fn a_cent_of_rounding_passes_as_the_invoice_rounds() {
    // Three lines of 0.10 at 5%: half a cent each, rounded line by line 0.03; on the sum, 0.015 rounds to 0.02.
    let line = json!({ "qty": 1, "rate": 0.1, "amount": 0.1 });
    let invoice = |tax: f64, total: f64| {
        json!({ "supplier": "Kiosk", "number": "7", "currency": "EUR", "lines": [line, line, line],
                "subtotal": 0.3, "tax_lines": [{ "rate": 5, "base": 0.3, "amount": tax }], "total": total })
    };
    let per = |rounding| With {
        rounding,
        ..With::default()
    };
    assert_eq!(checked(&invoice(0.03, 0.33), &per(Rounding::Either))["ok"], true);
    assert_eq!(checked(&invoice(0.02, 0.32), &per(Rounding::Either))["ok"], true);
    assert_eq!(checked(&invoice(0.03, 0.33), &per(Rounding::PerLine))["ok"], true);
    fails(
        &invoice(0.03, 0.33),
        &per(Rounding::PerTotal),
        "tax_lines",
        "tax_lines[0].amount",
    );
    // More than rounding can explain fails either way.
    fails(
        &invoice(0.05, 0.35),
        &per(Rounding::Either),
        "tax_lines",
        "tax_lines[0].amount",
    );
    // Lines that say their own tax rate are worked out one by one.
    let rated = json!({ "qty": 1, "rate": 0.1, "amount": 0.1, "tax_rate": 5 });
    let mut exact = invoice(0.03, 0.33);
    exact["lines"] = json!([rated, rated, rated]);
    assert_eq!(checked(&exact, &per(Rounding::PerLine))["ok"], true);
    fails(
        &change(
            change(exact, "/tax_lines/0/amount", json!(0.02)),
            "/total",
            json!(0.32),
        ),
        &per(Rounding::PerLine),
        "tax_lines",
        "tax_lines[0].amount",
    );
}

#[test]
fn all_zeros_do_not_pass_and_an_invoice_has_lines() {
    let zero = json!({ "supplier": "ACME", "number": "1", "currency": "EUR", "subtotal": 0, "total": 0, "lines": [] });
    let r = checked(&zero, &With::default());
    assert_eq!(
        rules(&r),
        [
            ("has_lines".to_owned(), "lines".to_owned()),
            ("not_zero".to_owned(), "total".to_owned())
        ]
    );
    let none = json!({ "supplier": "ACME", "number": "1", "currency": "EUR" });
    assert!(rules(&checked(&none, &With::default())).contains(&("not_zero".to_owned(), "total".to_owned())));
}

#[test]
fn a_tax_given_as_a_rate_only_is_worked_out_and_said() {
    let invoice = json!({ "supplier": "ACME", "number": "1", "currency": "USD", "tax_rate": 7.5,
        "lines": [{ "qty": 4, "rate": 50, "amount": 200 }], "subtotal": 200, "total": 215 });
    let r = checked(&invoice, &With::default());
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(r["notes"], json!(["tax calculated from rate: 7.5% of 200 is 15"]));
    fails(
        &change(invoice, "/total", json!(214)),
        &With::default(),
        "total_sum",
        "total",
    );
}

#[test]
fn two_tax_rates_are_each_checked_on_their_own_base() {
    let invoice = json!({ "supplier": "Markt", "number": "9", "currency": "EUR",
        "lines": [{ "qty": 1, "rate": 100, "amount": 100 }, { "qty": 2, "rate": 25, "amount": 50 }],
        "subtotal": 150,
        "tax_lines": [{ "rate": 19, "base": 100, "amount": 19 }, { "rate": 7, "base": 50, "amount": 3.5 }],
        "total": 172.5 });
    assert_eq!(checked(&invoice, &With::default())["ok"], true);
    // One global rate would give 28.5 or 10.5: neither is the invoice's 22.5, and each line is right on its own.
    let wrong = change(
        change(invoice, "/tax_lines/1/amount", json!(9.5)),
        "/total",
        json!(178.5),
    );
    fails(&wrong, &With::default(), "tax_lines", "tax_lines[1].amount");
}

#[test]
fn a_recovered_row_counts_by_its_own_sum_and_one_that_only_fits_the_gap_does_not() {
    const PAGE: &str =
        "Bearings 2 x 625.00  1,250.00\nShipping 19.90\nSubtotal 1,319.90\nTax 19% 250.78\nTotal 1,570.68";
    let with = With {
        text: Some(PAGE),
        ..With::default()
    };
    let mut invoice = clean();
    invoice["subtotal"] = json!(1319.9);
    invoice["tax_lines"] = json!([{ "rate": 19, "base": 1319.9, "amount": 250.78 }]);
    invoice["total"] = json!(1570.68);
    // A row recovered with its own quantity and rate... which the page does not write: its amount is not there.
    invoice["lines"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "description": "Handling", "amount": 50 }));
    let r = fails(&invoice, &with, "in_text", "lines[2].amount");
    assert_eq!(
        r["problems"][0]["message"],
        "lines[2].amount: 50 is not an amount the document writes"
    );
    assert_eq!(r["style"], "1,234.56");
    // The same row, when the page does write it with its own sum, counts.
    let page: &'static str = "Bearings 2 x 625.00  1,250.00\nShipping 19.90\nHandling 2 x 25.00 50.00\nSubtotal 1,319.90\nTax 19% 250.78\nTotal 1,570.68";
    invoice["lines"][2] = json!({ "description": "Handling", "qty": 2, "rate": 25, "amount": 50 });
    let r = checked(
        &invoice,
        &With {
            text: Some(page),
            ..With::default()
        },
    );
    assert_eq!(r["ok"], true, "{r}");
    // A blank amount the model filled in, as an extract step's sources say.
    let sources = json!({ "lines": [{ "amount": { "quote": "1,250.00", "found": true } }, { "amount": { "quote": null, "found": false } }] });
    let r = fails(
        &clean(),
        &With {
            sources,
            ..With::default()
        },
        "line_blank",
        "lines[1].amount",
    );
    assert!(
        r["problems"][0]["message"]
            .as_str()
            .unwrap()
            .contains("a blank filled in")
    );
}

#[test]
fn an_amount_a_thousand_times_too_small_keeps_every_sum_and_is_still_caught() {
    const PAGE: &str =
        "Rechnung 00417\n2 x 0,625  1.250,00\nNetto 1.250,00\nMwSt 19 % 237,50\nGesamt 1.487,50 EUR";
    // 1.250,00 read as 1.25, on the line, the subtotal, the tax and the total alike: it all adds up.
    let slipped = json!({ "supplier": "ACME Lager GmbH", "number": "00417", "currency": "EUR",
        "lines": [{ "qty": 2, "rate": 0.625, "amount": 1.25 }], "subtotal": 1.25,
        "tax_lines": [{ "rate": 19, "base": 1.25, "amount": 0.24 }], "total": 1.49 });
    assert_eq!(
        checked(&slipped, &With::default())["ok"],
        true,
        "the sums alone pass"
    );
    let r = checked(
        &slipped,
        &With {
            text: Some(PAGE),
            ..With::default()
        },
    );
    assert_eq!(r["style"], "1.234,56");
    let failed = rules(&r);
    assert!(failed.iter().all(|(rule, _)| rule == "in_text"), "{r}");
    assert_eq!(
        failed.iter().map(|(_, f)| f.as_str()).collect::<Vec<_>>(),
        ["lines[0].amount", "subtotal", "tax_lines[0].amount", "total"]
    );
    // A value marked as calculated is a note, not a problem.
    let right = json!({ "supplier": "ACME Lager GmbH", "number": "00417", "currency": "EUR",
        "lines": [{ "qty": 2, "rate": 625, "amount": 1250 }], "subtotal": 1250,
        "tax_lines": [{ "rate": 19, "base": 1250, "amount": 237.5 }], "total": 1487.5 });
    let page: &'static str = "Rechnung 00417\n2 x 625,00  1.250,00\nNetto 1.250,00\nGesamt 1.487,50 EUR";
    let r = checked(
        &right,
        &With {
            text: Some(page),
            calculated: vec!["tax_lines[0].amount".to_owned()],
            ..With::default()
        },
    );
    assert_eq!(r["ok"], true, "{r}");
    assert_eq!(
        r["notes"],
        json!(["tax_lines[0].amount: calculated, not on the document"])
    );
    fails(
        &right,
        &With {
            text: Some(page),
            ..With::default()
        },
        "in_text",
        "tax_lines[0].amount",
    );
}

#[test]
fn a_credit_note_goes_to_review_with_its_sign_as_it_is() {
    let mut credit = clean();
    for pointer in [
        "/lines/0/rate",
        "/lines/0/amount",
        "/lines/1/rate",
        "/lines/1/amount",
        "/subtotal",
        "/total",
    ] {
        let n = credit.pointer(pointer).unwrap().as_f64().unwrap();
        *credit.pointer_mut(pointer).unwrap() = json!(-n);
    }
    credit["tax_lines"] = json!([{ "rate": 19, "base": -1269.9, "amount": -241.28 }]);
    let r = checked(&credit, &With::default());
    assert_eq!(r["document_type"], "credit_note");
    assert_eq!(r["ok"], false);
    // Its sums are right as they stand: only the credit note itself is a problem, on each negative line and the total.
    assert!(rules(&r).iter().all(|(rule, _)| rule == "credit_note"), "{r}");
    assert_eq!(rules(&r).len(), 3);
    // The word alone says so too, with positive amounts.
    let page = "GUTSCHRIFT Nr. 00417\n2 x 625,00 1.250,00\nVersand 19,90\nNetto 1.269,90\nMwSt 241,28\nGesamt 1.511,18";
    let r = fails(
        &clean(),
        &With {
            text: Some(page),
            ..With::default()
        },
        "credit_note",
        "total",
    );
    assert_eq!(r["document_type"], "credit_note");
}

#[test]
fn a_currency_is_a_code_or_a_sign_that_names_one() {
    let with = |currencies: Json| With {
        currencies,
        ..With::default()
    };
    let none = With::default();
    for (written, want) in [
        ("USD", "USD"),
        ("cad", "CAD"),
        ("€", "EUR"),
        ("£", "GBP"),
        ("US$", "USD"),
        ("C$", "CAD"),
    ] {
        let r = checked(&change(clean(), "/currency", json!(written)), &none);
        assert_eq!(
            (&r["currency"], &r["ok"]),
            (&json!(want), &json!(true)),
            "{written}"
        );
    }
    // A bare $ could be several: only the supplier's known currency settles it.
    for sign in ["$", "kr", "R", "¥"] {
        let r = fails(
            &change(clean(), "/currency", json!(sign)),
            &none,
            "currency",
            "currency",
        );
        assert_eq!(r["currency"], Json::Null);
    }
    let r = checked(
        &change(clean(), "/currency", json!("$")),
        &with(json!({ "DE811907980": "CAD" })),
    );
    assert_eq!((&r["currency"], &r["ok"]), (&json!("CAD"), &json!(true)));
    let r = checked(
        &change(clean(), "/currency", json!("$")),
        &with(json!({ "Acme Lager": "USD" })),
    );
    assert_eq!(
        r["currency"], "USD",
        "by the supplier's name, its legal form aside"
    );
    // The same amounts in USD and in CAD both add up: the supplier's known currency tells them apart.
    let r = fails(
        &change(clean(), "/currency", json!("USD")),
        &with(json!({ "DE811907980": "CAD" })),
        "currency",
        "currency",
    );
    assert_eq!(
        r["problems"][0]["message"],
        "the invoice is in USD, and this supplier's are in CAD"
    );
    fails(
        &change(clean(), "/currency", Json::Null),
        &none,
        "currency",
        "currency",
    );
    fails(
        &change(clean(), "/currency", json!("dollars")),
        &none,
        "currency",
        "currency",
    );
}

#[test]
fn the_buyer_is_not_the_supplier() {
    let own = |names: &[&str]| With {
        own: names.iter().map(|n| (*n).to_owned()).collect(),
        ..With::default()
    };
    fails(&clean(), &own(&["de811907980"]), "own_company", "supplier");
    fails(&clean(), &own(&["Acme Lager"]), "own_company", "supplier");
    fails(
        &clean(),
        &own(&["ACME LAGER G.m.b.H."]),
        "own_company",
        "supplier",
    );
    assert_eq!(
        checked(&clean(), &own(&["Nordwind Handel AG", "DE123456789"]))["ok"],
        true
    );
}

#[test]
fn dates_are_in_order_and_read_in_the_order_the_page_settles() {
    fails(
        &change(clean(), "/due", json!("2026-03-25")),
        &With::default(),
        "dates",
        "due",
    );
    // Written as on the page: 03/04 reads two ways...
    let written = change(
        change(clean(), "/date", json!("03/04/2026")),
        "/due",
        json!("25/04/2026"),
    );
    let r = fails(&written, &With::default(), "dates", "date");
    assert!(
        r["problems"][0]["message"]
            .as_str()
            .unwrap()
            .contains("does not say which")
    );
    // ... until the page's own 25/04 settles that the day is first.
    let r = checked(
        &written,
        &With {
            text: Some("Date 03/04/2026, due 25/04/2026"),
            ..With::default()
        },
    );
    assert_eq!(
        r["problems"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["rule"] == "dates")
            .count(),
        0,
        "{r}"
    );
    assert_eq!(
        (&r["date"], &r["due"], &r["date_order"]),
        (&json!("2026-04-03"), &json!("2026-04-25"), &json!("day_first"))
    );
    // Or the workflow says the order it knows for this supplier.
    let r = checked(
        &change(written, "/due", json!("05/04/2026")),
        &With {
            order: Some("month_first"),
            ..With::default()
        },
    );
    assert_eq!(
        (&r["date"], &r["due"]),
        (&json!("2026-03-04"), &json!("2026-05-04"))
    );
}

#[test]
fn the_key_never_merges_two_suppliers_and_keeps_leading_zeros() {
    let key = |supplier: &str, id: Json, number: &str| {
        key_of(&json!({ "supplier": supplier, "supplier_tax_id": id, "number": number }))
    };
    // The same number from two suppliers is two invoices.
    assert_ne!(
        key("ACME Lager GmbH", Json::Null, "1001"),
        key("Nordwind Handel AG", Json::Null, "1001")
    );
    // The same invoice read twice is one, however its supplier's name and its number are spaced.
    assert_eq!(
        key("ACME Lager GmbH", Json::Null, "INV 00417"),
        key("Acme Lager G.m.b.H.", Json::Null, "inv00417")
    );
    assert_eq!(
        key("ACME Lager GmbH", Json::Null, "INV 00417").unwrap(),
        "acmelager|INV00417"
    );
    assert_ne!(
        key("ACME", Json::Null, "00417"),
        key("ACME", Json::Null, "417"),
        "leading zeros are kept"
    );
    // A tax id, when there is one, is the supplier.
    assert_eq!(
        key("Anything Ltd", json!("GB 123 4567 89"), "7").unwrap(),
        "GB123456789|7"
    );
    assert_eq!(key("", Json::Null, "7"), None);
    assert_eq!(key("ACME", Json::Null, " "), None);
    for (name, plain) in [
        ("Dupont S.A.R.L.", "dupont"),
        ("Rossi S.p.A.", "rossi"),
        ("Jansen B.V.", "jansen"),
        ("Tata Steel Pvt Ltd", "tatasteel"),
        ("Smith & Co. Inc.", "smith"),
        ("AG Motors Ltd", "agmotors"),
        ("GmbH", "gmbh"),
    ] {
        assert_eq!(plain_name(name), plain, "{name}");
    }
    let missing = checked(
        &json!({ "total": 5, "currency": "EUR", "lines": [{ "amount": 5 }] }),
        &With::default(),
    );
    assert_eq!(missing["key"], Json::Null);
    assert!(rules(&missing).contains(&("missing".to_owned(), "number".to_owned())));
}

#[test]
fn what_is_not_a_number_is_said_not_guessed() {
    let r = checked(&change(clean(), "/total", json!("1.511,18")), &With::default());
    assert!(
        rules(&r).contains(&("not_a_number".to_owned(), "total".to_owned())),
        "{r}"
    );
    // A plain number as text is taken.
    let r = checked(&change(clean(), "/total", json!("1511.18")), &With::default());
    assert_eq!(r["ok"], true, "{r}");
    assert!(
        check(&Given {
            invoice: &json!([]),
            text: None,
            sources: &Json::Null,
            calculated: &[],
            own_companies: &[],
            supplier_currencies: &Json::Null,
            date_order: None,
            rounding: Rounding::Either,
            tolerance: Decimal::ZERO
        })
        .is_err()
    );
}
