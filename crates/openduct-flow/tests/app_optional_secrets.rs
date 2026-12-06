// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's sign-in with an optional secret - a key that raises a limit, sent only when there is one - against a
//! stand-in service on this machine. Its formulas read the key as not set when the credential does not hold it
//! (left out, or left blank), in a real run, a test run and a preview alike; a key that is set reaches the service
//! and nothing else: a test run and a preview show it as •••, and no run's record or log holds it.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::{
    Credential, DryRun, Effects, Event, Live, MASK, Outcome, Preview, RunRecord, Secrets, Workflow, run,
};
use serde_json::{Value as Json, json};

/// The key a credential holds when it is set: it must reach the service and appear nowhere else.
const KEY: &str = "k-live-7f3a9c";

#[derive(Debug, Clone)]
struct Sent {
    line: String,
    headers: Vec<(String, String)>,
}

impl Sent {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A service that keeps what it is sent and answers each path its own way; it never says the key back.
fn server() -> (String, Arc<Mutex<Vec<Sent>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let kept = Arc::new(Mutex::new(Vec::new()));
    let keeping = Arc::clone(&kept);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = Vec::new();
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                headers.push((k.trim().to_ascii_lowercase(), v.trim().to_owned()));
            }
            let length: usize = headers
                .iter()
                .find(|(k, _)| k == "content-length")
                .map_or(0, |(_, v)| v.parse().unwrap());
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
            keeping.lock().unwrap().push(Sent {
                line: line.trim().to_owned(),
                headers,
            });
            let (status, body) = match path.as_str() {
                "/v1/down" => (
                    "500 Internal Server Error",
                    r#"{"message": "the service is down"}"#,
                ),
                _ if line.starts_with("POST") => ("201 Created", r#"{"id": "t-1"}"#),
                _ => ("200 OK", r#"{"things": [{"id": "t-0"}]}"#),
            };
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(body.as_bytes());
        }
    });
    (address, kept)
}

/// The app, under an id of the test's own (the apps are one list for every test here, each test its own server):
/// one sign-in, its key optional - sent as a bearer token when it is set, and nothing when it is not.
fn app(at: &str, id: &str) {
    let port = at.rsplit(':').next().unwrap();
    let text = r#"
format: 2
app: ID
name: Things
hosts: [127.0.0.1]
base_url: "http://127.0.0.1:PORT/v1"
sign_in:
  - id: ID
    label: No key, or a key for a higher limit
    fields:
      - { name: key, label: The key (optional), secret: true, optional: true }
    headers:
      Authorization: '{{ If(IsBlank(credential.key), Blank(), "Bearer " & credential.key) }}'
      X-Key-Given: '{{ If(IsBlank(credential.key), "no", "yes") }}'
error: "type(value) == map && has(value.message) ? value.message : null"
actions:
  list: { label: List things, method: GET, path: /things }
  add: { label: Add a thing, write: true, method: POST, path: /things, send: { name: "{{ input.name }}" }, inputs: [{ name: name, label: Its name }] }
  down: { label: A service that is down, method: GET, path: /down }
"#
    .replace("PORT", port)
    .replace("ID", id);
    openduct_flow::app_files::add(&text, &format!("{id}.yaml")).unwrap();
}

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

/// The three ways a credential of app `id` holds the key: set, left out, left blank.
fn credentials(id: &str) -> BTreeMap<String, Credential> {
    let of = |fields: &[(&str, &str)]| Credential {
        kind: id.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };
    [
        ("set".to_owned(), of(&[("key", KEY)])),
        ("unset".to_owned(), of(&[])),
        ("blank".to_owned(), of(&[("key", "")])),
    ]
    .into()
}

fn go(workflow: &str, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&json!({ "name": "a thing" })),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn step(id: &str, action: &str, credential: &str) -> String {
    let name = if action == "add" {
        ", name: '{{ value.name }}'"
    } else {
        ""
    };
    format!(
        "name: things\nsteps:\n- name: call\n  {id}: {{ action: {action}, credential: {credential}{name} }}\n"
    )
}

fn result(record: &RunRecord) -> Json {
    serde_json::from_str(&record.steps.last().unwrap().result.to_json()).unwrap()
}

fn live(id: &str) -> Live {
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept(credentials(id))))
}

#[test]
fn a_real_run_sends_an_optional_key_only_when_it_is_set() {
    let (at, arrived) = server();
    let id = "optional_key_real";
    app(&at, id);
    let live = live(id);
    for (credential, authorization, given) in [
        ("set", Some(format!("Bearer {KEY}")), "yes"),
        ("unset", None, "no"),
        ("blank", None, "no"),
    ] {
        let record = go(&step(id, "list", credential), &live);
        assert_eq!(
            record.outcome,
            Outcome::Done,
            "{credential}: {}",
            record.to_json()
        );
        assert_eq!(result(&record), json!({ "things": [{ "id": "t-0" }] }));
        let sent = arrived.lock().unwrap().pop().unwrap();
        assert_eq!(sent.line, "GET /v1/things HTTP/1.1");
        // Not "Bearer •••", and not "Bearer " with nothing after it: no header at all.
        assert_eq!(
            sent.header("authorization"),
            authorization.as_deref(),
            "{credential}"
        );
        assert_eq!(sent.header("x-key-given"), Some(given), "{credential}");
        assert!(
            !sent.headers.iter().any(|(_, v)| v.contains(MASK)),
            "{credential}"
        );
        // The run's record holds the service's answer, never the key.
        assert!(!record.to_json().to_string().contains(KEY), "{credential}");
    }
}

