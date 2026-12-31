// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A question asked in a messenger, followed up: its reminders sent where it went - a reply in its Slack thread, a
//! reply to its Telegram message, a reply in its Teams or Google Chat thread, a reply on Discord, an e-mail in the same
//! conversation (its `In-Reply-To`) - and, once it is decided or expires, its message changed to say so with its
//! buttons taken away, so nobody presses a button that does nothing: Slack's `chat.update`, Telegram's
//! `editMessageText`, the Teams card and the Google Chat card updated, the Discord message edited. WhatsApp and e-mail
//! cannot change a message sent: they get a short follow-up instead. The reminders' copies are changed the same way.
//!
//! What is kept of a message sent, to answer it or change it later, is where it is (its ids), never what it says.

use chrono_tz::Tz;
use openduct_expr::{Env, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};

use super::remind::{Asked, Place, Reminder};
use super::{Button, Message, Messenger, cut, email, plain, slack_text, with_links};
use crate::run::Effects;

/// A message a reminder sent: where it went and where it is, to change it once the question is decided.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Copy {
    pub place: Place,
    pub ids: Json,
}

/// Where a message is, from what its messenger answered when it was sent: Slack's channel and `ts`, Telegram's chat
/// and message id, Discord's channel and message id, the Teams message's id, the Google Chat message's name and
/// thread. Nothing of what it says.
pub(crate) fn ids(messenger: Messenger, answer: &Json) -> Json {
    // A messenger's step answers `{sent, answer}` or `{sent, message}`; its other actions answer as the service does.
    let inner = answer
        .get("answer")
        .or_else(|| answer.get("message"))
        .filter(|v| v.is_object())
        .unwrap_or(answer);
    let text = |v: Option<&Json>| match v {
        Some(Json::String(s)) => Some(s.clone()),
        Some(Json::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    let field = |name: &str| text(inner.get(name));
    let out = match messenger {
        Messenger::Slack => json!({ "channel": field("channel"), "ts": field("ts") }),
        Messenger::Telegram => {
            // A photo, a video or a document: its words are its caption.
            let captioned = ["photo", "video", "document", "animation"]
                .iter()
                .any(|k| inner.get(*k).is_some());
            json!({
                "chat_id": text(inner.pointer("/chat/id")),
                "message_id": text(inner.get("message_id")),
                "caption": captioned.then(|| "true".to_owned()),
            })
        }
        Messenger::Discord => json!({ "channel_id": field("channel_id"), "message_id": field("id") }),
        Messenger::Teams => json!({ "message_id": field("id") }),
        Messenger::GoogleChat => {
            json!({ "name": field("name"), "thread": text(inner.pointer("/thread/name")) })
        }
        Messenger::WhatsApp => json!({ "message_id": text(inner.pointer("/messages/0/id")) }),
        Messenger::Email => json!({}),
    };
    match out {
        Json::Object(fields) => Json::Object(fields.into_iter().filter(|(_, v)| !v.is_null()).collect()),
        other => other,
    }
}

fn id<'a>(ids: &'a Json, name: &str) -> Option<&'a str> {
    ids.get(name).and_then(Json::as_str).filter(|s| !s.is_empty())
}

/// An e-mail question's own `Message-ID` (without `<>`), made from its page's token and the domain it is sent from: a reminder and
/// the word that it was decided answer it.
pub(crate) fn message_id(credential: &crate::Credential, link: &str) -> Option<String> {
    let from = credential.fields.get("from")?;
    let domain = from.rsplit_once('@')?.1.trim_end_matches(['>', ' ']).trim();
    let token = link.rsplit('/').next()?.split('?').next()?;
    (!domain.is_empty() && crate::waits::is_token(token)).then(|| format!("openduct.{token}@{domain}"))
}

