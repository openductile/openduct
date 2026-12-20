// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Search by meaning in a data table, end to end on tables kept in memory: notes made vectors by an `embed` step (a
//! stand-in for a model's embeddings API) and kept in a vector column, then the notes nearest a question found by a
//! `get` with `nearest` - after its `where`, with their scores. Writes of the wrong length, or not of numbers, are
//! refused; a repeat is kept once; runs at once each keep theirs; a test run and a preview show what they would do.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::tables::{Access, Changes, Column, ColumnType, MemoryTables, Row, Tables};
use openduct_flow::{Credential, DryRun, Effects, Event, HttpRequest, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// The words the stand-in model's vectors are made of: one number for each, how often the text holds it.
const WORDS: [&str; 8] = [
    "milk", "bread", "flight", "paris", "dentist", "tuesday", "book", "train",
];

/// A run's effects: tables in memory, and a model whose vector of a text counts the [`WORDS`] it holds (cut to the
/// `dimensions` asked for), each request it was sent kept.
#[derive(Debug, Default)]
struct Brain {
    tables: Arc<MemoryTables>,
    asked: Mutex<Vec<Json>>,
}

fn vector_of(text: &str, dimensions: Option<usize>) -> Vec<f64> {
    let text = text.to_lowercase();
    let mut v: Vec<f64> = WORDS.iter().map(|w| text.matches(w).count() as f64).collect();
    // A little of every word, so no vector is all zeros.
    v.iter_mut().for_each(|n| *n += 0.05);
    v.truncate(dimensions.unwrap_or(WORDS.len()));
    v
}

impl Effects for Brain {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .map(|(_, b)| serde_json::from_slice(b).unwrap())
                .unwrap_or(Json::Null);
            assert!(r.url.ends_with("/embeddings"), "{}", r.url);
            self.asked.lock().unwrap().push(body.clone());
            let dimensions = body["dimensions"].as_u64().map(|d| d as usize);
            let texts: Vec<String> = match &body["input"] {
                Json::String(t) => vec![t.clone()],
                Json::Array(items) => items.iter().map(|t| t.as_str().unwrap().to_owned()).collect(),
                _ => Vec::new(),
            };
            let data: Vec<Json> = texts
                .iter()
                .enumerate()
                .map(|(i, t)| json!({ "object": "embedding", "index": i, "embedding": vector_of(t, dimensions) }))
                .collect();
            let body = json!({ "object": "list", "data": data, "model": "words-8", "usage": { "prompt_tokens": 4, "total_tokens": 4 } });
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": body }),
            ))
        })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        assert_eq!(name, "model");
        Ok(Credential {
            kind: "ai".to_owned(),
            fields: [
                ("base_url", "https://models.example/v1"),
                ("api", "chat_completions"),
                ("api_key", "k"),
                ("embedding_model", "words-8"),
            ]
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
        })
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
    fn tables(&self) -> Access<'_> {
        Access::Write(self.tables.as_ref())
    }
}

/// The table `notes`: its text, where it came from, its hash and its vector (of `dimensions`, or any one length).
fn notes(dimensions: Option<u16>) -> Arc<MemoryTables> {
    let tables = MemoryTables::new();
    let col = |name: &str, kind| Column {
        name: name.to_owned(),
        kind,
    };
    tables
        .create(
            "notes",
            vec![
                col("text", ColumnType::Text),
                col("source", ColumnType::Text),
                col("hash", ColumnType::Text),
                col("embedding", ColumnType::Vector(dimensions)),
            ],
        )
        .unwrap();
    Arc::new(tables)
}

fn brain(tables: &Arc<MemoryTables>) -> Brain {
    Brain {
        tables: Arc::clone(tables),
        ..Brain::default()
    }
}

async fn ran(effects: &dyn Effects, yaml: &str, value: Json) -> Json {
    let workflow = Workflow::parse(yaml).unwrap();
    let event = Event {
        value: Value::from_json(&value),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    run(&workflow, &event, effects).await.to_json()
}

fn done(record: &Json) -> &Json {
    assert_eq!(record["status"], "done", "{record:#}");
    record
}

fn step<'a>(record: &'a Json, name: &str) -> &'a Json {
    record["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == name)
        .map(|s| &s["result"])
        .unwrap_or_else(|| panic!("no step {name} in {record:#}"))
}

fn texts(found: &Json) -> Vec<&str> {
    found
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["text"].as_str().unwrap())
        .collect()
}

