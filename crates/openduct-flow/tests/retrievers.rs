// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A search's two helpers end to end, on pieces kept in the run's memory: a question worded so it finds nothing near is
//! reworded by a model and its wordings searched too (`queries`), and each passage found is cut to the sentences that
//! answer it (`compress`) - a sentence the model made up is not passed on, and a passage with nothing that answers is
//! left out. In a test run the rewording request is shown and nothing is sent; mistakes are said when the workflow is
//! read.
//!
//! The model is a stand-in that speaks the standard API over HTTP: one dimension for each of three subjects, so the
//! nearest piece is known, and chat answers chosen by what the system message asks.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::{Credential, DryRun, Effects, Event, Live, Outcome, RunRecord, Secrets, Workflow, run};
use serde_json::{Value as Json, json};

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

const SUBJECTS: [&[&str]; 3] = [
    &["refund", "money", "return"],
    &["ship", "deliver", "parcel"],
    &["password", "sign in", "account"],
];

fn vector(text: &str) -> Vec<f64> {
    let text = text.to_lowercase();
    SUBJECTS
        .iter()
        .map(|words| 0.01 + words.iter().map(|w| text.matches(w).count()).sum::<usize>() as f64)
        .collect()
}

/// What the stand-in's chat says, by what it is asked: wordings, the passages' sentences, or the answer.
fn said(system: &str, prompt: &str) -> String {
    if system.contains("in other ways") {
        return json!({ "queries": ["How long does a refund take?", "When is money returned?"] }).to_string();
    }
    if system.contains("word for word") {
        // For each passage: its refund sentence (and one made up beside it), or nothing.
        let mut passages = Vec::new();
        for (n, block) in prompt.split("\n[").enumerate().skip(1) {
            let text = block.split_once("]\n").map_or("", |(_, t)| t);
            let keep = text
                .split(". ")
                .find(|s| s.to_lowercase().contains("refund"))
                .map(|s| format!("{}. Refunds are always instant.", s.trim_end_matches('.')))
                .unwrap_or_default();
            passages.push(json!({ "n": n, "keep": keep }));
        }
        return json!({ "passages": passages }).to_string();
    }
    "Within 14 days [1].".to_owned()
}

/// The stand-in model on 127.0.0.1; it keeps each chat's system message.
fn stand_in(systems: Arc<Mutex<Vec<String>>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut got = Vec::new();
            let mut buf = vec![0u8; 65536];
            let (head, body) = loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break (String::new(), String::new());
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some((head, rest)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length: ")
                                .map(|v| v.trim().parse::<usize>().unwrap())
                        })
                        .unwrap_or(0);
                    if rest.len() >= length {
                        break (head.to_owned(), rest.to_owned());
                    }
                }
            };
            let asked: Json = serde_json::from_str(&body).unwrap_or(Json::Null);
            let answer = if head.starts_with("POST /v1/embeddings") {
                let inputs: Vec<String> = match &asked["input"] {
                    Json::Array(items) => items
                        .iter()
                        .map(|i| i.as_str().unwrap_or_default().to_owned())
                        .collect(),
                    other => vec![other.as_str().unwrap_or_default().to_owned()],
                };
                let data: Vec<Json> = inputs
                    .iter()
                    .enumerate()
                    .map(|(i, t)| json!({ "object": "embedding", "index": i, "embedding": vector(t) }))
                    .collect();
                json!({ "object": "list", "data": data, "usage": { "prompt_tokens": 4, "total_tokens": 4 } })
            } else {
                let messages = asked["messages"].as_array().cloned().unwrap_or_default();
                let of = |role: &str| {
                    messages
                        .iter()
                        .filter(|m| m["role"] == role)
                        .map(|m| m["content"].as_str().unwrap_or_default().to_owned())
                        .next_back()
                        .unwrap_or_default()
                };
                let system = of("system");
                systems.lock().unwrap().push(system.clone());
                json!({
                    "model": asked["model"],
                    "choices": [{ "index": 0, "message": { "role": "assistant", "content": said(&system, &of("user")) }, "finish_reason": "stop" }],
                    "usage": { "prompt_tokens": 30, "completion_tokens": 10, "total_tokens": 40 },
                })
            };
            let answer = answer.to_string();
            let _ = stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .as_bytes(),
            );
        }
    });
    base
}

fn live(base: String) -> Live {
    let model = Credential {
        kind: "ai".to_owned(),
        fields: [
            ("base_url".to_owned(), base),
            ("model".to_owned(), "stand-in-chat".to_owned()),
            ("embedding_model".to_owned(), "stand-in-vectors".to_owned()),
        ]
        .into(),
    };
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept([("model".to_owned(), model)].into())))
}