/// A Slack message's blocks: its words, then its buttons or a line of its own (the decision).
fn slack_blocks(title: &str, body: &str, buttons: &[Button], status: Option<&str>) -> Json {
    let words = if body.is_empty() {
        format!("*{}*", slack_text(title))
    } else {
        format!("*{}*\n{}", slack_text(title), slack_text(body))
    };
    let mut blocks = vec![json!({ "type": "section", "text": { "type": "mrkdwn", "text": words } })];
    if !buttons.is_empty() {
        let elements: Vec<Json> = buttons.iter().enumerate().map(|(i, b)| b.slack(i)).collect();
        blocks.push(json!({ "type": "actions", "elements": elements }));
    }
    if let Some(status) = status {
        blocks.push(
            json!({ "type": "context", "elements": [{ "type": "mrkdwn", "text": slack_text(status) }] }),
        );
    }
    Json::Array(blocks)
}

/// A Teams or Google Chat card that says what was decided: the question, then the decision, no buttons.
fn closed_card(messenger: Messenger, title: &str, body: &str, status: &str) -> Json {
    if messenger == Messenger::GoogleChat {
        let mut widgets = Vec::new();
        if !body.is_empty() {
            widgets.push(json!({ "textParagraph": { "text": body } }));
        }
        widgets.push(json!({ "textParagraph": { "text": status } }));
        return json!({ "header": { "title": title }, "sections": [{ "widgets": widgets }] });
    }
    let mut blocks = vec![
        json!({ "type": "TextBlock", "text": title, "weight": "Bolder", "size": "Medium", "wrap": true }),
    ];
    if !body.is_empty() {
        blocks.push(json!({ "type": "TextBlock", "text": body, "wrap": true }));
    }
    blocks.push(json!({ "type": "TextBlock", "text": status, "wrap": true, "weight": "Bolder" }));
    json!({
        "type": "AdaptiveCard",
        "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
        "version": "1.4",
        "body": blocks,
    })
}

/// The message a reminder sends in the question's place: its words, with the question's buttons.
fn reminder_message(asked: &Asked, place: &Place, text: &str) -> Message {
    Message {
        title: cut(text, 300),
        body: String::new(),
        buttons: asked.buttons.clone(),
        to: place.to.clone(),
        team: place.team.clone(),
        subject: if place.subject.is_empty() {
            asked.title.clone()
        } else {
            place.subject.clone()
        },
    }
}

/// The action and inputs that send a reminder in the question's thread (`ids`: where the question is), its words with
/// the question's buttons; `kind` is the credential's. A webhook's credential cannot answer in a thread: it sends a
/// new message with the buttons.
pub(crate) fn reminder_action(
    messenger: Messenger,
    kind: &str,
    ids: &Json,
    m: &Message,
) -> (&'static str, Json) {
    let webhook = kind.ends_with("_webhook");
    let inputs = match messenger {
        Messenger::Slack if !webhook => match (id(ids, "channel"), id(ids, "ts")) {
            (Some(channel), Some(ts)) => Some((
                "reply",
                json!({ "channel": channel, "thread_ts": ts, "text": plain(m),
                        "blocks": slack_blocks(&m.title, &m.body, &m.buttons, None) }),
            )),
            _ => None,
        },
        Messenger::Telegram => {
            let row: Vec<Json> = m.buttons.iter().map(Button::telegram).collect();
            let mut inputs =
                json!({ "chat_id": id(ids, "chat_id").unwrap_or(&m.to), "text": plain(m), "buttons": [row] });
            if let (Some(answers), Some(fields)) = (id(ids, "message_id"), inputs.as_object_mut()) {
                fields.insert("reply_to".to_owned(), json!(answers));
            }
            Some(("send", inputs))
        }
        Messenger::Discord if !webhook => match (id(ids, "channel_id"), id(ids, "message_id")) {
            (Some(channel), Some(message)) => {
                let row: Vec<Json> = m.buttons.iter().map(Button::discord).collect();
                Some((
                    "reply",
                    json!({ "channel_id": channel, "message_id": message, "text": cut(&plain(m), 2_000),
                            "components": [{ "type": 1, "components": row }] }),
                ))
            }
            _ => None,
        },
        Messenger::Teams if !webhook && !m.team.is_empty() => id(ids, "message_id").map(|message| {
            let links: Vec<String> = m
                .buttons
                .iter()
                .map(|b| format!("<a href=\"{}\">{}</a>", b.url, b.label))
                .collect();
            (
                "reply_in_thread",
                json!({ "team_id": m.team, "channel_id": m.to, "message_id": message, "format": "html",
                        "text": format!("{}<br>{}", m.title, links.join(" · ")) }),
            )
        }),
        Messenger::GoogleChat if !webhook => id(ids, "thread").map(|thread| {
            (
                "reply_in_thread",
                json!({ "space": m.to, "thread": thread, "text": with_links(m) }),
            )
        }),
        _ => None,
    };
    inputs.unwrap_or_else(|| super::action(messenger, kind, m))
}

