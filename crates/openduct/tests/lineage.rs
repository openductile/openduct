// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Lineage, end to end: `openduct start`, a workflow that takes orders over a webhook and writes them to a topic, a
//! second started by that topic that writes shipments to another, and a third whose first step fails. Each run is
//! on disk as OpenLineage events, one a line, in `<log directory>/lineage`: a START and how it ended, the job, the
//! run, and the data sets by name - the first workflow's output is the second's input, which is what a lineage
//! backend joins them by - and nothing of the orders themselves. A step that did not run wrote nothing.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::{Value, json};
use studio::{call, owner, start, stop, until};

fn events_in(dir: &std::path::Path) -> Vec<Value> {
    let Ok(files) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    files
        .filter_map(Result::ok)
        .flat_map(|f| {
            std::fs::read_to_string(f.path())
                .unwrap_or_default()
                .lines()
                .map(|l| serde_json::from_str::<Value>(l).expect("each line is an event of its own"))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn names(sets: &Value) -> Vec<String> {
    sets.as_array()
        .unwrap()
        .iter()
        .map(|s| {
            assert_eq!(s["namespace"], "openduct");
            s["name"].as_str().unwrap().to_owned()
        })
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn each_run_says_in_the_open_format_what_it_read_and_what_it_wrote() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let workspace = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let make = |definition: Value| {
        let made = call(
            &studio,
            &ada,
            "POST",
            "/api/workflows",
            Some(&json!({ "definition": definition }).to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
        let id = made.body["id"].as_str().unwrap().to_owned();
        let on = call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workflows/{id}/active"),
            Some(r#"{"active": true}"#),
        );
        assert_eq!(on.status, 200, "{}", on.body);
        id
    };
    let take = make(json!({
        "name": "Take an order", "trigger": { "webhook": { "token": "" } },
        "steps": [{ "name": "keep", "topic": { "name": "orders", "key": "{{ value.order }}",
            "value": { "order": "{{ value.order }}", "customer": "{{ value.customer }}" } } }]
    }));
    let ship = make(json!({
        "name": "Ship an order", "trigger": { "topic": { "name": "orders", "start": "earliest" } },
        "steps": [{ "name": "send", "topic": { "name": "shipments", "key": "{{ value.order }}",
            "value": { "order": "{{ value.order }}" } } }]
    }));
    let broken = make(json!({
        "name": "Refuse an order", "trigger": { "webhook": { "token": "" } },
        "steps": [
            { "name": "check", "stop": { "error": "no such customer" } },
            { "name": "never", "topic": { "name": "refunds", "value": { "order": "{{ value.order }}" } } },
        ]
    }));
    let hook = |id: &str| {
        call(&studio, &ada, "GET", &format!("/api/workflows/{id}"), None).body["hook"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let order = r#"{"order": "A-1042", "customer": "a customer's own name"}"#;
    assert_eq!(
        studio::http(&studio, "POST", &hook(&take), &[studio::JSON], Some(order)).status,
        202
    );
    assert_eq!(
        studio::http(&studio, "POST", &hook(&broken), &[studio::JSON], Some(order)).status,
        202
    );

    let dir = data.path().join("logs").join("lineage");
    let mut events = Vec::new();
    until(60, "the three runs' events on disk", || {
        events = events_in(&dir);
        events.len() >= 6
    });
    assert_eq!(events.len(), 6, "{events:#?}");
    let of = |id: &str| -> Vec<&Value> {
        events
            .iter()
            .filter(|e| e["job"]["name"].as_str().unwrap().ends_with(&format!("({id})")))
            .collect()
    };
    let (orders, shipments) = (
        format!("topics/w.{workspace}.orders"),
        format!("topics/w.{workspace}.shipments"),
    );

    // What every event has, as the standard asks.
    for event in &events {
        assert_eq!(
            event["schemaURL"],
            "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/RunEvent"
        );
        assert!(event["producer"].as_str().unwrap().starts_with("https://"));
        assert_eq!(event["job"]["namespace"], "openduct");
        assert_eq!(event["job"]["facets"]["jobType"]["integration"], "OPENDUCT");
        let time = event["eventTime"].as_str().unwrap();
        assert!(
            time.len() == 24 && time.ends_with('Z') && time.starts_with("20"),
            "{time}"
        );
        let id: Vec<usize> = event["run"]["runId"]
            .as_str()
            .unwrap()
            .split('-')
            .map(str::len)
            .collect();
        assert_eq!(id, [8, 4, 4, 4, 12]);
    }

    // The first workflow: started by a request (no data set read), it wrote the orders topic.
    let taken = of(&take);
    assert_eq!(taken.len(), 2);
    assert_eq!(taken[0]["job"]["name"], format!("Take an order ({take})"));
    assert_eq!(
        (&taken[0]["eventType"], &taken[1]["eventType"]),
        (&json!("START"), &json!("COMPLETE"))
    );
    assert_eq!(taken[0]["run"]["runId"], taken[1]["run"]["runId"]);
    assert!(taken[0]["eventTime"].as_str() <= taken[1]["eventTime"].as_str());
    assert!(names(&taken[1]["inputs"]).is_empty());
    assert_eq!(names(&taken[1]["outputs"]), std::slice::from_ref(&orders));

    // The second: its input is the first's output - what joins them - and it wrote shipments.
    let shipped = of(&ship);
    assert_eq!(shipped.len(), 2);
    assert_eq!(shipped[1]["eventType"], "COMPLETE");
    assert_eq!(names(&shipped[1]["inputs"]), [orders]);
    assert_eq!(names(&shipped[1]["outputs"]), [shipments]);
    assert_ne!(shipped[0]["run"]["runId"], taken[0]["run"]["runId"]);

    // The third failed at its first step: the event says where and why, and the step that never ran wrote nothing.
    let refused = of(&broken);
    assert_eq!(refused.len(), 2);
    assert_eq!(refused[1]["eventType"], "FAIL");
    assert_eq!(
        refused[1]["run"]["facets"]["errorMessage"]["message"],
        "check: no such customer"
    );
    assert!(names(&refused[1]["outputs"]).is_empty());

    // Names only: nothing of an order is in an event.
    let everything = events.iter().map(Value::to_string).collect::<String>();
    for private in ["A-1042", "own name"] {
        assert!(!everything.contains(private), "{private} is in the lineage");
    }
    stop(running);
}

/// Data tables, a loop, a branch not taken, and two workspaces that use the same names: a table read is an input, a
/// table written an output; a topic written inside a loop counts; a step in the branch that was not taken does not;
/// and two workspaces' `orders` are two data sets, never joined.
#[test]
#[allow(clippy::too_many_lines)]
fn tables_loops_and_branches_are_told_truly_and_two_workspaces_names_are_never_joined() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let first = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = call(
        &studio,
        &ada,
        "POST",
        "/api/workspaces",
        Some(r#"{"name": "Second"}"#),
    );
    assert_eq!(other.status, 201, "{}", other.body);
    let second = other.body["id"].as_str().unwrap().to_owned();
    let mut in_second = ada.clone();
    in_second.push(format!("x-openduct-workspace: {second}"));

    for (name, csv) in [
        ("stock", "Sku,Left\nTOTE,5\nMUG,0\n"),
        ("reservations", "Order,Sku\n"),
    ] {
        let made = call(
            &studio,
            &ada,
            "POST",
            "/api/tables",
            Some(&json!({ "name": name, "csv": csv }).to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
    }
    let make = |signed: &[String], definition: Value| {
        let made = call(
            &studio,
            signed,
            "POST",
            "/api/workflows",
            Some(&json!({ "definition": definition }).to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
        let id = made.body["id"].as_str().unwrap().to_owned();
        let on = call(
            &studio,
            signed,
            "POST",
            &format!("/api/workflows/{id}/active"),
            Some(r#"{"active": true}"#),
        );
        assert_eq!(on.status, 200, "{}", on.body);
        let hook = call(&studio, signed, "GET", &format!("/api/workflows/{id}"), None).body["hook"]
            .as_str()
            .unwrap()
            .to_owned();
        (id, hook)
    };
    let (reserve, reserve_hook) = make(
        &ada,
        json!({
            "name": "Reserve stock", "trigger": { "webhook": { "token": "" } },
            "steps": [
                { "name": "have", "table": { "name": "stock", "action": "get" } },
                { "name": "each", "for_each": { "items": "value.lines", "steps": [
                    { "name": "picked", "topic": { "name": "picked", "value": { "sku": "{{ item.sku }}" } } },
                ]}},
                { "name": "enough", "if": { "when": "size(value.lines) > 5",
                    "then": [{ "name": "alert", "topic": { "name": "alerts", "value": { "order": "{{ value.order }}" } } }],
                    "else": [{ "name": "hold", "table": { "name": "reservations", "action": "insert",
                        "row": { "order": "{{ value.order }}", "sku": "TOTE" } } }] } },
            ]
        }),
    );
    let same = json!({
        "name": "Take an order", "trigger": { "webhook": { "token": "" } },
        "steps": [{ "name": "keep", "topic": { "name": "orders", "value": { "order": "{{ value.order }}" } } }]
    });
    let (in_first, first_hook) = make(&ada, same.clone());
    let (in_other, other_hook) = make(&in_second, same);

    let order = r#"{"order": "A-1042", "lines": [{"sku": "TOTE"}, {"sku": "MUG"}]}"#;
    for hook in [&reserve_hook, &first_hook, &other_hook] {
        assert_eq!(
            studio::http(&studio, "POST", hook, &[studio::JSON], Some(order)).status,
            202
        );
    }
    let dir = data.path().join("logs").join("lineage");
    let mut events = Vec::new();
    until(60, "the three runs' events on disk", || {
        events = events_in(&dir);
        events.len() >= 6
    });
    let ended = |id: &str| {
        events
            .iter()
            .find(|e| {
                e["eventType"] != "START" && e["job"]["name"].as_str().unwrap().ends_with(&format!("({id})"))
            })
            .unwrap_or_else(|| panic!("no end of {id} in {events:#?}"))
    };

    // A table read is an input; a table written and a topic written in a loop are outputs; the branch that was not
    // taken wrote nothing.
    let reserved = ended(&reserve);
    assert_eq!(reserved["eventType"], "COMPLETE", "{reserved}");
    assert_eq!(names(&reserved["inputs"]), [format!("tables/w.{first}.stock")]);
    assert_eq!(
        names(&reserved["outputs"]),
        [
            format!("tables/w.{first}.reservations"),
            format!("topics/w.{first}.picked")
        ]
    );
    assert!(!reserved.to_string().contains("alerts"));

    // Two workspaces, the same workflow and topic names: two jobs and two data sets.
    let (one, two) = (ended(&in_first), ended(&in_other));
    assert_eq!(names(&one["outputs"]), [format!("topics/w.{first}.orders")]);
    assert_eq!(names(&two["outputs"]), [format!("topics/w.{second}.orders")]);
    assert_ne!(one["job"]["name"], two["job"]["name"]);
    assert_ne!(one["run"]["runId"], two["run"]["runId"]);
    stop(running);
}
