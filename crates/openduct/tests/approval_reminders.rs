// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Approvals that remind before they expire and say what they came to, in `openduct start`, with a stand-in for
//! Telegram's Bot API: a reminder replies to the question at its time, once - a restart in between changes nothing -
//! and none comes once the question is answered; approved or expired, the question and its reminder are edited to
//! say so, their buttons taken away; a late press on the old button gets a page that says what it came to (to the
//! people it names, signed in) and is written in the audit log, and nothing is taken.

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
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use studio::{Running, call, owner, start_with, stop, until};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// A stand-in for Telegram's Bot API: each request's method and body kept, each message sent given the next id.
fn bot_api() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut length = 0usize;
            let mut first = String::new();
            reader.read_line(&mut first).unwrap_or(0);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let method = first
                .split(' ')
                .nth(1)
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or_default()
                .to_owned();
            let id = {
                let mut all = kept.lock().unwrap();
                all.push((method, body.clone()));
                100 + all.len()
            };
            let chat = body["chat_id"].as_str().unwrap_or("42").to_owned();
            let answer = json!({ "ok": true, "result": { "message_id": id, "chat": { "id": chat.parse::<i64>().unwrap_or(42) } } })
                .to_string();
            let mut stream = reader.into_inner();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (address, seen)
}

/// What the stand-in was asked for one chat: each request's method and body.
fn asked(seen: &Seen, chat: &str) -> Vec<(String, Value)> {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|(_, b)| b["chat_id"].as_str() == Some(chat))
        .cloned()
        .collect()
}

/// A request whose answer is read as text (a page), with more header lines.
fn page(addr: &str, method: &str, path: &str, extra: &[&str], body: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let body = body.unwrap_or_default();
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nconnection: close\r\nhost: {addr}\r\ncontent-type: application/x-www-form-urlencoded\r\n"
    );
    for h in extra {
        head.push_str(h);
        head.push_str("\r\n");
    }
    write!(stream, "{head}content-length: {}\r\n\r\n{body}", body.len()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
}

fn started(data: &std::path::Path) -> Running {
    start_with(
        data,
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[],
    )
}

/// A workflow of one approval asked in Telegram chat `chat`, turned on: its id.
fn approval(studio: &str, signed: &[String], chat: &str, more: Value) -> String {
    let mut ask = json!({
        "title": "Refund {{ value.amount }}?",
        "via": { "app": "telegram", "credential": "bot", "to": chat },
    });
    for (k, v) in more.as_object().unwrap() {
        ask[k] = v.clone();
    }
    let definition = json!({
        "name": format!("Refunds {chat}"),
        "format": 2,
        "trigger": "manual",
        "steps": [
            { "name": "ok", "approval": ask },
            { "name": "after", "set": { "decision": "{{ steps.ok.decision }}" } },
        ],
    });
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
    let ran = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {"amount": 40}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    id
}