/// The action and inputs that change a message (`ids`) to say what was decided (`status`), its buttons taken away -
/// or, where a message cannot be changed (WhatsApp, a webhook's), a short follow-up. None when there is nothing to do.
pub(crate) fn closed_action(
    messenger: Messenger,
    kind: &str,
    ids: &Json,
    (title, body): (&str, &str),
    place: &Place,
    status: &str,
) -> Option<(&'static str, Json)> {
    let webhook = kind.ends_with("_webhook");
    let both = if body.is_empty() {
        format!("{title}\n\n{status}")
    } else {
        format!("{title}\n\n{body}\n\n{status}")
    };
    let follow_up = format!("{title}: {status}");
    let inputs = match messenger {
        Messenger::Slack if !webhook => {
            let (channel, ts) = (id(ids, "channel")?, id(ids, "ts")?);
            (
                "update",
                json!({ "channel": channel, "ts": ts, "text": follow_up, "blocks": slack_blocks(title, body, &[], Some(status)) }),
            )
        }
        Messenger::Telegram => {
            let message = id(ids, "message_id")?;
            let chat = id(ids, "chat_id").unwrap_or(&place.to);
            if id(ids, "caption").is_some() {
                (
                    "edit_caption",
                    json!({ "chat_id": chat, "message_id": message, "caption": cut(&both, 1_024) }),
                )
            } else {
                (
                    "edit_message",
                    json!({ "chat_id": chat, "message_id": message, "text": both }),
                )
            }
        }
        Messenger::Discord if !webhook => {
            let (channel, message) = (id(ids, "channel_id")?, id(ids, "message_id")?);
            (
                "edit_message",
                json!({ "channel_id": channel, "message_id": message, "text": cut(&both, 2_000), "components": [] }),
            )
        }
        Messenger::Teams if !webhook => {
            let mut inputs = json!({ "message_id": id(ids, "message_id")?, "card": closed_card(messenger, title, body, status) });
            if let Some(fields) = inputs.as_object_mut() {
                if place.team.is_empty() {
                    fields.insert("chat_id".to_owned(), json!(place.to));
                } else {
                    fields.insert("team_id".to_owned(), json!(place.team));
                    fields.insert("channel_id".to_owned(), json!(place.to));
                }
            }
            ("update_card", inputs)
        }
        Messenger::GoogleChat if !webhook => (
            "update_card",
            json!({ "name": id(ids, "name")?, "text": title, "card": closed_card(messenger, title, body, status) }),
        ),
        Messenger::WhatsApp => ("send", json!({ "to": place.to, "text": follow_up })),
        Messenger::Email => return None,
        // A webhook's message stays as sent: the decision follows it.
        _ => ("send", json!({ "text": follow_up })),
    };
    Some(inputs)
}

