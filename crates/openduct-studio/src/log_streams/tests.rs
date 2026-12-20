// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Log streaming: what each destination is sent (a signed webhook, a syslog message framed by its length, a
//! Sentry envelope), what a destination may be, tries again and what is given up, and the bounded queue.

use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::deliver::{Dsn, body_of, envelope, signature, syslog_line};
use super::*;
use crate::secret_stores::tests::{Asked, stand_in};

fn asked(body: Value) -> Result<(Destination, Option<String>), String> {
    checked(&body, None)
}

#[test]
fn a_destination_is_what_it_can_be_and_nothing_else() {
    let ok = asked(
        json!({ "name": "SIEM", "kind": "webhook", "address": "https://siem.example.com/in", "events": ["audit", "runs"] }),
    );
    assert_eq!(ok.unwrap().0.events, [Events::Audit, Events::Runs]);
    for (body, why) in [
        (
            json!({ "name": "", "kind": "webhook", "address": "https://siem.example.com" }),
            "name",
        ),
        (
            json!({ "name": "x".repeat(61), "kind": "webhook", "address": "https://siem.example.com" }),
            "name",
        ),
        (
            json!({ "name": "a", "kind": "email", "address": "https://siem.example.com" }),
            "kind",
        ),
        (
            json!({ "name": "a", "kind": "webhook", "address": "https://siem.example.com", "events": [] }),
            "events",
        ),
        (
            json!({ "name": "a", "kind": "webhook", "address": "https://siem.example.com", "events": ["all"] }),
            "events",
        ),
        (
            json!({ "name": "a", "kind": "webhook", "address": "http://siem.example.com" }),
            "address",
        ),
        (
            json!({ "name": "a", "kind": "webhook", "address": "file:///etc/passwd" }),
            "address",
        ),
        (
            json!({ "name": "a", "kind": "syslog", "address": "logs.example.com; rm", "port": 6514 }),
            "address",
        ),
        (
            json!({ "name": "a", "kind": "syslog", "address": "logs.example.com", "port": 0 }),
            "port",
        ),
        (
            json!({ "name": "a", "kind": "syslog", "address": "logs.example.com", "port": 70000 }),
            "port",
        ),
        (
            json!({ "name": "a", "kind": "syslog", "address": "logs.example.com", "port": 6514, "ca": "not a certificate" }),
            "ca",
        ),
        (
            json!({ "name": "a", "kind": "syslog", "address": "logs.example.com", "port": 6514, "ca": "x".repeat(70_000) }),
            "ca",
        ),
        (
            json!({ "name": "a", "kind": "sentry", "secret": "https://o0.ingest.sentry.io/42" }),
            "DSN",
        ),
        (
            json!({ "name": "a", "kind": "webhook", "address": "https://siem.example.com", "secret": "s".repeat(1025) }),
            "secret",
        ),
    ] {
        let refused = asked(body.clone()).unwrap_err();
        assert!(refused.contains(why), "{body}: {refused}");
    }
    let syslog = asked(json!({ "name": "a", "kind": "syslog", "address": "logs.example.com", "port": 6514 }))
        .unwrap()
        .0;
    assert!(syslog.tls, "TLS unless plain TCP is asked for");
}

