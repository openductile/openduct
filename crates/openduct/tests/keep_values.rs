// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! "Keep nothing" in `openduct start`: a value sent through every kind of step - a webhook's run that shapes
//! it, saves it with the run, loops over it, branches on it, sends it to a service, asks a model about it, gives it to
//! a script that logs it, hands it to another workflow, writes it to a topic another workflow is started by, and
//! answers the caller with it; a run that fails on it and the failure workflow that gets it; a run that waits for an
//! approval answered with it; a chat about it - is found in no file of the data directory (topic segments, logs,
//! traces) once its runs are done. Keeping run data and tables, the same value is found where it is kept; turning
//! keeping off, confirmed, deletes it. The admin's choice is switched live, audited, and wins over the flag at the
//! next start; a chat's earlier turns are held in memory only, and gone at a restart.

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
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use studio::{JSON, Running, call, http, owner, start_with, stop, until};

const CANARY: &str = "canary-g2-5e1d7b";
const SECOND: &str = "second-canary-9a4c";
const FORM: &str = "content-type: application/x-www-form-urlencoded";

/// A service on this machine: a model's chat completions (it answers with the last message), and anything else
/// answered with what it was sent. Every request is kept, as its path and body.
struct Service {
    addr: String,
    asked: Arc<Mutex<Vec<(String, String)>>>,
}

impl Service {
    fn to(&self, path: &str) -> Vec<String> {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| p.ends_with(path))
            .map(|(_, b)| b.clone())
            .collect()
    }
}

fn service() -> Service {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let kept = Arc::clone(&kept);
            std::thread::spawn(move || answer(stream, &kept));
        }
    });
    Service { addr, asked }
}

