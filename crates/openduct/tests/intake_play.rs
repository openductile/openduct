// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An intake step's window plays a conversation in `openduct start`: each message's reply, stage and record, by the
//! rules alone, nothing kept; settings that are not an intake step's are refused saying why, and a person who is not
//! signed in is not answered.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::json;
use studio::{JSON, call, http, owner, start, stop};

#[test]
fn a_conversation_plays_in_the_steps_window_with_nothing_kept() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let settings = json!({
        "key": "{{ value.from }}",
        "message": "{{ value.text }}",
        "fields": [
            { "name": "unit", "ask": "Which flat or unit is it?" },
            { "name": "urgency", "ask": "How urgent is it?", "choices": ["Emergency", "Soon", "Can wait"] },
        ],
    });
    let messages = json!([
        { "message": "Hi" },
        { "message": "12B" },
        { "choice": "Soon" },
        { "message": "yes" },
    ]);
    let played = call(
        &studio,
        &signed,
        "POST",
        "/api/intake/play",
        Some(&json!({ "intake": settings, "messages": messages }).to_string()),
    );
    assert_eq!(played.status, 200, "{}", played.body);
    let turns = played.body["turns"].as_array().unwrap();
    let stages: Vec<&str> = turns.iter().map(|t| t["stage"].as_str().unwrap()).collect();
    assert_eq!(stages, ["asking", "asking", "confirm", "done"]);
    assert_eq!(turns[1]["reply"], "How urgent is it?");
    assert_eq!(
        turns[1]["buttons"][0],
        json!({ "id": "Emergency", "title": "Emergency" })
    );
    assert_eq!(turns[3]["record"], json!({ "unit": "12B", "urgency": "Soon" }));

    // Settings that are not an intake step's: said, as a workflow's file would say it.
    let wrong = call(
        &studio,
        &signed,
        "POST",
        "/api/intake/play",
        Some(&json!({ "intake": { "key": "{{ value.from }}", "message": "x", "fields": [{ "name": "unit" }] }, "messages": messages }).to_string()),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    assert!(
        wrong.body["error"].as_str().unwrap().contains("ask"),
        "{}",
        wrong.body
    );

    let stranger = http(
        &studio,
        "POST",
        "/api/intake/play",
        &[JSON],
        Some(&json!({ "intake": settings, "messages": messages }).to_string()),
    );
    assert!(matches!(stranger.status, 401 | 403), "{}", stranger.status);
    stop(running);
}
