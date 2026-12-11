// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A test and a preview on the newest item an app trigger finds (`"from": "newest"`), end to end against a stand-in
//! mail service on this machine: the trigger's list asked once, the newest mail read in full and shaped as a poll
//! shapes it, the run made on it - and nothing of it kept: not in the sample input, not in what the trigger's polls
//! have seen, not as a run in the history. A trigger that does not check an app, a list with nothing in it, and a
//! workflow that hides its runs' values are said in words.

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
use std::process::Command;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{OPENDUCT, call, owner, start_with, until};

/// A stand-in mail service: `GET /v1/mails` lists two mails, the newest first (none for the search `nothing`), and
/// `GET /v1/mails/{id}` reads one in full. Each request's line is kept.
fn mail_service(seen: Arc<Mutex<Vec<String>>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = [0u8; 8192];
            let n = stream.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..n]).into_owned();
            let line = head.lines().next().unwrap_or_default().to_owned();
            seen.lock().unwrap().push(line.clone());
            let path = line.split(' ').nth(1).unwrap_or_default();
            let (status, answer) = if path.starts_with("/v1/mails?") && path.contains("q=nothing") {
                (200, json!({ "mails": [] }))
            } else if path.starts_with("/v1/mails?") {
                (200, json!({ "mails": [{ "id": "m3" }, { "id": "m2" }] }))
            } else if let Some(id) = path.strip_prefix("/v1/mails/") {
                let subject = if id == "m3" { "Shipped" } else { "Ordered" };
                (
                    200,
                    json!({ "id": id, "subject": subject, "from": "shop@example.com", "text": "Your order" }),
                )
            } else {
                (404, json!({ "message": "not this" }))
            };
            let text = answer.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            );
        }
    });
    addr
}

const MAILER: &str = r#"app: mailer
name: Mailer
hosts: [127.0.0.1]
base_url: http://ADDRESS/v1
sign_in:
  - id: mailer
    label: An API key
    fields:
      - { name: api_key, label: The API key, secret: true }
    headers: { Authorization: "Bearer {{ credential.api_key }}" }
