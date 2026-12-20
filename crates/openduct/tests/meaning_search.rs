// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Vector columns in `openduct start`: a table with one made in the studio (of a set length, and of any one length),
//! rows added and refused by their vectors' length, a workflow's runs at once keeping notes and finding the nearest -
//! after a `where`, with their scores, a test run too - the vectors exported, and all of it read back after a restart.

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
use studio::{JSON, call, http, owner, start, stop, until};

fn sign_in(studio: &str) -> Vec<String> {
    let body = json!({ "email": "Ada@Example.com", "password": "correct horse battery" }).to_string();
    let signed = http(studio, "POST", "/api/sign-in", &[JSON], Some(&body));
    assert_eq!(signed.status, 200, "{}", signed.body);
    vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
}

fn error(answer: &studio::Answer) -> String {
    answer.body["error"].as_str().unwrap_or_default().to_owned()
}

/// Each note's text and vector: three directions, each a little apart.
const NOTES: [(&str, &str, [f64; 3]); 4] = [
    ("Buy milk", "telegram", [1.0, 0.0, 0.0]),
    ("Flight to Paris on Tuesday", "form", [0.0, 1.0, 0.1]),
    ("Paris hotel booked", "telegram", [0.0, 0.9, 0.3]),
    ("Dentist at nine", "form", [0.0, 0.0, 1.0]),
];

/// A note kept (a test run works it out and writes nothing), and the notes nearest a vector found - of one source,
/// when the run names one.
fn workflow() -> Value {
    json!({
        "format": 2,
        "name": "Notes",
        "trigger": "manual",
        "steps": [
            { "name": "keep", "table": { "name": "notes", "action": "insert",
                "row": { "text": "{{ value.text }}", "source": "{{ value.source }}", "embedding": "{{ value.vector }}" } } },
            { "name": "found", "table": { "name": "notes", "action": "get",
                "where": "{{ Or(IsBlank(value.from), row.source = value.from) }}",
                "nearest": { "column": "embedding", "to": "{{ value.to }}", "limit": 2, "min_score": 0.3 } } },
        ],
    })
}

/// The vector of the row whose text is `text`, of a page of rows (the runs at once added them in any order).
fn vector_of(page: &Value, text: &str) -> Value {
    page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["text"] == text)
        .unwrap()["embedding"]
        .clone()
}

fn texts(found: &Value) -> Vec<&str> {
    found
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["text"].as_str().unwrap())
        .collect()
}