#[test]
fn a_test_run_shows_a_set_key_as_dots_and_leaves_out_one_that_is_not_set() {
    let (at, arrived) = server();
    let id = "optional_key_test_run";
    app(&at, id);
    let mut test = DryRun::default();
    for (name, c) in credentials(id) {
        // What the studio hands a test run: the credential masked.
        test.credentials.insert(name, c.masked());
    }
    // A key left blank holds no secret: it stays blank, and reads as not set.
    assert_eq!(
        test.credentials["blank"].fields.get("key").map(String::as_str),
        Some("")
    );
    assert_eq!(test.credentials["set"].fields["key"], MASK);
    for (credential, authorization, given) in [
        ("set", Some(format!("Bearer {MASK}")), "yes"),
        ("unset", None, "no"),
        ("blank", None, "no"),
        // No credential at all: the stand-in shows where a key would go.
        ("none_yet", Some(format!("Bearer {MASK}")), "yes"),
    ] {
        let record = go(&step(id, "list", credential), &test);
        assert_eq!(
            record.outcome,
            Outcome::Done,
            "{credential}: {}",
            record.to_json()
        );
        let shown = result(&record);
        assert_eq!(shown["test"], "not sent", "{credential}");
        let headers = &shown["request"]["headers"];
        assert_eq!(
            headers.get("authorization").and_then(Json::as_str),
            authorization.as_deref(),
            "{credential}: {shown}"
        );
        assert_eq!(headers["x-key-given"], given, "{credential}");
        assert!(!record.to_json().to_string().contains(KEY), "{credential}");
    }
    assert!(arrived.lock().unwrap().is_empty(), "a test run sends nothing");
}

#[test]
fn a_preview_reads_with_the_key_and_shows_a_write_with_it_hidden() {
    let (at, arrived) = server();
    let id = "optional_key_preview";
    app(&at, id);
    let preview = Preview::new(Arc::new(live(id)));
    // A read is sent for real, with the key.
    let read = go(&step(id, "list", "set"), &preview);
    assert_eq!(read.outcome, Outcome::Done, "{}", read.to_json());
    let sent = arrived.lock().unwrap().pop().unwrap();
    assert_eq!(
        sent.header("authorization"),
        Some(format!("Bearer {KEY}").as_str())
    );
    assert!(!read.to_json().to_string().contains(KEY));
    // A write is shown, not sent: the key as •••, or no header when there is none.
    for (credential, authorization) in [
        ("set", Some(format!("Bearer {MASK}"))),
        ("unset", None),
        ("blank", None),
    ] {
        let record = go(&step(id, "add", credential), &preview);
        assert_eq!(
            record.outcome,
            Outcome::Done,
            "{credential}: {}",
            record.to_json()
        );
        let shown = result(&record);
        assert_eq!(shown["request"]["method"], "POST", "{shown}");
        assert_eq!(
            shown["request"]["headers"]
                .get("authorization")
                .and_then(Json::as_str),
            authorization.as_deref(),
            "{credential}: {shown}"
        );
        assert!(!record.to_json().to_string().contains(KEY), "{credential}");
    }
    assert!(arrived.lock().unwrap().is_empty(), "no write was sent");
}

/// What OpenDuct logs while a run goes, every level, as text.
#[derive(Debug, Default, Clone)]
struct Log(Arc<Mutex<String>>);

struct Fields<'a>(&'a mut String);

impl tracing::field::Visit for Fields<'_> {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        self.0.push_str(&format!(" {}={value:?}", field.name()));
    }
}

impl tracing::Subscriber for Log {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        let mut text = self.0.lock().unwrap();
        text.push_str(span.metadata().name());
        span.record(&mut Fields(&mut text));
        text.push('\n');
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, values: &tracing::span::Record<'_>) {
        values.record(&mut Fields(&mut self.0.lock().unwrap()));
    }
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        let mut text = self.0.lock().unwrap();
        event.record(&mut Fields(&mut text));
        text.push('\n');
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}

#[test]
fn a_run_that_fails_and_tries_again_logs_why_and_never_the_key() {
    let (at, arrived) = server();
    let id = "optional_key_logs";
    app(&at, id);
    let live = live(id);
    let log = Log::default();
    let record = tracing::subscriber::with_default(log.clone(), || {
        go(
            &format!(
                "name: down\nsteps:\n- name: call\n  {id}: {{ action: down, credential: set }}\n  retry: {{ attempts: 2, wait: 10ms }}\n"
            ),
            &live,
        )
    });
    let Outcome::Failed { error, .. } = &record.outcome else {
        panic!("{}", record.to_json());
    };
    assert!(error.contains("the service is down"), "{error}");
    let sent = arrived.lock().unwrap().clone();
    assert_eq!(sent.len(), 2, "tried twice");
    assert!(
        sent.iter()
            .all(|s| s.header("authorization") == Some(&*format!("Bearer {KEY}")))
    );
    let logged = log.0.lock().unwrap().clone();
    assert!(
        logged.contains("the service is down"),
        "the first failure is logged: {logged}"
    );
    assert!(!logged.contains(KEY), "{logged}");
    assert!(!record.to_json().to_string().contains(KEY));
}
