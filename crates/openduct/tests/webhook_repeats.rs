// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook that treats repeats as one (`idempotency:`), in `openduct start`: a repeat of a call - by its key - gets
//! the first call's answer and starts no run; while the first still runs it is told to try again; the same key from a
//! header with another body is refused, while a key from the body names the event; two calls with one key at once
//! start one run; a call with no key is refused or runs, as set; a caller who is not signed in takes no key; a failed
//! run's repeat gets its failure again, or runs it again, as set; a key is forgotten after its time; and an
//! installation that keeps no values refuses the setting.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use studio::{Answer, JSON, call, http, owner, start, start_with, stop, until};

const TOKEN: &str = "orders-token-0123456789";

/// A workflow started by a webhook with these settings and steps, turned on: its id and its webhook's address.
fn made(studio: &str, signed: &[String], name: &str, webhook: &Value, steps: &Value) -> (String, String) {
    let definition = json!({ "name": name, "trigger": { "webhook": webhook }, "steps": steps });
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
    (id, made.body["hook"].as_str().unwrap().to_owned())
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

fn header<'a>(answer: &'a Answer, name: &str) -> Option<&'a str> {
    answer.headers.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

/// A call to `hook` with the token, `key` as its Idempotency-Key (none when empty) and `body`.
fn send(studio: &str, hook: &str, key: &str, body: &Value) -> Answer {
    let token = format!("x-openduct-token: {TOKEN}");
    let key = format!("idempotency-key: {key}");
    let mut headers = vec![JSON, token.as_str()];
    if !key.ends_with(": ") {
        headers.push(key.as_str());
    }
    http(studio, "POST", hook, &headers, Some(&body.to_string()))
}

fn by_header() -> Value {
    json!({ "key": "{{ trigger.headers[\"idempotency-key\"] }}" })
}