#[test]
fn a_vector_column_is_made_written_searched_exported_and_kept() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let post = |path: &str, body: &Value| call(&studio, &signed, "POST", path, Some(&body.to_string()));

    // Lengths a column cannot have, and a length on a column that is not a vector, are refused, saying why.
    for (columns, says) in [
        (
            json!([{ "name": "embedding", "type": "vector", "dimensions": 0 }]),
            "from 1 to 4096, not 0",
        ),
        (
            json!([{ "name": "embedding", "type": "vector", "dimensions": 5000 }]),
            "from 1 to 4096, not 5000",
        ),
        (
            json!([{ "name": "embedding", "type": "vector", "dimensions": "many" }]),
            "a whole number",
        ),
        (
            json!([{ "name": "text", "type": "text", "dimensions": 3 }]),
            "a text column has none",
        ),
        (
            json!([{ "name": "embedding", "type": "vectors" }]),
            "json or vector, not \"vectors\"",
        ),
    ] {
        let refused = post("/api/tables", &json!({ "name": "wrong", "columns": columns }));
        assert_eq!(refused.status, 422, "{}", refused.body);
        assert!(error(&refused).contains(says), "{says}: {}", refused.body);
    }
    let made = post(
        "/api/tables",
        &json!({ "name": "notes", "columns": [
            { "name": "text", "type": "text" },
            { "name": "source", "type": "text" },
            { "name": "embedding", "type": "vector", "dimensions": 3 },
        ] }),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    assert_eq!(
        made.body["columns"][2],
        json!({ "name": "embedding", "type": "vector", "dimensions": 3 })
    );

    // Rows added by hand: a vector of the wrong length, or not of numbers, refused, and nothing of the request kept.
    for (vector, says) in [
        (json!([1, 0]), "a vector of 2 numbers, not 3"),
        (json!([1, "two", 3]), "number 2 of the vector"),
        (json!("milk"), "is not a vector"),
    ] {
        let refused = post(
            "/api/tables/notes/rows",
            &json!({ "rows": [{ "text": "fine", "embedding": [1, 2, 3] }, { "text": "x", "embedding": vector }] }),
        );
        assert_eq!(refused.status, 422, "{}", refused.body);
        assert!(error(&refused).contains(says), "{says}: {}", refused.body);
    }
    let listed = call(&studio, &signed, "GET", "/api/tables/notes/rows", None);
    assert_eq!(listed.body["total"], 0, "{}", listed.body);

    // A workflow's runs at once keep the notes.
    let created = post("/api/workflows", &json!({ "definition": workflow() }));
    assert_eq!(created.status, 201, "{}", created.body);
    let id = created.body["id"].as_str().unwrap().to_owned();
    let on = post(&format!("/api/workflows/{id}/active"), &json!({ "active": true }));
    assert_eq!(on.status, 200, "{}", on.body);
    for (text, source, vector) in NOTES {
        let queued = post(
            &format!("/api/workflows/{id}/run"),
            &json!({ "input": { "text": text, "source": source, "vector": vector, "to": vector } }),
        );
        assert_eq!(queued.status, 202, "{}", queued.body);
    }
    until(60, "four runs done", || {
        let runs = call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/runs"),
            None,
        );
        let all = runs.body["runs"].as_array().cloned().unwrap_or_default();
        if let Some(failed) = all.iter().find(|r| r["status"] == "failed") {
            panic!("a run failed: {failed}");
        }
        all.iter().filter(|r| r["status"] == "done").count() == 4
    });
    let listed = call(&studio, &signed, "GET", "/api/tables/notes/rows?sort=id", None);
    assert_eq!(listed.body["total"], 4, "{}", listed.body);
    assert_eq!(
        vector_of(&listed.body, "Flight to Paris on Tuesday"),
        json!([0, 1, 0.1]),
        "as it was written"
    );

    // A run's search: nearest first, each with its score and without its vector; then only the ones a where keeps.
    let search = |input: Value| {
        let test = post(&format!("/api/workflows/{id}/test"), &json!({ "input": input }));
        assert_eq!(test.status, 200, "{}", test.body);
        assert_eq!(test.body["run"]["status"], "done", "{}", test.body);
        test.body["run"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "found")
            .unwrap()["result"]
            .clone()
    };
    let found = search(json!({ "to": [0, 1, 0.2] }));
    assert_eq!(
        texts(&found),
        ["Flight to Paris on Tuesday", "Paris hotel booked"]
    );
    assert!(found[0]["score"].as_f64().unwrap() > found[1]["score"].as_f64().unwrap());
    assert!(found[0].get("embedding").is_none(), "{found}");
    assert_eq!(
        texts(&search(json!({ "to": [0, 1, 0.2], "from": "telegram" }))),
        ["Paris hotel booked"]
    );
    // Nothing near enough, and a where that leaves no row: none found.
    assert_eq!(search(json!({ "to": [-1, 0, 0] })), json!([]));
    assert_eq!(search(json!({ "to": [0, 1, 0], "from": "email" })), json!([]));

    // Exported: the vector as its list of numbers, which an import reads back.
    let exported = call(&studio, &signed, "GET", "/api/tables/notes/export?as=json", None);
    let csv = exported.body["csv"].as_str().unwrap();
    assert!(csv.contains(r#",Buy milk,telegram,"[1,0,0]","#), "{csv}");
    let imported = post(
        "/api/tables/notes/import",
        &json!({ "csv": "text,embedding\nimported,\"[0.5,0.5,0]\"\n" }),
    );
    assert_eq!(imported.status, 200, "{}", imported.body);
    assert_eq!(imported.body["added"], 1);

    // A column of any one length: the first vector sets it, until none is left.
    let any = post(
        "/api/tables",
        &json!({ "name": "loose", "columns": [{ "name": "v", "type": "vector" }] }),
    );
    assert_eq!(any.status, 201, "{}", any.body);
    assert_eq!(any.body["columns"][0], json!({ "name": "v", "type": "vector" }));
    let first = post("/api/tables/loose/rows", &json!({ "rows": [{ "v": [1, 2] }] }));
    assert_eq!(first.status, 200, "{}", first.body);
    let longer = post("/api/tables/loose/rows", &json!({ "rows": [{ "v": [1, 2, 3] }] }));
    assert_eq!(longer.status, 422, "{}", longer.body);
    assert!(
        error(&longer).contains("a vector of 3 numbers, but the column's vectors have 2"),
        "{}",
        longer.body
    );
    // A text column made a vector column: its texts must each be a vector.
    let retyped = call(
        &studio,
        &signed,
        "PUT",
        "/api/tables/notes",
        Some(
            &json!({ "columns": [
            { "name": "text", "type": "vector", "dimensions": 3 },
            { "name": "source", "type": "text" },
            { "name": "embedding", "type": "vector", "dimensions": 3 },
        ] })
            .to_string(),
        ),
    );
    assert_eq!(retyped.status, 422, "{}", retyped.body);
    assert!(error(&retyped).contains("is not a vector"), "{}", retyped.body);

    // Kept: after a restart, the rows and their vectors are as they were, and a search finds the same.
    stop(running);
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = sign_in(&studio);
    let listed = call(&studio, &signed, "GET", "/api/tables/notes/rows?sort=id", None);
    assert_eq!(listed.body["total"], 5, "{}", listed.body);
    assert_eq!(
        vector_of(&listed.body, "Flight to Paris on Tuesday"),
        json!([0, 1, 0.1])
    );
    let tables = call(&studio, &signed, "GET", "/api/tables", None);
    let notes = tables.body["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "notes")
        .unwrap()
        .clone();
    assert_eq!(
        notes["columns"][2],
        json!({ "name": "embedding", "type": "vector", "dimensions": 3 }),
        "{notes}"
    );
    let test = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(&json!({ "input": { "to": [0, 1, 0.2] } }).to_string()),
    );
    assert_eq!(test.status, 200, "{}", test.body);
    let found = &test.body["run"]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "found")
        .unwrap()["result"];
    assert_eq!(texts(found), ["Flight to Paris on Tuesday", "Paris hotel booked"]);
    stop(running);
}
