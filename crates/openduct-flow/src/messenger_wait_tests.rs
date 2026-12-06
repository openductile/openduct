// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};

use super::*;
use crate::forms::{Approval, Form};
use crate::model::{Kind, Workflow};
use crate::run::{DryRun, Event, Outcome};

fn via(settings: Json) -> Result<Via, String> {
    read(&settings, "via", (openduct_expr::DEFAULT, Format::default()))
}

fn form(approval: bool) -> Form {
    Form {
        title: "Refund 30 on A-7?".to_owned(),
        description: "Asked by Ada <ada@example.com> & co".to_owned(),
        fields: Vec::new(),
        button: "Send".to_owned(),
        thanks: String::new(),
        redirect: String::new(),
        password: String::new(),
        rate_limit: 0,
        approval: approval.then(|| Approval {
            approve: "Approve".to_owned(),
            reject: "Reject".to_owned(),
            comment: false,
            approvers: Vec::new(),
        }),
    }
}

fn worked_out(v: &Via, f: &Form) -> Message {
    let names: Vec<(String, Value)> = Vec::new();
    let env = Env {
        value: &Value::from_json(&json!({ "room": "C123" })),
        message: &Value::Null,
        names: &names,
    };
    message(v, f, "https://flows.example.com/waits/abc", &env).unwrap()
}

#[test]
fn via_is_read_and_says_what_is_wrong() {
    let v = via(json!({ "app": "slack", "credential": "team", "to": "#ops" })).unwrap();
    assert_eq!((v.messenger, v.credential.as_str()), (Messenger::Slack, "team"));
    let wrong = |s: Json| via(s).unwrap_err();
    assert!(wrong(json!({ "app": "pager", "credential": "c" })).contains("slack, teams"));
    assert!(wrong(json!({ "app": "slack" })).contains("credential"));
    assert!(wrong(json!({ "app": "telegram", "credential": "bot" })).contains("chat's id"));
    assert!(wrong(json!({ "app": "whatsapp", "credential": "wa" })).contains("country code"));
    assert!(wrong(json!({ "app": "email", "credential": "mail" })).contains("e-mail addresses"));
    assert!(wrong(json!({ "app": "slack", "credential": "c", "team": "T1" })).contains("only Teams"));
    assert!(wrong(json!({ "app": "slack", "credential": "c", "subject": "S" })).contains("subject"));
    assert!(wrong(json!({ "app": "slack", "credential": "c", "colour": "red" })).contains("not a setting"));
    assert!(wrong(json!({ "app": "slack", "credential": "c", "button": "" })).contains("1 to 75"));
    assert!(wrong(json!("slack")).contains("where the question is sent"));
}

#[test]
fn an_approval_has_a_button_for_each_choice_and_a_form_one_to_answer() {
    let v = via(json!({ "app": "slack", "credential": "team", "to": "{{ value.room }}" })).unwrap();
    let m = worked_out(&v, &form(true));
    assert_eq!(m.to, "C123");
    let urls: Vec<&str> = m.buttons.iter().map(|b| b.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://flows.example.com/waits/abc?choice=approve",
            "https://flows.example.com/waits/abc?choice=reject"
        ]
    );
    let v = via(json!({ "app": "telegram", "credential": "bot", "to": "42", "button": "Reply" })).unwrap();
    let m = worked_out(&v, &form(false));
    assert_eq!(m.buttons.len(), 1);
    assert_eq!(
        (m.buttons[0].label.as_str(), m.buttons[0].url.as_str()),
        ("Reply", "https://flows.example.com/waits/abc")
    );
    let v = via(
        json!({ "app": "email", "credential": "m", "to": "boss@example.com", "text": "Hi {{ value.room }}" }),
    )
    .unwrap();
    let m = worked_out(&v, &form(true));
    assert_eq!(
        (m.body.as_str(), m.subject.as_str()),
        ("Hi C123", "Refund 30 on A-7?")
    );
}