#[test]
fn a_dsn_says_where_envelopes_go_and_with_which_key() {
    let dsn = Dsn::parse("https://0123456789abcdef0123456789abcdef@o12.ingest.sentry.io/4504").unwrap();
    assert_eq!(dsn.envelope, "https://o12.ingest.sentry.io/api/4504/envelope/");
    assert_eq!(dsn.key, "0123456789abcdef0123456789abcdef");
    let own =
        Dsn::parse("https://0123456789abcdef0123456789abcdef@sentry.example.com:9000/errors/7").unwrap();
    assert_eq!(
        own.envelope,
        "https://sentry.example.com:9000/errors/api/7/envelope/"
    );
    for bad in [
        "https://o12.ingest.sentry.io/4504",
        "https://not-hex-not-hex-not-hex-xx@o12.ingest.sentry.io/4504",
        "https://0123456789abcdef0123456789abcdef@o12.ingest.sentry.io/",
        "https://0123456789abcdef0123456789abcdef@o12.ingest.sentry.io/abc",
        "http://0123456789abcdef0123456789abcdef@sentry.example.com/1",
        "https://0123456789abcdef0123456789abcdef@o12.ingest.sentry.io/1?x=1",
    ] {
        assert!(Dsn::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn syslog_says_how_bad_each_event_is_in_rfc_5424() {
    let at = "2026-12-04T10:00:00.000Z";
    let audit = json!({ "type": "audit", "entry": { "action": "workflow.added", "done": true } });
    let line = syslog_line(&audit, "studio one/127.0.0.1:8080", &audit.to_string(), at);
    assert_eq!(
        line,
        format!("<134>1 {at} studioone/127.0.0.1:8080 openduct - audit - {audit}")
    );
    let refused = json!({ "type": "audit", "entry": { "done": false } });
    assert!(syslog_line(&refused, "n", "{}", at).starts_with("<133>1 "));
    let failed = json!({ "type": "run", "run": { "status": "failed" } });
    assert!(syslog_line(&failed, "", "{}", at).starts_with(&format!("<131>1 {at} - openduct - run - ")));
    let odd = json!({ "type": "anything\n<script>" });
    assert!(syslog_line(&odd, "n", "{}", at).contains(" openduct - event - "));
}

#[test]
fn a_webhook_signature_is_hmac_sha256_of_the_time_and_the_body() {
    let s = signature("whsec-made-up", "1764842400", r#"{"type":"audit"}"#);
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"whsec-made-up");
    let expected = ring::hmac::sign(&key, br#"1764842400.{"type":"audit"}"#);
    let hex: String = expected.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(s, hex);
    assert_ne!(
        s,
        signature("whsec-made-up", "1764842401", r#"{"type":"audit"}"#),
        "the time is signed too"
    );
}

#[test]
fn a_sentry_envelope_is_its_header_the_items_and_says_what_failed() {
    let failed = json!({ "type": "run", "node": "n1", "run": {
        "workflow": { "id": "w1", "name": "Orders" }, "status": "failed", "step": "charge", "error": "card declined"
    }});
    let sent = envelope(
        &failed,
        "n1",
        "0123456789abcdef0123456789abcdef",
        "2026-12-04T10:00:00.000Z",
    );
    let lines: Vec<&str> = sent.lines().collect();
    assert_eq!(lines.len(), 3);
    let head: Value = serde_json::from_str(lines[0]).unwrap();
    assert_eq!(head["event_id"], "0123456789abcdef0123456789abcdef");
    let item: Value = serde_json::from_str(lines[1]).unwrap();
    assert_eq!(item["length"].as_u64().unwrap() as usize, lines[2].len());
    let payload: Value = serde_json::from_str(lines[2]).unwrap();
    assert_eq!(payload["level"], "error");
    assert_eq!(
        payload["message"]["formatted"],
        "Orders failed at charge: card declined"
    );
}

#[test]
fn an_event_too_large_is_cut_to_what_it_was() {
    let huge = json!({ "type": "run", "node": "n", "run": { "error": "x".repeat(MOST_EVENT) } });
    let body: Value = serde_json::from_str(&body_of(&huge)).unwrap();
    assert_eq!(body["type"], "run");
    assert!(body["cut short"].as_str().unwrap().contains("more than"));
}

fn webhook_at(address: &str, secret: Option<&str>) -> Sender {
    let d = asked(json!({ "name": "w", "kind": "webhook", "address": address }))
        .unwrap()
        .0;
    Sender::new(&d, secret.map(str::to_owned), "n1")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_event_is_tried_again_then_given_up_and_counted() {
    let tries = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&tries);
    let (base, seen) = stand_in(Arc::new(move |_: &Asked| {
        let n = counted.fetch_add(1, Ordering::SeqCst);
        if n < 2 {
            (500, "{}".to_owned())
        } else {
            (200, "{}".to_owned())
        }
    }));
    let stats = Arc::new(Stats::default());
    let (queue, waiting) = mpsc::channel(4);
    let running = tokio::spawn(work(
        webhook_at(&base, Some("whsec-made-up")),
        waiting,
        Arc::clone(&stats),
    ));
    queue.send(json!({ "type": "audit", "entry": {} })).await.unwrap();
    drop(queue);
    running.await.unwrap();
    assert_eq!(
        (
            stats.sent.load(Ordering::SeqCst),
            stats.failed.load(Ordering::SeqCst)
        ),
        (1, 0)
    );
    let sent = seen.lock().unwrap().clone();
    assert_eq!(sent.len(), 3, "two refusals, then sent");
    let last = sent.last().unwrap();
    let expected = signature("whsec-made-up", &last.headers["x-openduct-timestamp"], &last.body);
    assert_eq!(last.headers["x-openduct-signature"], format!("sha256={expected}"));
    assert_eq!(last.headers["x-openduct-event"], "audit");

    let (down, _) = stand_in(Arc::new(|_: &Asked| (503, "{}".to_owned())));
    let stats = Arc::new(Stats::default());
    let (queue, waiting) = mpsc::channel(4);
    let running = tokio::spawn(work(webhook_at(&down, None), waiting, Arc::clone(&stats)));
    queue.send(json!({ "type": "audit" })).await.unwrap();
    drop(queue);
    running.await.unwrap();
    assert_eq!(stats.failed.load(Ordering::SeqCst), 1);
    assert_eq!(
        stats.last_error.lock().unwrap().as_deref(),
        Some("the webhook answered 503")
    );
}

#[test]
fn a_full_queue_drops_and_counts_and_a_destination_takes_only_what_it_asked_for() {
    let streams = Streams::new("n1");
    let failed_only = asked(json!({ "name": "s", "kind": "webhook", "address": "https://s.example.com", "events": ["failed_runs"] })).unwrap().0;
    let (queue, _held) = mpsc::channel(2);
    let id = failed_only.id.clone();
    *streams.workers.write().unwrap() = vec![Worker {
        destination: failed_only,
        queue,
    }];
    streams.send(Events::Runs, false, &json!({ "type": "run" }));
    streams.send(Events::Audit, false, &json!({ "type": "audit" }));
    assert_eq!(
        streams.stats_of(&id).dropped.load(Ordering::SeqCst),
        0,
        "not asked for: not queued"
    );
    for _ in 0..5 {
        streams.send(Events::Runs, true, &json!({ "type": "run" }));
    }
    assert_eq!(
        streams.stats_of(&id).dropped.load(Ordering::SeqCst),
        3,
        "two queued, three dropped"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn syslog_frames_each_message_by_its_length_on_one_connection() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let reading = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut messages = Vec::new();
        for _ in 0..2 {
            let mut length = Vec::new();
            reader.read_until(b' ', &mut length).unwrap();
            let n: usize = String::from_utf8_lossy(&length).trim().parse().unwrap();
            let mut message = vec![0; n];
            reader.read_exact(&mut message).unwrap();
            messages.push(String::from_utf8(message).unwrap());
        }
        messages
    });
    let d =
        asked(json!({ "name": "s", "kind": "syslog", "address": "127.0.0.1", "port": port, "tls": false }))
            .unwrap()
            .0;
    let mut sender = Sender::new(&d, None, "n1");
    sender
        .deliver(&json!({ "type": "audit", "entry": { "done": true } }))
        .await
        .unwrap();
    sender
        .deliver(&json!({ "type": "run", "run": { "status": "failed" } }))
        .await
        .unwrap();
    let messages = reading.join().unwrap();
    assert!(
        messages[0].starts_with("<134>1 ") && messages[0].contains(" openduct - audit - "),
        "{}",
        messages[0]
    );
    assert!(messages[1].starts_with("<131>1 "), "{}", messages[1]);
    let closed =
        asked(json!({ "name": "s", "kind": "syslog", "address": "127.0.0.1", "port": 1, "tls": false }))
            .unwrap()
            .0;
    assert!(
        Sender::new(&closed, None, "n1")
            .deliver(&json!({ "type": "audit" }))
            .await
            .unwrap_err()
            .contains("cannot connect")
    );
}
