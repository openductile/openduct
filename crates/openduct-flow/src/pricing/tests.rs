// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use chrono::{DateTime, Utc};
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::rules::read;
use super::{For, Money, price};

fn at(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_default()
}

/// The cart `items` priced by `rules` for `cart`, at noon on 2026-12-01 (UTC), as JSON.
fn priced_at(items: Json, rules: Json, cart: &For, when: &str, money: &Money) -> Json {
    let rules: Vec<Value> = rules
        .as_array()
        .map(|all| all.iter().map(Value::from_json).collect())
        .unwrap_or_default();
    let rules = read(&rules, chrono_tz::UTC, &[]).unwrap_or_else(|e| panic!("{e}"));
    let priced =
        price(&Value::from_json(&items), &rules, cart, at(when), money).unwrap_or_else(|e| panic!("{e}"));
    serde_json::from_str(&priced.to_json()).unwrap_or_default()
}

fn priced(items: Json, rules: Json, cart: &For) -> Json {
    priced_at(items, rules, cart, "2026-12-01T12:00:00Z", &Money::default())
}

fn cart(payment: Option<&str>, postcode: Option<&str>) -> For {
    For::read(
        payment.map(str::to_owned),
        postcode.map(Value::text).as_ref(),
        None,
    )
}

fn rule(name: &str, kind: &str, value: Json) -> Json {
    json!({ "name": name, "kind": kind, "value": value })
}

fn one(sku: &str, qty: u32, unit: &str) -> Json {
    json!({ "sku": sku, "qty": qty, "unit_price": unit })
}

#[test]
fn each_kind_of_item_rule() {
    let line = |rules: Json, qty: u32| {
        priced(json!([one("A", qty, "12.90")]), rules, &For::default())["lines"][0].clone()
    };
    // Take 3, pay 2: one unit free in each three.
    let l3p2 = line(
        json!([rule("Leve 3 pague 2", "buy_x_pay_y", json!({ "x": 3, "y": 2 }))]),
        7,
    );
    assert_eq!(l3p2["gross"], 90.3);
    assert_eq!(
        l3p2["discounts"],
        json!([{ "rule": "Leve 3 pague 2", "amount": 25.8 }])
    );
    assert_eq!(l3p2["total"], 64.5);
    // Two units: not enough for it.
    assert_eq!(
        line(json!([rule("L3P2", "buy_x_pay_y", json!({ "x": 3, "y": 2 }))]), 2)["discounts"],
        json!([])
    );
    assert_eq!(
        line(json!([rule("Ten", "percent_off", json!({ "percent": 10 }))]), 3)["total"],
        34.83
    );
    assert_eq!(
        line(json!([rule("Two off", "amount_off", json!({ "amount": 2 }))]), 3)["total"],
        32.7
    );
    assert_eq!(
        line(
            json!([rule("Now 9.90", "fixed_price", json!({ "price": "9.90" }))]),
            3
        )["total"],
        29.7
    );
    // A fixed price above the price is no surcharge.
    assert_eq!(
        line(json!([rule("Now 20", "fixed_price", json!({ "price": 20 }))]), 3)["total"],
        38.7
    );
    let tiers = json!([rule(
        "Breaks",
        "tiered",
        json!({ "tiers": [{ "min_qty": 3, "percent": 5 }, { "min_qty": 10, "price": 10 }] })
    )]);
    assert_eq!(line(tiers.clone(), 2)["total"], 25.8);
    assert_eq!(line(tiers.clone(), 3)["total"], 36.76);
    assert_eq!(line(tiers, 10)["total"], 100);
}

#[test]
fn a_rule_is_for_some_lines_only() {
    let items = json!([
        { "sku": "VIT-C", "qty": 1, "unit_price": 20, "category": "Vitamins", "tags": ["promo"] },
        { "sku": "SOAP", "qty": 1, "unit_price": 10, "category": "hygiene" },
    ]);
    for applies_to in [
        json!("sku: VIT-C"),
        json!({ "categories": ["vitamins"] }),
        json!("tag: promo"),
    ] {
        let mut ten = rule("Ten", "percent_off", json!({ "percent": 10 }));
        ten["applies_to"] = applies_to.clone();
        let out = priced(items.clone(), json!([ten]), &For::default());
        assert_eq!(
            (out["lines"][0]["total"].clone(), out["lines"][1]["total"].clone()),
            (json!(18), json!(10)),
            "{applies_to}"
        );
    }
}

