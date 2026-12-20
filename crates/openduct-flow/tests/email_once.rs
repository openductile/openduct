// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! E-mail sent once, and never to an address on the suppression list: against a provider on this machine that keeps
//! each message it is given, as its inbox, and a mail server that takes a message and closes without a word. A
//! verification sent with `once`, whose first try is taken and never answered, is tried again with the same key by a
//! provider that keeps keys, and the person has one e-mail; a second run with the same once key sends nothing. With
//! a provider that keeps no key, and with a mail server, the unclear send is not tried again, and a run with the same
//! key is held back for a person to look. An address that bounced is left out of a send, and a send to it alone
//! sends nothing.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openduct_expr::Value;
use openduct_flow::sending::events::add;
use openduct_flow::sending::{MemorySends, Reason, Sends};
use openduct_flow::{Credential, Event, Live, Outcome, RunRecord, Secrets, StepRecord, Workflow, run};
use serde_json::{Value as Json, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// What the provider took: each message it delivered, and each request.
#[derive(Default)]
struct Provider {
    /// Each delivered message's body, in order: the person's inbox.
    inbox: Vec<Json>,
    /// The key each message was taken under, and the id given it.
    keys: HashMap<String, String>,
    /// How many requests came.
    requests: usize,
}

type Shared = Arc<Mutex<Provider>>;

/// A provider of the test's own: `/keyed` keeps the key each message comes with and answers one seen before with the
/// id it gave, delivering it no more; `/plain` keeps none. The first request of each is delivered and never answered.
async fn provider() -> (String, Shared) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = format!("http://{}", listener.local_addr().unwrap());
    let shared: Shared = Arc::default();
    let serving = Arc::clone(&shared);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, Arc::clone(&serving)));
        }
    });
    (at, shared)
}

async fn serve(mut stream: tokio::net::TcpStream, shared: Shared) {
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
    let path = head
        .lines()
        .next()
        .unwrap_or_default()
        .split(' ')
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    let header = |name: &str| {
        head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
        })
    };
    let length: usize = header("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
    let mut body = seen[end..].to_vec();
    while body.len() < length {
        match stream.read(&mut buf).await {
            Ok(0) | Err(_) => return,
            Ok(n) => body.extend_from_slice(&buf[..n]),
        }
    }
    let message: Json = serde_json::from_slice(&body).unwrap_or(Json::Null);
    let (id, first) = {
        let mut p = shared.lock().unwrap();
        p.requests += 1;
        let key = header("idempotency-key").filter(|_| path == "/keyed");
        match key.as_ref().and_then(|k| p.keys.get(k).cloned()) {
            Some(id) => (id, false),
            None => {
                p.inbox.push(message);
                let id = format!("m-{}", p.inbox.len());
                if let Some(key) = key {
                    p.keys.insert(key, id.clone());
                }
                (id, p.requests == 1)
            }
        }
    };
    if first {
        // Taken, and never answered: the sender cannot tell whether it arrived.
        tokio::time::sleep(Duration::from_secs(5)).await;
        return;
    }
    let said = json!({ "id": id }).to_string();
    let answer = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{said}",
        said.len()
    );
    let _ = stream.write_all(answer.as_bytes()).await;
}

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

/// An app on the test's provider, under an id of its own: the apps are one list for every test here.
fn app(at: &str, id: &str) {
    let text = r#"
format: 2
app: ID
name: Mail stand-in
hosts: [127.0.0.1]
base_url: "AT"
sign_in:
  - id: ID
    label: A key
    fields: [{ name: key, label: The key, secret: true }]
    headers: { Authorization: "Bearer {{ credential.key }}" }
idempotency_key: { header: Idempotency-Key, docs: 'https://docs.mail.example/keys', actions: [send_keyed] }
actions:
  send_keyed:
    label: Send, keyed
    write: true
    sends: email
    method: POST
    path: /keyed
    timeout: 1
    inputs:
      - { name: to, label: To, required: true, recipient: email }
      - { name: subject, label: Subject }
    send: { to: "{{ input.to }}", subject: "{{ input.subject }}" }
  send_plain:
    label: Send
    write: true
    sends: email
    method: POST
    path: /plain
    timeout: 1
    inputs:
      - { name: to, label: To, required: true, recipient: email }
      - { name: subject, label: Subject }
    send: { to: "{{ input.to }}", subject: "{{ input.subject }}" }
"#
    .replace("AT", at)
    .replace("ID", id);
    openduct_flow::app_files::add(&text, &format!("{id}.yaml")).unwrap();
}