/// What a question came to, in one line: `✅ Approved by anna@example.com at 14:03 UTC on Sat 14 Dec (edited)`,
/// `❌ Rejected by …`, `⌛ Expired at 16:00 UTC on Sat 14 Dec: nobody answered`. `by` is who answered it (`answer`,
/// `timeout`), `answer` what was answered, `at` when.
pub(crate) fn status(kind: &str, by: &str, answer: &Json, at: i64, zone: Tz) -> String {
    let when = crate::working_hours::shown(at, zone);
    if by == "timeout" {
        return format!("⌛ Expired at {when}: nobody answered");
    }
    let who = answer
        .get("answered_by")
        .and_then(Json::as_str)
        .filter(|w| !w.is_empty())
        .map(|w| format!(" by {w}"))
        .unwrap_or_default();
    let edited = answer
        .get("edited")
        .and_then(Json::as_array)
        .is_some_and(|e| !e.is_empty());
    let edited = if edited { " (edited)" } else { "" };
    let decision = answer.get("decision").and_then(Json::as_str).unwrap_or_default();
    match (kind, decision) {
        ("approval", "rejected") => format!("❌ Rejected{who} at {when}{edited}"),
        ("approval", "approved") => format!("✅ Approved{who} at {when}{edited}"),
        ("approval", other) if !other.is_empty() => {
            format!("☑️ {}{who} at {when}{edited}", first_upper(other))
        }
        _ => format!("✅ Answered{who} at {when}{edited}"),
    }
}

fn first_upper(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Runs a messenger's action with its credential: what it answered.
async fn run(effects: &dyn Effects, place: &Place, name: &str, inputs: Json) -> Result<Json, String> {
    let messenger = place
        .messenger()
        .ok_or_else(|| format!("{}: not a messenger", place.app))?;
    let app = crate::app_files::find(messenger.app())
        .ok_or_else(|| format!("the {} app is not installed", messenger.app()))?;
    let files = crate::files::RunFiles::default();
    let names: Vec<(String, Value)> = Vec::new();
    let env = Env {
        value: &Value::Null,
        message: &Value::Null,
        names: &names,
    };
    let answer = super::run_action(effects, &files, (app, &place.credential), name, inputs, &env).await?;
    Ok(serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null))
}

/// An e-mail in the question's conversation: a reminder with its buttons, or the word that it was decided.
async fn mail(
    effects: &dyn Effects,
    place: &Place,
    answers: Option<String>,
    m: &Message,
) -> Result<(), String> {
    let credential = effects.credential(&place.credential)?;
    let (text, html) = email(m);
    let subject = if m.subject.starts_with("Re: ") {
        m.subject.clone()
    } else {
        format!("Re: {}", m.subject)
    };
    let request = crate::run::EmailRequest {
        credential,
        to: place
            .to
            .split([',', ';'])
            .map(str::trim)
            .filter(|a| !a.is_empty())
            .map(str::to_owned)
            .collect(),
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: None,
        subject: crate::app_files::one_line::joined(&subject),
        text: Some(text),
        html: Some(html),
        attachments: Vec::new(),
        message_id: None,
        in_reply_to: answers,
    };
    effects.email(request).await.map(drop)
}

/// The question's own e-mail id, from its page's token: a follow-up answers it.
fn question_id(effects: &dyn Effects, place: &Place, token: &str) -> Option<String> {
    let credential = effects.credential(&place.credential).ok()?;
    message_id(&credential, &format!("/waits/{token}"))
}