fn answer(stream: TcpStream, asked: &Mutex<Vec<(String, String)>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let (mut path, mut length) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if path.is_empty() {
            path = line.split(' ').nth(1).unwrap_or_default().to_owned();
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
    let body = String::from_utf8_lossy(&body).into_owned();
    asked.lock().unwrap().push((path.clone(), body.clone()));
    let request: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let whole = if path.ends_with("/chat/completions") {
        let last = request["messages"]
            .as_array()
            .and_then(|m| m.last())
            .and_then(|m| m["content"].as_str())
            .unwrap_or_default()
            .to_owned();
        json!({
            "model": "m-1",
            "choices": [{ "message": { "role": "assistant", "content": format!("You said: {last}") }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 9, "completion_tokens": 4 },
        })
    } else {
        json!({ "got": request })
    }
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

/// The program, keeping `mode` (as the flag says), taking away what runs are done with every second.
fn engine(data: &Path, mode: &str) -> Running {
    start_with(
        data,
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[
            ("OPENDUCT_KEEP_VALUES", mode),
            ("OPENDUCT_TRIM_EVERY_SECS", "1"),
            ("RUST_LOG", "warn"),
        ],
    )
}

/// Every file under `dir` that holds `text`, as its path below `dir`.
fn holding(dir: &Path, text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut todo: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(at) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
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
    found.sort();
    found
}

/// Waits up to `secs` seconds for no file under `dir` to hold `text`; else says which still do.
fn gone(dir: &Path, text: &str, secs: u64) {
    let deadline = std::time::Instant::now() + Duration::from_secs(secs);
    loop {
        let found = holding(dir, text);
        if found.is_empty() {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "{text} is still in {found:?}"
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// A workflow made and turned on: its id and its address (a webhook's, or a chat's).
fn make(studio: &str, signed: &[String], definition: &Value) -> (String, String) {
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
    let address = made.body["hook"]
        .as_str()
        .or(made.body["chat"].as_str())
        .unwrap_or_default()
        .to_owned();
    (id, address)
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn model_credential(studio: &str, signed: &[String], service: &Service) {
    let credential = json!({
        "name": "model", "kind": "ai",
        "fields": { "base_url": format!("http://{}/v1", service.addr), "api_key": "k-secret", "model": "m-1" },
    });
    let made = call(
        studio,
        signed,
        "POST",
        "/api/credentials",
        Some(&credential.to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
}

/// `PUT /api/installation/keeping`.
fn keep(studio: &str, signed: &[String], body: &Value) -> studio::Answer {
    call(
        studio,
        signed,
        "PUT",
        "/api/installation/keeping",
        Some(&body.to_string()),
    )
}

fn page(addr: &str, method: &str, path: &str, extra: &[&str], body: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nconnection: close\r\nhost: {addr}\r\n");
    for header in extra {
        request.push_str(header);
        request.push_str("\r\n");
    }
    let body = body.unwrap_or_default();
    request.push_str(&format!("content-length: {}\r\n\r\n{body}", body.len()));
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
}

fn encoded(pairs: &[(&str, &str)]) -> String {
    let enc = |t: &str| {
        t.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
                b' ' => "+".to_owned(),
                other => format!("%{other:02X}"),
            })
            .collect::<String>()
    };
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", enc(k), enc(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// A run of an approval workflow started with `text`, waiting, then approved on its page with `text` as the comment.
fn approved(studio: &str, signed: &[String], id: &str, text: &str) {
    let ran = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(&json!({ "input": { "text": text } }).to_string()),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    let waiting = || {
        call(
            studio,
            signed,
            "GET",
            &format!("/api/workflows/{id}/waiting"),
            None,
        )
        .body["waiting"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    until(30, "the run to wait", || waiting().len() == 1);
    let url = waiting()[0]["url"].as_str().unwrap().to_owned();
    let path = format!("/waits/{}", url.rsplit('/').next().unwrap());
    let (status, html) = page(studio, "GET", &path, &[], None);
    assert_eq!(status, 200, "{html}");
    assert!(
        html.contains(&format!("Approve {text}?")),
        "the page shows what the workflow chose: {html}"
    );
    let at = html.find("name=\"_form\" value=\"").unwrap() + "name=\"_form\" value=\"".len();
    let token = html[at..].split('"').next().unwrap().to_owned();
    let yes = encoded(&[("_form", &token), ("_decision", "approve"), ("_comment", text)]);
    let (status, html) = page(studio, "POST", &path, &[FORM], Some(&yes));
    assert_eq!(status, 200, "{html}");
    until(30, "the approved run to end", || {
        runs(studio, signed, id).iter().any(|r| r["status"] == "done")
    });
}

const APPROVAL: &str = "Approval";

fn approval(service: &Service) -> Value {
    json!({ "name": APPROVAL, "trigger": "manual", "steps": [
        { "name": "ok", "approval": { "title": "Approve {{ value.text }}?", "comment": true, "timeout": "90d" } },
        { "name": "after", "http": { "method": "POST", "url": format!("http://{}/approved", service.addr), "json": { "note": "{{ steps.ok.comment }}" } } },
    ] })
}

/// The workflows a value goes through, made and turned on: the one its webhook starts (`everything`), the one that
/// fails on it, an approval, and a chat.
struct Made {
    everything: (String, String),
    fails: (String, String),
    alerts: String,
    approval: String,
    chat: String,
}

fn every_kind(studio: &str, signed: &[String], service: &Service) -> Made {
    model_credential(studio, signed, service);
    let at = |path: &str| format!("http://{}/{path}", service.addr);
    let (child, _) = make(
        studio,
        signed,
        &json!({ "name": "Child", "trigger": "manual", "steps": [
        { "name": "took", "set": { "text": "{{ value.text }}" } },
    ] }),
    );
    let (alerts, _) = make(
        studio,
        signed,
        &json!({ "name": "Tell the team", "trigger": { "failed": {} }, "steps": [
        { "name": "tell", "http": { "method": "POST", "url": at("alert"), "json": { "why": "{{ trigger.error }}", "text": "{{ value.text }}" } } },
    ] }),
    );
    make(
        studio,
        signed,
        &json!({ "name": "Listener", "trigger": { "topic": { "name": "g2-topic", "start": "earliest" } }, "steps": [
        { "name": "heard", "http": { "method": "POST", "url": at("heard"), "json": { "text": "{{ value.text }}" } } },
    ] }),
    );
    let everything = make(
        studio,
        signed,
        &json!({ "name": "Everything", "trigger": { "webhook": {} }, "on_failure": alerts, "steps": [
        { "name": "shape", "set": { "text": "{{ value.text }}" } },
        { "name": "label", "run_data": { "order": "{{ value.text }}" } },
        { "name": "each", "for_each": { "items": "value.lines", "steps": [
            { "name": "line", "set": { "line": "{{ item }}" } },
        ] } },
        { "name": "when", "if": { "when": "{{ value.go == true }}", "then": [
            { "name": "yes", "set": { "again": "{{ value.text }}" } },
        ] } },
        { "name": "call", "http": { "method": "POST", "url": at("echo"), "json": { "text": "{{ value.text }}" } } },
        { "name": "ask", "ai": { "credential": "model", "prompt": "{{ value.text }}" } },
        { "name": "script", "javascript": "console.log('saw', value.text); return { text: value.text };" },
        { "name": "child", "run_workflow": { "workflow": child, "input": "{'text': value.text}" } },
        { "name": "send", "topic": { "name": "g2-topic", "value": { "text": "{{ value.text }}" } } },
        { "name": "answer", "respond": { "body": { "text": "{{ value.text }}" } } },
    ] }),
    );
    let fails = make(
        studio,
        signed,
        &json!({ "name": "Fails", "trigger": { "webhook": {} }, "on_failure": alerts, "steps": [
        { "name": "shape", "set": { "text": "{{ value.text }}" } },
        { "name": "refuse", "stop": { "error": "refused {{ value.text }}" } },
    ] }),
    );
    let (approval, _) = make(studio, signed, &approval(service));
    let (_, chat) = make(
        studio,
        signed,
        &json!({ "name": "Ask us", "trigger": { "chat": {} }, "steps": [
        { "name": "answer", "ai": { "credential": "model", "messages": "{{ value.history }}", "prompt": "{{ value.message }}" } },
    ] }),
    );
    Made {
        everything,
        fails,
        alerts,
        approval,
        chat,
    }
}

/// A chat message in conversation `session`: its answer.
fn chat(studio: &str, address: &str, session: &str, message: &str) -> Value {
    let said = http(
        studio,
        "POST",
        &format!("{address}/messages"),
        &[JSON],
        Some(&json!({ "message": message, "session": session }).to_string()),
    );
    assert_eq!(said.status, 200, "{}", said.body);
    said.body
}

/// How many of the model's chat requests, so far, carried `text` among their earlier turns.
fn earlier_turns_with(service: &Service, text: &str) -> Vec<bool> {
    service
        .to("/chat/completions")
        .iter()
        .map(|b| {
            let request: Value = serde_json::from_str(b).unwrap();
            let messages = request["messages"].as_array().unwrap();
            messages[..messages.len() - 1]
                .iter()
                .any(|m| m.to_string().contains(text))
        })
        .collect()
}

#[test]
fn keeping_nothing_no_value_is_on_the_disk_after_every_kind_of_step() {
    let data = tempfile::tempdir().unwrap();
    let service = service();
    let running = engine(data.path(), "none");
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let shown = call(&studio, &signed, "GET", "/api/installation/keeping", None);
    assert_eq!(shown.body["mode"], "none", "{}", shown.body);
    assert_eq!(shown.body["words"], "This workspace keeps no record values");
    assert_eq!(
        call(&studio, &signed, "GET", "/api/session", None).body["keeping"]["mode"],
        "none"
    );
    assert_eq!(
        http(&studio, "GET", "/api/status", &[], None).body["keeping"]["mode"],
        "none"
    );
    let made = every_kind(&studio, &signed, &service);

    // The caller of the webhook is answered with the run's values, held in memory until read.
    let sent = json!({ "text": CANARY, "lines": [CANARY, "b"], "go": true }).to_string();
    let answered = http(&studio, "POST", &made.everything.1, &[JSON], Some(&sent));
    assert_eq!(answered.status, 200, "{}", answered.body);
    assert_eq!(answered.body["text"], CANARY);
    // A run that fails: its record goes to the failure workflow, and is set aside nowhere.
    let failing = http(
        &studio,
        "POST",
        &made.fails.1,
        &[JSON],
        Some(&json!({ "text": CANARY }).to_string()),
    );
    assert_eq!(failing.status, 202, "{}", failing.body);
    approved(&studio, &signed, &made.approval, CANARY);
    // A chat: its earlier turns go to the model, from memory.
    let first = chat(&studio, &made.chat, "conversation-g2-0001", CANARY);
    assert_eq!(first["answer"], format!("You said: {CANARY}"));
    chat(&studio, &made.chat, "conversation-g2-0001", "and then?");
    assert_eq!(
        earlier_turns_with(&service, CANARY).last(),
        Some(&true),
        "the first turn was held"
    );

    until(30, "every service called", || {
        [("/echo", 1), ("/heard", 1), ("/alert", 1), ("/approved", 1)]
            .iter()
            .all(|(p, n)| service.to(p).len() >= *n)
    });
    assert!(
        service.to("/alert")[0].contains(CANARY),
        "the failure workflow got the record"
    );
    assert!(
        service.to("/approved")[0].contains(CANARY),
        "the run went on with its answer"
    );
    until(30, "the failure handled", || {
        runs(&studio, &signed, &made.alerts).len() == 1
    });

    // What the studio shows: outlines - how runs ended, their steps' names, an error's kind - never the values.
    for id in [&made.everything.0, &made.fails.0, &made.alerts, &made.approval] {
        let shown = runs(&studio, &signed, id);
        assert!(!shown.is_empty(), "{id}");
        let text = serde_json::to_string(&shown).unwrap();
        assert!(!text.contains(CANARY), "{text}");
        assert!(shown.iter().all(|r| r["kept"] == "nothing"), "{text}");
    }
    let failed = runs(&studio, &signed, &made.fails.0).remove(0);
    assert_eq!(failed["status"], "failed");
    assert_eq!(
        failed["error_kind"]["kind"], "refused",
        "its kind, not its words: {failed}"
    );
    let everything = runs(&studio, &signed, &made.everything.0);
    let names: Vec<&str> = everything[0]["steps"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "shape", "label", "line", "line", "each", "when", "yes", "call", "ask", "script", "child",
            "send", "answer"
        ]
    );
    let set_aside = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{}/failed", made.fails.0),
        None,
    );
    assert_eq!(
        (set_aside.body["failed"].clone(), set_aside.body["kept"].clone()),
        (json!([]), json!(false))
    );
    let again = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{}/failed/run", made.fails.0),
        Some("{}"),
    );
    assert_eq!(again.status, 409, "no Run again: {}", again.body);
    let last = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{}/preview", made.everything.0),
        Some(r#"{"from": "last"}"#),
    );
    assert_eq!(
        last.status, 409,
        "no preview on the last real record: {}",
        last.body
    );

    // Tables, a workflow's state and an agent's memory need keeping: refused at save, saying so.
    for steps in [
        json!([{ "name": "add", "table": { "name": "orders", "action": "insert", "row": { "id": "{{ value.id }}" } } }]),
        json!([{ "name": "count", "javascript": { "code": "state.n = (state.n || 0) + 1; return state.n;", "state": true } }]),
    ] {
        let refused = call(
            &studio,
            &signed,
            "POST",
            "/api/workflows",
            Some(&json!({ "definition": { "name": "Kept", "steps": steps } }).to_string()),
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
    }
    let table = call(
        &studio,
        &signed,
        "POST",
        "/api/tables",
        Some(r#"{"name": "orders", "columns": [{"name": "code", "type": "text"}]}"#),
    );
    assert_eq!(table.status, 422, "{}", table.body);
    assert!(table.body.to_string().contains("needs Keep run data and tables"));

    // within seconds, the value is in no file - topic segments, the program's log, its traces.
    gone(data.path(), CANARY, 60);
    stop(running);
    assert_eq!(
        holding(data.path(), CANARY),
        Vec::<String>::new(),
        "nothing of it after the program stopped"
    );

    // Started again: still keeping nothing, and the chat's earlier turns are gone.
    let running = engine(data.path(), "none");
    let studio = running.studio.clone();
    chat(&studio, &made.chat, "conversation-g2-0001", SECOND);
    assert_eq!(
        earlier_turns_with(&service, CANARY).last(),
        Some(&false),
        "forgotten at the restart"
    );
    gone(data.path(), SECOND, 60);
    stop(running);
}

/// Everything a keeping-on run of `everything` leaves, found where it is kept.
fn kept_where_expected(dir: &Path) -> Vec<String> {
    holding(dir, CANARY)
}

#[test]
fn keeping_switched_on_keeps_values_where_expected_and_off_deletes_them_live_and_across_restarts() {
    let data = tempfile::tempdir().unwrap();
    let service = service();
    let running = engine(data.path(), "none");
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let tabled = json!({ "name": "Tabled", "trigger": { "webhook": {} }, "steps": [
        { "name": "add", "table": { "name": "orders", "action": "insert", "row": { "code": "{{ value.text }}" } } },
    ] });
    let refused = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": tabled }).to_string()),
    );
    assert_eq!(refused.status, 422, "{}", refused.body);

    // Turned on, by the admin only, at once and in the audit log.
    assert_eq!(keep(&studio, &signed, &json!({ "mode": "some" })).status, 422);
    let on = keep(&studio, &signed, &json!({ "mode": "all" }));
    assert_eq!(on.status, 200, "{}", on.body);
    assert_eq!(on.body["words"], "This workspace keeps run data and tables");
    assert_eq!(on.body["by"], "ada@example.com", "{}", on.body);
    assert_eq!(
        http(
            &studio,
            "PUT",
            "/api/installation/keeping",
            &[JSON],
            Some(r#"{"mode": "none"}"#)
        )
        .status,
        401
    );
    let audit = audited(&studio, &signed);
    assert!(
        audit.contains("installation.keeping-changed") && audit.contains(r#""mode":"all""#),
        "{audit}"
    );

    // Keeping: whole runs, set-aside failures, tables, the waiting run, topics - each where it is kept.
    let table = call(
        &studio,
        &signed,
        "POST",
        "/api/tables",
        Some(r#"{"name": "orders", "columns": [{"name": "code", "type": "text"}]}"#),
    );
    assert_eq!(table.status, 201, "{}", table.body);
    let (_, tabled_hook) = make(&studio, &signed, &tabled);
    let made = every_kind(&studio, &signed, &service);
    assert_eq!(
        http(
            &studio,
            "POST",
            &tabled_hook,
            &[JSON],
            Some(&json!({ "text": CANARY }).to_string())
        )
        .status,
        202
    );
    let answered = http(
        &studio,
        "POST",
        &made.everything.1,
        &[JSON],
        Some(&json!({ "text": CANARY, "lines": [] }).to_string()),
    );
    assert_eq!(answered.body["text"], CANARY);
    assert_eq!(
        http(
            &studio,
            "POST",
            &made.fails.1,
            &[JSON],
            Some(&json!({ "text": CANARY }).to_string())
        )
        .status,
        202
    );
    approved(&studio, &signed, &made.approval, CANARY);
    until(30, "the failure set aside", || {
        call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{}/failed", made.fails.0),
            None,
        )
        .body["failed"]
            .as_array()
            .is_some_and(|f| f.len() == 1)
    });
    until(30, "the row added", || {
        call(&studio, &signed, "GET", "/api/tables/orders/rows", None)
            .body
            .to_string()
            .contains(CANARY)
    });
    let whole = runs(&studio, &signed, &made.everything.0);
    assert!(
        serde_json::to_string(&whole).unwrap().contains(CANARY),
        "whole runs: {whole:?}"
    );
    std::thread::sleep(Duration::from_secs(3)); // three sweeps' time: none takes anything away while keeping
    let found = kept_where_expected(data.path());
    for kept in [
        ".runs",
        ".failed",
        "__openduct.model.tables",
        "__openduct.flow.waits",
        "g2-topic",
        ".in",
    ] {
        assert!(found.iter().any(|f| f.contains(kept)), "{kept} in {found:?}");
    }

    // Turned off: only when the admin confirms deleting what was kept; then it is gone at once.
    let refused = keep(&studio, &signed, &json!({ "mode": "none" }));
    assert_eq!(refused.status, 409, "{}", refused.body);
    assert!(refused.body.to_string().contains("delete_kept"));
    let off = keep(&studio, &signed, &json!({ "mode": "none", "delete_kept": true }));
    assert_eq!(off.status, 200, "{}", off.body);
    assert!(off.body["deleted"].as_u64().unwrap() > 0, "{}", off.body);
    gone(data.path(), CANARY, 30);
    assert!(runs(&studio, &signed, &made.everything.0).is_empty());
    let rows = call(
        &studio,
        &signed,
        "POST",
        "/api/tables/orders/rows",
        Some(r#"{"rows": [{"code": "x"}]}"#),
    );
    assert_eq!(rows.status, 422, "{}", rows.body);
    let audit = audited(&studio, &signed);
    assert!(audit.contains(r#""delete_kept":true"#), "{audit}");

    // The admin's choice wins over the flag at the next start: off stays off, on stays on.
    stop(running);
    let running = engine(data.path(), "all");
    let studio = running.studio.clone();
    let signed = signed_in(&studio);
    assert_eq!(
        call(&studio, &signed, "GET", "/api/installation/keeping", None).body["mode"],
        "none"
    );
    assert_eq!(keep(&studio, &signed, &json!({ "mode": "all" })).status, 200);
    stop(running);
    let running = engine(data.path(), "none");
    let studio = running.studio.clone();
    let signed = signed_in(&studio);
    assert_eq!(
        call(&studio, &signed, "GET", "/api/installation/keeping", None).body["mode"],
        "all"
    );
    // On again: a chat's turns are kept with its runs, and read back after a restart.
    chat(&studio, &made.chat, "conversation-g2-0002", SECOND);
    stop(running);
    let running = engine(data.path(), "none");
    let studio = running.studio.clone();
    chat(&studio, &made.chat, "conversation-g2-0002", "and then?");
    assert_eq!(
        earlier_turns_with(&service, SECOND).last(),
        Some(&true),
        "kept with its runs"
    );
    stop(running);
}

/// The audit log, the installation's and the workspace's, as text.
fn audited(studio: &str, signed: &[String]) -> String {
    let installation = call(studio, signed, "GET", "/api/audit?scope=installation", None);
    let workspace = call(studio, signed, "GET", "/api/audit", None);
    format!("{} {}", installation.body, workspace.body)
}

fn signed_in(studio: &str) -> Vec<String> {
    let body = r#"{"email": "ada@example.com", "password": "correct horse battery"}"#;
    let answer = http(studio, "POST", "/api/sign-in", &[JSON], Some(body));
    assert_eq!(answer.status, 200, "{}", answer.body);
    vec![
        format!("cookie: {}", answer.cookie()),
        format!("x-openduct-csrf: {}", answer.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
}