fn live(kind: &str, sends: &Arc<MemorySends>) -> Live {
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept(BTreeMap::from([(
            "service".to_owned(),
            Credential {
                kind: kind.to_owned(),
                fields: [
                    ("key".to_owned(), "k-1".to_owned()),
                    ("host".to_owned(), "127.0.0.1".to_owned()),
                    ("port".to_owned(), SMTP_PORT.load(Ordering::SeqCst).to_string()),
                    ("security".to_owned(), "none".to_owned()),
                    ("from".to_owned(), "Shop <hello@shop.example>".to_owned()),
                ]
                .into(),
            },
        )]))))
        .with_sends(Arc::clone(sends) as Arc<dyn Sends>)
}

/// A verification code sent through the app's `action`, once for each user, tried 3 times.
fn verification(id: &str, action: &str) -> String {
    format!(
        "format: 2\nname: verify\nsteps:\n  - name: send\n    retry: {{ attempts: 3, wait: 10ms }}\n    {id}: {{ action: {action}, credential: service, to: '{{{{ value.to }}}}', subject: Your code, once: 'verify:{{{{ value.user }}}}' }}\n"
    )
}

async fn go(workflow: &str, value: Json, live: &Live) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(&value),
        details: Value::Null,
    };
    run(&workflow, &event, live).await
}

fn step<'a>(record: &'a RunRecord, name: &str) -> &'a StepRecord {
    record.steps.iter().find(|s| s.name == name).unwrap()
}

fn result(record: &RunRecord) -> Json {
    serde_json::from_str(&step(record, "send").result.to_json()).unwrap()
}