#[test]
fn of_rules_that_do_not_stack_the_best_for_the_customer_applies_then_those_that_stack() {
    let mut small = rule("Five", "percent_off", json!({ "percent": 5 }));
    small["priority"] = json!(9);
    let big = rule("Take 3 pay 2", "buy_x_pay_y", json!({ "x": 3, "y": 2 }));
    let mut club = rule("Club", "percent_off", json!({ "percent": 10 }));
    club["stacks"] = json!(true);
    let out = priced(
        json!([one("A", 3, "10")]),
        json!([small, big, club]),
        &For::default(),
    );
    // The larger discount wins whatever its priority; the stacking rule then takes 10% of what is left.
    assert_eq!(
        out["lines"][0]["discounts"],
        json!([{ "rule": "Take 3 pay 2", "amount": 10 }, { "rule": "Club", "amount": 2 }])
    );
    assert_eq!(out["total"], 18);
    assert_eq!(out["applied"], json!(["Take 3 pay 2", "Club"]));
    // A tie goes to the higher priority, then to the name first in the alphabet.
    let mut b = rule("B", "percent_off", json!({ "percent": 10 }));
    let a = rule("A", "amount_off", json!({ "amount": 1 }));
    let tied = priced(
        json!([one("A", 1, "10")]),
        json!([b.clone(), a.clone()]),
        &For::default(),
    );
    assert_eq!(tied["applied"], json!(["A"]));
    b["priority"] = json!(1);
    let tied = priced(json!([one("A", 1, "10")]), json!([b, a]), &For::default());
    assert_eq!(tied["applied"], json!(["B"]));
}

#[test]
fn a_rule_starting_at_six_holds_from_six() {
    let mut evening = rule("Evening", "percent_off", json!({ "percent": 10 }));
    evening["from"] = json!("2026-12-01 18:00");
    evening["until"] = json!("2026-12-01 22:00");
    let total = |when: &str| {
        priced_at(
            json!([one("A", 1, "100")]),
            json!([evening.clone()]),
            &For::default(),
            when,
            &Money::default(),
        )["total"]
            .clone()
    };
    assert_eq!(total("2026-12-01T17:59:59Z"), 100);
    assert_eq!(total("2026-12-01T18:00:00Z"), 90);
    assert_eq!(total("2026-12-01T22:00:00Z"), 100);
    let mut off = rule("Off", "percent_off", json!({ "percent": 10 }));
    off["active"] = json!(false);
    assert_eq!(
        priced(json!([one("A", 1, "100")]), json!([off]), &For::default())["total"],
        100
    );
}

#[test]
fn the_payment_adjusts_what_is_left_after_the_discounts() {
    let mut pix = rule("Pix -5%", "payment_adjust", json!({ "percent": -5 }));
    pix["when"] = json!({ "payment": "pix" });
    let mut card = rule("Card +3%", "payment_adjust", json!({ "percent": 3 }));
    card["when"] = json!({ "payment": ["card", "credit"] });
    let rules = json!([
        rule("Ten", "percent_off", json!({ "percent": 10, "per": "cart" })),
        pix,
        card
    ]);
    let by = |payment: Option<&str>| priced(json!([one("A", 2, "50")]), rules.clone(), &cart(payment, None));
    // 100, less 10% is 90; Pix takes 5% of the 90.
    let paid = by(Some("Pix"));
    assert_eq!(paid["goods"], 90);
    assert_eq!(
        paid["payment"],
        json!({ "method": "pix", "adjustment": -4.5, "rules": [{ "rule": "Pix -5%", "amount": -4.5 }] })
    );
    assert_eq!(paid["total"], 85.5);
    assert_eq!(by(Some("card"))["total"], 92.7);
    assert_eq!(by(Some("cash"))["total"], 90);
    assert_eq!(by(None)["total"], 90);
}

#[test]
fn delivery_is_by_postcode_and_free_over_an_amount() {
    let mut centre = rule(
        "Entrega centro",
        "delivery_fee",
        json!({ "fee": 8, "free_over": 100 }),
    );
    centre["when"] = json!({ "postcode": { "from": "01000-000", "to": "05999-999" } });
    let mut london = rule("Central London", "delivery_fee", json!({ "fee": "4.50" }));
    london["when"] = json!({ "postcode": [{ "prefix": "SW1" }, { "prefix": "w1" }] });
    let rules = json!([centre, london]);
    let to = |postcode: Option<&str>, unit: &str| {
        priced(json!([one("A", 1, unit)]), rules.clone(), &cart(None, postcode))
    };
    let near = to(Some("01310-100"), "60");
    assert_eq!(
        near["delivery"],
        json!({ "fee": 8, "free": false, "rule": "Entrega centro" })
    );
    assert_eq!(near["total"], 68);
    let free = to(Some("01310100"), "100");
    assert_eq!(free["delivery"]["free"], true);
    assert_eq!(free["total"], 100);
    assert!(
        free["breakdown"]
            .as_str()
            .unwrap_or_default()
            .contains("Entrega centro: free")
    );
    assert_eq!(to(Some("w1a 1aa"), "10")["total"], 14.5);
    // Nowhere a rule covers: said, and never charged at nothing.
    assert_eq!(
        to(Some("99999-000"), "60")["delivery"],
        json!({ "fee": null, "covered": false })
    );
    // Not asked for: no delivery at all.
    assert!(to(None, "60").get("delivery").is_none());
}

