// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's "shall I?" asked in the same chat, in `openduct start`, with a stand-in on this machine for Telegram's
//! Bot API, the model and a calendar: a chat assistant on a Telegram bot asks to `book_meeting`; the message shows the
//! fields its approval names (one not given says so) with Approve, Reject and Change buttons that call back; a press
//! by someone else is refused, the asker's Yes books the meeting once with exactly the arguments shown, and a second
//! Yes is told it was answered already; the message is then changed to say who approved. No tells the model and books
//! nothing; Change tells the model the person wants a change, and it asks what.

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
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop, until};

type Seen = Arc<Mutex<Vec<(String, Value)>>>;

/// The arguments the model gives `book_meeting`: no attendee's name.
fn meeting() -> Value {
    json!({ "title": "Intro call", "start": "2026-12-15T09:00:00Z", "timezone": "Europe/Madrid",
        "attendee_email": "ada@example.com" })
}

/// What the model answers, from what it was told of its call.
fn model(request: &Value) -> Value {
    let told = request["messages"]
        .as_array()
        .and_then(|m| m.iter().rfind(|m| m["role"] == "tool"))
        .map(|m| m["content"].as_str().unwrap_or_default().to_owned());
    let message = match told {
        None => json!({ "role": "assistant", "content": null, "tool_calls": [
            { "id": "call-1", "type": "function", "function": { "name": "book_meeting", "arguments": meeting().to_string() } }] }),
        Some(t) if t.contains("ask me what to change") => {
            json!({ "role": "assistant", "content": "What would you like to change?" })
        }
        Some(t) if t.contains("refused") => json!({ "role": "assistant", "content": "I did not book it." }),
        Some(_) => json!({ "role": "assistant", "content": "Booked." }),
    };
    let finish = if message.get("tool_calls").is_some() {
        "tool_calls"
    } else {
        "stop"
    };
    json!({ "model": "m-1", "choices": [{ "message": message, "finish_reason": finish }],
        "usage": { "prompt_tokens": 50, "completion_tokens": 7 } })
}

/// A stand-in for Telegram's Bot API, the model and a calendar: each request's last path part and body kept.
fn service() -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut reader = BufReader::new(stream);
            let (mut path, mut length) = (String::new(), 0usize);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if path.is_empty() {
                    path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let method = path.rsplit('/').next().unwrap_or_default().to_owned();
            let answer = if method == "completions" {
                model(&body)
            } else if method == "meetings" {
                json!({ "booked": true, "id": "m-1" })
            } else {
                let n = kept.lock().unwrap().len();
                // Telegram's answer, and Slack's (the channel and the message's ts).
                json!({ "ok": true, "result": { "message_id": 100 + n, "chat": { "id": 42 } }, "channel": "C1", "ts": "1700.1" })
            };
            kept.lock().unwrap().push((method, body));
            let answer = answer.to_string();
            let mut stream = reader.into_inner();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                answer.len()
            );
        }
    });
    (addr, seen)
}

fn of(seen: &Seen, method: &str) -> Vec<Value> {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|(m, _)| m == method)
        .map(|(_, b)| b.clone())
        .collect()
}

/// A delivery from Telegram to the bot's address, signed with the secret it was given.
fn deliver(studio: &str, (path, secret): (&str, &str), update: &Value) -> studio::Answer {
    let header = format!("x-telegram-bot-api-secret-token: {secret}");
    http(studio, "POST", path, &[JSON, &header], Some(&update.to_string()))
}

fn press(id: u64, from: u64, data: &str) -> Value {
    json!({ "update_id": id, "callback_query": { "id": format!("q{id}"), "data": data,
        "from": { "id": from, "is_bot": false, "first_name": "Ana", "username": if from == 4242 { "ana_r" } else { "someone" } },
        "message": { "message_id": 101, "chat": { "id": 42, "type": "private" } } } })
}