fn error(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

#[tokio::test]
async fn a_verification_tried_again_with_the_same_key_arrives_once_and_a_second_run_sends_nothing() {
    let (at, took) = provider().await;
    let id = "mail_keyed";
    app(&at, id);
    let sends = Arc::new(MemorySends::new("ws"));
    let live = live(id, &sends);
    let value = json!({ "to": "ann@example.com", "user": "u-1" });
    let record = go(&verification(id, "send_keyed"), value.clone(), &live).await;
    assert_eq!(record.outcome, Outcome::Done, "{:?}", step(&record, "send").error);
    assert_eq!(
        step(&record, "send").attempts,
        2,
        "its first try was never answered"
    );
    let p = took.lock().unwrap().requests;
    assert_eq!(p, 2);
    assert_eq!(took.lock().unwrap().inbox.len(), 1, "the person has one e-mail");
    assert_eq!(result(&record)["id"], "m-1");
    // The same user again, in another run: sent before, so not sent.
    let again = go(&verification(id, "send_keyed"), value, &live).await;
    assert_eq!(again.outcome, Outcome::Done);
    let said = result(&again);
    assert_eq!(said["sent"], false, "{said}");
    assert_eq!(said["already_sent"], true, "{said}");
    assert_eq!(said["message_id"], "m-1");
    assert_eq!(took.lock().unwrap().requests, 2, "the provider was not asked");
    assert_eq!(took.lock().unwrap().inbox.len(), 1);
}

#[tokio::test]
async fn an_unclear_send_with_no_key_kept_is_not_tried_again_and_a_run_with_its_key_waits_for_a_person() {
    let (at, took) = provider().await;
    let id = "mail_plain";
    app(&at, id);
    let sends = Arc::new(MemorySends::new("ws"));
    let live = live(id, &sends);
    let value = json!({ "to": "ann@example.com", "user": "u-2" });
    let record = go(&verification(id, "send_plain"), value.clone(), &live).await;
    let said = error(&record);
    assert_eq!(step(&record, "send").attempts, 1, "not tried again: {said}");
    assert!(
        step(&record, "send").failure.is_some_and(|f| f.may_send_twice),
        "{said}"
    );
    assert!(
        said.contains("check Mail stand-in's log for ann@example.com"),
        "{said}"
    );
    let again = go(&verification(id, "send_plain"), value, &live).await;
    let held = error(&again);
    assert!(held.contains("may have been sent"), "{held}");
    assert!(held.contains("sends it anyway"), "{held}");
    assert_eq!(step(&again, "send").attempts, 1);
    let p = took.lock().unwrap();
    assert_eq!((p.requests, p.inbox.len()), (1, 1), "the person has one e-mail");
}

#[tokio::test]
async fn an_address_that_bounced_is_left_out_and_a_send_to_it_alone_sends_nothing() {
    let (at, took) = provider().await;
    let id = "mail_listed";
    app(&at, id);
    let sends = Arc::new(MemorySends::new("ws"));
    add(
        sends.as_ref(),
        "Bo <BO@example.com>",
        Reason::HardBounce,
        "postmark",
    )
    .await
    .unwrap();
    let live = live(id, &sends);
    // Answered at once: the provider's first request is the one never answered.
    took.lock().unwrap().requests = 1;
    let workflow = |to: &str| {
        format!(
            "name: notice\nsteps:\n  - name: send\n    {id}: {{ action: send_plain, credential: service, to: '{to}', subject: Your order }}\n"
        )
    };
    let both = go(&workflow("ann@example.com, bo@example.com"), json!({}), &live).await;
    assert_eq!(both.outcome, Outcome::Done, "{:?}", step(&both, "send").error);
    assert_eq!(
        result(&both)["suppressed"],
        json!([{ "to": "bo@example.com", "reason": "hard_bounce" }])
    );
    assert_eq!(
        took.lock().unwrap().inbox,
        vec![json!({ "to": "ann@example.com", "subject": "Your order" })]
    );
    let alone = go(&workflow("bo@example.com"), json!({}), &live).await;
    assert_eq!(alone.outcome, Outcome::Done);
    assert_eq!(result(&alone)["sent"], false);
    assert_eq!(took.lock().unwrap().inbox.len(), 1, "nothing more sent");
    // A step may say a suppressed address fails it.
    let strict = format!(
        "name: notice\nsteps:\n  - name: send\n    {id}: {{ action: send_plain, credential: service, to: bo@example.com, subject: Hi, on_suppressed: fail }}\n"
    );
    let failed = go(&strict, json!({}), &live).await;
    assert!(error(&failed).contains("suppression list"), "{}", error(&failed));
}

/// The port of the mail server below, once it listens.
static SMTP_PORT: AtomicUsize = AtomicUsize::new(0);

/// A mail server that takes each message whole and closes without a word: the sender cannot tell whether it was
/// taken. Counts the messages it took.
fn mail_server() -> Arc<AtomicUsize> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    SMTP_PORT.store(
        usize::from(listener.local_addr().unwrap().port()),
        Ordering::SeqCst,
    );
    let took = Arc::new(AtomicUsize::new(0));
    let taking = Arc::clone(&took);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let mut out = stream.try_clone().unwrap();
            let mut lines = BufReader::new(stream);
            let _ = out.write_all(b"220 stand-in ESMTP\r\n");
            let mut line = String::new();
            loop {
                line.clear();
                if lines.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                let command = line.trim_end().to_ascii_uppercase();
                if command == "DATA" {
                    let _ = out.write_all(b"354 go on\r\n");
                    loop {
                        line.clear();
                        if lines.read_line(&mut line).unwrap_or(0) == 0 || line == ".\r\n" {
                            break;
                        }
                    }
                    taking.fetch_add(1, Ordering::SeqCst);
                    break; // closed, no answer
                }
                let answer: &[u8] = if command.starts_with("EHLO") || command.starts_with("HELO") {
                    b"250-stand-in\r\n250 8BITMIME\r\n"
                } else if command == "QUIT" {
                    b"221 bye\r\n"
                } else {
                    b"250 ok\r\n"
                };
                let _ = out.write_all(answer);
            }
        }
    });
    took
}

