// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A write is never repeated blindly: against a service on this machine that takes a request's body and never
//! answers, closes after reading it, answers 502, 504, 500 or 503, or reads only the request's head - and against a
//! port nothing listens on and a name that does not resolve - a step whose request changes something and may have
//! arrived is not tried again, unless its method or its action only reads, its app says its service honours the key
//! it carries, or the step says it may be sent twice. A request never sent, and a 503, are tried again as before. A
//! step that carries on passes the kind on, for a workflow to choose by.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openduct_expr::Value;
use openduct_flow::delivery::{Delivery, Failure};
use openduct_flow::{Credential, Event, Live, Outcome, RunRecord, Secrets, StepRecord, Workflow, run};
use serde_json::{Value as Json, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Each request the service took: its method, its path, and its Idempotency-Key.
type Took = Arc<Mutex<Vec<(String, String, Option<String>)>>>;

/// A service of the test's own: what it does with a request is its path's.
///
/// - `/silent`: reads the request whole and never answers;
/// - `/close`: reads it whole and closes the connection;
/// - `/status/<n>`: reads it whole and answers `n`;
/// - `/head`: reads the request's head only, and closes.
async fn service() -> (String, Took) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let took: Took = Arc::default();
    let taking = Arc::clone(&took);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, Arc::clone(&taking)));
        }
    });
    (at, took)
}

async fn serve(mut stream: tokio::net::TcpStream, took: Took) {
    let mut seen = Vec::new();
    let mut buf = [0u8; 16384];
    let end = loop {
        if let Some(at) = seen.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => seen.extend_from_slice(&buf[..n]),
        }
    };
    let head = String::from_utf8_lossy(&seen[..end]).into_owned();
    let mut first = head.lines().next().unwrap_or_default().split(' ');
    let (method, path) = (
        first.next().unwrap_or_default().to_owned(),
        first.next().unwrap_or_default().to_owned(),
    );
    let header = |name: &str| {
        head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
        })
    };
    took.lock()
        .unwrap()
        .push((method, path.clone(), header("idempotency-key")));
    if path == "/head" {
        return; // closed with the body unread
    }
    let length: usize = header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
    let mut have = seen.len() - end;
    while have < length {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => have += n,
        }
    }
    match path.as_str() {
        "/silent" => tokio::time::sleep(Duration::from_secs(60)).await,
        "/close" => {}
        // What the body came as: its length said before it, or in chunks.
        "/length" => {
            let said = format!(
                "{{\"length\": {length}, \"chunked\": {}}}",
                header("transfer-encoding").is_some()
            );
            let answer = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{said}",
                said.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
        _ => {
            let status = path.strip_prefix("/status/").unwrap_or("200");
            let answer = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{{}}"
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    }
}

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

fn live(app: Option<&str>) -> Live {
    let live = Live::new("127.0.0.1:1", true).unwrap();
    match app {
        Some(kind) => live.with_secrets(Arc::new(Kept(BTreeMap::from([(
            "service".to_owned(),
            Credential {
                kind: kind.to_owned(),
                fields: [("key".to_owned(), "k-1".to_owned())].into(),
            },
        )])))),
        None => live,
    }
}

async fn go(workflow: &str, value: Json, live: &Live) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&value),
        details: Value::Null,
    };
    run(&workflow, &event, live).await
}

/// A workflow of one HTTP step, tried 3 times, 10 ms apart.
fn http(method: &str, url: &str, more: &str) -> String {
    format!(
        "name: w\nsteps:\n  - name: send\n    retry: {{ attempts: 3, wait: 10ms{more} }}\n    http: {{ method: {method}, url: \"{url}\", json: {{ order: A-1 }}, timeout: 300ms }}\n"
    )
}

fn step<'a>(record: &'a RunRecord, name: &str) -> &'a StepRecord {
    record.steps.iter().find(|s| s.name == name).unwrap()
}

