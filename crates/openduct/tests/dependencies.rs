// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What uses what, end to end: three workflows - one calling a service with a credential, reading variables and
//! writing a topic; one running it; one started by the topic. Each one's uses (said to be there or missing) and the
//! workflows that use it; and for a credential, a variable, a workflow and a topic, the workflows that use it.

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
use studio::{call, owner, start, stop};

fn made(studio: &str, signed: &[String], definition: &Value) -> String {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    made.body["id"].as_str().unwrap().to_owned()
}

fn names(list: &Value) -> Vec<String> {
    let mut out: Vec<String> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["name"].as_str().unwrap().to_owned())
        .collect();
    out.sort();
    out
}

#[test]
fn a_workspace_says_what_uses_what() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let key = json!({ "name": "shop", "kind": "bearer", "fields": { "token": "made-up" } });
    assert_eq!(
        call(&studio, &ada, "POST", "/api/credentials", Some(&key.to_string())).status,
        201
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "PUT",
            "/api/variables",
            Some(r#"{"values": {"region": "eu"}}"#)
        )
        .status,
        200
    );

    let orders = made(
        &studio,
        &ada,
        &json!({ "name": "Orders", "format": 2, "trigger": "manual", "steps": [
        { "name": "fetch", "http": { "credential": "shop", "url": "https://shop.example/{{ vars.region }}/{{ vars.missing }}" } },
        { "name": "out", "topic": { "name": "orders.done" } }
    ] }),
    );
    let caller = made(
        &studio,
        &ada,
        &json!({ "name": "Nightly", "trigger": "manual", "steps": [
        { "name": "call", "run_workflow": { "workflow": orders } }
    ] }),
    );
    let _reader = made(
        &studio,
        &ada,
        &json!({ "name": "Ship", "trigger": { "topic": { "name": "orders.done" } }, "steps": [
        { "name": "a", "set": { "x": 1 } }
    ] }),
    );

    let uses = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workflows/{orders}/uses"),
        None,
    );
    assert_eq!(uses.status, 200, "{}", uses.body);
    assert_eq!(
        uses.body["uses"]["credentials"],
        json!([{ "name": "shop", "there": true }])
    );
    assert_eq!(
        uses.body["uses"]["variables"],
        json!([
            { "name": "missing", "there": false }, { "name": "region", "there": true }
        ])
    );
    assert_eq!(
        uses.body["uses"]["topics"],
        json!({ "read": [], "written": ["orders.done"] })
    );
    assert_eq!(names(&uses.body["used_by"]), ["Nightly", "Ship"]);
    let nightly = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workflows/{caller}/uses"),
        None,
    );
    assert_eq!(
        nightly.body["uses"]["workflows"],
        json!([{ "id": orders, "name": "Orders", "there": true }])
    );
    assert!(nightly.body["used_by"].as_array().unwrap().is_empty());

    let asked = |query: &str| call(&studio, &ada, "GET", &format!("/api/dependencies?{query}"), None).body;
    assert_eq!(names(&asked("credential=shop")["workflows"]), ["Orders"]);
    assert_eq!(names(&asked("variable=region")["workflows"]), ["Orders"]);
    assert_eq!(
        names(&asked(&format!("workflow={orders}"))["workflows"]),
        ["Nightly"]
    );
    let topic = asked("topic=orders.done");
    assert_eq!(names(&topic["workflows"]), ["Orders", "Ship"]);
    assert!(
        topic["workflows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["name"] == "Ship" && w["how"] == "reads it")
    );
    assert!(
        asked("credential=nothing")["workflows"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        call(&studio, &ada, "GET", "/api/dependencies?workflow=nope", None).status,
        404
    );

    let every = asked("");
    assert_eq!(every["credential"]["shop"][0]["name"], "Orders");
    assert_eq!(every["workflow"][orders.as_str()][0]["name"], "Nightly");
    assert_eq!(names(&every["topic"]["orders.done"]), ["Orders", "Ship"]);
    stop(running);
}
