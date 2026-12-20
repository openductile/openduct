// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Rounds of changes in `openduct start`, with a stand-in for Telegram's Bot API: each round makes a video and asks
//! about it - the video uploaded with the question as its caption, its buttons under it - and while the answer asks for
//! a change, goes round again with what was said, each round's approval a wait of its own. A restart between rounds
//! changes nothing; round 1's button pressed once round 2 is asked is told it has had its answer; an answer sent twice
//! is taken once; an approval's own choices end the rounds at their most.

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

use serde_json::{Map, Value, json};
use studio::{JSON, OWNER, Running, call, http, owner, start_with, stop, until};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// A multipart body's parts by name: text as it is (a record's JSON read as JSON), a file as its name and size.
fn parts(content_type: &str, body: &[u8]) -> Value {
    let Some(boundary) = content_type.split("boundary=").nth(1) else {
        return Value::Null;
    };
    let boundary = format!("--{}", boundary.trim().trim_matches('"'));
    let text = String::from_utf8_lossy(body).into_owned();
    let mut out = Map::new();
    for part in text.split(&boundary).skip(1) {
        let Some((head, content)) = part.split_once("\r\n\r\n") else {
            continue;
        };
        let content = content.strip_suffix("\r\n").unwrap_or(content);
        let field = |key: &str| {
            head.split(&format!("{key}=\""))
                .nth(1)
                .and_then(|r| r.split('"').next())
                .map(str::to_owned)
        };
        let Some(name) = field("name") else { continue };
        let value = match field("filename") {
            Some(file) => json!({ "filename": file, "size": content.len() }),
            // A record or a list is sent as its JSON; text as it is.
            None if content.starts_with(['{', '[']) => {
                serde_json::from_str(content).unwrap_or_else(|_| json!(content))
            }
            None => json!(content),
        };
        out.insert(name, value);
    }
    Value::Object(out)
}

/// A stand-in for Telegram's Bot API: each request's method and body kept (a multipart one as its parts), each
/// message sent given the next id - a video's answered as Telegram answers a video.
fn bot_api() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let mut length = 0usize;
            let mut kind = String::new();
            let mut first = String::new();
            reader.read_line(&mut first).unwrap_or(0);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                let lower = line.to_ascii_lowercase();
                if let Some(v) = lower.strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
                if lower.starts_with("content-type:") {
                    kind = line["content-type:".len()..].trim().to_owned();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body: Value = if kind.starts_with("multipart/") {
                parts(&kind, &body)
            } else {
                serde_json::from_slice(&body).unwrap_or(Value::Null)
            };
            let method = first
                .split(' ')
                .nth(1)
                .and_then(|p| p.rsplit('/').next())
                .unwrap_or_default()
                .to_owned();
            let id = {
                let mut all = kept.lock().unwrap();
                all.push((method.clone(), body.clone()));
                100 + all.len()
            };
            let chat = body["chat_id"]
                .as_str()
                .unwrap_or("42")
                .parse::<i64>()
                .unwrap_or(42);
            let mut result = json!({ "message_id": id, "chat": { "id": chat } });
            if method == "sendVideo" {
                result["video"] = json!({ "file_id": format!("v{id}"), "duration": 12 });
            }
            let answer = json!({ "ok": true, "result": result }).to_string();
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

/// The videos asked about in one chat, in order.
fn videos(seen: &Seen, chat: &str) -> Vec<Value> {
    asked(seen, chat)
        .into_iter()
        .filter(|(m, _)| m == "sendVideo")
        .map(|(_, b)| b)
        .collect()
}

/// A request whose answer is read as text (a page).
fn page(addr: &str, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let body = body.unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nconnection: close\r\nhost: {addr}\r\n\
         content-type: application/x-www-form-urlencoded\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), body.to_owned())
}

/// The token of the form on the page at `path`, as a browser that opened it sends back.
fn opened(studio: &str, path: &str) -> String {
    let (_, html) = page(studio, "GET", path, None);
    let at = html.find("name=\"_form\" value=\"").unwrap() + "name=\"_form\" value=\"".len();
    html[at..].split('"').next().unwrap().to_owned()
}

/// Answers the page at `path` with `answer` (its form's token added): the status and the page.
fn answer(studio: &str, path: &str, answer: &str) -> (u16, String) {
    let token = opened(studio, path);
    page(studio, "POST", path, Some(&format!("_form={token}&{answer}")))
}

