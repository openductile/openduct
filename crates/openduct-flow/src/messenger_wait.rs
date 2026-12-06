// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Asking in a messenger, and waiting for the answer: a form step or an approval with `via:` sends its question to
//! Slack, Microsoft Teams, Telegram, Discord, Google Chat, WhatsApp or e-mail - through the workspace's own credential
//! for that app - with buttons that open its one-time page (an approval's Approve and Reject, a form's Answer). The
//! run then waits as any form or approval does (see [`crate::waits`]): kept on the log, going on with the first
//! answer, or as its `timeout` and `on_timeout` say when none comes.
//!
//! The buttons are links, so they work in every messenger with nothing to set up at the messenger's end. A link
//! opened by a messenger's preview answers nothing: the page it opens takes the answer with one more press.
//!
//! This is a reply that lets a waiting run go on - not a messenger starting a workflow.

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use crate::run::Effects;
use crate::template::{Format, Template};

/// The settings `via` takes.
const SETTINGS: &[&str] = &["app", "credential", "to", "team", "text", "subject", "button"];
/// The longest message sent, in characters (Discord takes 2,000; the others more).
const MAX_TEXT: usize = 1_900;
/// The longest button label.
const MAX_LABEL: usize = 75;

/// Where a question is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Messenger {
    Slack,
    Teams,
    Telegram,
    Discord,
    GoogleChat,
    WhatsApp,
    Email,
}

impl Messenger {
    fn read(name: &str) -> Option<Self> {
        Some(match name {
            "slack" => Self::Slack,
            "teams" => Self::Teams,
            "telegram" => Self::Telegram,
            "discord" => Self::Discord,
            "google_chat" => Self::GoogleChat,
            "whatsapp" => Self::WhatsApp,
            "email" => Self::Email,
            _ => return None,
        })
    }

    /// The app it is sent through (e-mail: the `email` step's SMTP credential).
    pub fn app(self) -> &'static str {
        match self {
            Self::Slack => "slack",
            Self::Teams => "teams",
            Self::Telegram => "telegram",
            Self::Discord => "discord",
            Self::GoogleChat => "google_chat",
            Self::WhatsApp => "whatsapp",
            Self::Email => "email",
        }
    }

    /// Whether it needs to know whom it is sent to whatever the credential (a webhook's credential has its place).
    fn needs_to(self) -> bool {
        matches!(self, Self::Telegram | Self::WhatsApp | Self::Email)
    }
}

/// How a form step or an approval is sent to a messenger.
#[derive(Debug, Clone)]
pub struct Via {
    pub messenger: Messenger,
    /// The credential, by name: the app's (a bot token, a webhook, a sign-in), or for e-mail an SMTP one.
    pub credential: String,
    /// Whom it is sent to: a channel, a chat, a number, a space, e-mail addresses.
    to: Option<Template>,
    /// Teams: the team whose channel `to` is (none: `to` is a chat).
    team: Option<Template>,
    /// The message (none: the form's title and description).
    text: Option<Template>,
    /// E-mail: its subject (none: the form's title).
    subject: Option<Template>,
    /// A form's button in the message.
    button: String,
}

fn text_of(v: Option<&Json>) -> Option<&str> {
    v.and_then(Json::as_str)
}

