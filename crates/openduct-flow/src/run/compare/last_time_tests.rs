// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use openduct_expr::{Record, Value};
use rust_decimal::Decimal;
use serde_json::{Value as Json, json};

use super::colour;
use super::last_time::{Decided, Entry, Item, Run, decide, key_of};
use super::rules::{How, url_of};
use crate::data::{As, LastTime, Rule, Store, Within};

fn settings(history: usize, gone_after: u32) -> LastTime {
    LastTime {
        name: "drift".to_owned(),
        store: Store::State,
        history,
        gone_after,
        failed: None,
        report_first: false,
    }
}

fn rule(kind: As, within: Option<Within>) -> Rule {
    Rule {
        kind,
        within,
        case: true,
    }
}

fn record(j: &Json) -> Record {
    match Value::from_json(j) {
        Value::Record(r) => r.as_ref().clone(),
        _ => panic!("not a record: {j}"),
    }
}

fn item(j: Json, ignore: &[&str], failed: Option<&str>) -> Item {
    let r = record(&j);
    Item {
        key: key_of(&r, &["site"]),
        kept: r
            .iter()
            .filter(|(k, _)| !ignore.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
        item: Value::from_json(&j),
        failed: failed.map(str::to_owned),
    }
}

/// One step's runs against a list kept in memory, as the state keeps it.
struct Steps {
    kept: Vec<(String, Entry)>,
    rules: Vec<(String, Rule)>,
    ignore: Vec<String>,
    settings: LastTime,
}

impl Steps {
    fn new(settings: LastTime) -> Self {
        Self {
            kept: Vec::new(),
            rules: Vec::new(),
            ignore: Vec::new(),
            settings,
        }
    }

    fn run(&mut self, mark: &str, items: Vec<Item>) -> Json {
        let run = Run {
            on: &["site"],
            how: How {
                rules: &self.rules,
                ignore: &self.ignore,
                loosely: false,
            },
            settings: &self.settings,
            mark,
            now: "2026-12-14T09:00:00Z",
        };
        let Decided { result, next } = decide(items, &self.kept, &run);
        self.kept = next.into_iter().filter_map(|(k, e)| Some((k, e?))).collect();
        serde_json::from_str(&result.to_json()).unwrap()
    }
}

fn brand(site: &str, colour: &str, font: &str) -> Json {
    json!({ "site": site, "brand_name": "Acme", "primary_colour": colour, "heading_font": font,
            "palette": ["#ffffff", colour], "checked_at": "2026-12-14T09:00:00Z" })
}

#[test]
fn the_first_run_is_kept_quietly_and_the_next_tells_each_change_field_by_field() {
    let mut steps = Steps::new(settings(10, 1));
    steps.ignore = vec!["checked_at".to_owned()];
    let first = steps.run(
        "r1",
        vec![
            item(brand("acme.com", "#0B5FBF", "Inter"), &["checked_at"], None),
            item(brand("bolt.io", "#12864A", "Lato"), &["checked_at"], None),
        ],
    );
    assert_eq!(first["first_run"], true);
    assert_eq!(first["new"], json!([]));
    assert_eq!(first["summary"], "");
    assert_eq!(first["counts"]["new"], 0);
    let mut later = brand("acme.com", "#1A73E8", "Roboto");
    later["checked_at"] = json!("2026-12-15T09:00:00Z");
    let mut bolt = brand("bolt.io", "#12864A", "Lato");
    bolt["checked_at"] = json!("2026-12-15T09:00:00Z");
    let second = steps.run(
        "r2",
        vec![
            item(later, &["checked_at"], None),
            item(bolt, &["checked_at"], None),
        ],
    );
    assert_eq!(second["first_run"], false);
    let changed = &second["changed"][0];
    assert_eq!(changed["key"], "acme.com");
    assert_eq!(
        changed["changes"],
        json!([
            {"field": "primary_colour", "before": "#0B5FBF", "after": "#1A73E8"},
            {"field": "heading_font", "before": "Inter", "after": "Roboto"},
            {"field": "palette", "before": ["#ffffff", "#0B5FBF"], "after": ["#ffffff", "#1A73E8"]}
        ])
    );
    assert_eq!(
        changed["summary"],
        "primary colour #0B5FBF → #1A73E8; heading font Inter → Roboto; palette [\"#ffffff\",\"#0B5FBF\"] → [\"#ffffff\",\"#1A73E8\"]"
    );
    // The ignored field changed too, and is not told; bolt.io is unchanged.
    assert_eq!(second["unchanged"], json!(["bolt.io"]));
    assert_eq!(second["counts"]["changed"], 1);
    assert_eq!(
        second["different"][0]["fields"],
        json!(["primary_colour", "heading_font", "palette"])
    );
    assert!(
        second["summary"]
            .as_str()
            .unwrap()
            .starts_with("acme.com: primary colour")
    );
    // Its history keeps the change.
    let acme = steps.kept.iter().find(|(k, _)| k == "acme.com").unwrap();
    assert_eq!(acme.1.history.len(), 1);
}

#[test]
fn report_first_tells_the_first_run_s_items_as_new() {
    let mut steps = Steps::new(LastTime {
        report_first: true,
        ..settings(10, 1)
    });
    let first = steps.run("r1", vec![item(brand("acme.com", "#0B5FBF", "Inter"), &[], None)]);
    assert_eq!(first["first_run"], true);
    assert_eq!(first["new"][0]["site"], "acme.com");
    assert_eq!(first["only_in_a"][0]["site"], "acme.com");
    assert_eq!(first["summary"], "New: acme.com.");
}

#[test]
fn rules_set_colour_number_and_url_take_the_noise_out() {
    let mut steps = Steps::new(settings(10, 1));
    steps.rules = vec![
        ("palette".to_owned(), rule(As::Set, None)),
        (
            "primary_colour".to_owned(),
            rule(As::Colour, Some(Within::Amount(Decimal::from(3)))),
        ),
        (
            "price".to_owned(),
            rule(As::Number, Some(Within::Share(Decimal::new(1, 2)))),
        ),
        ("logo_url".to_owned(), rule(As::Url, None)),
    ];
    let one = |palette: Json, colour: &str, price: Json, logo: &str| {
        item(
            json!({"site": "acme.com", "palette": palette, "primary_colour": colour, "price": price, "logo_url": logo}),
            &[],
            None,
        )
    };
    steps.run(
        "r1",
        vec![one(
            json!(["#fff", "#000"]),
            "#0B5FBF",
            json!(100),
            "https://Acme.com/logo.png?v=1",
        )],
    );
    // Reordered, a shade apart, 0.5% dearer as text, the same logo with a cache-buster and a tracker: alike.
    let quiet = steps.run(
        "r2",
        vec![one(
            json!(["#000", "#fff"]),
            "rgb(12, 95, 191)",
            json!("100.50"),
            "https://acme.com/logo.png?v=123&utm_source=mail#top",
        )],
    );
    assert_eq!(quiet["unchanged"], json!(["acme.com"]), "{quiet}");
    // 2% dearer, and another colour: told.
    let told = steps.run(
        "r3",
        vec![one(
            json!(["#000", "#fff"]),
            "#1A73E8",
            json!(102),
            "https://acme.com/logo.png",
        )],
    );
    let fields: Vec<&str> = told["changed"][0]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, ["primary_colour", "price"], "{told}");
}

