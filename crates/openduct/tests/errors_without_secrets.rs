// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a failed run says holds no credential's secret, end to end, in real runs with their values kept: a service that
//! is not there, and one that says a request back - its address, its headers, a user name and password in Base64, a
//! token fetched and renewed on the way. The message a failure workflow posts to a chat, the kept run, CatchErr, the
//! stream of finished runs and every file of the data directory are read for the secrets, and the error still says
//! where the request went and what the service answered.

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
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop, until};

/// The secrets the runs are given, each made up; the last two are the tokens the service hands out.
const QUERY: &str = "madeup-query-7f31c9";
const SIGNS: &str = "madeup+signs/and=4b2";
const BEARER: &str = "madeup-bearer-90ad12";
const PASSWORD: &str = "madeup-password-55e0";
const BOT: &str = "778899:madeup-bot-token-1c";
const BY_HAND: &str = "madeup-by-hand-ab64";
const FIRST_TOKEN: &str = "madeup-token-first-31";
const NEXT_TOKEN: &str = "madeup-token-next-32";

/// The body of each request to one address of the service.
type Took = Arc<Mutex<Vec<String>>>;

struct Service {
    at: String,
    /// What the chat was sent.
    chat: Took,
    /// What the stream of finished runs was sent.
    stream: Took,
}

/// A service on this machine: a chat and a stream that take what they are sent, a token address that gives one token
/// and then another, and everything else refused with 401 and the request said back.
fn service() -> Service {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let (chat, stream): (Took, Took) = (Arc::default(), Arc::default());
    let (to_chat, to_stream) = (Arc::clone(&chat), Arc::clone(&stream));
    let tokens = Mutex::new([FIRST_TOKEN, NEXT_TOKEN].into_iter());
    std::thread::spawn(move || {
        for connection in listener.incoming().flatten() {
            let mut reader = BufReader::new(connection.try_clone().unwrap());
            let (mut path, mut signed, mut length) = (String::new(), String::new(), 0usize);
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|n| n > 0) && !line.trim().is_empty() {
                if path.is_empty() {
                    path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                } else if let Some((name, value)) = line.split_once(':') {
                    match name.trim().to_ascii_lowercase().as_str() {
                        "content-length" => length = value.trim().parse().unwrap_or(0),
                        "authorization" => signed = value.trim().to_owned(),
                        _ => {}
                    }
                }
                line.clear();
            }
            let mut body = vec![0u8; length];
            let _ = reader.read_exact(&mut body);
            let body = String::from_utf8_lossy(&body).into_owned();
            let (status, answer) = if path.starts_with("/chat") {
                to_chat.lock().unwrap().push(body);
                ("200 OK", json!({ "ok": true }))
            } else if path.starts_with("/stream") {
                to_stream.lock().unwrap().push(body);
                ("200 OK", json!({}))
            } else if path.starts_with("/token") {
                let token = tokens.lock().unwrap().next().unwrap_or(NEXT_TOKEN);
                ("200 OK", json!({ "access_token": token, "expires_in": 3600 }))
            } else {
                (
                    "401 Unauthorized",
                    json!({ "error": "Invalid key", "you_sent": { "url": path, "authorization": signed } }),
                )
            };
            let answer = answer.to_string();
            let _ = (&connection).write_all(
                format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: \
                     close\r\n\r\n{answer}",
                    answer.len()
                )
                .as_bytes(),
            );
        }
    });
    Service { at, chat, stream }
}

/// An address nobody answers at.
fn nobody() -> String {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", taken.local_addr().unwrap())
}

/// Every way the secrets can stand in a text: as they are, as an address and a form write them, and - with the user
/// name before it - in Base64.
fn written() -> Vec<String> {
    let mut all: Vec<String> = [
        QUERY,
        SIGNS,
        BEARER,
        PASSWORD,
        BOT,
        BY_HAND,
        FIRST_TOKEN,
        NEXT_TOKEN,
    ]
    .map(str::to_owned)
    .to_vec();
    all.push(SIGNS.replace('+', "%2B").replace('/', "%2F").replace('=', "%3D"));
    all.push(SIGNS.replace('+', "%2B").replace('=', "%3D"));
    all.push(BOT.replace(':', "%3A"));
    // "ada:" and the password, as `basic` sends them.
    all.push("YWRhOm1hZGV1cC1wYXNzd29yZC01NWUw".to_owned());
    all
}

/// Which of the secrets `text` holds.
fn found(text: &str) -> Vec<String> {
    written()
        .into_iter()
        .filter(|s| text.contains(s.as_str()))
        .collect()
}

/// The files under `dir` a secret stands in, each with the secret.
fn files_with(dir: &Path, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            files_with(&path, out);
        } else if let Ok(bytes) = std::fs::read(&path) {
            let held = found(&String::from_utf8_lossy(&bytes));
            // Written into a workflow by hand, it is where the workflow is kept.
            out.extend(
                held.iter()
                    .filter(|s| *s != BY_HAND)
                    .map(|s| format!("{}: {s}", path.display())),
            );
        }
    }
}

