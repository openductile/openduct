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
//!
//! Once it is decided or expires, the question's message is changed to say so, its buttons taken away (`update:
//! false` leaves it); before it expires, `remind:` asks again in its thread ([`remind`], [`follow`]).
//!
//! An approval with `answer: in_chat` is answered by the press of a button in the chat itself, with no page in
//! between, where the messenger's buttons call back ([`in_chat`]); `show:` puts named fields in its message ([`show`]).

use openduct_expr::{Env, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json, json};

use crate::run::Effects;
use crate::template::{Format, Template};

pub(crate) mod files; // the files an approval is about, sent with it
pub(crate) mod follow; // reminders sent, and the message changed once it is decided
pub mod in_chat; // an approval answered by a press in the chat
pub(crate) mod remind; // reminders before it expires, working hours
pub(crate) mod show; // named fields shown in an approval's message

pub(crate) use remind::{Asked, Reminders};

/// The settings `via` takes.
const SETTINGS: &[&str] = &[
    "app",
    "credential",
    "to",
    "team",
    "text",
    "subject",
    "button",
    "update",
    "answer",
    "change",
    "show",
    "files",
];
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
    /// Its message changed once the question is decided or expires (`update: false` leaves it as sent).
    pub update: bool,
    /// Answered by a press of its buttons in the chat, with no page in between (`answer: in_chat`).
    pub in_chat: bool,
    /// A third button, Change: rejected, with a comment that asks for a change (`change: true`, with `in_chat`).
    pub change: bool,
    /// The fields of the run's value its message shows (`show`).
    pub(crate) show: Vec<show::Show>,
    /// The run's files sent with it (`files`): each gives a file, or a list of them.
    pub(crate) files: Vec<Template>,
}

/// Where a question's page is, and who asks: its link, and what a file's link made for it is listed under.
pub(crate) struct Asking<'a> {
    pub link: &'a str,
    pub workflow: &'a str,
    pub step: &'a str,
    /// When the question expires: how long a file's link lasts (7 days at most).
    pub until_ms: i64,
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
    let update = match s.get("update") {
        None | Some(Json::Null) => true,
        Some(Json::Bool(b)) => *b,
        Some(_) => {
            return Err(format!(
                "{at}.update: false leaves the message as sent once it is decided"
            ));
        }
    };
    let in_chat = match text_of(s.get("answer")) {
        None | Some("page") => false,
        Some("in_chat") if in_chat::calls_back(messenger) => true,
        Some("in_chat") => {
            return Err(format!(
                "{at}.answer: in_chat is for telegram, slack, discord and whatsapp, whose buttons call back - {}'s \
                 open the page",
                messenger.app()
            ));
        }
        Some(_) => return Err(format!("{at}.answer: in_chat, or page (the default)")),
    };
    let change = match s.get("change") {
        None | Some(Json::Null | Json::Bool(false)) => false,
        Some(Json::Bool(true)) if in_chat => true,
        Some(Json::Bool(true)) => {
            return Err(format!(
                "{at}.change: a Change button answers in the chat (answer: in_chat)"
            ));
        }
        Some(_) => return Err(format!("{at}.change: true adds a Change button")),
    };
    Ok(Via {
        messenger,
        credential,
        to,
        team,
        text: template("text")?,
        subject,
        button,
        update,
        in_chat,
        change,
        show: show::read(s.get("show"), &format!("{at}.show"), how)?,
        files: match s.get("files") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::String(t)) => vec![file_template(t, &format!("{at}.files"), how)?],
            Some(Json::Array(list)) if (1..=files::MAX_FILES).contains(&list.len()) => list
                .iter()
                .enumerate()
                .map(|(i, t)| match t {
                    Json::String(t) => file_template(t, &format!("{at}.files[{i}]"), how),
                    _ => Err(format!("{at}.files[{i}]: a formula giving a run's file")),
                })
                .collect::<Result<_, _>>()?,
            Some(_) => {
                return Err(format!(
                    "{at}.files: a formula giving a run's file, or a list of up to {} of them",
                    files::MAX_FILES
                ));
            }
        },
    })
}

