// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use serde_json::json;

use super::*;

fn buttons() -> Vec<Button> {
    vec![
        Button {
            label: "Approve".to_owned(),
            url: "https://flows.example.com/waits/t?choice=approve".to_owned(),
            style: "primary".to_owned(),
            data: String::new(),
        },
        Button {
            label: "Reject".to_owned(),
            url: "https://flows.example.com/waits/t?choice=reject".to_owned(),
            style: "danger".to_owned(),
            data: String::new(),
        },
    ]
}

fn place(app: &str, to: &str, team: &str) -> Place {
    Place {
        app: app.to_owned(),
        credential: "c".to_owned(),
        to: to.to_owned(),
        team: team.to_owned(),
        subject: String::new(),
    }
}

fn reminder(to: &str, team: &str) -> Message {
    let asked = Asked {
        place: None,
        title: "Reply to Ada?".to_owned(),
        body: String::new(),
        buttons: buttons(),
        update: true,
        zone: "UTC".to_owned(),
        kind: "approval".to_owned(),
        reminders: Vec::new(),
        requester: None,
    };
    reminder_message(&asked, &place("x", to, team), "Still waiting: Reply to Ada?")
}

#[test]
fn a_slack_reminder_is_a_reply_in_the_questions_thread_and_its_decision_a_chat_update() {
    // What Slack answered when the question went: the step's `sent`.
    let sent = json!({ "sent": true, "answer": { "ok": true, "channel": "C024BE91L", "ts": "1765700000.000100", "message": { "text": "Reply to Ada?" } } });
    let at = ids(Messenger::Slack, &sent);
    assert_eq!(
        at,
        json!({ "channel": "C024BE91L", "ts": "1765700000.000100" }),
        "where it is, not what it says"
    );
    let (name, inputs) = reminder_action(Messenger::Slack, "slack", &at, &reminder("#leads", ""));
    assert_eq!(name, "reply");
    assert_eq!(
        (inputs["channel"].as_str(), inputs["thread_ts"].as_str()),
        (Some("C024BE91L"), Some("1765700000.000100"))
    );
    assert_eq!(
        inputs["blocks"][1]["elements"][0]["url"],
        "https://flows.example.com/waits/t?choice=approve"
    );
    // A webhook cannot answer in a thread: a new message with the buttons.
    assert_eq!(
        reminder_action(Messenger::Slack, "slack_webhook", &at, &reminder("", "")).0,
        "send"
    );

    let status = "✅ Approved by anna@example.com at 14:03 UTC on Sat 19 Dec (edited)";
    let (name, inputs) = closed_action(
        Messenger::Slack,
        "slack",
        &at,
        ("Reply to Ada?", "Draft: Our price is 40"),
        &place("slack", "#leads", ""),
        status,
    )
    .unwrap();
    assert_eq!(name, "update");
    assert_eq!(
        (inputs["channel"].as_str(), inputs["ts"].as_str()),
        (Some("C024BE91L"), Some("1765700000.000100"))
    );
    let blocks = inputs["blocks"].as_array().unwrap();
    assert!(
        blocks.iter().all(|b| b["type"] != "actions"),
        "no buttons left: {inputs}"
    );
    assert_eq!(blocks.last().unwrap()["elements"][0]["text"], status);
}

#[test]
fn a_telegram_reminder_replies_to_the_question_and_its_decision_edits_it_taking_the_buttons_away() {
    let sent =
        json!({ "sent": true, "message": { "message_id": 7, "chat": { "id": 42 }, "text": "Refund 40?" } });
    let at = ids(Messenger::Telegram, &sent);
    assert_eq!(at, json!({ "chat_id": "42", "message_id": "7" }));
    let (name, inputs) = reminder_action(Messenger::Telegram, "telegram", &at, &reminder("42", ""));
    assert_eq!(name, "send");
    assert_eq!(
        (inputs["chat_id"].as_str(), inputs["reply_to"].as_str()),
        (Some("42"), Some("7"))
    );
    assert_eq!(inputs["buttons"][0][1]["text"], "Reject");
    let (name, inputs) = closed_action(
        Messenger::Telegram,
        "telegram",
        &at,
        ("Refund 40?", ""),
        &place("telegram", "42", ""),
        "⌛ Expired at 16:00 UTC on Sat 19 Dec: nobody answered",
    )
    .unwrap();
    assert_eq!(name, "edit_message");
    assert_eq!(inputs["message_id"], "7");
    assert_eq!(
        inputs["text"],
        "Refund 40?\n\n⌛ Expired at 16:00 UTC on Sat 19 Dec: nobody answered"
    );
    assert!(
        inputs.get("buttons").is_none(),
        "editMessageText with no keyboard takes the buttons away"
    );
}