#[test]
fn what_a_failed_run_says_holds_no_secret_and_still_says_what_went_wrong() {
    let service = service();
    let (at, gone) = (service.at.clone(), nobody());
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
        &[("OPENDUCT_KEEP_VALUES", "all"), ("RUST_LOG", "debug")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let post = |path: &str, body: Value| {
        let got = call(&studio, &signed, "POST", path, Some(&body.to_string()));
        assert!(matches!(got.status, 200..=202), "{path}: {}", got.body);
        got.body
    };
    for (name, kind, fields) in [
        ("q", "query", json!({ "name": "api_key", "value": QUERY })),
        ("signs", "query", json!({ "name": "api_key", "value": SIGNS })),
        ("b", "bearer", json!({ "token": BEARER })),
        ("p", "basic", json!({ "username": "ada", "password": PASSWORD })),
        ("t", "telegram", json!({ "bot_token": BOT, "base_url": gone })),
        (
            "o",
            "oauth2",
            json!({ "token_url": format!("{at}/token"), "client_id": "c1", "client_secret": "madeup-client-secret" }),
        ),
    ] {
        post(
            "/api/credentials",
            json!({ "name": name, "kind": kind, "fields": fields }),
        );
    }
    post(
        "/api/log-streams",
        json!({ "name": "Runs", "kind": "webhook", "address": format!("{at}/stream"), "secret": "madeup-signing-1", "events": ["audit", "runs"] }),
    );
    let made = |definition: Value| {
        let id = post("/api/workflows", json!({ "definition": definition }))["id"]
            .as_str()
            .unwrap()
            .to_owned();
        post(&format!("/api/workflows/{id}/active"), json!({ "active": true }));
        id
    };
    let tell = made(json!({
        "name": "Tell the team", "trigger": "failed",
        "steps": [{ "name": "tell", "http": { "method": "POST", "url": format!("{at}/chat"), "json": { "text": "{{ trigger.name }}: {{ trigger.error }}" } } }],
    }));
    let get = |url: String, credential: Option<&str>| {
        let mut http = json!({ "method": "GET", "url": url });
        if let Some(c) = credential {
            http["credential"] = json!(c);
        }
        json!({ "name": "call", "http": http })
    };
    let host = |address: &str| address.trim_start_matches("http://").to_owned();
    // Each: its name, its one step, and what its error still says.
    let cases = [
        (
            "nobody there",
            get(format!("{gone}/v1/items"), Some("q")),
            vec![host(&gone), "/v1/items".to_owned()],
        ),
        (
            "nobody there, by hand",
            get(format!("{gone}/v1/items?api_key={BY_HAND}"), None),
            vec![host(&gone), "/v1/items".to_owned()],
        ),
        (
            "nobody there, an app",
            json!({ "name": "call", "telegram": { "credential": "t", "chat_id": "1", "text": "hi" } }),
            vec![host(&gone), "/sendMessage".to_owned()],
        ),
        (
            "said back, in the address",
            get(format!("{at}/v1/items"), Some("q")),
            vec![
                "401".to_owned(),
                "Invalid key".to_owned(),
                "/v1/items?api_key=".to_owned(),
            ],
        ),
        (
            "said back, signs in it",
            get(format!("{at}/v1/items"), Some("signs")),
            vec![
                "401".to_owned(),
                "Invalid key".to_owned(),
                "/v1/items?api_key=".to_owned(),
            ],
        ),
        (
            "said back, a header",
            get(format!("{at}/v1/items"), Some("b")),
            vec![
                "401".to_owned(),
                "Invalid key".to_owned(),
                "/v1/items".to_owned(),
                "Bearer ".to_owned(),
            ],
        ),
        (
            "said back, a password",
            get(format!("{at}/v1/items"), Some("p")),
            vec![
                "401".to_owned(),
                "Invalid key".to_owned(),
                "/v1/items".to_owned(),
                "Basic ".to_owned(),
            ],
        ),
        (
            "said back, a renewed token",
            get(format!("{at}/v1/items"), Some("o")),
            vec![
                "401".to_owned(),
                "Invalid key".to_owned(),
                "/v1/items".to_owned(),
                "Bearer ".to_owned(),
            ],
        ),
    ];
    let runs: Vec<(String, String, Vec<String>)> = cases
        .into_iter()
        .map(|(name, step, says)| {
            let id = made(json!({ "name": name, "trigger": "manual", "on_failure": tell, "steps": [step] }));
            post(&format!("/api/workflows/{id}/run"), json!({}));
            (name.to_owned(), id, says)
        })
        .collect();

    until(60, "every failed run told in the chat", || {
        service.chat.lock().unwrap().len() >= runs.len()
    });
    let streamed = |id: &str| {
        let sent = service.stream.lock().unwrap().join("\n");
        sent.contains(id) && sent.contains("\"failed\"")
    };
    until(60, "every failed run in the stream", || {
        runs.iter().all(|(_, id, _)| streamed(id))
    });

    let chat = service.chat.lock().unwrap().clone();
    let mut leaks: Vec<String> = Vec::new();
    let mut look = |place: &str, text: &str| {
        for secret in found(text) {
            leaks.push(format!("{place}: {secret}"));
        }
    };
    for (name, id, says) in &runs {
        let told = chat
            .iter()
            .find(|m| m.contains(&format!("\"{name}: ")))
            .unwrap_or_else(|| panic!("{name} was not told: {chat:?}"));
        look(&format!("{name}, the chat"), told);
        for said in says {
            assert!(told.contains(said.as_str()), "{name}: {said:?} is not in {told}");
        }
        let kept = call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/runs"),
            None,
        )
        .body;
        assert!(kept.to_string().contains("\"failed\""), "{kept}");
        look(&format!("{name}, the kept run"), &kept.to_string());
        let waiting = call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/failed"),
            None,
        );
        assert_eq!(waiting.status, 200, "{}", waiting.body);
        look(&format!("{name}, CatchErr"), &waiting.body.to_string());
    }
    look("the stream", &service.stream.lock().unwrap().join("\n"));
    stop(running);
    files_with(data.path(), &mut leaks);
    assert!(leaks.is_empty(), "{}", leaks.join("\n"));
}