/// A wait, then an answer of its own: 201, the order's number in a header and the body.
fn answering() -> Value {
    json!([
        { "name": "slow", "wait": "2s" },
        { "name": "reply", "respond": { "status": 201, "headers": { "x-order": "{{ value.order }}" },
                                        "body": { "order": "{{ value.order }}", "at": "{{ trigger.at }}" } } }
    ])
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_repeat_is_answered_as_the_first_call_was_and_starts_no_run() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (id, hook) = made(
        &studio,
        &signed,
        "Orders",
        &json!({ "token": TOKEN, "idempotency": by_header() }),
        &answering(),
    );

    // A caller not signed in is refused before its key is looked at: it takes no key.
    let unsigned = http(
        &studio,
        "POST",
        &hook,
        &[JSON, "x-openduct-token: wrong", "idempotency-key: k-1"],
        Some(r#"{"order": 1}"#),
    );
    assert_eq!(unsigned.status, 401, "{}", unsigned.body);

    // The first call runs; a repeat while it runs is told to try again once it is due.
    let first = {
        let (studio, hook) = (studio.clone(), hook.clone());
        std::thread::spawn(move || send(&studio, &hook, "k-1", &json!({ "order": 1 })))
    };
    std::thread::sleep(Duration::from_millis(900));
    let during = send(&studio, &hook, "k-1", &json!({ "order": 1 }));
    assert_eq!(during.status, 409, "{}", during.body);
    let wait: u64 = header(&during, "retry-after").unwrap().parse().unwrap();
    assert!((1..=40).contains(&wait), "{}", during.headers);
    let first = first.join().unwrap();
    assert_eq!(first.status, 201, "{}", first.body);
    assert_eq!(first.body["order"], json!(1));
    assert_eq!(header(&first, "x-order"), Some("1"));
    assert_eq!(header(&first, "x-openduct-repeat-of"), None);

    // A repeat after it was answered: the same answer, said to be a repeat, and no run.
    let again = send(&studio, &hook, "k-1", &json!({ "order": 1 }));
    assert_eq!(again.status, 201, "{}", again.body);
    assert_eq!(again.body, first.body, "the first answer, not a new one");
    assert_eq!(header(&again, "x-order"), Some("1"));
    let run = header(&again, "x-openduct-repeat-of").unwrap().to_owned();
    // The same key with another body: refused.
    let other = send(&studio, &hook, "k-1", &json!({ "order": 2 }));
    assert_eq!(other.status, 422, "{}", other.body);

    // Two at once - eight - with one key: one run.
    let at_once: Vec<_> = (0..8)
        .map(|_| {
            let (studio, hook) = (studio.clone(), hook.clone());
            std::thread::spawn(move || send(&studio, &hook, "k-2", &json!({ "order": 2 })))
        })
        .collect();
    let answers: Vec<Answer> = at_once.into_iter().map(|t| t.join().unwrap()).collect();
    let ran: Vec<&Answer> = answers
        .iter()
        .filter(|a| a.status == 201 && header(a, "x-openduct-repeat-of").is_none())
        .collect();
    assert_eq!(
        ran.len(),
        1,
        "{:?}",
        answers.iter().map(|a| a.status).collect::<Vec<_>>()
    );
    assert!(
        answers.iter().all(|a| a.status == 201 || a.status == 409),
        "{:?}",
        answers.iter().map(|a| a.status).collect::<Vec<_>>()
    );
    let later = send(&studio, &hook, "k-2", &json!({ "order": 2 }));
    assert_eq!((later.status, &later.body), (201, &ran[0].body));

    // A call with no key: refused, as the setting says by default.
    let none = send(&studio, &hook, "", &json!({ "order": 3 }));
    assert_eq!(none.status, 400, "{}", none.body);
    assert!(none.body.to_string().contains("idempotency-key"), "{}", none.body);

    // Two runs in all, each with its key in its record.
    until(30, "the runs kept", || {
        runs(&studio, &signed, &id)
            .iter()
            .filter(|r| r["status"] == "done")
            .count()
            == 2
    });
    std::thread::sleep(Duration::from_millis(500));
    let all = runs(&studio, &signed, &id);
    assert_eq!(all.len(), 2, "{all:?}");
    let mut keys: Vec<&str> = all
        .iter()
        .map(|r| r["trigger"]["idempotency_key"].as_str().unwrap())
        .collect();
    keys.sort_unstable();
    assert_eq!(keys, ["k-1", "k-2"]);
    assert!(all.iter().any(|r| r["run"] == run.as_str()), "{run}: {all:?}");

    // What the trigger's window shows.
    let shown = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/hook"),
        None,
    );
    assert_eq!(shown.status, 200, "{}", shown.body);
    let repeats = &shown.body["repeats"];
    assert_eq!(
        (
            repeats["other_call"].clone(),
            repeats["without_key"].clone(),
            repeats["keys"].clone()
        ),
        (json!(1), json!(1), json!(2)),
        "{repeats}"
    );
    assert!(repeats["answered_again"].as_u64().unwrap() >= 2, "{repeats}");
    assert!(repeats["in_flight"].as_u64().unwrap() >= 1, "{repeats}");

    // With `required: false`, a call with no key runs as any call; one with a key is still taken once.
    let (loose, loose_hook) = made(
        &studio,
        &signed,
        "Loose",
        &json!({ "token": TOKEN, "idempotency": { "key": "{{ value.id }}", "required": false } }),
        &json!([{ "name": "seen", "set": { "id": "{{ value.id }}" } }]),
    );
    let no_key = send(&studio, &loose_hook, "", &json!({ "note": "no id" }));
    assert_eq!(no_key.status, 202, "{}", no_key.body);
    let keyed = send(&studio, &loose_hook, "", &json!({ "id": "evt_1" }));
    assert_eq!(keyed.status, 202, "{}", keyed.body);
    let repeat = send(&studio, &loose_hook, "", &json!({ "id": "evt_1" }));
    assert_eq!((repeat.status, &repeat.body), (202, &keyed.body));
    assert_eq!(
        header(&repeat, "x-openduct-repeat-of"),
        keyed.body["run"].as_str()
    );
    // A key read from the body is the sender's own id for the event: its resend is the event, even with something
    // else in it changed.
    let resent = send(
        &studio,
        &loose_hook,
        "",
        &json!({ "id": "evt_1", "deliveries_left": 2 }),
    );
    assert_eq!((resent.status, &resent.body), (202, &keyed.body));
    until(30, "two runs of the loose webhook", || {
        runs(&studio, &signed, &loose).len() == 2
    });
    stop(running);
}

/// A service that is down (503) until it is told it is up, counting the requests each path was sent.
fn service() -> (u16, Arc<AtomicBool>, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (up, seen) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
    let (is_up, kept) = (Arc::clone(&up), Arc::clone(&seen));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut got = Vec::new();
            let mut buf = [0u8; 8192];
            while let Ok(n) = stream.read(&mut buf) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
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
                        break;
                    }
                }
            }
            let text = String::from_utf8_lossy(&got).into_owned();
            let path = text.split(' ').nth(1).unwrap_or_default().to_owned();
            kept.lock().unwrap().push(path);
            let answer: &[u8] = if is_up.load(Ordering::SeqCst) {
                b"HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 15\r\nconnection: close\r\n\r\n{\"booked\":true}"
            } else {
                b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            };
            let _ = stream.write_all(answer);
        }
    });
    (port, up, seen)
}