#[tokio::test]
async fn a_mail_server_that_closes_after_the_message_is_not_sent_it_again() {
    let took = mail_server();
    let sends = Arc::new(MemorySends::new("ws"));
    let live = live("smtp", &sends);
    let workflow = "format: 2\nname: verify\nsteps:\n  - name: send\n    retry: { attempts: 3, wait: 10ms }\n    email: { credential: service, to: '{{ value.to }}', subject: Your code, text: '123456', once: 'verify:{{ value.user }}' }\n";
    let value = json!({ "to": "ann@example.com", "user": "u-3" });
    let record = go(workflow, value.clone(), &live).await;
    let said = error(&record);
    assert_eq!(step(&record, "send").attempts, 1, "not tried again: {said}");
    assert!(said.contains("did not confirm"), "{said}");
    let again = go(workflow, value, &live).await;
    assert!(error(&again).contains("may have been sent"), "{}", error(&again));
    assert_eq!(took.load(Ordering::SeqCst), 1, "the person has one e-mail");
}

#[tokio::test]
async fn an_email_step_via_a_provider_is_its_apps_send_and_a_test_run_sends_nothing() {
    let workflow = Workflow::parse(
        "format: 2\nname: receipt\nsteps:\n  - name: send\n    email: { credential: postmark, via: postmark, from: receipts@harbourworks.example, to: ana@customer.example, subject: Your receipt, text: Thanks, stream: outbound, tags: { order: A-1042 }, once: 'receipt:A-1042' }\n",
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::Null,
        details: Value::Null,
    };
    let tested = run(&workflow, &event, &openduct_flow::DryRun::default()).await;
    assert_eq!(tested.outcome, Outcome::Done, "{}", tested.to_json());
    let shown = result(&tested);
    assert_eq!(shown["provider"], "postmark", "{shown}");
    assert_eq!(shown["sent"], true);
    // Postmark's recorded answer, as a test run gives it.
    assert_eq!(shown["message_id"], "0a129aee-e1cd-480d-b08d-4f48548ff48d");
    // A provider that takes no stream is refused when the workflow is read.
    let wrong = Workflow::parse(
        "name: receipt\nsteps:\n  - name: send\n    email: { credential: r, via: resend, from: a@b.example, to: c@d.example, subject: S, text: T, stream: outbound }\n",
    );
    assert!(wrong.unwrap_err().contains("no streams"));
}

#[test]
fn the_email_pages_workflows_are_read_as_they_are_written() {
    let page = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/studio/email-and-messengers.md"
    ))
    .unwrap();
    let mut read = 0;
    for block in page.split("```yaml\n").skip(1) {
        let written = block.split("```").next().unwrap();
        if written.starts_with("format:") {
            Workflow::parse(written).unwrap_or_else(|e| panic!("{e}\n{written}"));
            read += 1;
        }
    }
    assert_eq!(read, 2, "the e-mail page's whole workflows");
}

#[tokio::test]
async fn a_bounce_from_a_providers_trigger_keeps_the_address_off_the_next_send() {
    let (at, took) = provider().await;
    let id = "mail_events";
    app(&at, id);
    let sends = Arc::new(MemorySends::new("ws"));
    let live = live(id, &sends);
    took.lock().unwrap().requests = 1;
    let listing =
        "format: 2\nname: listed\nsteps:\n  - name: listed\n    suppression: { event: '{{ value }}' }\n";
    let bounce = json!({ "event": "bounced", "to": ["Cy <cy@example.com>"], "message_id": "m-9", "provider": "resend",
                         "reason": "Permanent", "at": "2026-12-14T10:00:00Z" });
    let listed = go(listing, bounce, &live).await;
    assert_eq!(listed.outcome, Outcome::Done, "{}", listed.to_json());
    let said: Json = serde_json::from_str(&step(&listed, "listed").result.to_json()).unwrap();
    assert_eq!(said["addresses"][0]["reason"], "hard_bounce", "{said}");
    let send = format!(
        "name: notice\nsteps:\n  - name: send\n    {id}: {{ action: send_plain, credential: service, to: cy@example.com, subject: Hi }}\n"
    );
    let record = go(&send, json!({}), &live).await;
    assert_eq!(result(&record)["sent"], false, "{}", record.to_json());
    assert!(took.lock().unwrap().inbox.is_empty());
}

