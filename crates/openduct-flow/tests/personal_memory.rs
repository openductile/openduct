// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The personal memory templates, as they are in `templates/`, run for real on tables kept in memory: notes from
//! Telegram and the web form kept (a repeat once), questions answered from the nearest notes only - citing them, or
//! saying plainly that the notes do not hold the answer - and the week summed up. The model and Telegram are
//! stand-ins that keep what they were sent, so what reaches a model is checked against what the descriptions say.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::tables::{Access, Column, ColumnType, MemoryTables, Tables};
use openduct_flow::{Credential, Effects, Event, HttpRequest, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// The words the stand-in model's vectors are made of: one number for each, how often the text holds it.
const WORDS: [&str; 11] = [
    "venue", "offsite", "lakeside", "lena", "milk", "passport", "renew", "book", "read", "paris", "garden",
];

fn vector_of(text: &str) -> Vec<f64> {
    let text = text.to_lowercase();
    WORDS
        .iter()
        .map(|w| text.matches(w).count() as f64 + 0.01)
        .collect()
}

/// A run's effects: the templates' tables in memory, a model and Telegram that keep each request.
#[derive(Debug, Default)]
struct Memory {
    tables: Arc<MemoryTables>,
    embedded: Mutex<Vec<String>>,
    asked: Mutex<Vec<Json>>,
    sent: Mutex<Vec<String>>,
}

impl Memory {
    fn new() -> Self {
        let tables = MemoryTables::new();
        let text = |name: &str| Column {
            name: name.to_owned(),
            kind: ColumnType::Text,
        };
        let mut columns: Vec<Column> = ["text", "source", "link", "page_title", "page_text", "hash"]
            .into_iter()
            .map(text)
            .collect();
        columns.push(Column {
            name: "embedding".to_owned(),
            kind: ColumnType::Vector(None),
        });
        tables.create("notes", columns).unwrap();
        Memory {
            tables: Arc::new(tables),
            ..Memory::default()
        }
    }

    /// What the model was sent to answer with, as one text: its system words and prompt.
    fn last_asked(&self) -> String {
        let asked = self.asked.lock().unwrap();
        asked
            .last()
            .map(|b| b["messages"].to_string())
            .unwrap_or_default()
    }
}

/// The stand-in model's answer to a question: from the notes when one is about the venue, else none.
fn answer_of(messages: &str) -> Json {
    if messages.contains("sum up one person's notes") {
        return json!("Your week: the March offsite venue, milk to buy.");
    }
    let json = if messages.contains("Question:") && messages.to_lowercase().contains("lakeside") {
        let n = messages
            .split('[')
            .skip(1)
            .find(|part| part.to_lowercase().contains("lakeside"))
            .and_then(|part| part.split(']').next())
            .unwrap_or("1")
            .to_owned();
        // A note that is not there (9) is given too: it is left out of what the answer cites.
        json!({ "found": true, "answer": format!("At the lakeside venue Lena found [{n}]."), "used": [n.parse::<u32>().unwrap(), 9] })
    } else {
        json!({ "found": false, "answer": "The notes do not say.", "used": [] })
    };
    json!(json.to_string())
}

impl Effects for Memory {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            let answer = if r.url.ends_with("/embeddings") {
                let text = body["input"].as_str().unwrap().to_owned();
                self.embedded.lock().unwrap().push(text.clone());
                json!({ "data": [{ "index": 0, "embedding": vector_of(&text) }], "model": "words-10", "usage": { "prompt_tokens": 3, "total_tokens": 3 } })
            } else if r.url.ends_with("/chat/completions") {
                self.asked.lock().unwrap().push(body.clone());
                let content = answer_of(&body["messages"].to_string());
                json!({ "choices": [{ "index": 0, "message": { "role": "assistant", "content": content }, "finish_reason": "stop" }],
                        "usage": { "prompt_tokens": 50, "completion_tokens": 20, "total_tokens": 70 } })
            } else if r.url.contains("api.telegram.org/bot") {
                self.sent
                    .lock()
                    .unwrap()
                    .push(body["text"].as_str().unwrap_or_default().to_owned());
                json!({ "ok": true, "result": { "message_id": 1 } })
            } else {
                panic!("no stand-in for {}", r.url)
            };
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": answer }),
            ))
        })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        let (kind, fields): (&str, &[(&str, &str)]) = match name {
            "model" => (
                "ai",
                &[
                    ("base_url", "https://models.example/v1"),
                    ("api", "chat_completions"),
                    ("api_key", "k"),
                    ("model", "chat-model"),
                    ("embedding_model", "words-10"),
                ],
            ),
            "telegram" => ("telegram", &[("bot_token", "123:abc")]),
            other => return Err(format!("no credential {other}")),
        };
        Ok(Credential {
            kind: kind.to_owned(),
            fields: fields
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
    /// The templates a `run_workflow` step names, by their names, as the studio finds a workspace's workflows.
    fn workflow<'a>(&'a self, id: &'a str) -> Pending<'a> {
        Box::pin(async move {
            for entry in std::fs::read_dir(templates()).unwrap().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with("ai-personal-memory-") {
                    continue;
                }
                let definition =
                    openduct_flow::yaml_to_json(&std::fs::read_to_string(entry.path()).unwrap()).unwrap();
                if definition["name"] == id {
                    return Ok(Value::from_json(&definition));
                }
            }
            Err(format!("no template {id}"))
        })
    }
}