#[test]
fn a_nested_change_is_named_by_its_path_and_json_names_list_items() {
    let mut steps = Steps::new(settings(10, 1));
    steps.rules = vec![("tags".to_owned(), rule(As::Json, None))];
    steps.ignore = vec!["address.checked".to_owned()];
    let one = |city: &str, checked: &str, tags: Json| {
        item(
            json!({"site": "acme.com", "address": {"city": city, "zip": "10115", "checked": checked}, "tags": tags}),
            &[],
            None,
        )
    };
    steps.run("r1", vec![one("Berlin", "mon", json!(["a", "b", "c"]))]);
    let told = steps.run("r2", vec![one("Hamburg", "tue", json!(["a", "b", "d"]))]);
    assert_eq!(
        told["changed"][0]["changes"],
        json!([
            {"field": "address.city", "before": "Berlin", "after": "Hamburg"},
            {"field": "tags[2]", "before": "c", "after": "d"}
        ])
    );
    assert_eq!(told["different"][0]["fields"], json!(["address", "tags"]));
}

#[test]
fn an_item_that_could_not_be_read_is_kept_apart_and_its_copy_stays() {
    let mut steps = Steps::new(settings(10, 1));
    steps.run("r1", vec![item(brand("acme.com", "#0B5FBF", "Inter"), &[], None)]);
    let down = steps.run(
        "r2",
        vec![item(
            json!({"site": "acme.com", "error": "timed out"}),
            &[],
            Some("timed out"),
        )],
    );
    assert_eq!(down["failed"][0]["error"], "timed out");
    assert_eq!(down["failed"][0]["last"]["primary_colour"], "#0B5FBF");
    assert_eq!(down["changed"], json!([]));
    assert_eq!(down["missing"], json!([]));
    assert_eq!(down["summary"], "Could not read: acme.com (timed out).");
    // Read again, it is compared with the copy kept before it failed.
    let back = steps.run("r3", vec![item(brand("acme.com", "#0B5FBF", "Inter"), &[], None)]);
    assert_eq!(back["unchanged"], json!(["acme.com"]), "{back}");
    // A blank key and a key twice are failed too.
    let odd = steps.run(
        "r4",
        vec![
            item(brand("acme.com", "#0B5FBF", "Inter"), &[], None),
            item(json!({"site": "", "brand_name": "x"}), &[], None),
            item(brand("acme.com", "#000000", "Inter"), &[], None),
        ],
    );
    assert_eq!(odd["failed"][0]["error"], "its site is blank");
    assert_eq!(odd["failed"][1]["error"], "the same site as an item before it");
    assert_eq!(odd["unchanged"], json!(["acme.com"]));
}