fn message(id: u64) -> Value {
    json!({ "update_id": id, "message": { "message_id": id, "from": { "id": 4242, "first_name": "Ana", "username": "ana_r" },
        "chat": { "id": 42, "type": "private" }, "text": "Book an intro call with Ada tomorrow at 10" } })
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None).body["runs"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `n`th question sent: its text and its buttons' presses (Approve, Reject, Change).
fn question(seen: &Seen, n: usize) -> (String, Vec<String>) {
    until(60, "the question sent", || of(seen, "sendMessage").len() > n);
    let q = of(seen, "sendMessage")[n].clone();
    let presses = q["reply_markup"]["inline_keyboard"][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            assert!(
                b.get("url").is_none(),
                "a button that calls back, not a link: {b}"
            );
            b["callback_data"].as_str().unwrap().to_owned()
        })
        .collect();
    (q["text"].as_str().unwrap().to_owned(), presses)
}

#[test]
fn a_chat_assistant_asks_in_the_same_chat_and_one_press_answers_once() {
    let (service, seen) = service();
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
        &[("RUST_LOG", "warn")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    for credential in [
        json!({ "name": "model", "kind": "ai", "fields": { "base_url": format!("http://{service}/v1"), "api_key": "k-made-up-0123456789", "model": "m-1" } }),
        json!({ "name": "bot", "kind": "telegram", "fields": { "bot_token": "123:made-up", "base_url": format!("http://{service}") } }),
    ] {
        let made = call(
            &studio,
            &signed,
            "POST",
            "/api/credentials",
            Some(&credential.to_string()),
        );
        assert_eq!(made.status, 201, "{}", made.body);
    }
    let definition = json!({ "name": "Meeting assistant", "format": 2,
        "trigger": { "telegram": { "when": "update", "credential": "bot" } },
        "steps": [{ "name": "assistant", "agent": {
            "credential": "model", "instructions": "You book meetings.", "input": "{{ value.text }}",
            "tools": [{ "name": "book_meeting", "description": "Books a meeting.",
                "parameters": { "type": "object", "properties": { "title": { "type": "string" }, "start": { "type": "string" },
                    "timezone": { "type": "string" }, "attendee_name": { "type": "string" }, "attendee_email": { "type": "string" } } },
                "http": { "url": format!("http://{service}/meetings"), "method": "POST", "json": "{{ args }}" } }],
            "approve": {
                "tools": ["book_meeting"],
                "via": { "app": "telegram", "credential": "bot", "to": "{{ value.chat_id }}", "answer": "in_chat", "change": true },
                "show": [
                    { "field": "title", "label": "What" },
                    { "field": "start", "label": "When",
                      "format": "{{ Text(DateTimeValue(arg), \"EEE d MMM, HH:mm\", { timeZone: args.timezone }) }} ({{ args.timezone }})" },
                    { "field": "attendee_name", "label": "With" },
                    { "field": "attendee_email", "label": "Invite goes to" },
                ],
            },
        } }],
    });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let registered = of(&seen, "setWebhook");
    assert_eq!(registered.len(), 1, "{registered:?}");
    let url = registered[0]["url"].as_str().unwrap();
    let path = format!("/hooks/{}", url.rsplit_once("/hooks/").unwrap().1);
    let secret = registered[0]["secret_token"].as_str().unwrap().to_owned();
    let bot = (path.as_str(), secret.as_str());

    // Asked in the chat, the fields named shown, with buttons that call back.
    assert_eq!(deliver(&studio, bot, &message(1)).status, 202);
    let (text, presses) = question(&seen, 0);
    assert!(text.contains("What: Intro call"), "{text}");
    assert!(text.contains("When: Tue 15 Dec, 10:00 (Europe/Madrid)"), "{text}");
    assert!(
        text.contains("With: (not given)") && text.contains("Invite goes to: ada@example.com"),
        "{text}"
    );
    assert_eq!(presses.len(), 3, "Approve, Reject, Change");
    assert!(presses.iter().all(|p| p.len() <= 64));

    // Someone else in the chat: refused, nothing taken.
    let refused = deliver(&studio, bot, &press(2, 9999, &presses[0]));
    assert_eq!(refused.status, 200, "{}", refused.body);
    assert_eq!(refused.body["method"], "answerCallbackQuery");
    assert_eq!(refused.body["show_alert"], true);
    assert!(
        refused.body["text"]
            .as_str()
            .unwrap()
            .contains("Only the person who asked"),
        "{}",
        refused.body
    );
    // A made-up press is no answer: it goes to the trigger as any button would.
    let forged = presses[0].replacen(".a.", ".r.", 1);
    assert_eq!(
        deliver(&studio, bot, &press(3, 4242, &forged)).body["method"],
        Value::Null
    );

    // The asker's Yes: taken, the meeting booked once with exactly what was shown; a second Yes changes nothing.
    let yes = deliver(&studio, bot, &press(4, 4242, &presses[0]));
    assert_eq!(yes.body["text"], "Approved", "{}", yes.body);
    let again = deliver(&studio, bot, &press(5, 4242, &presses[0]));
    assert!(
        again.body["text"].as_str().unwrap().contains("Already answered"),
        "{}",
        again.body
    );
    until(60, "the run to book and answer", || {
        runs(&studio, &signed, &id)
            .iter()
            .any(|r| r["status"] == "done" && r.to_string().contains("Booked."))
    });
    let booked = of(&seen, "meetings");
    assert_eq!(booked, vec![meeting()], "once, with the arguments shown");
    until(30, "the question changed to say who approved", || {
        of(&seen, "editMessageText").iter().any(|e| {
            e["text"]
                .as_str()
                .unwrap_or_default()
                .contains("✅ Approved by @ana_r (telegram:4242)")
        })
    });
    let edited = of(&seen, "editMessageText").pop().unwrap();
    assert!(
        edited.get("reply_markup").is_none(),
        "its buttons taken away: {edited}"
    );
    let run = runs(&studio, &signed, &id)
        .into_iter()
        .find(|r| r.to_string().contains("Booked."))
        .unwrap();
    assert_eq!(
        run["steps"][0]["result"]["calls"][0]["approval"]["shown"],
        json!(["title", "start", "attendee_name", "attendee_email"]),
        "the run's history says what was shown: {run}"
    );

    // Change: the model is told the person wants a change, and asks what; nothing is booked.
    assert_eq!(deliver(&studio, bot, &message(6)).status, 202);
    let (_, presses) = question(&seen, 1);
    let change = deliver(&studio, bot, &press(7, 4242, &presses[2]));
    assert_eq!(change.body["text"], "Asked for a change", "{}", change.body);
    until(60, "the model to ask what to change", || {
        runs(&studio, &signed, &id)
            .iter()
            .any(|r| r.to_string().contains("What would you like to change?"))
    });

    // No: the model is told, and nothing is booked.
    assert_eq!(deliver(&studio, bot, &message(8)).status, 202);
    let (_, presses) = question(&seen, 2);
    assert_eq!(
        deliver(&studio, bot, &press(9, 4242, &presses[1])).body["text"],
        "Rejected"
    );
    until(60, "the model told no", || {
        runs(&studio, &signed, &id)
            .iter()
            .any(|r| r.to_string().contains("I did not book it."))
    });
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(of(&seen, "meetings").len(), 1, "booked once, by the one Yes");
    stop(running);
}

const SIGNING: &str = "8f742231b10e8888abcd99yyyzzz85a5";

/// A delivery signed as Slack signs one.
fn slack(studio: &str, hook: &str, (body, kind): (&str, &str)) -> studio::Answer {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        .to_string();
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, SIGNING.as_bytes());
    let tag = ring::hmac::sign(&key, format!("v0:{time}:{body}").as_bytes());
    let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let headers = [
        format!("content-type: {kind}"),
        format!("x-slack-request-timestamp: {time}"),
        format!("x-slack-signature: v0={hex}"),
    ];
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    http(studio, "POST", hook, &headers, Some(body))
}