fn templates() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates")
}

fn template(file: &str) -> Workflow {
    let text = std::fs::read_to_string(templates().join(format!("{file}.yaml"))).unwrap();
    Workflow::parse(&text).unwrap()
}

async fn ran(effects: &Memory, file: &str, value: Json) -> Json {
    let event = Event {
        value: Value::from_json(&value),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    let record = run(&template(file), &event, effects).await.to_json();
    assert_eq!(record["status"], "done", "{file}: {record:#}");
    record
}

const TELEGRAM: &str = "ai-personal-memory-captured-and-asked-on-telegram";
const FORM: &str = "ai-personal-memory-captured-from-a-web-form";
const CHAT: &str = "ai-personal-memory-asked-in-a-chat";
const WEEK: &str = "ai-personal-memory-summed-up-each-week-on-telegram";

fn message(text: &str) -> Json {
    json!({ "message_id": 5, "from": { "id": 731942001, "first_name": "Ana" }, "chat": { "id": 731942001, "type": "private" },
            "date": 1796307120, "text": text })
}

async fn notes(effects: &Memory) -> Vec<Json> {
    let data = effects.tables.read("notes").await.unwrap();
    data.shown()
        .iter()
        .map(|v| serde_json::from_str(&v.to_json()).unwrap())
        .collect()
}

#[tokio::test]
async fn notes_are_kept_once_and_questions_answered_from_them_alone() {
    let effects = Memory::new();
    // Kept from Telegram, and from the form with a link whose page is read.
    ran(
        &effects,
        TELEGRAM,
        message("Ask Lena about the lakeside venue for the March offsite"),
    )
    .await;
    ran(&effects, TELEGRAM, message("Buy milk")).await;
    ran(
        &effects,
        FORM,
        json!({ "note": "Renew my passport before May", "link": "https://example.com/passports" }),
    )
    .await;
    // A repeat - other case, other spaces - is not kept again, and is not sent to the model again.
    ran(&effects, TELEGRAM, message("  buy   MILK ")).await;
    let kept = notes(&effects).await;
    assert_eq!(kept.len(), 3, "{kept:#?}");
    assert_eq!(kept[2]["source"], "form");
    assert_eq!(kept[2]["link"], "https://example.com/passports");
    assert_eq!(
        kept[2]["page_title"], "A sample page",
        "the page read (a sample one: no run here fetches)"
    );
    assert_eq!(kept[0]["embedding"].as_array().unwrap().len(), WORDS.len());
    assert_eq!(
        *effects.sent.lock().unwrap(),
        ["Kept.", "Kept.", "That is in your notes already."]
    );
    let embedded = effects.embedded.lock().unwrap().clone();
    assert_eq!(embedded.len(), 3, "{embedded:?}");
    assert_eq!(
        embedded[0],
        "Ask Lena about the lakeside venue for the March offsite"
    );
    assert!(
        embedded[2].starts_with("Renew my passport before May\n\nA sample page\n"),
        "the page's text with the note"
    );

    // Asked on Telegram: the answer cites the note it used, by number, day and start - not the one it named that is
    // not there.
    ran(&effects, TELEGRAM, message("? where is the offsite venue")).await;
    let reply = effects.sent.lock().unwrap().last().cloned().unwrap();
    assert!(
        reply.starts_with("At the lakeside venue Lena found [1]."),
        "{reply}"
    );
    assert!(reply.contains("\n\n[1] 20"), "{reply}");
    assert!(reply.contains(": Ask Lena about the lakeside venue"), "{reply}");
    assert!(!reply.contains("[9]"), "{reply}");
    // What the model was given: the question and the notes near it - not the far one, no vector, no hash, nothing
    // of Telegram's.
    let given = effects.last_asked();
    assert!(given.contains("Question: where is the offsite venue"), "{given}");
    assert!(given.contains("Ask Lena about the lakeside venue"), "{given}");
    assert!(
        !given.contains("Buy milk"),
        "a note far from the question is not sent: {given}"
    );
    assert!(!given.contains("731942001") && !given.contains("Ana"), "{given}");
    assert!(
        !given.contains(&kept[0]["hash"].as_str().unwrap()[..16]),
        "{given}"
    );
    assert!(!given.contains("embedding"), "{given}");

    // Asked in the chat, of what the notes do not hold: said plainly.
    let record = ran(&effects, CHAT, json!({ "message": "Which flight to Paris did I book?", "session": "s1", "history": [], "person": {} })).await;
    let answer = &record["steps"].as_array().unwrap().last().unwrap()["result"]["answer"];
    assert_eq!(answer, "Your notes do not hold the answer to that.");
    // A question near no note asks no model at all.
    let calls = effects.asked.lock().unwrap().len();
    let record = ran(
        &effects,
        CHAT,
        json!({ "message": "What did I plant in the garden?", "session": "s1", "history": [], "person": {} }),
    )
    .await;
    assert_eq!(
        record["steps"].as_array().unwrap().last().unwrap()["result"]["answer"],
        "Your notes do not hold the answer to that."
    );
    assert_eq!(effects.asked.lock().unwrap().len(), calls, "no model asked");
    // Only the people listed are heard.
    let stranger = json!({ "message_id": 6, "from": { "id": 99 }, "chat": { "id": 99, "type": "private" }, "date": 1796307120, "text": "Buy bread" });
    let event = Event {
        value: Value::from_json(&stranger),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    assert_eq!(
        run(&template(TELEGRAM), &event, &effects).await.to_json()["status"],
        "skipped"
    );
    assert_eq!(notes(&effects).await.len(), 3);
}

#[tokio::test]
async fn the_week_is_summed_up_from_its_notes_texts_and_nothing_else() {
    let effects = Memory::new();
    ran(
        &effects,
        FORM,
        json!({ "note": "Ask Lena about the lakeside venue", "link": "https://example.com/venue" }),
    )
    .await;
    ran(&effects, TELEGRAM, message("Buy milk")).await;
    ran(&effects, WEEK, json!({ "scheduled_at": "2026-12-13T18:00:00Z" })).await;
    let sent = effects.sent.lock().unwrap().last().cloned().unwrap();
    assert!(sent.starts_with("Your week in notes (2)\n\nYour week:"), "{sent}");
    let given = effects.last_asked();
    assert!(
        given.contains("from form: Ask Lena about the lakeside venue (the page: A sample page)"),
        "{given}"
    );
    assert!(given.contains("from telegram: Buy milk"), "{given}");
    assert!(
        !given.contains("A test run fetches nothing"),
        "the page's text is not sent: {given}"
    );
    // A week with no notes sends nothing.
    let empty = Memory::new();
    let event = Event {
        value: Value::from_json(&json!({ "scheduled_at": "2026-12-13T18:00:00Z" })),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    assert_eq!(
        run(&template(WEEK), &event, &empty).await.to_json()["status"],
        "skipped"
    );
    assert!(empty.sent.lock().unwrap().is_empty() && empty.asked.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_same_note_sent_twice_at_once_is_kept_once() {
    let effects = Memory::new();
    let (a, b) = tokio::join!(
        ran(&effects, TELEGRAM, message("Book the lakeside venue")),
        ran(
            &effects,
            FORM,
            json!({ "note": "book the  lakeside VENUE", "link": "" })
        ),
    );
    assert_eq!(
        (a["status"].as_str(), b["status"].as_str()),
        (Some("done"), Some("done"))
    );
    let kept = notes(&effects).await;
    assert_eq!(kept.len(), 1, "{kept:#?}");
}