fn error(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

/// How many requests the service took on `path`.
fn taken(took: &Took, path: &str) -> usize {
    took.lock().unwrap().iter().filter(|(_, p, _)| p == path).count()
}

fn may_have_arrived(status: Option<u16>, may_send_twice: bool) -> Option<Failure> {
    Some(Failure {
        delivery: Delivery::MayHaveArrived(status),
        may_send_twice,
    })
}

#[tokio::test]
async fn a_write_that_was_taken_whole_and_never_answered_is_not_sent_again() {
    let (at, took) = service().await;
    let record = go(&http("POST", &format!("{at}/silent"), ""), json!({}), &live(None)).await;
    let said = error(&record);
    assert!(said.starts_with("no answer in time"), "{said}");
    assert!(
        said.ends_with("the request was sent and may have arrived, so it was not sent again"),
        "{said}"
    );
    assert_eq!(taken(&took, "/silent"), 1, "sent once, though it had 3 tries");
    let send = step(&record, "send");
    assert_eq!(send.attempts, 1);
    assert_eq!(send.failure, may_have_arrived(None, true));
    // The history says it, for the step and for the run.
    let history = record.to_json();
    assert_eq!(history["steps"][0]["error_kind"], "may_have_arrived");
    assert_eq!(history["steps"][0]["may_send_twice"], true);
    assert_eq!(
        (&history["error_kind"], &history["may_send_twice"]),
        (&json!("may_have_arrived"), &json!(true))
    );
}

#[tokio::test]
async fn a_write_whose_connection_closed_after_its_body_or_that_a_gateway_or_a_500_answered_is_not_sent_again()
 {
    let (at, took) = service().await;
    let closed = go(&http("POST", &format!("{at}/close"), ""), json!({}), &live(None)).await;
    assert_eq!(step(&closed, "send").failure, may_have_arrived(None, true));
    assert_eq!(taken(&took, "/close"), 1);
    for status in [502, 504, 500] {
        let path = format!("/status/{status}");
        let record = go(&http("POST", &format!("{at}{path}"), ""), json!({}), &live(None)).await;
        let said = error(&record);
        assert!(said.starts_with(&format!("answered {status}")), "{said}");
        assert!(
            said.contains("may have arrived, so it was not sent again"),
            "{said}"
        );
        assert_eq!(
            step(&record, "send").failure,
            may_have_arrived(Some(status), true)
        );
        assert_eq!(record.to_json()["steps"][0]["error_status"], status);
        assert_eq!(taken(&took, &path), 1, "{status}");
    }
}

#[tokio::test]
async fn a_write_a_service_did_not_handle_is_tried_again_as_before() {
    let (at, took) = service().await;
    let record = go(
        &http("POST", &format!("{at}/status/503"), ""),
        json!({}),
        &live(None),
    )
    .await;
    assert_eq!(taken(&took, "/status/503"), 3);
    let send = step(&record, "send");
    assert_eq!(send.attempts, 3);
    assert_eq!(
        send.failure,
        Some(Failure {
            delivery: Delivery::Answered(503),
            may_send_twice: false
        })
    );
    assert!(!error(&record).contains("may have arrived"));
    assert_eq!(record.to_json()["steps"][0]["error_kind"], "answered");
}

#[tokio::test]
async fn a_write_never_sent_is_tried_again() {
    // Nothing listens on the port; the name does not resolve.
    let refused = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/orders", listener.local_addr().unwrap())
    };
    for url in [refused.as_str(), "http://orders.openduct-test.invalid/orders"] {
        let record = go(&http("POST", url, ""), json!({}), &live(None)).await;
        let send = step(&record, "send");
        assert_eq!(send.attempts, 3, "{url}: {:?}", send.error);
        assert_eq!(
            send.failure,
            Some(Failure {
                delivery: Delivery::NotSent,
                may_send_twice: false
            }),
            "{url}"
        );
        assert!(!error(&record).contains("may have arrived"), "{url}");
        assert_eq!(record.to_json()["steps"][0]["error_kind"], "not_sent");
    }
    // A body the service never read to its end: the connection broke before its last byte left.
    let (at, took) = service().await;
    let (workflow, value) = large(&format!("{at}/head"), 36, "retry: { attempts: 3, wait: 10ms }");
    let record = go(&workflow, value, &live(None)).await;
    let send = step(&record, "send");
    assert_eq!(
        send.failure.map(|f| f.delivery),
        Some(Delivery::NotSent),
        "{:?}",
        send.error
    );
    assert_eq!((send.attempts, taken(&took, "/head")), (3, 3));
}