#[test]
fn each_messenger_gets_its_own_buttons() {
    let m = worked_out(
        &via(json!({ "app": "slack", "credential": "c", "to": "#ops" })).unwrap(),
        &form(true),
    );
    let (name, slack) = action(Messenger::Slack, "slack", &m);
    assert_eq!(name, "send");
    assert_eq!(slack["channel"], "#ops");
    assert_eq!(slack["blocks"][1]["elements"][1]["style"], "danger");
    let words = slack["blocks"][0]["text"]["text"].as_str().unwrap();
    assert!(words.contains("&lt;ada@example.com&gt; &amp; co"), "{words}");
    let (_, webhook) = action(
        Messenger::Slack,
        "slack_webhook",
        &Message {
            to: String::new(),
            ..m.clone()
        },
    );
    assert!(webhook.get("channel").is_none(), "a webhook has its own channel");

    let (name, telegram) = action(Messenger::Telegram, "telegram", &m);
    assert_eq!(name, "send");
    assert_eq!(telegram["buttons"][0][0]["text"], "Approve");

    let (name, bot) = action(Messenger::Discord, "discord_bot", &m);
    assert_eq!(name, "send_message");
    assert_eq!(bot["components"][0]["components"][0]["style"], 5);
    let (name, hook) = action(Messenger::Discord, "discord_webhook", &m);
    assert_eq!(name, "send");
    assert!(hook["text"].as_str().unwrap().contains("[Reject](<https://"));

    let (name, card) = action(
        Messenger::Teams,
        "teams",
        &Message {
            team: "T1".to_owned(),
            ..m.clone()
        },
    );
    assert_eq!(name, "post_card");
    assert_eq!(
        (card["team_id"].as_str(), card["channel_id"].as_str()),
        (Some("T1"), Some("#ops"))
    );
    assert_eq!(card["card"]["actions"][0]["type"], "Action.OpenUrl");
    let (_, chat) = action(Messenger::Teams, "teams", &m);
    assert_eq!(chat["chat_id"], "#ops");
    let (name, _) = action(Messenger::Teams, "teams_webhook", &m);
    assert_eq!(name, "send");

    let (name, google) = action(Messenger::GoogleChat, "google_chat_webhook", &m);
    assert_eq!(name, "send_card");
    assert_eq!(
        google["card"]["sections"][0]["widgets"][1]["buttonList"]["buttons"][0]["onClick"]["openLink"]["url"],
        "https://flows.example.com/waits/abc?choice=approve"
    );

    let (_, whatsapp) = action(Messenger::WhatsApp, "whatsapp", &m);
    assert!(
        whatsapp["text"]
            .as_str()
            .unwrap()
            .contains("Approve: https://flows.example.com/waits/abc?choice=approve")
    );

    let (text, html) = email(&m);
    assert!(text.contains("Reject: https://"));
    assert!(
        html.contains("&lt;ada@example.com&gt;") && !html.contains("<ada@"),
        "{html}"
    );
}

#[test]
fn a_long_message_is_cut_to_what_a_messenger_takes() {
    let mut f = form(false);
    f.description = "x".repeat(5_000);
    let m = worked_out(
        &via(json!({ "app": "discord", "credential": "c", "to": "1" })).unwrap(),
        &f,
    );
    assert!(m.body.chars().count() <= MAX_TEXT);
    let (_, hook) = action(Messenger::Discord, "discord_webhook", &m);
    assert!(hook["text"].as_str().unwrap().chars().count() <= 2_000);
}

const ASKED: &str = "name: w\ntrigger: manual\nsteps:\n  - name: decide\n    approval:\n      title: 'Refund {{ value.amount }}?'\n      via: { app: slack, credential: team, to: '#refunds' }\n      timeout: 2d\n      on_timeout: continue\n";

#[test]
fn a_step_with_via_reads_and_keeps_where_it_is_sent() {
    let w = Workflow::parse(ASKED).unwrap();
    let Kind::Pause(p) = &w.steps[0].kind else {
        panic!("an approval")
    };
    assert_eq!(p.via.as_ref().map(|v| v.messenger), Some(Messenger::Slack));
    let refused =
        Workflow::parse(&ASKED.replace("to: '#refunds'", "to: '#refunds', colour: red")).unwrap_err();
    assert!(
        refused.contains("steps[0].approval.via.colour") || refused.contains("via.colour"),
        "{refused}"
    );
    let named_sent = "name: w\ntrigger: manual\nsteps:\n  - name: ask\n    form:\n      title: T\n      fields: [{ name: sent }]\n      via: { app: telegram, credential: bot, to: '1' }\n";
    assert!(Workflow::parse(named_sent).unwrap_err().contains("another name"));
}

#[tokio::test]
async fn a_test_run_shows_the_message_it_would_send_and_stands_in_for_the_answer() {
    let w = Workflow::parse(ASKED).unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "amount": 30 })),
        details: Value::Null,
    };
    let record = crate::run::run(&w, &event, &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done);
    let result: Json = serde_json::from_str(&record.steps[0].result.to_json()).unwrap();
    assert_eq!(result["approved"], true);
    let sent = result["sent"].to_string();
    assert!(
        sent.contains("not sent") && sent.contains("chat.postMessage"),
        "{sent}"
    );
    assert!(sent.contains("Refund 30?"), "{sent}");
}

#[tokio::test]
async fn an_email_is_sent_with_an_smtp_credential_only() {
    let w = Workflow::parse(&ASKED.replace(
        "via: { app: slack, credential: team, to: '#refunds' }",
        "via: { app: email, credential: mail, to: 'boss@example.com, deputy@example.com' }",
    ))
    .unwrap();
    let event = Event {
        value: Value::from_json(&json!({ "amount": 30 })),
        details: Value::Null,
    };
    let record = crate::run::run(&w, &event, &DryRun::default()).await;
    assert_eq!(record.outcome, Outcome::Done);
    let shown = record.steps[0].result.to_json();
    assert!(
        shown.contains("deputy@example.com") && shown.contains("choice=approve"),
        "{shown}"
    );
}