/// A note kept: its text made a vector, and kept once - by the hash of its words - with where it came from.
const KEEP: &str = r#"
format: 2
name: Keep a note
trigger: manual
steps:
  - name: vector
    embed: { credential: model, input: "{{ value.text }}" }
  - name: keep
    table:
      name: notes
      action: upsert
      key: hash
      row:
        text: "{{ value.text }}"
        source: "{{ value.source }}"
        hash: "{{ Hash(Lower(Trim(value.text))) }}"
        embedding: "{{ steps.vector.embedding }}"
"#;

/// A question made a vector, and the notes nearest it - from one source, when it names one.
const ASK: &str = r#"
format: 2
name: Ask my notes
trigger: manual
steps:
  - name: vector
    embed: { credential: model, input: "{{ value.question }}" }
  - name: found
    table:
      name: notes
      action: get
      where: "{{ Or(IsBlank(value.source), row.source = value.source) }}"
      nearest: { column: embedding, to: "{{ steps.vector.embedding }}", limit: 2, min_score: 0.5 }
"#;

async fn keep_four(effects: &Brain) {
    for (text, source) in [
        ("Buy milk and bread", "telegram"),
        ("Flight to Paris on Tuesday, book a train to the airport", "form"),
        ("Dentist on Tuesday at 9", "telegram"),
        ("Paris hotel: book it once the flight is paid", "telegram"),
    ] {
        done(&ran(effects, KEEP, json!({ "text": text, "source": source })).await);
    }
}

#[tokio::test]
async fn notes_kept_by_meaning_are_found_nearest_first_with_their_scores() {
    let tables = notes(Some(8));
    let effects = brain(&tables);
    keep_four(&effects).await;
    let record = ran(
        &effects,
        ASK,
        json!({ "question": "When is my flight to Paris?", "source": "" }),
    )
    .await;
    let found = step(done(&record), "found");
    // The note that is most about flights and Paris first; the one about more besides, next.
    assert_eq!(
        texts(found),
        [
            "Paris hotel: book it once the flight is paid",
            "Flight to Paris on Tuesday, book a train to the airport"
        ]
    );
    let first = &found[0];
    assert!(first["score"].as_f64().unwrap() > found[1]["score"].as_f64().unwrap());
    assert!(first["score"].as_f64().unwrap() <= 1.0 && found[1]["score"].as_f64().unwrap() >= 0.5);
    assert!(
        first.get("embedding").is_none(),
        "the vector is left out: {first}"
    );
    assert_eq!(first["source"], "telegram");
    assert!(first["id"].is_number() && first["created_at"].is_string());
    // The where first: only the notes from the form are ranked.
    let record = ran(
        &effects,
        ASK,
        json!({ "question": "When is my flight to Paris?", "source": "form" }),
    )
    .await;
    assert_eq!(
        texts(step(done(&record), "found")),
        ["Flight to Paris on Tuesday, book a train to the airport"]
    );
    // A where that leaves no row finds none, and so does a question near nothing kept (below min_score).
    let record = ran(&effects, ASK, json!({ "question": "flight", "source": "email" })).await;
    assert_eq!(step(done(&record), "found"), &json!([]));
    let record = ran(&effects, ASK, json!({ "question": "milk", "source": "form" })).await;
    assert_eq!(step(done(&record), "found"), &json!([]));
    // Each text was sent to the model as it was given, and nothing else.
    let asked = effects.asked.lock().unwrap();
    assert_eq!(
        asked[0],
        json!({ "model": "words-8", "input": "Buy milk and bread" })
    );
}

#[tokio::test]
async fn an_empty_table_finds_nothing() {
    let tables = notes(None);
    let effects = brain(&tables);
    let record = ran(&effects, ASK, json!({ "question": "anything", "source": "" })).await;
    assert_eq!(step(done(&record), "found"), &json!([]));
}