/// A press of a Slack button, as Slack sends it: a form whose `payload` is the interaction.
fn slack_press(user: &str, value: &str) -> String {
    let payload = json!({ "type": "block_actions", "user": { "id": user, "username": "ana" },
        "channel": { "id": "C1" }, "message": { "ts": "1700.1" },
        "actions": [{ "action_id": "openduct-0", "type": "button", "value": value }] });
    url::form_urlencoded::Serializer::new(String::new())
        .append_pair("payload", &payload.to_string())
        .finish()
}

#[test]
fn an_approval_step_is_answered_by_a_slack_button_pressed_by_the_person_who_asked() {
    let (service, seen) = service();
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
        &[("RUST_LOG", "warn")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let team = json!({ "name": "team", "kind": "slack",
        "fields": { "bot_token": "xoxb-made-up", "signing_secret": SIGNING, "base_url": format!("http://{service}") } });
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            "/api/credentials",
            Some(&team.to_string())
        )
        .status,
        201
    );
    let definition = json!({ "name": "Quotes", "format": 2,
        "trigger": { "slack": { "when": "message", "credential": "team" } },
        "steps": [
            { "name": "ok", "approval": { "title": "Send the quote?",
                "via": { "app": "slack", "credential": "team", "to": "{{ value.channel }}", "answer": "in_chat",
                    "show": [{ "field": "text", "label": "Asked" }, { "field": "amount", "label": "Amount" }] } } },
            { "name": "after", "set": { "decision": "{{ steps.ok.decision }}", "by": "{{ steps.ok.answered_by }}" } },
        ] });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let hook = call(&studio, &signed, "GET", &format!("/api/workflows/{id}"), None).body["hook"]
        .as_str()
        .unwrap()
        .to_owned();

    let event = json!({ "type": "event_callback", "event_id": "Ev1",
        "event": { "type": "message", "user": "U024", "channel": "C1", "text": "Please send the quote" } });
    let sent = slack(&studio, &hook, (&event.to_string(), "application/json"));
    assert_eq!(sent.status, 202, "{}", sent.body);
    until(60, "the question posted", || {
        !of(&seen, "chat.postMessage").is_empty()
    });
    let posted = of(&seen, "chat.postMessage")[0].clone();
    assert!(
        posted["text"]
            .as_str()
            .unwrap()
            .contains("Asked: Please send the quote\nAmount: (not given)"),
        "{posted}"
    );
    let buttons = posted["blocks"][1]["elements"].as_array().unwrap().clone();
    assert_eq!(buttons.len(), 2);
    assert!(
        buttons
            .iter()
            .all(|b| b.get("url").is_none() && b["action_id"].is_string()),
        "{buttons:?}"
    );
    let yes = buttons[0]["value"].as_str().unwrap();

    let kind = "application/x-www-form-urlencoded";
    let other = slack(&studio, &hook, (&slack_press("U999", yes), kind));
    assert_eq!(
        other.body["answered"], false,
        "only the person who asked: {}",
        other.body
    );
    let taken = slack(&studio, &hook, (&slack_press("U024", yes), kind));
    assert_eq!(
        (taken.body["answered"].as_bool(), taken.body["said"].as_str()),
        (Some(true), Some("Approved")),
        "{}",
        taken.body
    );
    let mut run = Value::Null;
    until(60, "the run to go on", || {
        run = runs(&studio, &signed, &id)
            .into_iter()
            .find(|r| r["status"] == "done")
            .unwrap_or(Value::Null);
        !run.is_null()
    });
    assert_eq!(
        run["steps"][1]["result"],
        json!({ "decision": "approved", "by": "ana (slack:U024)" }),
        "{run}"
    );
    until(30, "the question changed to say so", || {
        of(&seen, "chat.update")
            .iter()
            .any(|u| u.to_string().contains("Approved by ana (slack:U024)"))
    });
    stop(running);
}
