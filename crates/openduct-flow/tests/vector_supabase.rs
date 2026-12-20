// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Supabase's vector store end to end, against a stand-in for its REST API (PostgREST as Supabase serves it: a
//! table's rows, filters in the address, a search function under `/rpc`): pieces added, found by a vector with
//! filters on a field and a list, a document added again with fewer pieces, a document deleted, a row another
//! program wrote found too - and a test run and a preview. The requests are checked against the shapes Supabase
//! documents.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod vector_support;

use std::sync::{Arc, Mutex};

use serde_json::{Value as Json, json};
use vector_support::{
    ADD, DELETE, SEARCH, Server, cosine, credential, failed, go, live, numbers, pieces, result, serve,
    test_run_and_preview, workflow,
};

/// A row of the stand-in's table.
#[derive(Debug, Clone)]
struct Row {
    id: u64,
    content: String,
    metadata: Json,
    embedding: Vec<f64>,
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap();
            out.push(u8::from_str_radix(hex, 16).unwrap());
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// A PostgREST list, `("a","b",3)`, as its values.
fn list(text: &str) -> Vec<String> {
    let inner = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap();
    let (mut out, mut cur, mut quoted, mut escaped) = (Vec::new(), String::new(), false, false);
    for c in inner.chars() {
        match c {
            _ if escaped => {
                cur.push(c);
                escaped = false;
            }
            '\\' if quoted => escaped = true,
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    out.push(cur);
    out
}

/// Whether `have` holds `want`, as PostgreSQL's `jsonb @>` says.
fn holds(have: &Json, want: &Json) -> bool {
    match (have, want) {
        (Json::Object(h), Json::Object(w)) => w.iter().all(|(k, v)| h.get(k).is_some_and(|x| holds(x, v))),
        (Json::Array(h), Json::Array(w)) => w.iter().all(|v| h.iter().any(|x| holds(x, v))),
        (Json::Array(h), v) => h.iter().any(|x| holds(x, v)),
        (a, b) => match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => x == y,
            _ => a == b,
        },
    }
}

fn text_at(row: &Row, key: &str) -> String {
    match key {
        "id" => row.id.to_string(),
        _ => {
            let field = key.strip_prefix("metadata->>").unwrap();
            match row.metadata.get(field) {
                Some(Json::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            }
        }
    }
}

/// Whether a row meets every filter of the address.
fn meets(row: &Row, filters: &[(String, String)]) -> bool {
    filters.iter().all(|(k, v)| {
        let have = text_at(row, k);
        if let Some(l) = v.strip_prefix("not.in.") {
            !list(l).contains(&have)
        } else if let Some(l) = v.strip_prefix("in.") {
            list(l).contains(&have)
        } else if let Some(x) = v.strip_prefix("eq.") {
            have == x
        } else {
            panic!("a filter the stand-in does not know: {k}={v}")
        }
    })
}

/// A Supabase project's REST API with one table, `kb`, and its search function, `match_kb`.
fn supabase() -> (Server, Arc<Mutex<Vec<Row>>>) {
    let rows: Arc<Mutex<Vec<Row>>> = Arc::default();
    let kept = Arc::clone(&rows);
    let server = serve(move |_| {
        let mut next = 100;
        Box::new(move |asked| {
            let (path, query) = asked.path.split_once('?').unwrap_or((asked.path.as_str(), ""));
            let pairs: Vec<(String, String)> = query
                .split('&')
                .filter(|p| !p.is_empty())
                .map(|p| {
                    let (k, v) = p.split_once('=').unwrap();
                    (decode(k), decode(v))
                })
                .collect();
            let param = |name: &str| pairs.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
            let filters: Vec<(String, String)> = pairs
                .iter()
                .filter(|(k, _)| !matches!(k.as_str(), "select" | "order" | "limit" | "offset"))
                .cloned()
                .collect();
            if asked.headers.get("apikey").map(String::as_str) != Some("sb_secret_x") {
                return (401, json!({ "message": "Invalid API key" }));
            }
            let mut rows = kept.lock().unwrap();
            match (asked.method.as_str(), path) {
                ("POST", "/rest/v1/rpc/match_kb") => {
                    let q = numbers(&asked.body["query_embedding"]);
                    let count = asked.body["match_count"].as_u64().unwrap() as usize;
                    let filter = asked.body["filter"].clone();
                    let mut found: Vec<(f64, &Row)> = rows
                        .iter()
                        .filter(|r| holds(&r.metadata, &filter))
                        .map(|r| (cosine(&q, &r.embedding), r))
                        .collect();
                    found.sort_by(|a, b| b.0.total_cmp(&a.0));
                    let out: Vec<Json> = found
                        .into_iter()
                        .take(count)
                        .map(|(s, r)| json!({ "id": r.id, "content": r.content, "metadata": r.metadata, "similarity": s }))
                        .collect();
                    (200, Json::Array(out))
                }
                ("POST", p) if p.starts_with("/rest/v1/rpc/") => (
                    404,
                    json!({ "code": "PGRST202", "message": "Could not find the function in the schema cache" }),
                ),
                (_, "/rest/v1/kb") => match asked.method.as_str() {
                    "GET" => {
                        let offset: usize = param("offset").map_or(0, |o| o.parse().unwrap());
                        let limit: usize = param("limit").map_or(1000, |l| l.parse().unwrap());
                        let select = param("select").unwrap();
                        let out: Vec<Json> = rows
                            .iter()
                            .filter(|r| meets(r, &filters))
                            .skip(offset)
                            .take(limit.min(2))
                            .map(|r| {
                                if select == "id" {
                                    json!({ "id": r.id })
                                } else {
                                    json!({ "id": r.id, "piece": r.metadata.get("piece_id") })
                                }
                            })
                            .collect();
                        (200, Json::Array(out))
                    }
                    "POST" => {
                        let mut made = Vec::new();
                        for r in asked.body.as_array().unwrap() {
                            next += 1;
                            rows.push(Row {
                                id: next,
                                content: r["content"].as_str().unwrap().to_owned(),
                                metadata: r["metadata"].clone(),
                                embedding: numbers(&r["embedding"]),
                            });
                            made.push(json!({ "id": next }));
                        }
                        (201, Json::Array(made))
                    }
                    "DELETE" => {
                        assert!(!filters.is_empty(), "a delete always says which rows");
                        let gone: Vec<Json> = rows
                            .iter()
                            .filter(|r| meets(r, &filters))
                            .map(|r| json!({ "id": r.id }))
                            .collect();
                        rows.retain(|r| !meets(r, &filters));
                        (200, Json::Array(gone))
                    }
                    _ => (405, json!({ "message": "no" })),
                },
                _ => (
                    404,
                    json!({ "code": "PGRST205", "message": "Could not find the table in the schema cache" }),
                ),
            }
        })
    });
    (server, rows)
}

fn project(server: &Server) -> openduct_flow::Credential {
    credential(
        "supabase",
        &[("project_url", &server.base), ("api_key", "sb_secret_x")],
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn supabase_keeps_finds_replaces_and_deletes_through_its_rest_api() {
    let (server, rows) = supabase();
    let fx = live(project(&server));
    let add = workflow(ADD, "supabase", "kb", "");
    let added = result(&go(&add, json!({ "pieces": pieces() }), &fx).await, "store");
    assert_eq!(
        (
            added["added"].clone(),
            added["created"].clone(),
            added["store"].clone()
        ),
        (json!(3), json!(false), json!("supabase")),
        "nothing is made: the table was there: {added}"
    );
    // The table and its function were looked at, the rows written with the piece's own fields in their metadata.
    assert_eq!(server.to("GET", "/rest/v1/kb?select=id&limit=1").len(), 1);
    let probe = &server.to("POST", "/rest/v1/rpc/match_kb")[0].body;
    assert_eq!(
        (
            probe["match_count"].clone(),
            numbers(&probe["query_embedding"]).len()
        ),
        (json!(1), 3)
    );
    let written = &server.to("POST", "/rest/v1/kb?select=id")[0];
    assert_eq!(written.headers["prefer"], "return=representation");
    assert_eq!(
        written.body[0]["metadata"],
        json!({ "team": "support", "tags": ["faq", "money"], "year": 2024, "piece_id": "handbook#0",
                "piece_source": "handbook", "piece_position": 0 })
    );
    assert_eq!(written.body[0]["embedding"], json!([1.0, 0.0, 0.0]));
    let replaced = &server.to("DELETE", "/rest/v1/kb?metadata-%3E%3Epiece_id=in.")[0].path;
    assert!(
        replaced.contains("&id=not.in.%28%22101%22%2C%22102%22%2C%22103%22%29"),
        "{replaced}"
    );

    let search = |more: &str| workflow(SEARCH, "supabase", "kb", more);
    let found = result(
        &go(&search(""), json!({ "v": [0.9, 0.1, 0.0] }), &fx).await,
        "find",
    );
    assert_eq!(found["count"], 2, "{found}");
    let first = &found["matches"][0];
    assert_eq!(
        (
            first["id"].clone(),
            first["source"].clone(),
            first["position"].clone()
        ),
        (json!("handbook#0"), json!("handbook"), json!(0))
    );
    assert_eq!(
        first["metadata"],
        json!({ "team": "support", "tags": ["faq", "money"], "year": 2024 })
    );
    let score = first["score"].as_f64().unwrap();
    assert!(
        (score - cosine(&[0.9, 0.1, 0.0], &[1.0, 0.0, 0.0])).abs() < 1e-9,
        "{found}"
    );
    let asked = server.to("POST", "/rest/v1/rpc/match_kb");
    assert_eq!(
        asked.last().unwrap().body["filter"],
        json!({}),
        "no filter: every row"
    );

    let it = result(
        &go(
            &search("      filter: { team: it }\n"),
            json!({ "v": [1.0, 0.0, 0.0] }),
            &fx,
        )
        .await,
        "find",
    );
    assert_eq!(
        (it["count"].clone(), it["matches"][0]["source"].clone()),
        (json!(1), json!("accounts")),
        "{it}"
    );
    let money = result(
        &go(
            &search("      filter: { tags: [money] }\n"),
            json!({ "v": [0.0, 1.0, 0.0] }),
            &fx,
        )
        .await,
        "find",
    );
    assert_eq!(
        (money["count"].clone(), money["matches"][0]["id"].clone()),
        (json!(1), json!("handbook#0")),
        "{money}"
    );
    assert_eq!(
        server.to("POST", "/rest/v1/rpc/match_kb").last().unwrap().body["filter"],
        json!({ "tags": ["money"] }),
        "the filter as the function's jsonb"
    );

    // The handbook again, its shipping piece gone: it is removed, read a page at a time.
    let shorter = json!({ "pieces": [pieces()[0].clone()] });
    let again = result(&go(&add, shorter, &fx).await, "store");
    assert_eq!(
        (again["added"].clone(), again["removed"].clone()),
        (json!(1), json!(1)),
        "{again}"
    );
    let pages = server.to("GET", "/rest/v1/kb?select=id,piece");
    assert!(pages.len() >= 2, "paged: {}", pages.len());
    {
        let rows = rows.lock().unwrap();
        let ids: Vec<&Json> = rows.iter().map(|r| &r.metadata["piece_id"]).collect();
        assert_eq!(
            ids,
            [&json!("accounts#0"), &json!("handbook#0")],
            "one row a piece"
        );
    }

    let gone = result(
        &go(
            &workflow(DELETE, "supabase", "kb", ""),
            json!({ "source": "accounts" }),
            &fx,
        )
        .await,
        "forget",
    );
    assert_eq!(gone["deleted"], 1, "{gone}");

    // A row another program wrote, its document in its metadata's source.
    rows.lock().unwrap().push(Row {
        id: 7,
        content: "Opening hours are nine to five.".to_owned(),
        metadata: json!({ "source": "hours.md" }),
        embedding: vec![0.0, 0.0, 1.0],
    });
    let last = result(
        &go(&search(""), json!({ "v": [0.0, 0.0, 1.0] }), &fx).await,
        "find",
    );
    assert_eq!(
        (
            last["matches"][0]["id"].clone(),
            last["matches"][0]["source"].clone()
        ),
        (json!("7"), json!("hours.md")),
        "{last}"
    );
    assert_eq!(last["count"], 2);
    test_run_and_preview("supabase", "kb", project(&server), &|| server.count()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn supabase_says_what_to_make_when_the_table_or_function_is_missing() {
    let (server, _) = supabase();
    let fx = live(project(&server));
    let e = failed(
        &go(
            &workflow(ADD, "supabase", "other", ""),
            json!({ "pieces": pieces() }),
            &fx,
        )
        .await,
    );
    assert!(e.contains("no table other") && e.contains("SQL editor"), "{e}");
    let e = failed(
        &go(
            &workflow(SEARCH, "supabase", "kb", "      function: find_pieces\n"),
            json!({ "v": [1.0, 0.0, 0.0] }),
            &fx,
        )
        .await,
    );
    assert!(e.contains("no search function find_pieces"), "{e}");
    let wrong = live(credential(
        "supabase",
        &[("project_url", &server.base), ("api_key", "sb_secret_y")],
    ));
    let e = failed(
        &go(
            &workflow(SEARCH, "supabase", "kb", ""),
            json!({ "v": [1.0, 0.0, 0.0] }),
            &wrong,
        )
        .await,
    );
    assert_eq!(e, "Supabase answered 401: Invalid API key");
    let e = failed(
        &go(&workflow(ADD, "supabase", "kb", ""), json!({ "pieces": [{ "source": "a", "text": "x", "embedding": [1.0, 0.0, 0.0], "metadata": { "piece_id": "mine" } }] }), &fx).await,
    );
    assert!(e.contains("names beginning piece_ are the store's own"), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_older_key_is_sent_as_a_token_too() {
    let (server, _) = supabase();
    let fx = live(credential(
        "supabase",
        &[
            ("project_url", &format!("{}/rest/v1/", server.base)),
            ("api_key", "eyJold"),
        ],
    ));
    let _ = go(
        &workflow(SEARCH, "supabase", "kb", ""),
        json!({ "v": [1.0, 0.0, 0.0] }),
        &fx,
    )
    .await;
    let asked = &server.asked()[0];
    assert_eq!(
        asked.path, "/rest/v1/rpc/match_kb",
        "the address's /rest/v1 is not doubled"
    );
    assert_eq!(
        (
            asked.headers["apikey"].as_str(),
            asked.headers["authorization"].as_str()
        ),
        ("eyJold", "Bearer eyJold")
    );
}