actions:
  find_mails:
    label: Find mails
    method: GET
    path: /mails
    inputs:
      - { name: q, label: Which mails }
    query: { q: "{{ input.q }}" }
    items: value.mails
  read_mail:
    label: Read a mail
    method: GET
    path: "/mails/{{ input.id }}"
    inputs:
      - { name: id, label: The mail's id, required: true }
triggers:
  new_mail:
    label: A new mail
    inputs:
      - { name: q, label: Which mails }
    poll:
      action: find_mails
      input: { q: "{{ input.q }}" }
      newest_first: true
      id: item.id
      each: { action: read_mail, input: { id: "{{ item.id }}" } }
      event: "{'id': item.id, 'subject': item.subject, 'from': item.from}"
"#;

/// A workflow started by the stand-in's new mail, searching `q`, whose one step reads the mail it is given.
fn by_mail(q: &str) -> Value {
    json!({
        "name": "Mail",
        "trigger": { "mailer": { "when": "new_mail", "credential": "mailbox", "q": q, "every": "1d" } },
        "sample": { "id": "made-up" },
        "steps": [{ "name": "read", "mailer": { "action": "read_mail", "credential": "mailbox", "id": "{{ id }}" } }],
    })
}

#[test]
fn a_test_and_a_preview_run_on_the_newest_mail_and_keep_nothing_of_it() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let at = mail_service(Arc::clone(&seen));
    let apps = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(apps.path().join("mailer")).unwrap();
    std::fs::write(
        apps.path().join("mailer/app.yaml"),
        MAILER.replace("ADDRESS", &at),
    )
    .unwrap();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
            "--apps-dir",
            apps.path().to_str().unwrap(),
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&json!({ "name": "mailbox", "kind": "mailer", "fields": { "api_key": "k1" } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": by_mail("in:inbox") }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    // Live, so its trigger's polls have a place for what they see; the first is not due before tomorrow.
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let polls_topic = format!("__openduct.flow.{id}.in");
    let polls_kept = || {
        Command::new(OPENDUCT)
            .args([
                "read",
                &polls_topic,
                "--partition",
                "0",
                "--format",
                "json",
                "--bootstrap",
            ])
            .arg(&running.broker)
            .output()
            .unwrap()
    };
    until(30, "the workflow's own topic to be made", || {
        polls_kept().status.success()
    });
    let try_it = |how: &str, body: Value| {
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/{how}"),
            Some(&body.to_string()),
        )
    };

    // A test: the list asked once and the newest mail read in full, then the run on it sends nothing - its step
    // only shows the request it would make for that mail.
    let tested = try_it("test", json!({ "from": "newest" }));
    assert_eq!(tested.status, 200, "{}", tested.body);
    assert_eq!(tested.body["run"]["status"], "done", "{}", tested.body);
    assert!(
        tested.body["run"].to_string().contains("/v1/mails/m3"),
        "{}",
        tested.body
    );
    assert_eq!(
        *seen.lock().unwrap(),
        ["GET /v1/mails?q=in%3Ainbox HTTP/1.1", "GET /v1/mails/m3 HTTP/1.1"]
    );

    // A preview of the editor's definition: the same mail, shaped by the trigger's event, and its step's read made
    // for real.
    let previewed = try_it(
        "preview",
        json!({ "from": "newest", "definition": by_mail("in:inbox") }),
    );
    assert_eq!(previewed.status, 200, "{}", previewed.body);
    assert_eq!(
        previewed.body["input"],
        json!({ "id": "m3", "subject": "Shipped", "from": "shop@example.com" })
    );
    assert_eq!(previewed.body["run"]["steps"][0]["result"]["subject"], "Shipped");
    assert_eq!(seen.lock().unwrap().len(), 5, "{:?}", seen.lock().unwrap());

    // Nothing of it kept: the sample is as it was, there is no run in the history, and the trigger's polls have
    // seen nothing.
    let kept = call(&studio, &signed, "GET", &format!("/api/workflows/{id}"), None);
    assert_eq!(kept.body["definition"]["sample"], json!({ "id": "made-up" }));
    let runs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/runs"),
        None,
    );
    assert_eq!(runs.body["runs"], json!([]), "{}", runs.body);
    let polls = polls_kept();
    assert!(polls.status.success());
    let polls = String::from_utf8_lossy(&polls.stdout);
    assert!(!polls.contains("poll/seen"), "{polls}");

    // A search that finds nothing, and a trigger that does not check an app: said in words, nothing run.
    for how in ["test", "preview"] {
        let none = try_it(how, json!({ "from": "newest", "definition": by_mail("nothing") }));
        assert_eq!(none.status, 404, "{}", none.body);
        assert_eq!(
            none.body["error"],
            "its trigger finds nothing there right now: once there is something, it runs on the newest"
        );
        let by_hand = json!({ "name": "Mail", "trigger": "manual", "steps": [] });
        let refused = try_it(how, json!({ "from": "newest", "definition": by_hand }));
        assert_eq!(refused.status, 422, "{}", refused.body);
        assert_eq!(
            refused.body["error"],
            "its trigger does not check an app for new items"
        );
    }
    // A workflow that hides its runs' values shows no real record's, the newest included: nothing is asked.
    let mut hidden = by_mail("in:inbox");
    hidden["hide_values"] = json!(true);
    let asked = seen.lock().unwrap().len();
    let refused = try_it("test", json!({ "from": "newest", "definition": hidden }));
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert!(
        refused.body["error"]
            .as_str()
            .unwrap()
            .contains("hides its runs' values"),
        "{}",
        refused.body
    );
    assert_eq!(seen.lock().unwrap().len(), asked);
}