#[tokio::test]
async fn a_repeat_is_kept_once() {
    let tables = notes(Some(8));
    let effects = brain(&tables);
    for text in ["Buy milk", "  buy MILK ", "Buy milk"] {
        let record = ran(&effects, KEEP, json!({ "text": text, "source": "telegram" })).await;
        // The row written comes back without its vector.
        let row = &step(done(&record), "keep")["rows"][0];
        assert!(row.get("embedding").is_none() && row["text"] == text, "{row}");
    }
    assert_eq!(tables.read("notes").await.unwrap().rows.len(), 1);
    // A get leaves the vectors out, unless it asks for them.
    let get = |more: &str| {
        format!(
            "format: 2\nname: t\nsteps:\n  - name: all\n    table: {{ name: notes, action: get{more} }}\n"
        )
    };
    let record = ran(&effects, &get(""), json!({})).await;
    assert!(step(done(&record), "all")[0].get("embedding").is_none());
    let record = ran(&effects, &get(", vectors: true"), json!({})).await;
    assert_eq!(
        step(done(&record), "all")[0]["embedding"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
}

#[tokio::test]
async fn a_vector_of_the_wrong_length_or_not_of_numbers_is_refused_when_written_or_asked_with() {
    let tables = notes(Some(8));
    let effects = brain(&tables);
    let cases = [
        (
            r#"table: { name: notes, action: insert, row: { text: x, embedding: [1, 2] } }"#,
            "embedding: a vector of 2 numbers, not 8",
        ),
        (
            r#"table: { name: notes, action: insert, row: { text: x, embedding: "milk" } }"#,
            "is not a vector",
        ),
        (
            r#"table: { name: notes, action: insert, row: { text: x, embedding: [1, 2, 3, 4, 5, 6, 7, "x"] } }"#,
            "number 8 of the vector",
        ),
        (
            r#"table: { name: notes, action: get, nearest: { column: embedding, to: [1, 2] } }"#,
            "nearest.to: a vector of 2 numbers, not 8",
        ),
        (
            r#"table: { name: notes, action: get, nearest: { column: text, to: [1, 2] } }"#,
            "text is a text column, not a vector",
        ),
        (
            r#"table: { name: notes, action: get, nearest: { column: embedding, to: "{{ value.missing }}" } }"#,
            "nearest.to gave nothing",
        ),
    ];
    for (yaml, says) in cases {
        let record = ran(
            &effects,
            &format!("format: 2\nname: t\nsteps:\n  - {yaml}\n"),
            json!({}),
        )
        .await;
        assert_eq!(record["status"], "failed", "{yaml}");
        assert!(
            record["error"].as_str().unwrap().contains(says),
            "{yaml}: {}",
            record["error"]
        );
    }
    assert!(
        tables.read("notes").await.unwrap().rows.is_empty(),
        "nothing was written"
    );
}

#[tokio::test]
async fn a_shorter_vector_is_asked_for_and_the_column_keeps_the_first_length() {
    let tables = notes(None);
    let effects = brain(&tables);
    let short = KEEP.replace(
        "embed: { credential: model, input: \"{{ value.text }}\" }",
        "embed: { credential: model, input: \"{{ value.text }}\", dimensions: 4 }",
    );
    done(&ran(&effects, &short, json!({ "text": "Buy milk", "source": "form" })).await);
    assert_eq!(effects.asked.lock().unwrap()[0]["dimensions"], 4);
    // A vector of the model's own 8 numbers no longer fits: the column holds vectors of 4.
    let record = ran(&effects, KEEP, json!({ "text": "Buy bread", "source": "form" })).await;
    assert_eq!(record["status"], "failed");
    assert!(
        record["error"]
            .as_str()
            .unwrap()
            .contains("a vector of 8 numbers, but the column's vectors have 4"),
        "{}",
        record["error"]
    );
    let record = ran(&effects, ASK, json!({ "question": "milk", "source": "" })).await;
    assert_eq!(record["status"], "failed");
    assert!(
        record["error"]
            .as_str()
            .unwrap()
            .contains("but the vectors in embedding have 4"),
        "{}",
        record["error"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runs_keeping_notes_at_once_each_keep_theirs() {
    let tables = notes(Some(8));
    let effects = Arc::new(brain(&tables));
    let mut runs = Vec::new();
    for n in 0..12 {
        let effects = Arc::clone(&effects);
        runs.push(tokio::spawn(async move {
            let record = ran(
                effects.as_ref(),
                KEEP,
                json!({ "text": format!("note {n}: book a train"), "source": "form" }),
            )
            .await;
            assert_eq!(record["status"], "done", "{record:#}");
        }));
    }
    for run in runs {
        run.await.unwrap();
    }
    let data = tables.read("notes").await.unwrap();
    assert_eq!(data.rows.len(), 12);
    assert_eq!(data.next_id, 13, "every row its own id");
}

#[tokio::test]
async fn a_test_run_makes_no_vector_and_says_so_and_a_preview_searches_for_real() {
    let tables = notes(Some(8));
    keep_four(&brain(&tables)).await;
    let test = DryRun {
        tables: Some(tables.clone() as Arc<dyn Tables>),
        ..DryRun::default()
    };
    let record = ran(&test, ASK, json!({ "question": "flight", "source": "" })).await;
    let record = done(&record);
    assert_eq!(step(record, "found"), &json!([]));
    let noted = record["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "found")
        .unwrap();
    assert!(
        noted
            .to_string()
            .contains("a test run makes no vector to compare with"),
        "{noted}"
    );
    // Without tables at all, each is an empty stand-in, and the run goes through.
    done(
        &ran(
            &DryRun::default(),
            ASK,
            json!({ "question": "flight", "source": "" }),
        )
        .await,
    );
    done(
        &ran(
            &DryRun::default(),
            KEEP,
            json!({ "text": "Buy milk", "source": "form" }),
        )
        .await,
    );
    // A preview asks the model and reads the table for real.
    let live: Arc<dyn Effects> = Arc::new(brain(&tables));
    let preview = openduct_flow::Preview::new(live);
    let record = ran(&preview, ASK, json!({ "question": "dentist", "source": "" })).await;
    assert_eq!(texts(step(done(&record), "found")), ["Dentist on Tuesday at 9"]);
    let record = ran(&preview, KEEP, json!({ "text": "Buy eggs", "source": "form" })).await;
    assert_eq!(step(done(&record), "keep")["test"], "not written");
    assert_eq!(tables.read("notes").await.unwrap().rows.len(), 4);
}

/// How long a `get` with `nearest` takes over many rows: run by hand, in an optimised build, for the numbers the
/// documentation gives (`cargo test --release -p openduct-flow --test meaning_search -- --ignored --nocapture`).
#[tokio::test]
#[ignore = "a measurement, not a check: run it by hand in an optimised build"]
async fn how_long_the_nearest_rows_take_to_find() {
    // Numbers as a model's are: from -0.1 to 0.1, to nine digits, the same each time.
    let mut seed: u64 = 42;
    let mut next = move || {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((seed >> 33) as f64 / f64::from(u32::MAX) - 0.5) / 5.0
    };
    // A studio's workspace holds at most 50 MiB of tables: about 2,600 vectors of 1,536 numbers. Larger tables are
    // timed too, kept in memory here, to show how the time grows.
    for (rows, dimensions) in [
        (1_000, 1_536),
        (2_600, 1_536),
        (1_300, 3_072),
        (6_000, 768),
        (50_000, 64),
        (10_000, 1_536),
    ] {
        let tables = notes(Some(dimensions));
        let mut id = 1;
        while id <= rows {
            let batch: Vec<Row> = (id..=rows.min(id + 999))
                .map(|i| {
                    let vector: Vec<f64> = (0..dimensions).map(|_| (next() * 1e9).round() / 1e9).collect();
                    let values = json!({ "text": format!("note {i}"), "source": if i % 2 == 0 { "form" } else { "telegram" }, "embedding": vector });
                    let Value::Record(values) = Value::from_json(&values) else { unreachable!() };
                    Row { id: i as u64, values, created: 0, updated: 0 }
                })
                .collect();
            let next_id = rows.min(id + 999) as u64 + 1;
            tables
                .change(
                    "notes",
                    Box::new(move |_| {
                        Ok((
                            Changes {
                                put: batch,
                                delete: Vec::new(),
                                next_id,
                            },
                            Value::Null,
                        ))
                    }),
                )
                .await
                .unwrap();
            id += 1_000;
        }
        let to: Vec<f64> = (0..dimensions).map(|_| next()).collect();
        let event = Event {
            value: Value::from_json(&json!({ "to": to })),
            details: Value::from_json(&json!({ "trigger": "test" })),
        };
        let effects = brain(&tables);
        // The fastest of five runs, of the whole table and of half of it (a where first).
        let mut best = Vec::new();
        for filter in ["", "where: { source: form }, "] {
            let yaml = format!(
                "format: 2\nname: ask\nsteps:\n  - name: found\n    table: {{ name: notes, action: get, {filter}nearest: {{ column: embedding, to: \"{{{{ value.to }}}}\", limit: 5 }} }}\n"
            );
            let workflow = Workflow::parse(&yaml).unwrap();
            let mut fastest = f64::MAX;
            for _ in 0..5 {
                let started = std::time::Instant::now();
                let record = run(&workflow, &event, &effects).await.to_json();
                fastest = fastest.min(started.elapsed().as_secs_f64() * 1000.0);
                assert_eq!(step(done(&record), "found").as_array().unwrap().len(), 5);
            }
            best.push(fastest);
        }
        let data = tables.read("notes").await.unwrap();
        let bytes: usize = data.rows.values().map(Row::size).sum();
        eprintln!(
            "{rows} rows of {dimensions} numbers ({:.1} MiB as kept): the 5 nearest of all in {:.1} ms, of half (where) in {:.1} ms",
            bytes as f64 / 1024.0 / 1024.0,
            best[0],
            best[1]
        );
    }
}