/// The question's page path, from its first button.
fn path_of(question: &Value) -> String {
    let url = question["reply_markup"]["inline_keyboard"][0][0]["url"]
        .as_str()
        .unwrap();
    let path = format!("/waits/{}", url.rsplit("/waits/").next().unwrap());
    path.split('?').next().unwrap().to_owned()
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

/// The owner signed in again, after a restart.
fn sign_in(studio: &str) -> Vec<String> {
    let owner: Value = serde_json::from_str(OWNER).unwrap();
    let body = json!({ "email": owner["email"], "password": owner["password"] }).to_string();
    let signed = http(studio, "POST", "/api/sign-in", &[JSON], Some(&body));
    assert_eq!(signed.status, 200, "{}", signed.body);
    vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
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

/// A workflow of rounds of a video asked about in Telegram chat `chat`, turned on and run: its id.
fn rounds(studio: &str, signed: &[String], chat: &str, (max, more): (u32, Value)) -> String {
    let mut ask = json!({
        "title": "Post this video? (round {{ round }})",
        "description": "Change asked: {{ rounds.last.comment }}",
        "about": "round {{ round }}",
        "via": { "app": "telegram", "credential": "bot", "to": chat, "files": "{{ steps.make }}" },
        "timeout": "1h",
    });
    for (k, v) in more.as_object().unwrap() {
        ask[k] = v.clone();
    }
    let definition = json!({
        "name": format!("Shorts {chat}"),
        "trigger": "manual",
        "steps": [
            { "name": "video", "rounds": { "max": max, "steps": [
                { "name": "make", "convert": { "format": "base64", "base64": "{{ value.data }}", "name": "short.mp4", "type": "video/mp4" } },
                { "name": "ok", "approval": ask },
            ] } },
            { "name": "after", "set": {
                "met": "steps.video.met", "rounds": "steps.video.rounds",
                "decision": "steps.video.answer.decision", "about": "steps.video.answer.about",
            } },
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
    // A few bytes stand in for the video a render would give.
    let ran = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(r#"{"input": {"data": "AAAAIGZ0eXBpc29t"}}"#),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    id
}

/// Waits for the `n`th video in `chat` - or says what the run did instead.
fn asked_round(studio: &str, signed: &[String], id: &str, (seen, chat): (&Seen, &str), n: usize) -> Value {
    for _ in 0..120 {
        if let Some(v) = videos(seen, chat).get(n - 1) {
            return v.clone();
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let runs = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    panic!(
        "round {n} not asked: runs {} - asked {:?}",
        runs.body,
        seen.lock().unwrap()
    );
}

fn done(studio: &str, signed: &[String], id: &str) -> Value {
    let mut last = Value::Null;
    until(90, "the run to go on and end", || {
        let runs = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
        last = runs.body["runs"]
            .as_array()
            .and_then(|r| r.iter().find(|r| r["status"] == "done").cloned())
            .unwrap_or(Value::Null);
        !last.is_null()
    });
    last
}

fn after(run: &Value) -> Value {
    run["steps"]
        .as_array()
        .and_then(|s| s.iter().find(|s| s["name"] == "after"))
        .map(|s| s["result"].clone())
        .unwrap_or(Value::Null)
}

#[test]
fn rounds_of_changes_ask_about_each_video_and_go_on_after_a_restart_old_buttons_doing_nothing() {
    let (api, seen) = bot_api();
    let data = tempfile::tempdir().unwrap();
    let running = started(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    bot(&studio, &signed, &api);
    let id = rounds(&studio, &signed, "42", (3, json!({ "comment": true })));

    // Round 1: the video, the question its caption, the buttons under it.
    let first = asked_round(&studio, &signed, &id, (&seen, "42"), 1);
    assert_eq!(first["video"]["filename"], "short.mp4", "{first}");
    let caption = first["caption"].as_str().unwrap();
    assert!(
        caption.contains("Post this video? (round 1)") && caption.contains("About: round 1"),
        "{caption}"
    );
    assert_eq!(
        first["reply_markup"]["inline_keyboard"][0]
            .as_array()
            .unwrap()
            .len(),
        2,
        "{first}"
    );
    let round_1 = path_of(&first);

    // A change asked, and the same page's answer sent again (a double tap): taken once.
    let token = opened(&studio, &round_1);
    let sent = format!("_form={token}&_decision=reject&_comment=shorter+hook");
    let (status, html) = page(&studio, "POST", &round_1, Some(&sent));
    assert_eq!(status, 200, "{html}");
    let (status, html) = page(
        &studio,
        "POST",
        &round_1,
        Some(&format!("_form={token}&_decision=approve")),
    );
    assert_eq!(status, 409, "{html}");
    assert!(html.contains("had its answer"), "{html}");

    // Round 2: made with the change, asked at an address of its own; round 1's caption says what it came to.
    let second = asked_round(&studio, &signed, &id, (&seen, "42"), 2);
    let caption = second["caption"].as_str().unwrap();
    assert!(
        caption.contains("(round 2)") && caption.contains("Change asked: shorter hook"),
        "{caption}"
    );
    let round_2 = path_of(&second);
    assert_ne!(round_1, round_2);
    until(30, "round 1's caption changed", || {
        asked(&seen, "42").iter().any(|(m, b)| {
            m == "editMessageCaption" && b["caption"].as_str().unwrap_or_default().contains("❌ Rejected")
        })
    });

    // Round 1's button, pressed once round 2 is asked: told it has had its answer, nothing taken.
    let (status, html) = page(&studio, "GET", &format!("{round_1}?choice=approve"), None);
    assert_eq!(status, 200, "{html}");
    assert!(html.contains("This request is closed"), "{html}");

    // A restart between rounds: the run waits on, and goes on from round 2.
    stop(running);
    let running = started(data.path());
    let studio = running.studio.clone();
    let signed = sign_in(&studio);
    let (status, html) = answer(&studio, &round_2, "_decision=reject&_comment=brighter");
    assert_eq!(status, 200, "{html}");
    let third = asked_round(&studio, &signed, &id, (&seen, "42"), 3);
    let caption = third["caption"].as_str().unwrap();
    assert!(
        caption.contains("(round 3)") && caption.contains("Change asked: brighter"),
        "{caption}"
    );

    // Approved: the rounds end, saying which it was about.
    let (status, html) = answer(&studio, &path_of(&third), "_decision=approve");
    assert_eq!(status, 200, "{html}");
    let run = done(&studio, &signed, &id);
    assert_eq!(
        after(&run),
        json!({ "met": true, "rounds": 3, "decision": "approved", "about": "round 3" }),
        "{run}"
    );
    assert_eq!(videos(&seen, "42").len(), 3, "each round's video sent once");
    stop(running);
}

#[test]
fn an_approval_s_own_choices_go_round_until_the_rounds_run_out() {
    let (api, seen) = bot_api();
    let data = tempfile::tempdir().unwrap();
    let running = started(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    bot(&studio, &signed, &api);
    let choices = json!({ "choices": ["Post it", { "name": "Change", "comment": "required" }, { "name": "Drop", "comment": false }] });
    let id = rounds(&studio, &signed, "43", (2, choices));

    let first = asked_round(&studio, &signed, &id, (&seen, "43"), 1);
    let buttons = first["reply_markup"]["inline_keyboard"][0]
        .as_array()
        .unwrap()
        .clone();
    let labels: Vec<&str> = buttons.iter().map(|b| b["text"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Post it", "Change", "Drop"]);
    assert!(
        buttons[1]["url"].as_str().unwrap().ends_with("?choice=2"),
        "{buttons:?}"
    );
    let round_1 = path_of(&first);

    // Change needs a comment: refused without one, taken with it.
    let (_, html) = answer(&studio, &round_1, "_decision=2");
    assert!(html.contains("Change needs a comment"), "{html}");
    let (status, html) = answer(&studio, &round_1, "_decision=2&_comment=warmer");
    assert_eq!(status, 200, "{html}");

    let second = asked_round(&studio, &signed, &id, (&seen, "43"), 2);
    assert!(
        second["caption"]
            .as_str()
            .unwrap()
            .contains("Change asked: warmer"),
        "{second}"
    );
    let (status, html) = answer(&studio, &path_of(&second), "_decision=2&_comment=again");
    assert_eq!(status, 200, "{html}");

    // Two rounds at most: they end there, a change still asked.
    let run = done(&studio, &signed, &id);
    assert_eq!(
        after(&run),
        json!({ "met": false, "rounds": 2, "decision": "Change", "about": "round 2" }),
        "{run}"
    );
    stop(running);
}