fn bot(studio: &str, signed: &[String], api: &str) {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/credentials",
        Some(&json!({ "name": "bot", "kind": "telegram", "fields": { "bot_token": "123:made-up", "base_url": api } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
}

fn done(studio: &str, signed: &[String], id: &str) -> Value {
    let mut last = Value::Null;
    until(60, "the run to go on and end", || {
        let runs = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
        last = runs.body["runs"]
            .as_array()
            .and_then(|r| r.iter().find(|r| r["status"] == "done").cloned())
            .unwrap_or(Value::Null);
        !last.is_null()
    });
    last
}

/// A message's id, as a number or as text.
fn number(v: &Value) -> i64 {
    v.as_i64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(-1)
}

/// The question's page path, from its Approve button.
fn path_of(question: &Value) -> String {
    let url = question["reply_markup"]["inline_keyboard"][0][0]["url"]
        .as_str()
        .unwrap();
    format!("/waits/{}", url.rsplit("/waits/").next().unwrap())
}

#[test]
fn an_approval_reminds_in_its_thread_says_what_it_came_to_and_a_late_press_is_told_so() {
    let (api, seen) = bot_api();
    let data = tempfile::tempdir().unwrap();
    let running = started(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    bot(&studio, &signed, &api);

    // Reminded in its thread at its time, with its buttons.
    let id = approval(
        &studio,
        &signed,
        "42",
        json!({ "remind": [{ "after": "2s" }], "timeout": "1h" }),
    );
    until(30, "the question sent", || !asked(&seen, "42").is_empty());
    until(30, "the reminder sent", || asked(&seen, "42").len() >= 2);
    let sent = asked(&seen, "42");
    let (question, reminder) = (&sent[0].1, &sent[1].1);
    assert_eq!(sent[1].0, "sendMessage");
    assert_eq!(
        number(&reminder["reply_parameters"]["message_id"]),
        101,
        "a reply to the question: {reminder}"
    );
    assert!(
        reminder["text"].as_str().unwrap().contains("Refund 40?"),
        "{reminder}"
    );
    assert_eq!(
        reminder["reply_markup"], question["reply_markup"],
        "the same buttons"
    );

    // Approved on its page: the question and its reminder are edited to say so, their buttons gone.
    let path = path_of(question);
    let (status, html) = page(&studio, "GET", &path, &[], None);
    assert_eq!(status, 200, "{html}");
    let at = html.find("name=\"_form\" value=\"").unwrap() + "name=\"_form\" value=\"".len();
    let token = html[at..].split('"').next().unwrap();
    let (status, html) = page(
        &studio,
        "POST",
        &path,
        &[],
        Some(&format!("_form={token}&_decision=approve")),
    );
    assert_eq!(status, 200, "{html}");
    let run = done(&studio, &signed, &id);
    assert_eq!(run["steps"][0]["result"]["edited"], json!([]), "{run}");
    until(30, "the question and its reminder edited", || {
        asked(&seen, "42")
            .iter()
            .filter(|(m, _)| m == "editMessageText")
            .count()
            == 2
    });
    let edits: Vec<Value> = asked(&seen, "42")
        .into_iter()
        .filter(|(m, _)| m == "editMessageText")
        .map(|(_, b)| b)
        .collect();
    let mut ids: Vec<i64> = edits.iter().map(|e| number(&e["message_id"])).collect();
    ids.sort_unstable();
    assert_eq!(ids, [101, 102], "{edits:?}");
    for edit in &edits {
        assert!(
            edit["text"].as_str().unwrap().contains("✅ Approved at"),
            "{edit}"
        );
        assert!(edit.get("reply_markup").is_none(), "no buttons left: {edit}");
    }

    // A late press on the old button: told it is closed, nothing taken; the workspace's members see what it came to.
    let pressed = format!("{path}?choice=reject");
    let (status, html) = page(&studio, "GET", &pressed, &[], None);
    assert_eq!(status, 200, "never a 404: {html}");
    assert!(
        html.contains("This request is closed") && !html.contains("Approved"),
        "{html}"
    );
    let cookie = signed[0].as_str();
    let (status, html) = page(&studio, "GET", &pressed, &[cookie], None);
    assert_eq!(status, 200, "{html}");
    assert!(
        html.contains("Approved by ada@example.com") || html.contains("Approved at"),
        "{html}"
    );
    let (status, html) = page(
        &studio,
        "POST",
        &path,
        &[],
        Some(&format!("_form={token}&_decision=reject")),
    );
    assert_eq!(status, 409, "{html}");
    assert!(html.contains("had its answer"), "{html}");
    let audit = call(&studio, &signed, "GET", "/api/audit", None);
    let late: Vec<&Value> = audit.body["entries"]
        .as_array()
        .map(|e| e.iter().filter(|e| e["action"] == "run.late-press").collect())
        .unwrap_or_default();
    assert!(late.len() >= 2, "{}", audit.body);
    assert_eq!(late[0]["target"]["step"], "ok");

    // Answered before its reminder: none comes.
    approval(
        &studio,
        &signed,
        "43",
        json!({ "remind": [{ "after": "4s" }], "timeout": "1h" }),
    );
    until(30, "the second question sent", || !asked(&seen, "43").is_empty());
    let path = path_of(&asked(&seen, "43")[0].1);
    let (_, html) = page(&studio, "GET", &path, &[], None);
    let at = html.find("name=\"_form\" value=\"").unwrap() + "name=\"_form\" value=\"".len();
    let token = html[at..].split('"').next().unwrap();
    let (status, _) = page(
        &studio,
        "POST",
        &path,
        &[],
        Some(&format!("_form={token}&_decision=reject")),
    );
    assert_eq!(status, 200);
    until(30, "the second question edited", || {
        asked(&seen, "43").iter().any(|(m, b)| {
            m == "editMessageText" && b["text"].as_str().unwrap_or_default().contains("❌ Rejected")
        })
    });
    std::thread::sleep(Duration::from_secs(6));
    assert!(
        asked(&seen, "43")
            .iter()
            .all(|(_, b)| b.get("reply_parameters").is_none()),
        "no reminder once answered: {:?}",
        asked(&seen, "43")
    );

    // Expired: the question says so.
    approval(
        &studio,
        &signed,
        "44",
        json!({ "timeout": "2s", "on_timeout": "continue" }),
    );
    until(40, "the expired question edited", || {
        asked(&seen, "44").iter().any(|(m, b)| {
            m == "editMessageText" && b["text"].as_str().unwrap_or_default().contains("⌛ Expired at")
        })
    });
    stop(running);
}

#[test]
fn a_reminder_due_after_a_restart_is_sent_once() {
    let (api, seen) = bot_api();
    let data = tempfile::tempdir().unwrap();
    let running = started(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    bot(&studio, &signed, &api);
    approval(
        &studio,
        &signed,
        "42",
        json!({ "remind": [{ "after": "8s", "text": "Waiting {{ waited }}: Refund {{ value.amount }}?" }], "timeout": "1h" }),
    );
    until(30, "the question sent", || !asked(&seen, "42").is_empty());
    stop(running);

    let running = started(data.path());
    until(60, "the reminder sent after the restart", || {
        asked(&seen, "42").len() >= 2
    });
    std::thread::sleep(Duration::from_secs(5));
    let sent = asked(&seen, "42");
    let reminders: Vec<&Value> = sent
        .iter()
        .map(|(_, b)| b)
        .filter(|b| b.get("reply_parameters").is_some())
        .collect();
    assert_eq!(reminders.len(), 1, "once: {sent:?}");
    assert_eq!(reminders[0]["text"], "Waiting 8s: Refund 40?");
    stop(running);
}