#[test]
fn a_rule_can_need_a_cart_and_a_minimum_order_is_held_against_the_goods() {
    let mut over = rule("Over 100", "amount_off", json!({ "amount": 15, "per": "cart" }));
    over["when"] = json!({ "cart_total_min": 100 });
    let mut club = rule("Club", "percent_off", json!({ "percent": 20 }));
    club["when"] = json!({ "customer_group": "Club", "quantity_min": 2 });
    let least = rule("Minimum order", "minimum_order", json!({ "amount": 30 }));
    let rules = json!([over, club, least]);
    assert_eq!(
        priced(json!([one("A", 1, "100")]), rules.clone(), &For::default())["total"],
        85
    );
    let small = priced(json!([one("A", 1, "20")]), rules.clone(), &For::default());
    assert_eq!(
        small["minimum_order"],
        json!({ "rule": "Minimum order", "amount": 30, "met": false, "short_by": 10 })
    );
    assert_eq!(small["total"], 20);
    let member = For::read(None, None, Some(&Value::from_json(&json!({ "group": "club" }))));
    assert_eq!(
        priced(json!([one("A", 2, "20")]), rules.clone(), &member)["lines"][0]["total"],
        32
    );
    // One unit is under the quantity the rule needs.
    assert_eq!(
        priced(json!([one("A", 1, "20")]), rules, &member)["lines"][0]["total"],
        20
    );
}

#[test]
fn each_line_is_rounded_to_the_cent_and_the_lines_add_up() {
    // 7 x 0.333 is 2.331: 2.33, and 15% of it 0.3495: 0.35.
    let rules = json!([rule("Fifteen", "percent_off", json!({ "percent": 15 }))]);
    let out = priced(
        json!([one("A", 7, "0.333"), one("B", 3, "0.005")]),
        rules,
        &For::default(),
    );
    assert_eq!(out["lines"][0]["gross"], 2.33);
    assert_eq!(out["lines"][0]["discounts"][0]["amount"], 0.35);
    assert_eq!(out["lines"][0]["total"], 1.98);
    // 3 x 0.005 is 0.015: a half goes away from zero.
    assert_eq!(out["lines"][1]["gross"], 0.02);
    // 15% of it is under half a cent: nothing off, and the two lines add up to the subtotal.
    assert_eq!(out["lines"][1]["total"], 0.02);
    assert_eq!(out["subtotal"], 2);
    // A currency without cents rounds to whole units.
    let yen = Money::read("¥1,234").unwrap_or_default();
    let whole = priced_at(
        json!([one("A", 3, "333.5")]),
        json!([]),
        &For::default(),
        "2026-12-01T12:00:00Z",
        &yen,
    );
    assert_eq!(whole["total"], 1001);
    assert_eq!(whole["total_text"], "¥1,001");
}

#[test]
fn the_brazilian_example_reads_as_a_shop_would_say_it() {
    let mut l3p2 = rule("Leve 3 pague 2", "buy_x_pay_y", json!({ "x": 3, "y": 2 }));
    l3p2["applies_to"] = json!("sku: DIP-500");
    let mut pix = rule("Pix -5%", "payment_adjust", json!({ "percent": -5 }));
    pix["when"] = json!({ "payment": "pix" });
    let mut entrega = rule("Entrega", "delivery_fee", json!({ "fee": 8, "free_over": 100 }));
    entrega["when"] = json!({ "postcode": { "from": "01000-000", "to": "05999-999" } });
    let items = json!([
        { "sku": "DIP-500", "name": "Dipirona 500mg", "qty": 3, "unit_price": "12.90" },
        { "sku": "VIT-C", "name": "Vitamina C", "qty": 1, "unit_price": "24.50" },
    ]);
    let real = Money::read("R$ 1.234,56").unwrap_or_default();
    let out = priced_at(
        items,
        json!([l3p2, pix, entrega]),
        &cart(Some("pix"), Some("01310-100")),
        "2026-12-01T12:00:00Z",
        &real,
    );
    assert_eq!(
        out["breakdown"],
        "3 x Dipirona 500mg: R$ 38,70\n  Leve 3 pague 2: -R$ 12,90\n1 x Vitamina C: R$ 24,50\nPix -5%: -R$ 2,52\n\
         Entrega: R$ 8,00\nTotal: R$ 55,78"
    );
    assert_eq!(out["total"], 55.78);
    assert_eq!(out["applied"], json!(["Leve 3 pague 2", "Pix -5%", "Entrega"]));
}

#[test]
fn a_cart_that_does_not_read_is_refused() {
    let none: Vec<super::rules::Rule> = Vec::new();
    for (items, why) in [
        (json!("three"), "items: a list of"),
        (json!([{ "qty": 1, "unit_price": 1 }]), "items[0].sku"),
        (
            json!([{ "sku": "A", "qty": -1, "unit_price": 1 }]),
            "items[0].qty",
        ),
        (json!([{ "sku": "A", "qty": 1 }]), "items[0].unit_price"),
    ] {
        let refused = price(
            &Value::from_json(&items),
            &none,
            &For::default(),
            at("2026-12-01T12:00:00Z"),
            &Money::default(),
        )
        .err()
        .unwrap_or_default();
        assert!(refused.contains(why), "{items}: {refused}");
    }
}