#[tokio::test]
async fn a_read_or_a_method_that_does_the_same_twice_is_tried_again_after_it_may_have_arrived() {
    let (at, took) = service().await;
    for (method, path) in [("GET", "/silent"), ("PUT", "/close"), ("DELETE", "/status/502")] {
        let record = go(&http(method, &format!("{at}{path}"), ""), json!({}), &live(None)).await;
        let send = step(&record, "send");
        assert_eq!(send.attempts, 3, "{method}");
        assert_eq!(
            send.failure
                .map(|f| (f.delivery.may_have_arrived(), f.may_send_twice)),
            Some((true, false)),
            "{method}"
        );
        assert!(!error(&record).contains("may have arrived"), "{method}");
        assert_eq!(
            took.lock()
                .unwrap()
                .iter()
                .filter(|(m, p, _)| m == method && p == path)
                .count(),
            3,
            "{method}"
        );
    }
}

#[tokio::test]
async fn a_step_that_says_it_may_be_sent_twice_is_tried_again() {
    let (at, took) = service().await;
    let workflow = http(
        "POST",
        &format!("{at}/status/504"),
        ", after_may_have_arrived: true",
    );
    let record = go(&workflow, json!({}), &live(None)).await;
    assert_eq!(taken(&took, "/status/504"), 3);
    let send = step(&record, "send");
    assert_eq!(send.attempts, 3);
    assert_eq!(send.failure, may_have_arrived(Some(504), false), "it said so");
    assert!(!error(&record).contains("not sent again"));
    assert!(
        Workflow::parse(&http(
            "POST",
            "https://x.example",
            ", after_may_have_arrived: yes"
        ))
        .unwrap_err()
        .contains("retry.after_may_have_arrived: true")
    );
}

#[tokio::test]
async fn a_step_that_carries_on_passes_the_kind_to_the_steps_after_it() {
    let (at, took) = service().await;
    let workflow = |url: &str| {
        format!(
            r#"
name: w
format: 2
steps:
  - name: post
    on_error: continue
    retry: {{ attempts: 3, wait: 10ms }}
    http: {{ method: POST, url: "{url}", json: {{ text: hello }}, timeout: 300ms }}
  - name: what
    if:
      when: '{{{{ steps.post.error_kind = "may_have_arrived" }}}}'
      then:
        - name: look
          set: {{ said: '{{{{ "look before posting again" }}}}', twice: "{{{{ steps.post.may_send_twice }}}}" }}
      else:
        - name: other
          set: {{ said: "{{{{ steps.post.error_kind }}}}" }}
"#
        )
    };
    let record = go(&workflow(&format!("{at}/status/502")), json!({}), &live(None)).await;
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let post: Json = serde_json::from_str(&step(&record, "post").result.to_json()).unwrap();
    assert_eq!(
        (
            &post["error_kind"],
            &post["error_status"],
            &post["may_send_twice"]
        ),
        (&json!("may_have_arrived"), &json!(502), &json!(true))
    );
    assert_eq!(taken(&took, "/status/502"), 1);
    let look: Json = serde_json::from_str(&step(&record, "look").result.to_json()).unwrap();
    assert_eq!(
        look,
        json!({ "said": "look before posting again", "twice": true })
    );
    // Never sent: the other way.
    let refused = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}/post", listener.local_addr().unwrap())
    };
    let record = go(&workflow(&refused), json!({}), &live(None)).await;
    let other: Json = serde_json::from_str(&step(&record, "other").result.to_json()).unwrap();
    assert_eq!(other, json!({ "said": "not_sent" }));
}