#[test]
fn a_repeat_of_a_failed_run_gets_its_failure_or_runs_it_again_as_set() {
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
    let (port, up, seen) = service();
    let steps = |path: &str| {
        json!([
            { "name": "book", "http": { "method": "POST", "url": format!("http://127.0.0.1:{port}/{path}"),
                                        "json": { "order": "{{ value.order }}" } } },
            { "name": "reply", "respond": { "status": 201, "body": { "order": "{{ value.order }}" } } }
        ])
    };
    let (answer, answer_hook) = made(
        &studio,
        &signed,
        "Answer",
        &json!({ "token": TOKEN, "idempotency": by_header() }),
        &steps("answer"),
    );
    let mut again_setting = by_header();
    again_setting["failed"] = json!("run_again");
    let (again, again_hook) = made(
        &studio,
        &signed,
        "Again",
        &json!({ "token": TOKEN, "idempotency": again_setting }),
        &steps("again"),
    );
    let body = json!({ "order": 7 });
    let sent = |path: &str| {
        seen.lock()
            .unwrap()
            .iter()
            .filter(|p| p.as_str() == format!("/{path}"))
            .count()
    };

    // The service is down: each first call fails, 500.
    let failed = send(&studio, &answer_hook, "f-1", &body);
    assert_eq!(failed.status, 500, "{}", failed.body);
    let failed_again = send(&studio, &again_hook, "f-1", &body);
    assert_eq!(failed_again.status, 500, "{}", failed_again.body);
    up.store(true, Ordering::SeqCst);

    // failed: answer (the default) - its repeat gets the same 500, the service up or not: nothing is sent twice.
    let repeat = send(&studio, &answer_hook, "f-1", &body);
    assert_eq!(repeat.status, 500, "{}", repeat.body);
    assert!(header(&repeat, "x-openduct-repeat-of").is_some());
    assert_eq!(sent("answer"), 1);

    // failed: run_again - the failed run runs again from the step it failed at, once; a repeat after it gets its
    // answer.
    let ran_again = send(&studio, &again_hook, "f-1", &body);
    assert_eq!(ran_again.status, 201, "{}", ran_again.body);
    assert_eq!(header(&ran_again, "x-openduct-repeat-of"), None);
    let after = send(&studio, &again_hook, "f-1", &body);
    assert_eq!((after.status, &after.body), (201, &ran_again.body));
    assert!(header(&after, "x-openduct-repeat-of").is_some());
    assert_eq!(sent("again"), 2, "once failed, once run again");

    until(30, "the runs kept", || {
        runs(&studio, &signed, &again).len() == 2 && runs(&studio, &signed, &answer).len() == 1
    });
    std::thread::sleep(Duration::from_millis(500));
    let mut statuses: Vec<String> = runs(&studio, &signed, &again)
        .iter()
        .map(|r| r["status"].as_str().unwrap().to_owned())
        .collect();
    statuses.sort_unstable();
    assert_eq!(statuses, ["done", "failed"]);
    assert_eq!(runs(&studio, &signed, &answer).len(), 1);
    let shown = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{again}/hook"),
        None,
    );
    assert_eq!(shown.body["repeats"]["ran_again"], 1, "{}", shown.body);
    stop(running);
}

#[test]
fn a_key_is_forgotten_after_its_time() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let mut setting = by_header();
    setting["keep"] = json!("1m");
    let (id, hook) = made(
        &studio,
        &signed,
        "Minute",
        &json!({ "token": TOKEN, "idempotency": setting }),
        &json!([{ "name": "seen", "set": { "order": "{{ value.order }}" } }]),
    );
    let body = json!({ "order": 1 });
    let first = send(&studio, &hook, "e-1", &body);
    assert_eq!(first.status, 202, "{}", first.body);
    let repeat = send(&studio, &hook, "e-1", &body);
    assert_eq!((repeat.status, &repeat.body), (202, &first.body));
    std::thread::sleep(Duration::from_secs(61));
    let later = send(&studio, &hook, "e-1", &body);
    assert_eq!(later.status, 202, "{}", later.body);
    assert_ne!(later.body["run"], first.body["run"], "a new run");
    assert_eq!(header(&later, "x-openduct-repeat-of"), None);
    until(30, "two runs", || runs(&studio, &signed, &id).len() == 2);
    stop(running);
}

#[test]
fn an_installation_that_keeps_no_values_refuses_the_setting() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[("OPENDUCT_KEEP_VALUES", "none")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let definition = json!({ "name": "Kept", "trigger": { "webhook": { "idempotency": by_header() } },
                             "steps": [{ "name": "seen", "set": { "a": "1" } }] });
    let refused = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert!(
        refused
            .body
            .to_string()
            .contains("needs Keep run data and tables"),
        "{}",
        refused.body
    );
    stop(running);
}