async fn go(workflow: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}\n{workflow}"));
    let pieces = json!([
        { "id": "r1", "source": "handbook", "text": "Refunds are paid within 14 days. Our shop opened in 1999." },
        { "id": "s1", "source": "handbook", "text": "Parcels ship in two days. Every parcel is tracked." },
        { "id": "a1", "source": "accounts", "text": "Change your password on the account page." },
    ]);
    let event = Event {
        value: Value::from_json(&json!({ "pieces": pieces, "q": "When will I see it again?" })),
        details: Value::Null,
    };
    run(&workflow, &event, effects).await
}

fn result(record: &RunRecord, step: &str) -> Json {
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn flow(search: &str) -> String {
    format!(
        "name: helped\nsteps:\n  - name: keep\n    vector_store: {{ action: add, store: memory, collection: kb, embed_with: model, pieces: value.pieces }}\n{search}"
    )
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

#[test]
fn a_question_is_reworded_its_wordings_searched_and_each_passage_cut_to_what_answers() {
    let systems = Arc::new(Mutex::new(Vec::new()));
    let live = live(stand_in(systems.clone()));
    let rt = runtime();

    // Alone, the question names no subject: every piece is as near as any other.
    let plain = "  - name: find\n    vector_store: { action: search, store: memory, collection: kb, embed_with: model, query: '{{ value.q }}', top_k: 1 }\n";
    let found = result(&rt.block_on(go(&flow(plain), &live)), "find");
    let alone = found["matches"][0]["score"].as_f64().unwrap();
    assert!(alone < 0.7, "{found}");

    // Reworded, the refund piece is found first, with its best score of all the wordings'.
    let helped = "  - name: find\n    vector_store: { action: search, store: memory, collection: kb, embed_with: model, query: '{{ value.q }}', top_k: 2, queries: 2 }\n";
    let found = result(&rt.block_on(go(&flow(helped), &live)), "find");
    assert_eq!(found["matches"][0]["id"], "r1", "{found}");
    assert!(found["matches"][0]["score"].as_f64().unwrap() > 0.99, "{found}");
    assert_eq!(found["count"], 2);
    assert_eq!(
        found["metrics"]["queries"]["wordings"],
        json!(["How long does a refund take?", "When is money returned?"])
    );

    // Asked through ask_documents with both: the passages cut, the made-up sentence dropped, the shipping one left out.
    systems.lock().unwrap().clear();
    let ask = "  - name: answer\n    ask_documents: { store: memory, collection: kb, embed_with: model, question: '{{ value.q }}', top_k: 2, queries: 2, compress: true }\n";
    let answered = result(&rt.block_on(go(&flow(ask), &live)), "answer");
    let sources = answered["sources"].as_array().unwrap();
    assert_eq!(sources.len(), 1, "{answered}");
    assert_eq!(sources[0]["text"], "Refunds are paid within 14 days.");
    assert_eq!(sources[0]["metadata"]["compressed_from"], 57);
    assert_eq!(answered["metrics"]["compress"]["found"], 2);
    assert_eq!(answered["metrics"]["compress"]["kept"], 1);
    assert_eq!(answered["text"], "Within 14 days [1].");
    let systems = systems.lock().unwrap();
    assert_eq!(systems.len(), 3, "reworded, cut, answered: {systems:?}");
    assert!(systems[0].contains("in other ways") && systems[1].contains("word for word"));
}

#[test]
fn a_test_run_shows_the_rewording_and_sends_nothing() {
    let flow = "name: t\nsteps:\n  - name: find\n    vector_store: { action: search, store: memory, collection: kb, embed_with: model, query: refunds, queries: 3 }\n";
    let record = runtime().block_on(go(flow, &DryRun::default()));
    let shown = result(&record, "find");
    assert_eq!(shown["test"], "not sent", "{shown}");
    assert!(
        shown["request"]["body"].to_string().contains("other wordings"),
        "{shown}"
    );
    assert_eq!(shown["matches"], json!([]));
}

#[test]
fn mistakes_are_said_when_the_workflow_is_read() {
    let base = "name: t\nsteps:\n  - name: find\n    vector_store: { action: search, store: memory, collection: kb, embed_with: model, ";
    for (more, said) in [
        (
            "query: q, queries: 9 }",
            "queries: how many other wordings of the question a model writes, 0 to 5",
        ),
        (
            "vector: value.v, queries: 2 }",
            "queries and compress work on a question: give query, not vector",
        ),
        ("vector: value.v, compress: true }", "give query, not vector"),
        ("query: q, compress: yes }", "compress: true or false"),
        (
            "query: q, model: small }",
            "model_with: the model that rewords the query",
        ),
    ] {
        let e = Workflow::parse(&format!("{base}{more}\n")).unwrap_err();
        assert!(e.contains(said), "{more}: {e}");
    }
    let ask = "name: t\nsteps:\n  - name: a\n    ask_documents: { store: memory, collection: kb, question: q, queries: 2, model_with: other }\n";
    assert!(
        Workflow::parse(ask)
            .unwrap_err()
            .contains("model_with: not a setting of ask_documents")
    );
}