#[test]
fn a_teams_card_is_updated_where_it_went_a_channels_reminder_is_a_reply_in_its_thread() {
    let sent = json!({ "id": "1616991463151", "createdDateTime": "2026-12-14T09:00:00Z" });
    let at = ids(Messenger::Teams, &sent);
    let (name, inputs) = closed_action(
        Messenger::Teams,
        "teams",
        &at,
        ("Refund 40?", ""),
        &place("teams", "19:chat@thread.v2", ""),
        "❌ Rejected by lead@example.com at 09:30 UTC on Mon 14 Dec",
    )
    .unwrap();
    assert_eq!(name, "update_card");
    assert_eq!(
        (inputs["chat_id"].as_str(), inputs["message_id"].as_str()),
        (Some("19:chat@thread.v2"), Some("1616991463151"))
    );
    let card = &inputs["card"];
    assert!(card.get("actions").is_none(), "no buttons on the card: {card}");
    assert_eq!(
        card["body"].as_array().unwrap().last().unwrap()["text"],
        "❌ Rejected by lead@example.com at 09:30 UTC on Mon 14 Dec"
    );
    let (name, inputs) = closed_action(
        Messenger::Teams,
        "teams",
        &at,
        ("Refund 40?", ""),
        &place("teams", "19:channel@thread.tacv2", "team-1"),
        "x",
    )
    .unwrap();
    assert_eq!(
        (name, inputs["team_id"].as_str(), inputs["channel_id"].as_str()),
        ("update_card", Some("team-1"), Some("19:channel@thread.tacv2"))
    );
    let (name, inputs) = reminder_action(
        Messenger::Teams,
        "teams",
        &at,
        &reminder("19:channel@thread.tacv2", "team-1"),
    );
    assert_eq!(
        (name, inputs["message_id"].as_str()),
        ("reply_in_thread", Some("1616991463151"))
    );
    // A webhook's card stays: the decision follows it.
    let (name, _) = closed_action(
        Messenger::Teams,
        "teams_webhook",
        &json!({}),
        ("T", ""),
        &place("teams", "", ""),
        "x",
    )
    .unwrap();
    assert_eq!(name, "send");
}

#[test]
fn whatsapp_follows_up_and_discord_and_google_chat_are_edited() {
    let (name, inputs) = closed_action(
        Messenger::WhatsApp,
        "whatsapp",
        &json!({}),
        ("Refund 40?", ""),
        &place("whatsapp", "+34600000000", ""),
        "✅ Approved",
    )
    .unwrap();
    assert_eq!(
        (name, inputs["text"].as_str()),
        ("send", Some("Refund 40?: ✅ Approved"))
    );
    let at = ids(Messenger::Discord, &json!({ "id": "99", "channel_id": "55" }));
    let (name, inputs) = closed_action(
        Messenger::Discord,
        "discord",
        &at,
        ("T", ""),
        &place("discord", "55", ""),
        "x",
    )
    .unwrap();
    assert_eq!((name, inputs["components"].clone()), ("edit_message", json!([])));
    let at = ids(
        Messenger::GoogleChat,
        &json!({ "name": "spaces/A/messages/B", "thread": { "name": "spaces/A/threads/C" } }),
    );
    assert_eq!(
        reminder_action(
            Messenger::GoogleChat,
            "google_chat",
            &at,
            &reminder("spaces/A", "")
        )
        .1["thread"],
        "spaces/A/threads/C"
    );
    assert_eq!(
        closed_action(
            Messenger::GoogleChat,
            "google_chat",
            &at,
            ("T", ""),
            &place("google_chat", "spaces/A", ""),
            "x"
        )
        .unwrap()
        .1["name"],
        "spaces/A/messages/B"
    );
    assert!(
        closed_action(
            Messenger::Slack,
            "slack",
            &json!({}),
            ("T", ""),
            &place("slack", "#a", ""),
            "x"
        )
        .is_none(),
        "nowhere to change"
    );
}

#[test]
fn an_email_question_has_an_id_of_its_own_and_a_status_says_who_and_when() {
    let mut credential = crate::Credential::default();
    credential
        .fields
        .insert("from".to_owned(), "Shop <shop@example.com>".to_owned());
    let token = "a".repeat(22);
    assert_eq!(
        message_id(&credential, &format!("https://flows.example.com/waits/{token}")),
        Some(format!("openduct.{token}@example.com"))
    );
    assert_eq!(
        message_id(&credential, "https://flows.example.com/waits/../x"),
        None
    );
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-19T14:03:00Z")
        .unwrap()
        .timestamp_millis();
    let answer = json!({ "decision": "approved", "answered_by": "anna@example.com", "edited": ["reply"] });
    assert_eq!(
        status("approval", "answer", &answer, at, Tz::UTC),
        "✅ Approved by anna@example.com at 14:03 UTC on Sat 19 Dec (edited)"
    );
    assert_eq!(
        status(
            "approval",
            "answer",
            &json!({ "decision": "rejected", "answered_by": null, "edited": [] }),
            at,
            Tz::Europe__Madrid
        ),
        "❌ Rejected at 15:03 Europe/Madrid on Sat 19 Dec"
    );
    assert_eq!(
        status("approval", "timeout", &json!({}), at, Tz::UTC),
        "⌛ Expired at 14:03 UTC on Sat 19 Dec: nobody answered"
    );
    assert_eq!(
        status("form", "answer", &json!({}), at, Tz::UTC),
        "✅ Answered at 14:03 UTC on Sat 19 Dec"
    );
}