/// A formula of `via.files`: it gives a run's file, so it is one.
fn file_template(t: &str, at: &str, how: (&str, Format)) -> Result<Template, String> {
    if !crate::template::is_worked_out(t) {
        return Err(format!(
            "{at}: a formula giving a run's file, as '{{{{ steps.render.file }}}}'"
        ));
    }
    Template::read(t, how.0, how.1).map_err(|e| format!("{at}: {e}"))
}

/// A button of the message: its label, its address, and whether it says yes (`primary`) or no (`danger`) - or, for
/// one answered in the chat, the press it calls back with instead of an address ([`in_chat`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Button {
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    pub style: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub data: String,
}

impl Button {
    /// Slack's button: a link, or one that calls back with its press.
    pub(crate) fn slack(&self, i: usize) -> Json {
        let mut b = Map::new();
        b.insert("type".to_owned(), json!("button"));
        b.insert(
            "text".to_owned(),
            json!({ "type": "plain_text", "text": self.label }),
        );
        if self.data.is_empty() {
            b.insert("url".to_owned(), json!(self.url));
        } else {
            b.insert("action_id".to_owned(), json!(format!("openduct-{i}")));
            b.insert("value".to_owned(), json!(self.data));
        }
        if matches!(self.style.as_str(), "primary" | "danger") {
            b.insert("style".to_owned(), json!(self.style));
        }
        Json::Object(b)
    }

    /// Telegram's button under a message (an inline keyboard's).
    pub(crate) fn telegram(&self) -> Json {
        if self.data.is_empty() {
            json!({ "text": self.label, "url": self.url })
        } else {
            json!({ "text": self.label, "callback_data": self.data })
        }
    }