#[test]
fn an_item_is_gone_after_missing_three_runs_in_a_row_and_new_when_it_comes_back() {
    let mut steps = Steps::new(settings(10, 3));
    let both = || {
        vec![
            item(brand("acme.com", "#0B5FBF", "Inter"), &[], None),
            item(brand("bolt.io", "#12864A", "Lato"), &[], None),
        ]
    };
    let acme = || vec![item(brand("acme.com", "#0B5FBF", "Inter"), &[], None)];
    steps.run("r1", both());
    let one = steps.run("r2", acme());
    assert_eq!(one["missing"][0]["key"], "bolt.io");
    assert_eq!(one["missing"][0]["runs"], 1);
    // Back after one run away: not new, not changed.
    let back = steps.run("r3", both());
    assert_eq!(back["unchanged"], json!(["acme.com", "bolt.io"]));
    steps.run("r4", acme());
    steps.run("r5", acme());
    let gone = steps.run("r6", acme());
    assert_eq!(gone["gone"][0]["site"], "bolt.io");
    assert_eq!(gone["only_in_b"][0]["site"], "bolt.io");
    assert_eq!(gone["summary"], "Gone: bolt.io.");
    assert_eq!(gone["missing"], json!([]));
    let after = steps.run("r7", acme());
    assert_eq!(after["gone"], json!([]));
    assert!(steps.kept.iter().all(|(k, _)| k != "bolt.io"));
    let returned = steps.run("r8", both());
    assert_eq!(returned["new"][0]["site"], "bolt.io");
}

#[test]
fn history_keeps_the_last_versions_only() {
    let mut steps = Steps::new(settings(2, 1));
    for (i, font) in ["Inter", "Lato", "Roboto", "Arial", "Georgia"].iter().enumerate() {
        steps.run(
            &format!("r{i}"),
            vec![item(brand("acme.com", "#0B5FBF", font), &[], None)],
        );
    }
    let history = &steps.kept[0].1.history;
    assert_eq!(history.len(), 2);
    let last: Json = serde_json::from_str(&history[1].to_json()).unwrap();
    assert_eq!(
        last["changes"][0],
        json!({"field": "heading_font", "before": "Arial", "after": "Georgia"})
    );
    let none = Steps::new(settings(0, 1));
    assert_eq!(none.settings.history, 0);
}

#[test]
fn a_run_repeated_after_a_crash_is_told_the_same() {
    let mut steps = Steps::new(settings(10, 2));
    steps.run(
        "r1",
        vec![
            item(brand("acme.com", "#0B5FBF", "Inter"), &[], None),
            item(brand("bolt.io", "#12864A", "Lato"), &[], None),
        ],
    );
    let second = || {
        vec![
            item(brand("acme.com", "#1A73E8", "Inter"), &[], None),
            item(brand("cyan.dev", "#00FFFF", "Inter"), &[], None),
        ]
    };
    let first_try = steps.run("r2", second());
    let again = steps.run("r2", second());
    for part in ["changed", "new", "missing", "unchanged", "summary"] {
        assert_eq!(first_try[part], again[part], "{part}");
    }
    assert_eq!(steps.kept[0].1.history.len(), 1, "one version, not two");
    // The next run goes on from the repeat.
    let third = steps.run("r3", second());
    assert_eq!(third["unchanged"], json!(["acme.com", "cyan.dev"]));
    assert_eq!(third["gone"][0]["site"], "bolt.io");
    // The first run repeated is still the first.
    let mut fresh = Steps::new(settings(10, 1));
    fresh.run("f1", second());
    let repeated = fresh.run("f1", second());
    assert_eq!(repeated["first_run"], true);
    assert_eq!(repeated["new"], json!([]));
}

