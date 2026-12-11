// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! In `openduct start`: what a run cost. The installation's price list is empty until its admin sets it; with it,
//! each run that asked a model is shown with the sum - worked out as the run is read, never kept with it - and the
//! workflow's metrics add tokens and cost up by day; without it, tokens only. Keeping nothing, a run's outline
//! holds the token counts and the model's name, so its cost is worked out all the same.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

/// A model's service on this machine: every answer the same, reporting 9 tokens in and 4 out by the model `m-1`.
fn model_service() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || answer(stream));
        }
    });
    addr
}

fn answer(stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let whole = json!({
        "model": "m-1",
        "choices": [{ "message": { "role": "assistant", "content": "Thank you, both tickets are answered." }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 9, "completion_tokens": 4 },
    })
    .to_string();
    let mut out = stream;
    let _ = out.write_all(
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{whole}",
            whole.len()
        )
        .as_bytes(),
    );
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A workflow that asks the model once and counts the tickets it answered; one run of it made, and its id.
fn one_run(studio: &str, signed: &[String], service: &str) -> String {
    let credential = json!({ "name": "model", "kind": "ai",
        "fields": { "base_url": format!("http://{service}/v1"), "api_key": "k-secret-0123456789", "model": "m-1" } });
    let made = call(
        studio,
        signed,
        "POST",
        "/api/credentials",
        Some(&credential.to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let definition = json!({ "name": "Tickets", "format": 2, "trigger": { "webhook": {} },
        "goal": { "what": "Tickets are answered", "measure": "{{ value.tickets }}", "target": "at least 1", "unit": "tickets answered" },
        "steps": [{ "name": "reply", "ai": { "credential": "model", "prompt": "{{ value.text }}" } }] });
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let hook = made.body["hook"].as_str().unwrap();
    let sent = http(
        studio,
        "POST",
        hook,
        &[JSON],
        Some(r#"{"text": "two tickets from clerk-7781", "tickets": 2}"#),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the run", || runs(studio, signed, &id).len() == 1);
    id
}

fn prices(studio: &str, headers: &[String], body: &Value) -> studio::Answer {
    call(
        studio,
        headers,
        "PUT",
        "/api/installation/prices",
        Some(&body.to_string()),
    )
}

/// Every file under `dir` that holds `text`.
fn holding(dir: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut todo: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(at) = todo.pop() {
        for entry in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                todo.push(path);
            } else if std::fs::read(&path)
                .unwrap_or_default()
                .windows(text.len())
                .any(|w| w == text.as_bytes())
            {
                found.push(path.strip_prefix(dir).unwrap().display().to_string());
            }
        }
    }
    found
}

fn today() -> String {
    openduct_flow::runner::iso(
        i64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap(),
    )
    .chars()
    .take(10)
    .collect()
}

#[test]
fn a_run_is_shown_with_what_it_cost_once_the_admin_sets_prices_and_nothing_of_it_is_kept() {
    let service = model_service();
    let data = tempfile::tempdir().unwrap();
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
    let id = one_run(&studio, &signed, &service);
    let metrics = |signed: &[String]| {
        call(
            &studio,
            signed,
            "GET",
            &format!("/api/workflows/{id}/metrics"),
            None,
        )
        .body["metrics"]["cost"]
            .clone()
    };

    // No prices yet - OpenDuct comes with none: tokens only.
    let list = call(&studio, &signed, "GET", "/api/installation/prices", None);
    assert_eq!(list.status, 200, "{}", list.body);
    assert_eq!(list.body["prices"], json!([]));
    let run = &runs(&studio, &signed, &id)[0];
    assert_eq!(run["status"], "done", "{run}");
    assert!(run.get("cost").is_none(), "{run}");
    assert_eq!(run["steps"][0]["result"]["usage"]["prompt_tokens"], 9);
    let before = metrics(&signed);
    assert_eq!(before["priced"], false);
    assert_eq!(
        (before["tokens_in"].as_u64(), before["tokens_out"].as_u64()),
        (Some(9), Some(4))
    );
    assert!(before.get("says").is_none());

    // Only the installation's admin sets prices: an editor's token does not.
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/tokens",
        Some(r#"{"name": "CI", "role": "editor"}"#),
    );
    let token = vec![
        format!("authorization: Bearer {}", made.body["token"].as_str().unwrap()),
        JSON.to_owned(),
    ];
    let list = json!({ "currency": "USD", "prices": [{ "model": "m-1", "input": 1000, "output": 2000 }] });
    assert_eq!(prices(&studio, &token, &list).status, 403);
    // A list that does not read is refused in plain words.
    let wrong = prices(
        &studio,
        &signed,
        &json!({ "currency": "USD", "prices": [{ "model": "m-1", "input": -1, "output": 1 }] }),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    assert!(
        wrong.body["error"]
            .as_str()
            .unwrap()
            .contains("prices[0].input: the price of a million tokens")
    );
    let set = prices(&studio, &signed, &list);
    assert_eq!(set.status, 200, "{}", set.body);
    assert_eq!(set.body["prices"][0]["set"], today());
    assert_eq!(set.body["by"], "ada@example.com");

    // The same run, read again: 9 tokens in at 1,000 and 4 out at 2,000 for a million.
    let run = &runs(&studio, &signed, &id)[0];
    let said = format!("about 1.7 cents (prices set {})", today());
    assert_eq!(run["cost"]["says"], said, "{run}");
    assert_eq!(run["cost"]["amount"], 0.017);
    assert_eq!(run["cost"]["currency"], "USD");
    assert_eq!(
        (
            run["cost"]["tokens_in"].as_u64(),
            run["cost"]["tokens_out"].as_u64()
        ),
        (Some(9), Some(4))
    );
    // The goal counted two tickets: the cost of one.
    assert_eq!(
        run["cost"]["each"],
        json!({ "says": "about 0.85 cents each", "unit": "tickets answered" })
    );
    let all = call(&studio, &signed, "GET", "/api/runs", None);
    assert_eq!(all.body["runs"][0]["cost"]["says"], said);
    let after = metrics(&signed);
    assert_eq!(after["says"], said, "{after}");
    assert_eq!(after["by_day"][0]["day"], today());
    assert_eq!(after["by_day"][0]["amount"], 0.017);
    assert_eq!(after["each"]["says"], "about 0.85 cents each");
    // Worked out as it is read, never kept with the run.
    assert_eq!(holding(data.path(), "about 1.7 cents"), Vec::<String>::new());
    assert_eq!(
        holding(&data.path().join("topics"), "\"cost\""),
        Vec::<String>::new()
    );

    // The price put right: every figure follows, the old run's too. An unchanged list keeps its day.
    let halved = json!({ "currency": "USD", "prices": [{ "model": "m-1", "input": 500, "output": 1000 }] });
    assert_eq!(prices(&studio, &signed, &halved).status, 200);
    assert_eq!(runs(&studio, &signed, &id)[0]["cost"]["amount"], 0.0085);
    // The list emptied: tokens only again.
    assert_eq!(prices(&studio, &signed, &json!({ "prices": [] })).status, 200);
    assert!(runs(&studio, &signed, &id)[0].get("cost").is_none());
    stop(running);
}

#[test]
fn keeping_nothing_a_runs_cost_is_worked_out_from_its_counts_and_the_models_name() {
    let service = model_service();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[
            ("OPENDUCT_KEEP_VALUES", "none"),
            ("OPENDUCT_TRIM_EVERY_SECS", "1"),
            ("RUST_LOG", "warn"),
        ],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let id = one_run(&studio, &signed, &service);
    let list = json!({ "currency": "EUR", "prices": [{ "model": "m-1", "input": 1000, "output": 2000, "set": "2026-11-01" }] });
    assert_eq!(prices(&studio, &signed, &list).status, 200);
    let run = &runs(&studio, &signed, &id)[0];
    assert_eq!(run["kept"], "nothing", "{run}");
    assert_eq!(
        run["steps"][0]["result"],
        json!({ "usage": { "prompt_tokens": 9, "completion_tokens": 4, "total_tokens": 13 }, "model": "m-1" })
    );
    assert_eq!(run["cost"]["says"], "about 1.7 cents (prices set 2026-11-01)");
    assert_eq!(run["cost"]["currency"], "EUR");
    // Nothing of what the model was sent or answered is in the run.
    assert!(
        !run.to_string().contains("clerk-7781") && !run.to_string().contains("Thank you"),
        "{run}"
    );
    stop(running);
}
