// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Preview and Run in the editor, end to end against a stand-in mail service on this machine: each on what the
//! trigger really gives when the request names nothing - the newest mail for a trigger that checks an app, nothing
//! for one started by hand, the last real record for any other - never a made-up record, even one the workflow
//! carries. Preview reads for real and makes no change; Run makes it. A draft is tried as well as a live one, and
//! neither keeps a run in the history.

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
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use studio::{call, owner, start_with, stop};

/// A stand-in mail service: `GET /v1/mails` lists two mails, the newest first; `GET /v1/mails/{id}` reads one;
/// `POST /v1/mails/{id}/file` files one. Each request's line is kept.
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
            let answer = if path.starts_with("/v1/mails?") {
                json!({ "mails": [{ "id": "m3" }, { "id": "m2" }] })
            } else if let Some(id) = path
                .strip_prefix("/v1/mails/")
                .and_then(|p| p.strip_suffix("/file"))
            {
                json!({ "filed": id })
            } else if let Some(id) = path.strip_prefix("/v1/mails/") {
                json!({ "id": id, "subject": if id == "m3" { "Shipped" } else { "Ordered" }, "from": "shop@example.com" })
            } else {
                json!({ "message": "not this" })
            };
            let text = answer.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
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
  file_mail:
    label: File a mail
    write: true
    method: POST
    path: "/mails/{{ input.id }}/file"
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
      event: "{'id': item.id, 'subject': item.subject}"
"#;

#[test]
#[allow(clippy::too_many_lines)]
fn preview_and_run_take_what_the_trigger_really_gives_and_only_run_makes_changes() {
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
    let add = |definition: Value| {
        let made = call(
            &studio,
            &signed,
            "POST",
            "/api/workflows",
            Some(&json!({ "definition": definition }).to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
        made.body["id"].as_str().unwrap().to_owned()
    };
    let try_it = |id: &str, how: &str, body: Value| {
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/{how}"),
            Some(&body.to_string()),
        )
    };
    // A draft started by new mail: it reads the mail and files it. It carries a made-up record, never run on.
    let mail = add(json!({
        "name": "File mail",
        "trigger": { "mailer": { "when": "new_mail", "credential": "mailbox", "q": "in:inbox", "every": "1d" } },
        "sample": { "id": "made-up", "subject": "Invented" },
        "steps": [
            { "name": "read", "mailer": { "action": "read_mail", "credential": "mailbox", "id": "{{ id }}" } },
            { "name": "file", "mailer": { "action": "file_mail", "credential": "mailbox", "id": "{{ id }}" } },
        ],
    }));

    // Preview: the newest mail, read for real; the filing shown, not made.
    let previewed = try_it(&mail, "preview", json!({}));
    assert_eq!(previewed.status, 200, "{}", previewed.body);
    assert_eq!(
        previewed.body["input"],
        json!({ "id": "m3", "subject": "Shipped" })
    );
    assert_eq!(previewed.body["run"]["status"], "done", "{}", previewed.body);
    assert_eq!(previewed.body["run"]["steps"][0]["result"]["subject"], "Shipped");
    // How the trigger gave it comes with it: the step window shows it beside the record.
    assert!(previewed.body["trigger"].is_object(), "{}", previewed.body);
    assert_ne!(
        previewed.body["trigger"]["trigger"], "given",
        "{}",
        previewed.body
    );
    let lines = seen.lock().unwrap().clone();
    assert!(
        lines.iter().any(|l| l.starts_with("GET /v1/mails/m3 ")),
        "{lines:?}"
    );
    assert!(
        !lines.iter().any(|l| l.starts_with("POST")),
        "a preview made a change: {lines:?}"
    );
    assert!(
        !previewed.body.to_string().contains("made-up"),
        "{}",
        previewed.body
    );

    // Run, here and now: the same newest mail, and the filing made.
    let ran = try_it(&mail, "run", json!({ "here": true }));
    assert_eq!(ran.status, 200, "{}", ran.body);
    assert_eq!(ran.body["input"]["id"], "m3");
    assert_eq!(ran.body["run"]["status"], "done", "{}", ran.body);
    assert_eq!(
        ran.body["run"]["steps"][1]["result"]["filed"], "m3",
        "{}",
        ran.body
    );
    let lines = seen.lock().unwrap().clone();
    assert_eq!(
        lines
            .iter()
            .filter(|l| l.starts_with("POST /v1/mails/m3/file "))
            .count(),
        1,
        "{lines:?}"
    );
    // Queued for a live run, as before, only when it is live.
    let queued = try_it(&mail, "run", json!({}));
    assert_eq!(queued.status, 409, "{}", queued.body);
    // Neither kept a run.
    let runs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{mail}/runs"),
        None,
    );
    assert_eq!(runs.body["runs"], json!([]), "{}", runs.body);

    // Started by hand: it starts with nothing, so it is tried with nothing.
    let by_hand = add(
        json!({ "name": "By hand", "trigger": "manual", "steps": [{ "name": "say", "set": { "n": 1 } }] }),
    );
    for how in ["preview", "run"] {
        let body = if how == "run" {
            json!({ "here": true })
        } else {
            json!({})
        };
        let tried = try_it(&by_hand, how, body);
        assert_eq!(tried.status, 200, "{how}: {}", tried.body);
        assert_eq!(tried.body["input"], json!({}));
        assert_eq!(tried.body["run"]["steps"][0]["result"]["n"], 1);
        assert_eq!(
            tried.body["trigger"]["trigger"], "manual",
            "{how}: {}",
            tried.body
        );
        // A run made here says who made it.
        assert_eq!(
            tried.body["trigger"]["by"].is_string(),
            how == "run",
            "{how}: {}",
            tried.body
        );
    }

    // A step that waits for an answer: Run says so before anything is done, Preview goes through with it stood in.
    let asks = add(json!({ "name": "Asks", "trigger": "manual", "steps": [
        { "name": "first", "set": { "n": 1 } },
        { "name": "back", "wait": { "webhook": true, "timeout": "1h" } },
    ] }));
    let refused = try_it(&asks, "run", json!({ "here": true }));
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert!(
        refused.body["error"]
            .as_str()
            .unwrap()
            .starts_with("the step back waits for an answer"),
        "{}",
        refused.body
    );
    let previewed = try_it(&asks, "preview", json!({}));
    assert_eq!(previewed.status, 200, "{}", previewed.body);
    assert_eq!(previewed.body["run"]["status"], "done", "{}", previewed.body);

    // Started by a webhook that has had no call: there is nothing real to try it on, and it says so.
    let hook = add(
        json!({ "name": "Hook", "trigger": { "webhook": {} }, "sample": { "id": "made-up" }, "steps": [] }),
    );
    let none = try_it(&hook, "preview", json!({}));
    assert_eq!(none.status, 404, "{}", none.body);
    assert_eq!(
        none.body["error"],
        "there is no real record to run it on yet: its trigger gives it one once it is live"
    );
    stop(running);
}