const BOUNCES: &str = "operations-email-bounces-and-complaints-kept-off-the-list.yaml";

/// The template as written, its CRM set to none and its digest's send left out: run on tables kept in memory, it
/// reaches no service.
fn bounces_template() -> Workflow {
    let path = format!("{}/../../templates/{BOUNCES}", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap();
    let text = text.replace(r#"crm: '{{ "hubspot" }}'"#, r#"crm: '{{ "none" }}'"#);
    let digest = text.find("            - name: digest\n").unwrap();
    let tidied = text.find("            # Events older than").unwrap();
    let text = format!("{}{}", &text[..digest], &text[tidied..]);
    Workflow::parse(&text).unwrap_or_else(|e| panic!("{e}"))
}

#[tokio::test]
async fn the_bounces_template_keeps_the_list_and_its_digest_warns_above_the_limits() {
    use openduct_flow::tables::{Column, ColumnType, MemoryTables, Tables};
    let tables = Arc::new(MemoryTables::new());
    let column = |name: &str, kind| Column {
        name: name.to_owned(),
        kind,
    };
    tables
        .create(
            "email_events",
            vec![
                column("stream", ColumnType::Text),
                column("event", ColumnType::Text),
                column("at", ColumnType::DateTime),
            ],
        )
        .unwrap();
    let sends = Arc::new(MemorySends::new("ws"));
    let live = Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_outbound_blocked("a test reaches no service")
        .with_tables(Arc::clone(&tables) as Arc<dyn Tables>)
        .with_sends(Arc::clone(&sends) as Arc<dyn Sends>);
    let workflow = bounces_template();
    let on = |value: Json, name: &str| {
        let details = json!({ "trigger": if name == "weekly" { "schedule" } else { "app" }, "name": name });
        let workflow = &workflow;
        let live = &live;
        async move {
            let event = Event {
                value: Value::from_json(&value),
                details: Value::from_json(&details),
            };
            run(workflow, &event, live).await
        }
    };
    let event = |event: &str, to: &str| {
        json!({ "event": event, "to": to, "message_id": "m", "provider": "postmark", "stream": "outbound",
                "reason": "", "at": "2026-12-14T10:00:00Z" })
    };
    for (kind, to) in [
        ("delivered", "ann@example.com"),
        ("delivered", "cy@example.com"),
        ("delivered", "dee@example.com"),
        ("bounced", "bo@example.com"),
    ] {
        // With no CRM, the run stops where the contact would be marked.
        let record = on(event(kind, to), "events").await;
        assert!(
            matches!(record.outcome, Outcome::Skipped { .. }),
            "{}",
            record.to_json()
        );
        assert_eq!(step(&record, "counted").error, None);
    }
    let bo = openduct_flow::sending::address_digest(&sends.salt(), "bo@example.com");
    let listed = sends.listed(std::slice::from_ref(&bo)).await.unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].reason, Some(Reason::HardBounce));
    let digest = on(json!({ "scheduled_at": "2026-12-14T07:00:00Z" }), "weekly").await;
    assert_eq!(digest.outcome, Outcome::Done, "{}", digest.to_json());
    let shown = digest.to_json().to_string();
    assert!(
        shown.contains("outbound: 3 delivered, 1 bounced (25%), 0 complaints (0%) - ABOVE THE LIMIT"),
        "{shown}"
    );
}