/// Sends reminder `r` of the question (`sent`: what its messenger answered when it went) - in its thread, and to its
/// `to` too: where each copy went, to change it once the question is decided.
pub(crate) async fn remind(
    effects: &dyn Effects,
    asked: &Asked,
    sent: Option<&Json>,
    r: &Reminder,
    token: &str,
) -> Result<Vec<Copy>, String> {
    let mut copies = Vec::new();
    let mut failed = Vec::new();
    if let Some(place) = &asked.place {
        let m = reminder_message(asked, place, &r.text);
        match place.messenger() {
            Some(Messenger::Email) => {
                if let Err(e) = mail(effects, place, question_id(effects, place, token), &m).await {
                    failed.push(e);
                }
            }
            Some(messenger) => {
                let kind = effects.credential(&place.credential)?.kind;
                let question = sent.map(|s| ids(messenger, s)).unwrap_or(Json::Null);
                let (name, inputs) = reminder_action(messenger, &kind, &question, &m);
                match run(effects, place, name, inputs).await {
                    Ok(answer) => copies.push(Copy {
                        place: place.clone(),
                        ids: ids(messenger, &answer),
                    }),
                    Err(e) => failed.push(e),
                }
            }
            None => {}
        }
    }
    // Escalation: the reminder asks someone else too, as a question of its own.
    if let Some(to) = &r.to {
        let mut m = reminder_message(asked, to, &r.text);
        m.body = asked.title.clone();
        match to.messenger() {
            Some(Messenger::Email) => {
                if let Err(e) = mail(effects, to, None, &m).await {
                    failed.push(e);
                }
            }
            Some(messenger) => {
                let kind = effects.credential(&to.credential)?.kind;
                let (name, inputs) = super::action(messenger, &kind, &m);
                match run(effects, to, name, inputs).await {
                    Ok(answer) => copies.push(Copy {
                        place: to.clone(),
                        ids: ids(messenger, &answer),
                    }),
                    Err(e) => failed.push(e),
                }
            }
            None => {}
        }
    }
    if copies.is_empty() && !failed.is_empty() {
        return Err(failed.join("; "));
    }
    for e in failed {
        tracing::warn!(error = e, "a reminder could not be sent everywhere");
    }
    Ok(copies)
}

/// Changes the question's message and its reminders' copies to say what it came to (`status`). What cannot be
/// changed is logged, never the run's failure: the answer is in.
pub(crate) async fn closed(
    effects: &dyn Effects,
    asked: &Asked,
    sent: Option<&Json>,
    copies: &[Copy],
    status: &str,
    token: &str,
) {
    if !asked.update {
        return;
    }
    let mut changes: Vec<(&Place, Json, (&str, &str))> = Vec::new();
    if let Some(place) = &asked.place {
        let messenger = place.messenger();
        let question = match (messenger, sent) {
            (Some(m), Some(s)) => ids(m, s),
            _ => Json::Null,
        };
        changes.push((place, question, (&asked.title, &asked.body)));
    }
    for copy in copies {
        changes.push((&copy.place, copy.ids.clone(), (&asked.title, "")));
    }
    for (n, (place, at, words)) in changes.into_iter().enumerate() {
        let Some(messenger) = place.messenger() else {
            continue;
        };
        let done = if messenger == Messenger::Email {
            // One word in the conversation, for the question alone.
            if n > 0 {
                continue;
            }
            let m = Message {
                title: format!("{}: {status}", words.0),
                body: String::new(),
                buttons: Vec::new(),
                to: place.to.clone(),
                team: String::new(),
                subject: if place.subject.is_empty() {
                    asked.title.clone()
                } else {
                    place.subject.clone()
                },
            };
            mail(effects, place, question_id(effects, place, token), &m).await
        } else {
            let kind = match effects.credential(&place.credential) {
                Ok(c) => c.kind,
                Err(e) => {
                    tracing::warn!(error = e, "a question's message could not be changed");
                    continue;
                }
            };
            // A follow-up message (WhatsApp, a webhook's) is sent once, for the question alone.
            let follows_up = matches!(messenger, Messenger::WhatsApp) || kind.ends_with("_webhook");
            if follows_up && n > 0 {
                continue;
            }
            match closed_action(messenger, &kind, &at, words, place, status) {
                Some((name, inputs)) => run(effects, place, name, inputs).await.map(drop),
                None => Ok(()),
            }
        };
        if let Err(e) = done {
            tracing::warn!(
                error = e,
                app = place.app.as_str(),
                "a question's message could not be changed to say what it came to"
            );
        }
    }
}

#[cfg(test)]
#[path = "follow_tests.rs"]
mod tests;
