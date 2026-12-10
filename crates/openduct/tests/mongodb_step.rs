// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `mongodb` step in `openduct start`: a MongoDB credential sealed by the studio, a workflow that finds and
//! inserts documents run for real against a stand-in that speaks MongoDB's protocol
//! (crates/openduct-flow/tests/stand_in/mongo.rs), a test run that sends nothing, and a step written wrongly refused
//! when the workflow is checked.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use mongodb::bson;

#[path = "../../openduct-flow/tests/stand_in/mongo.rs"]
#[allow(dead_code, unreachable_pub)]
mod mongo;

use serde_json::{Value, json};
use studio::{call, owner, start_with, until};

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

#[test]
fn a_mongodb_step_runs_through_the_studio() {
    let (port, held) = mongo::start(vec![
        bson::doc! { "_id": 1, "number": "A-1", "status": "open", "total": 120 },
        bson::doc! { "_id": 2, "number": "A-2", "status": "paid", "total": 80 },
    ]);
    let data = tempfile::tempdir().unwrap();
    // The stand-in is on this machine: workflows may reach it only when OpenDuct is told they may.
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);

    let sealed = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(
            &json!({ "name": "shop-mongo", "kind": "mongodb", "fields": {
                "url": format!("mongodb://127.0.0.1:{port}"), "username": "shop", "password": "made-up-secret", "tls": "false",
            } })
            .to_string(),
        ),
    );
    assert_eq!(sealed.status, 201, "{}", sealed.body);
    let listed = call(&studio, &signed, "GET", "/api/credentials", None);
    assert!(!listed.body.to_string().contains("made-up-secret"));

    // Written wrongly: refused when the workflow is checked, before anything runs.
    let wrong = call(
        &studio,
        &signed,
        "POST",
        "/api/check",
        Some(
            &json!({ "definition": { "name": "x", "steps": [
                { "name": "q", "mongodb": { "credential": "shop-mongo", "collection": "orders", "action": "find" } },
            ] } })
            .to_string(),
        ),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    assert!(
        wrong.body.to_string().contains("database.collection"),
        "{}",
        wrong.body
    );

    // A credential that signs in is not answered by the stand-in, which has no sign-in: a second, without one.
    let open = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(
            &json!({ "name": "local-mongo", "kind": "mongodb", "fields": { "url": format!("mongodb://127.0.0.1:{port}") } })
                .to_string(),
        ),
    );
    assert_eq!(open.status, 201, "{}", open.body);
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(
            &json!({ "definition": { "format": 2, "name": "Orders", "trigger": { "manual": {} }, "steps": [
                { "name": "open", "mongodb": { "credential": "local-mongo", "collection": "shop.orders", "action": "find", "filter": { "status": "open" } } },
                { "name": "add", "mongodb": { "credential": "local-mongo", "collection": "shop.orders", "action": "insert",
                  "document": { "number": "{{ value.number }}", "status": "open", "total": "{{ value.total }}" } } },
            ] } })
            .to_string(),
        ),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();

    // A test run: nothing reaches the server; the step shows what it would send.
    let tested = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(r#"{"input": {"number": "A-3", "total": 45}}"#),
    );
    assert_eq!(tested.status, 200, "{}", tested.body);
    let run = &tested.body["run"];
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(run["steps"][1]["result"]["test"], "not sent", "{run}");
    assert_eq!(run["steps"][1]["result"]["command"]["documents"][0]["total"], 45);
    assert!(
        held.lock().unwrap().asked.is_empty(),
        "a test run reaches no server"
    );

    // A run for real.
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {"number": "A-3", "total": 45}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(30, "the run", || !runs(&studio, &signed, &id).is_empty());
    let run = runs(&studio, &signed, &id)[0].clone();
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(
        run["steps"][0]["result"]["documents"],
        json!([{ "_id": 1, "number": "A-1", "status": "open", "total": 120 }])
    );
    assert_eq!(run["steps"][1]["result"]["inserted"], 1);
    let held = held.lock().unwrap();
    assert_eq!(held.docs.len(), 3);
    assert_eq!(held.docs[2].get_i32("total").unwrap(), 45);

    // The credential's form says what it is for.
    let kinds = call(&studio, &signed, "GET", "/api/credential-kinds", None);
    let mongodb = kinds.body["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["kind"] == "mongodb")
        .unwrap()
        .clone();
    assert!(mongodb.to_string().contains("the mongodb step"), "{mongodb}");
}