#[test]
fn kept_entries_read_back_as_they_were_written() {
    let mut steps = Steps::new(settings(10, 3));
    steps.run("r1", vec![item(brand("acme.com", "#0B5FBF", "Inter"), &[], None)]);
    steps.run("r2", vec![item(brand("acme.com", "#1A73E8", "Inter"), &[], None)]);
    steps.run("r3", Vec::new());
    let (key, entry) = &steps.kept[0];
    assert_eq!(key, "acme.com");
    let read = Entry::read(&entry.value()).unwrap();
    assert_eq!(read.value().to_json(), entry.value().to_json());
    assert_eq!(read.missing, 1);
    assert_eq!(read.before.as_ref().unwrap().run, "r3");
}

#[test]
fn keys_of_several_fields_are_kept_apart_and_shown_as_a_record() {
    let r = record(&json!({"site": "acme.com", "page": "/pricing", "x": 1}));
    let (id, shown) = key_of(&r, &["site", "page"]).unwrap();
    assert_eq!(id, r#"["acme.com","/pricing"]"#);
    assert_eq!(shown.to_json(), r#"{"site":"acme.com","page":"/pricing"}"#);
    assert!(key_of(&r, &["site", "missing"]).is_none());
    assert_eq!(key_of(&r, &["x"]).unwrap().0, "1");
}

#[test]
fn colours_are_read_in_each_way_and_measured_in_oklab() {
    for same in [
        "#0b5fbf",
        "#0B5FBF",
        "rgb(11, 95, 191)",
        "rgba(11,95,191,1)",
        "rgb(11 95 191 / 100%)",
    ] {
        assert!(
            colour::alike(&Value::text("#0b5fbf"), &Value::text(same), None),
            "{same}"
        );
    }
    assert!(colour::alike(&Value::text("white"), &Value::text("#fff"), None));
    assert!(colour::alike(
        &Value::text("RebeccaPurple"),
        &Value::text("#663399"),
        None
    ));
    assert!(!colour::alike(
        &Value::text("#0b5fbf"),
        &Value::text("#1a73e8"),
        None
    ));
    let black = colour::of("black").unwrap();
    let white = colour::of("white").unwrap();
    assert!((colour::distance(black, white) - 100.0).abs() < 0.01);
    let near = colour::distance(colour::of("#0b5fbf").unwrap(), colour::of("#0c5fbf").unwrap());
    assert!(near < 1.0, "{near}");
    // Not colours: compared as text, capitals aside.
    assert!(colour::alike(
        &Value::text(" Brand Blue "),
        &Value::text("brand blue"),
        None
    ));
    assert!(colour::of("#12345").is_none());
    assert!(colour::of("rgb(300, 0, 0)").is_none());
}

#[test]
fn addresses_lose_only_what_tracks_a_visit_or_busts_a_cache() {
    let u = |s: &str| url_of(&Value::text(s));
    assert_eq!(
        u("HTTPS://Acme.COM/a?b=2&a=1&utm_source=x&gclid=9#top"),
        "https://acme.com/a?a=1&b=2"
    );
    assert_eq!(
        u("https://acme.com/logo.png?v=123"),
        u("https://acme.com/logo.png")
    );
    // What picks the page stays.
    assert_ne!(u("https://acme.com/p?id=1"), u("https://acme.com/p?id=2"));
    assert_ne!(u("https://acme.com/a"), u("https://acme.com/b"));
    assert_eq!(u(" not an address "), "not an address");
}

#[test]
fn two_lists_take_rules_too() {
    let step = crate::data::CompareStep {
        a: crate::template::Template::compile("{{ value.a }}", "cel").unwrap(),
        b: Some(crate::template::Template::compile("{{ value.b }}", "cel").unwrap()),
        on: vec![("sku".to_owned(), "sku".to_owned())],
        fields: None,
        ignore: Vec::new(),
        loosely: false,
        rules: vec![
            (
                "price".to_owned(),
                rule(As::Number, Some(Within::Share(Decimal::new(1, 2)))),
            ),
            (
                "name".to_owned(),
                Rule {
                    kind: As::Text,
                    within: None,
                    case: false,
                },
            ),
        ],
        last_time: None,
    };
    let a = Value::from_json(
        &json!([{"sku": 1, "price": 100.5, "name": "Mug"}, {"sku": 2, "price": 110, "name": "Cup"}]),
    );
    let b = Value::from_json(
        &json!([{"sku": 1, "price": "100", "name": "MUG "}, {"sku": 2, "price": 100, "name": "Cup"}]),
    );
    let out: Json = serde_json::from_str(&super::compare(&step, a, b).unwrap().to_json()).unwrap();
    assert_eq!(out["same"][0]["sku"], 1);
    assert_eq!(out["different"][0]["fields"], json!(["price"]));
}