/// An app on the test's service, under an id of its own: the apps are one list for every test here.
fn app(at: &str, id: &str, keys: &str) {
    let text = r#"
format: 2
app: ID
name: Orders
hosts: [127.0.0.1]
base_url: "AT"
sign_in:
  - id: ID
    label: A key
    fields: [{ name: key, label: The key, secret: true }]
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  create: { label: Create, write: true, method: POST, path: /close }
  find: { label: Find, method: POST, path: /close }
  create_keyed:
    label: Create, keyed
    write: true
    method: POST
    path: /status/500
    inputs: [{ name: key, label: The request's key }]
    headers: { Idempotency-Key: "{{ input.key }}" }
KEYS
"#
    .replace("AT", at)
    .replace("ID", id)
    .replace("KEYS", keys);
    openduct_flow::app_files::add(&text, &format!("{id}.yaml")).unwrap();
}

fn action(id: &str, action: &str, inputs: &str) -> String {
    format!(
        "name: w\nsteps:\n  - name: send\n    retry: {{ attempts: 3, wait: 10ms }}\n    {id}: {{ action: {action}, credential: service{inputs} }}\n"
    )
}

#[tokio::test]
async fn an_apps_write_is_not_sent_again_its_read_is() {
    let (at, took) = service().await;
    let id = "writes_once";
    app(&at, id, "");
    let live = live(Some(id));
    let created = go(&action(id, "create", ""), json!({}), &live).await;
    assert_eq!(step(&created, "send").failure, may_have_arrived(None, true));
    assert_eq!(taken(&took, "/close"), 1);
    // An action not marked as a write only reads, POST or not.
    let found = go(&action(id, "find", ""), json!({}), &live).await;
    assert_eq!(step(&found, "send").attempts, 3);
    assert_eq!(step(&found, "send").failure, may_have_arrived(None, false));
    assert_eq!(taken(&took, "/close"), 4);
}

#[tokio::test]
async fn an_apps_write_is_tried_again_when_its_service_honours_the_key_it_carries() {
    let (at, took) = service().await;
    let id = "writes_keyed";
    app(
        &at,
        id,
        "idempotency_key: { header: Idempotency-Key, docs: 'https://docs.orders.example/keys', actions: [create_keyed] }",
    );
    let live = live(Some(id));
    let record = go(&action(id, "create_keyed", ", key: order-A-1"), json!({}), &live).await;
    let send = step(&record, "send");
    assert_eq!(send.attempts, 3);
    assert_eq!(
        send.failure,
        may_have_arrived(Some(500), true),
        "tried again, and Run again later still asks: a key is kept only for a while"
    );
    let keys: Vec<_> = took.lock().unwrap().iter().map(|(_, _, k)| k.clone()).collect();
    assert_eq!(
        keys,
        vec![Some("order-A-1".to_owned()); 3],
        "the same key each time"
    );
    // An action the declaration leaves out is a write like any other.
    let plain = go(&action(id, "create", ""), json!({}), &live).await;
    assert_eq!(step(&plain, "send").failure, may_have_arrived(None, true));
    assert_eq!(taken(&took, "/close"), 1);
}

#[tokio::test]
async fn a_large_body_sent_in_pieces_still_says_its_length_first() {
    let (at, _) = service().await;
    let (workflow, value) = large(&format!("{at}/length"), 4, "");
    let record = go(&workflow, value, &live(None)).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", step(&record, "send").error);
    let body: Json = serde_json::from_str(&step(&record, "send").result.to_json()).unwrap();
    assert_eq!(body["body"]["chunked"], false);
    assert!(body["body"]["length"].as_u64().unwrap() > 4 * PART as u64);
}

/// Each field of a JSON body below the most a formula gives.
const PART: usize = 900 * 1024;

/// A workflow that POSTs to `url` a JSON body of `parts` fields of `PART` bytes each, and the value it reads them from.
fn large(url: &str, parts: usize, retry: &str) -> (String, Json) {
    let fields: Vec<String> = (0..parts)
        .map(|n| format!("p{n}: \"{{{{ value.p{n} }}}}\""))
        .collect();
    let workflow = format!(
        "name: w\nsteps:\n  - name: send\n    {retry}\n    http: {{ method: POST, url: \"{url}\", json: {{ {} }}, timeout: 10s }}\n",
        fields.join(", ")
    );
    let value: serde_json::Map<String, Json> = (0..parts)
        .map(|n| (format!("p{n}"), json!("x".repeat(PART))))
        .collect();
    (workflow, Json::Object(value))
}