/// Reads `via`; `how` says what its `{{ }}` hold.
pub(crate) fn read(source: &Json, at: &str, how: (&str, Format)) -> Result<Via, String> {
    let s = source.as_object().ok_or_else(|| {
        format!("{at}: where the question is sent, as {{app: slack, credential: team, to: '#ops'}}")
    })?;
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of via ({})",
            SETTINGS.join(", ")
        ));
    }
    let name = text_of(s.get("app")).unwrap_or_default();
    let messenger = Messenger::read(name).ok_or_else(|| {
        format!("{at}.app: slack, teams, telegram, discord, google_chat, whatsapp or email, not {name:?}")
    })?;
    let credential = text_of(s.get("credential"))
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| {
            format!(
                "{at}.credential: the {} credential it is sent with",
                messenger.app()
            )
        })?
        .to_owned();
    let template = |key: &str| -> Result<Option<Template>, String> {
        match s.get(key) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::String(t)) if t.len() <= 4_000 => Template::read(t, how.0, how.1)
                .map(Some)
                .map_err(|e| format!("{at}.{key}: {e}")),
            Some(Json::Number(n)) => Ok(Some(Template::text(&n.to_string()))),
            Some(_) => Err(format!("{at}.{key}: text of at most 4000 characters")),
        }
    };
    let to = template("to")?;
    if to.is_none() && messenger.needs_to() {
        return Err(format!(
            "{at}.to: whom it is sent to ({})",
            match messenger {
                Messenger::Telegram => "the chat's id, or @channel",
                Messenger::WhatsApp => "the number, with its country code",
                _ => "e-mail addresses",
            }
        ));
    }
    let team = template("team")?;
    if team.is_some() && messenger != Messenger::Teams {
        return Err(format!("{at}.team: only Teams has teams"));
    }
    let subject = template("subject")?;
    if subject.is_some() && messenger != Messenger::Email {
        return Err(format!("{at}.subject: only an e-mail has a subject"));
    }
    let button = match text_of(s.get("button")) {
        None => "Answer".to_owned(),
        Some(b) if !b.trim().is_empty() && b.chars().count() <= MAX_LABEL => b.to_owned(),
        Some(_) => return Err(format!("{at}.button: 1 to {MAX_LABEL} characters")),
    };
    Ok(Via {
        messenger,
        credential,
        to,
        team,
        text: template("text")?,
        subject,
        button,
    })
}

/// A button of the message: its label, its address, and whether it says yes (`primary`) or no (`danger`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Button {
    pub label: String,
    pub url: String,
    pub style: &'static str,
}

/// The message, worked out for the run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Message {
    pub title: String,
    /// The words under the title (`via.text` instead of the form's description, when given).
    pub body: String,
    pub buttons: Vec<Button>,
    pub to: String,
    pub team: String,
    pub subject: String,
}

fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(most.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The message for a form whose page is at `link`: an approval's two buttons (each opening the page with its choice
/// made), or a form's one.
pub(crate) fn message(
    via: &Via,
    form: &crate::forms::Form,
    link: &str,
    env: &Env<'_>,
) -> Result<Message, String> {
    let render = |t: &Option<Template>, what: &str| -> Result<String, String> {
        t.as_ref()
            .map(|t| t.render(env).map_err(|e| format!("via.{what}: {e}")))
            .transpose()
            .map(Option::unwrap_or_default)
    };
    let body = match &via.text {
        Some(_) => render(&via.text, "text")?,
        None => form.description.clone(),
    };
    let choose = |choice: &str| {
        let joiner = if link.contains('?') { '&' } else { '?' };
        format!("{link}{joiner}choice={choice}")
    };
    let buttons = match &form.approval {
        Some(a) => vec![
            Button {
                label: cut(&a.approve, MAX_LABEL),
                url: choose("approve"),
                style: "primary",
            },
            Button {
                label: cut(&a.reject, MAX_LABEL),
                url: choose("reject"),
                style: "danger",
            },
        ],
        None => vec![Button {
            label: via.button.clone(),
            url: link.to_owned(),
            style: "primary",
        }],
    };
    let to = render(&via.to, "to")?.trim().to_owned();
    if to.is_empty() && via.messenger.needs_to() {
        return Err("via.to: worked out to nothing: whom is it sent to?".to_owned());
    }
    Ok(Message {
        title: cut(&form.title, 300),
        body: cut(&body, MAX_TEXT),
        buttons,
        to,
        team: render(&via.team, "team")?.trim().to_owned(),
        subject: match &via.subject {
            Some(_) => render(&via.subject, "subject")?,
            None => form.title.clone(),
        },
    })
}

/// The title and the words, as plain text.
fn plain(m: &Message) -> String {
    if m.body.is_empty() {
        m.title.clone()
    } else {
        format!("{}\n\n{}", m.title, m.body)
    }
}

/// Text with each button as `label: address`, for messengers that show addresses as links.
fn with_links(m: &Message) -> String {
    let links: Vec<String> = m
        .buttons
        .iter()
        .map(|b| format!("{}: {}", b.label, b.url))
        .collect();
    format!("{}\n\n{}", plain(m), links.join("\n"))
}

/// Slack's mrkdwn: `&`, `<` and `>` written so they show as themselves.
fn slack_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Markdown's link text: brackets that would end it written so they show.
fn link_text(text: &str) -> String {
    text.replace('[', "(").replace(']', ")")
}

/// The app's action and its inputs that send `m`; `kind` is the credential's (a bot or a webhook, a sign-in).
pub(crate) fn action(messenger: Messenger, kind: &str, m: &Message) -> (&'static str, Json) {
    let mut inputs = match messenger {
        Messenger::Slack => {
            let elements: Vec<Json> = m
                .buttons
                .iter()
                .map(|b| json!({ "type": "button", "text": { "type": "plain_text", "text": b.label }, "url": b.url, "style": b.style }))
                .collect();
            let words = if m.body.is_empty() {
                format!("*{}*", slack_text(&m.title))
            } else {
                format!("*{}*\n{}", slack_text(&m.title), slack_text(&m.body))
            };
            (
                "send",
                json!({
                    "text": plain(m),
                    "channel": m.to,
                    "blocks": [
                        { "type": "section", "text": { "type": "mrkdwn", "text": words } },
                        { "type": "actions", "elements": elements },
                    ],
                }),
            )
        }
        Messenger::Telegram => {
            let row: Vec<Json> = m
                .buttons
                .iter()
                .map(|b| json!({ "text": b.label, "url": b.url }))
                .collect();
            (
                "send",
                json!({ "chat_id": m.to, "text": plain(m), "buttons": [row] }),
            )
        }
        Messenger::Discord if kind == "discord_webhook" => {
            let links: Vec<String> = m
                .buttons
                .iter()
                .map(|b| format!("[{}](<{}>)", link_text(&b.label), b.url))
                .collect();
            (
                "send",
                json!({ "text": cut(&format!("{}\n\n{}", plain(m), links.join("  ·  ")), 2_000) }),
            )
        }
        Messenger::Discord => {
            let row: Vec<Json> = m
                .buttons
                .iter()
                .map(|b| json!({ "type": 2, "style": 5, "label": b.label, "url": b.url }))
                .collect();
            (
                "send_message",
                json!({
                    "channel_id": m.to,
                    "text": cut(&plain(m), 2_000),
                    "components": [{ "type": 1, "components": row }],
                }),
            )
        }
        Messenger::Teams if kind == "teams_webhook" => {
            let links: Vec<String> = m
                .buttons
                .iter()
                .map(|b| format!("[{}]({})", link_text(&b.label), b.url))
                .collect();
            (
                "send",
                json!({ "text": format!("**{}**\n\n{}\n\n{}", m.title, m.body, links.join(" · ")) }),
            )
        }
        Messenger::Teams => {
            let actions: Vec<Json> = m
                .buttons
                .iter()
                .map(|b| {
                    let style = if b.style == "danger" {
                        "destructive"
                    } else {
                        "positive"
                    };
                    json!({ "type": "Action.OpenUrl", "title": b.label, "url": b.url, "style": style })
                })
                .collect();
            let mut body = vec![
                json!({ "type": "TextBlock", "text": m.title, "weight": "Bolder", "size": "Medium", "wrap": true }),
            ];
            if !m.body.is_empty() {
                body.push(json!({ "type": "TextBlock", "text": m.body, "wrap": true }));
            }
            let card = json!({
                "type": "AdaptiveCard",
                "$schema": "http://adaptivecards.io/schemas/adaptive-card.json",
                "version": "1.4",
                "body": body,
                "actions": actions,
            });
            let mut inputs = json!({ "card": card });
            if let Some(fields) = inputs.as_object_mut() {
                if m.team.is_empty() {
                    fields.insert("chat_id".to_owned(), json!(m.to));
                } else {
                    fields.insert("team_id".to_owned(), json!(m.team));
                    fields.insert("channel_id".to_owned(), json!(m.to));
                }
            }
            ("post_card", inputs)
        }
        Messenger::GoogleChat => {
            let buttons: Vec<Json> = m
                .buttons
                .iter()
                .map(|b| json!({ "text": b.label, "onClick": { "openLink": { "url": b.url } } }))
                .collect();
            let mut widgets = Vec::new();
            if !m.body.is_empty() {
                widgets.push(json!({ "textParagraph": { "text": m.body } }));
            }
            widgets.push(json!({ "buttonList": { "buttons": buttons } }));
            let card = json!({ "header": { "title": m.title }, "sections": [{ "widgets": widgets }] });
            (
                "send_card",
                json!({ "card": card, "text": m.title, "space": m.to }),
            )
        }
        Messenger::WhatsApp => ("send", json!({ "to": m.to, "text": with_links(m) })),
        // E-mail is not an app's action: see `email`.
        Messenger::Email => ("", Json::Null),
    };
    // An empty place is left out: a webhook's credential has its own.
    if let Json::Object(fields) = &mut inputs.1 {
        fields.retain(|_, v| v.as_str() != Some(""));
    }
    inputs
}

/// The e-mail that sends `m`: its plain text and its HTML, each button a link.
pub(crate) fn email(m: &Message) -> (String, String) {
    let escape = |t: &str| {
        t.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let buttons: Vec<String> = m
        .buttons
        .iter()
        .map(|b| {
            let colour = if b.style == "danger" { "#b42318" } else { "#0b5fbf" };
            format!(
                "<a href=\"{}\" style=\"display:inline-block;padding:10px 18px;margin:0 8px 8px 0;border-radius:6px;\
                 background:{colour};color:#ffffff;text-decoration:none;font-weight:600\">{}</a>",
                escape(&b.url),
                escape(&b.label)
            )
        })
        .collect();
    let body = escape(&m.body).replace('\n', "<br>");
    let html = format!(
        "<div style=\"font-family:system-ui,sans-serif;font-size:15px;line-height:1.5;color:#0b111a\">\
         <h2 style=\"font-size:18px;margin:0 0 12px\">{}</h2><p style=\"margin:0 0 16px\">{body}</p><p>{}</p>\
         <p style=\"color:#5d6472;font-size:13px\">Each button opens a page where the answer is sent.</p></div>",
        escape(&m.title),
        buttons.join("")
    );
    (with_links(m), html)
}

/// Sends the question of a form step or an approval whose page is at `link`: what the messenger answered.
pub(crate) async fn send(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    via: &Via,
    form: &crate::forms::Form,
    link: &str,
    env: &Env<'_>,
) -> Result<Value, String> {
    let m = message(via, form, link, env)?;
    let credential = effects.credential(&via.credential)?;
    if via.messenger == Messenger::Email {
        if !matches!(credential.kind.as_str(), "smtp" | "test") {
            return Err(format!(
                "via: {} is a {} credential: an e-mail is sent with an smtp one",
                via.credential, credential.kind
            ));
        }
        let (text, html) = email(&m);
        let to: Vec<String> =
            m.to.split([',', ';'])
                .map(str::trim)
                .filter(|a| !a.is_empty())
                .map(str::to_owned)
                .collect();
        let request = crate::run::EmailRequest {
            credential,
            to,
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: None,
            subject: m.subject.clone(),
            text: Some(text),
            html: Some(html),
            attachments: Vec::new(),
        };
        return effects.email(request).await;
    }
    let app = crate::app_files::find(via.messenger.app())
        .ok_or_else(|| format!("via: the {} app is not installed", via.messenger.app()))?;
    // A webhook's credential has its place; a bot's or a sign-in's is told where.
    if m.to.is_empty() && !credential.kind.ends_with("_webhook") && credential.kind != "test" {
        return Err(format!(
            "via.to: where {} sends it - a {} credential has no place of its own",
            app.name, credential.kind
        ));
    }
    let (name, inputs) = action(via.messenger, &credential.kind, &m);
    let mut given = Vec::new();
    if let Json::Object(fields) = inputs {
        for (k, v) in fields {
            given.push((k, crate::model::Tree::Literal(v)));
        }
    }
    let defined = crate::model::Defined {
        app,
        action: name.to_owned(),
        credential: via.credential.clone(),
        inputs: given,
    };
    crate::run::defined::run(effects, files, &defined, env)
        .await
        .map_err(|e| format!("via {}: {e}", app.name))
}

/// `via` settings taken out of a form step's or an approval's, to be read apart.
pub(crate) fn split(s: &Map<String, Json>) -> (Map<String, Json>, Option<&Json>) {
    let mut rest = s.clone();
    let via = s.get("via");
    rest.remove("via");
    (rest, via)
}

#[cfg(test)]
#[path = "messenger_wait_tests.rs"]
mod tests;