    /// Discord's button: a link, or a bot's that calls back (green for yes, red for no, grey otherwise).
    pub(crate) fn discord(&self) -> Json {
        if self.data.is_empty() {
            return json!({ "type": 2, "style": 5, "label": self.label, "url": self.url });
        }
        let style = match self.style.as_str() {
            "primary" => 3,
            "danger" => 4,
            _ => 2,
        };
        json!({ "type": 2, "style": style, "label": self.label, "custom_id": self.data })
    }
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

pub(crate) fn cut(text: &str, most: usize) -> String {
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
    let mut body = match &via.text {
        Some(_) => render(&via.text, "text")?,
        None => form.description.clone(),
    };
    // The fields of the run's value it shows.
    if !via.show.is_empty() {
        let value: Json = serde_json::from_str(&env.value.to_json()).unwrap_or(Json::Null);
        let shown = show::lines(&via.show, &value, env)?;
        body = if body.trim().is_empty() {
            shown
        } else {
            format!("{body}\n\n{shown}")
        };
    }
    // What an approval is about, on a line of its own at the end.
    if let Some(about) = form.approval.as_ref().map(|a| &a.about).filter(|a| !a.is_empty()) {
        body = if body.trim().is_empty() {
            format!("About: {about}")
        } else {
            format!("{body}\n\nAbout: {about}")
        };
    }
    let choose = |choice: &str| {
        let joiner = if link.contains('?') { '&' } else { '?' };
        format!("{link}{joiner}choice={choice}")
    };
    let buttons = match &form.approval {
        // A button for each answer it offers - approve and reject, or its own choices.
        Some(a) => a
            .offered()
            .into_iter()
            .map(|o| Button {
                label: cut(&o.label, MAX_LABEL),
                url: choose(&o.value),
                style: o.style.to_owned(),
                data: String::new(),
            })
            .collect(),
        None => vec![Button {
            label: via.button.clone(),
            url: link.to_owned(),
            style: "primary".to_owned(),
            data: String::new(),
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
            let elements: Vec<Json> = m.buttons.iter().enumerate().map(|(i, b)| b.slack(i)).collect();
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
            let row: Vec<Json> = m.buttons.iter().map(Button::telegram).collect();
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
            let row: Vec<Json> = m.buttons.iter().map(Button::discord).collect();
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
        // Reply buttons, when it is answered in the chat (their titles at most 20 characters, the text 1,024).
        Messenger::WhatsApp if m.buttons.iter().any(|b| !b.data.is_empty()) => {
            let buttons: Vec<Json> = m
                .buttons
                .iter()
                .map(|b| json!({ "id": b.data, "title": cut(&b.label, 20) }))
                .collect();
            (
                "send_buttons",
                json!({ "to": m.to, "text": cut(&plain(m), 1_024), "buttons": buttons }),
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

/// Asks the question of a form step or an approval whose page is at `link`: the message sent - its buttons pressed in
/// the chat, when it answers there and the run is one that waits - and what the messenger answered.
pub(crate) async fn ask(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    via: &Via,
    form: &crate::forms::Form,
    asking: &Asking<'_>,
    env: &Env<'_>,
) -> Result<(Message, Value), String> {
    let link = asking.link;
    let mut m = message(via, form, link, env)?;
    let token = link
        .rsplit_once("/waits/")
        .map(|(_, t)| t)
        .filter(|t| crate::waits::is_token(t));
    if let (true, Some(approval), Some(waits), Some(token)) =
        (via.in_chat, &form.approval, effects.waits(), token)
    {
        let presses = waits.presses(token, via.change).await?;
        m.buttons = in_chat::buttons(approval, &presses);
    }
    // The files it is about: uploaded with it where they fit, a link to each other one.
    let attached = if via.files.is_empty() {
        files::Attached::default()
    } else {
        let kind = effects.credential(&via.credential)?.kind;
        let named = files::named(effects, files, via, env).await?;
        files::attached(effects, via, &kind, named, asking).await
    };
    if !attached.lines.is_empty() {
        let lines = attached.lines.join("\n");
        m.body = if m.body.trim().is_empty() {
            lines
        } else {
            format!("{}\n\n{lines}", m.body)
        };
    }
    let answer = send(effects, files, via, &m, (link, &attached.uploads), env).await?;
    Ok((m, answer))
}

/// Sends `m`, the question of a form step or an approval whose page is at `link`: what the messenger answered.
async fn send(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    via: &Via,
    m: &Message,
    (link, uploads): (&str, &[files::Upload]),
    env: &Env<'_>,
) -> Result<Value, String> {
    let m = m.clone();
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
        // Its own message id, so a reminder or the word that it was decided goes in the same conversation.
        let message_id = follow::message_id(&credential, link);
        let request = crate::run::EmailRequest {
            credential,
            to,
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: None,
            subject: crate::app_files::one_line::joined(&m.subject),
            text: Some(text),
            html: Some(html),
            attachments: uploads.iter().map(|u| u.data.clone()).collect(),
            message_id,
            in_reply_to: None,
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
    if m.buttons.iter().any(|b| !b.data.is_empty()) && credential.kind.ends_with("_webhook") {
        return Err(format!(
            "via: {} is a webhook: a button answered in the chat needs a bot's credential",
            via.credential
        ));
    }
    let (name, inputs) = action(via.messenger, &credential.kind, &m);
    if uploads.is_empty() {
        return run_action(effects, files, (app, &via.credential), name, inputs, env).await;
    }
    files::send_with(effects, files, (app, via), (name, inputs), (&m, uploads), env).await
}

/// Runs an app's action with these inputs, through the credential named: what it answered.
pub(crate) async fn run_action(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    (app, credential): (&'static crate::app_files::AppDef, &str),
    name: &str,
    inputs: Json,
    env: &Env<'_>,
) -> Result<Value, String> {
    let mut given = Vec::new();
    if let Json::Object(fields) = inputs {
        for (k, v) in fields {
            given.push((k, crate::model::Tree::Literal(v)));
        }
    }
    let defined = crate::model::Defined {
        app,
        action: name.to_owned(),
        credential: credential.to_owned(),
        inputs: given,
        sending: None,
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
