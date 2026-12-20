// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The providers an `email` step sends through with `via`, each by its app's own action - so a provider's sign-in,
//! its address, its refusals and the key it honours are the app's - with the step's fields given as that action's
//! inputs. Each provider's own limits are in `docs/studio/email-and-messengers.md`.

use std::time::Duration;

use base64::Engine as _;
use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::Settings;

/// The names `via` takes besides `smtp`.
pub(crate) const NAMES: &[&str] = &[
    "postmark", "resend", "ses", "sendgrid", "mailgun", "brevo", "mailjet",
];

/// A provider an `email` step sends through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provider {
    Postmark,
    Resend,
    Ses,
    Sendgrid,
    Mailgun,
    Brevo,
    Mailjet,
}

/// A message as a step worked it out, before it goes to a provider.
#[derive(Debug, Clone, Default)]
pub(crate) struct Message {
    pub from: Option<String>,
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub bcc: Vec<String>,
    pub reply_to: Option<String>,
    pub subject: String,
    pub text: Option<String>,
    pub html: Option<String>,
    pub attachments: Vec<crate::files::FileData>,
    pub template: Option<String>,
    pub values: Option<Json>,
    pub stream: Option<String>,
    pub tags: Map<String, Json>,
}

impl Provider {
    /// The provider `via` names.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Some(match name.trim() {
            "postmark" => Self::Postmark,
            "resend" => Self::Resend,
            "ses" => Self::Ses,
            "sendgrid" => Self::Sendgrid,
            "mailgun" => Self::Mailgun,
            "brevo" => Self::Brevo,
            "mailjet" => Self::Mailjet,
            _ => return None,
        })
    }

    /// Its name, as `via` writes it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Postmark => "postmark",
            Self::Resend => "resend",
            Self::Ses => "ses",
            Self::Sendgrid => "sendgrid",
            Self::Mailgun => "mailgun",
            Self::Brevo => "brevo",
            Self::Mailjet => "mailjet",
        }
    }

    /// The app it sends through.
    #[must_use]
    pub fn app(self) -> &'static str {
        match self {
            Self::Ses => "amazon_ses",
            other => other.name(),
        }
    }

    /// The app's action a message is sent by: written out, or from one of the provider's templates.
    #[must_use]
    pub fn action(self, template: bool) -> &'static str {
        match (self, template) {
            (Self::Postmark, true) => "send_with_template",
            (Self::Resend, _) => "create_email",
            _ => "send_email",
        }
    }

    /// How long the provider keeps the key a request carries, doing a repeat of it once: none for a provider that
    /// does not say it keeps one (Resend keeps a key 24 hours: <https://resend.com/docs/dashboard/emails/idempotency-keys>).
    #[must_use]
    pub fn keeps_key(self) -> Option<Duration> {
        match self {
            // A little less than it says, for the clocks.
            Self::Resend => Some(Duration::from_secs(23 * 3600)),
            _ => None,
        }
    }

    fn takes_stream(self) -> bool {
        matches!(self, Self::Postmark | Self::Ses)
    }

    fn takes_tags(self) -> bool {
        !matches!(self, Self::Mailjet)
    }

    fn takes_attachments(self) -> bool {
        !matches!(self, Self::Mailgun)
    }

    /// Whether a template is the provider's number, not its name.
    fn template_is_number(self) -> bool {
        matches!(self, Self::Brevo | Self::Mailjet)
    }

    /// What a step that names it may not say: the settings the provider has no place for.
    pub(crate) fn check(self, s: &Settings, at: &str) -> Result<(), String> {
        if s.stream.is_some() && !self.takes_stream() {
            return Err(format!(
                "{at}.stream: {} has no streams: keep alerts and customer mail apart with a credential (and a \
                 sending domain) for each; postmark and ses take a stream",
                self.name()
            ));
        }
        if s.tags.is_some() && !self.takes_tags() {
            return Err(format!("{at}.tags: {} takes no tags", self.name()));
        }
        Ok(())
    }

    /// The inputs of the app's action that send `m`.
    pub(crate) fn inputs(self, m: &Message) -> Result<Map<String, Json>, String> {
        let from = m.from.clone().filter(|f| !f.trim().is_empty()).ok_or_else(|| {
            format!(
                "from: who it is from, an address {} lets you send from",
                self.name()
            )
        })?;
        if !m.attachments.is_empty() && !self.takes_attachments() {
            return Err(format!(
                "attachments: send files through smtp or another provider than {}",
                self.name()
            ));
        }
        if m.template.is_none() && m.text.is_none() && m.html.is_none() {
            return Err("text, html or both - or a template of the provider's".to_owned());
        }
        let joined = |list: &[String]| (!list.is_empty()).then(|| json!(list.join(", ")));
        let mut i = Map::new();
        let mut put = |name: &str, value: Option<Json>| {
            if let Some(v) = value.filter(|v| !v.is_null()) {
                i.insert(name.to_owned(), v);
            }
        };
        let text = |t: &Option<String>| t.as_ref().map(|t| json!(t));
        let subject = (!m.subject.is_empty()).then(|| json!(m.subject));
        let template = m.template.as_ref().map(|t| {
            if self.template_is_number() {
                t.trim()
                    .parse::<u64>()
                    .map(|n| json!(n))
                    .map_err(|_| format!("template: {}'s templates are numbers, not {t:?}", self.name()))
            } else {
                Ok(json!(t))
            }
        });
        let template = template.transpose()?;
        let values = m.values.clone();
        let tags = (!m.tags.is_empty()).then(|| m.tags.clone());
        let pairs = |names: (&str, &str)| tags.as_ref().map(|t| pairs(t, names));
        match self {
            Self::Postmark => {
                put("from", Some(json!(from)));
                put("to", joined(&m.to));
                put("cc", joined(&m.cc));
                put("bcc", joined(&m.bcc));
                put("reply_to", text(&m.reply_to));
                put("message_stream", text(&m.stream));
                put("metadata", tags.clone().map(Json::Object));
                put(
                    "attachments",
                    files(&m.attachments, ("Name", "Content", "ContentType")),
                );
                match template {
                    Some(t) => {
                        let id = t.as_str().and_then(|t| t.trim().parse::<u64>().ok());
                        match id {
                            Some(n) => put("template_id", Some(json!(n))),
                            None => put("template_alias", Some(t)),
                        }
                        put("model", Some(values.unwrap_or_else(|| json!({}))));
                    }
                    None => {
                        put("subject", subject);
                        put("text", text(&m.text));
                        put("html", text(&m.html));
                    }
                }
            }
            Self::Resend => {
                put("from", Some(json!(from)));
                put("to", Some(json!(m.to)));
                put("cc", (!m.cc.is_empty()).then(|| json!(m.cc)));
                put("bcc", (!m.bcc.is_empty()).then(|| json!(m.bcc)));
                put("reply_to", text(&m.reply_to));
                put("subject", subject);
                put("text", text(&m.text));
                put("html", text(&m.html));
                put("tags", pairs(("name", "value")));
                put(
                    "attachments",
                    files(&m.attachments, ("filename", "content", "content_type")),
                );
                put(
                    "template",
                    template.map(|t| json!({ "id": t, "variables": values.unwrap_or_else(|| json!({})) })),
                );
            }
            Self::Ses => {
                put("from", Some(json!(from)));
                put("to", joined(&m.to));
                put("cc", joined(&m.cc));
                put("bcc", joined(&m.bcc));
                put("reply_to", text(&m.reply_to));
                put("subject", subject);
                put("text", text(&m.text));
                put("html", text(&m.html));
                put("configuration_set", text(&m.stream));
                put("tags", pairs(("Name", "Value")));
                put(
                    "attachments",
                    files(&m.attachments, ("FileName", "RawContent", "ContentType")),
                );
                put("template_name", template);
                put("template_data", values.map(|v| json!(v.to_string())));
            }
            Self::Sendgrid => {
                let (name, address) = named(&from);
                put("from", Some(json!(address)));
                put("from_name", name);
                put("to", joined(&m.to));
                put("cc", joined(&m.cc));
                put("bcc", joined(&m.bcc));
                put("reply_to", text(&m.reply_to));
                put("subject", subject);
                put("text", text(&m.text));
                put("html", text(&m.html));
                put("template_id", template);
                put("template_data", values);
                put("custom_args", tags.clone().map(Json::Object));
                put(
                    "attachments",
                    files(&m.attachments, ("filename", "content", "type")),
                );
            }
            Self::Mailgun => {
                if m.tags.len() > 1 {
                    return Err("tags: mailgun takes one tag a message".to_owned());
                }
                put("from", Some(json!(from)));
                put("to", joined(&m.to));
                put("cc", joined(&m.cc));
                put("bcc", joined(&m.bcc));
                put("reply_to", text(&m.reply_to));
                put("subject", subject);
                put("text", text(&m.text));
                put("html", text(&m.html));
                put("template", template);
                put("template_variables", values.map(|v| json!(v.to_string())));
                put(
                    "tag",
                    m.tags
                        .values()
                        .next()
                        .map(|v| json!(crate::template::as_text(&Value::from_json(v)))),
                );
            }
            Self::Brevo => {
                let (name, address) = named(&from);
                put("sender_email", Some(json!(address)));
                put("sender_name", name);
                put("to", joined(&m.to));
                put("cc", joined(&m.cc));
                put("bcc", joined(&m.bcc));
                put("reply_to", text(&m.reply_to));
                put("subject", subject);
                put("text", text(&m.text));
                put("html", text(&m.html));
                put("template_id", template);
                put("params", values);
                put(
                    "tags",
                    tags.as_ref().map(|t| {
                        json!(
                            t.iter()
                                .map(|(k, v)| format!(
                                    "{k}:{}",
                                    crate::template::as_text(&Value::from_json(v))
                                ))
                                .collect::<Vec<_>>()
                                .join(",")
                        )
                    }),
                );
                put("attachments", files(&m.attachments, ("name", "content", "")));
            }
            Self::Mailjet => {
                let (name, address) = named(&from);
                put("from_email", Some(json!(address)));
                put("from_name", name);
                put("to", joined(&m.to));
                put("cc", joined(&m.cc));
                put("bcc", joined(&m.bcc));
                put("reply_to", text(&m.reply_to));
                put("subject", subject);
                put("text", text(&m.text));
                put("html", text(&m.html));
                put("template_id", template);
                put("variables", values);
                put(
                    "attachments",
                    files(&m.attachments, ("Filename", "Base64Content", "ContentType")),
                );
            }
        }
        Ok(i)
    }

    /// The id the provider gave the message it took, from the action's answer.
    #[must_use]
    pub fn message_id(self, answer: &Json) -> Option<String> {
        let found = match self {
            Self::Postmark => answer.get("MessageID"),
            Self::Resend | Self::Mailgun => answer.get("id"),
            Self::Ses => answer.get("MessageId"),
            Self::Brevo => answer.get("messageId"),
            Self::Mailjet => answer
                .pointer("/To/0/MessageUUID")
                .or_else(|| answer.pointer("/To/0/MessageID")),
            // SendGrid answers 202 with nothing more: its id comes in a header the app does not read.
            Self::Sendgrid => None,
        }?;
        Some(crate::template::as_text(&Value::from_json(found))).filter(|t| !t.is_empty())
    }
}

/// Tags as a provider takes them in JSON: a list of records, each a name and its value as text, under the
/// provider's own names.
fn pairs(tags: &Map<String, Json>, (name, value): (&str, &str)) -> Json {
    Json::Array(
        tags.iter()
            .map(|(k, v)| {
                let mut one = Map::new();
                one.insert(name.to_owned(), json!(k));
                one.insert(
                    value.to_owned(),
                    json!(crate::template::as_text(&Value::from_json(v))),
                );
                Json::Object(one)
            })
            .collect(),
    )
}

/// Files as a provider takes them in JSON: their name, their bytes in Base64, and their type, under the provider's
/// own names (a type's name left empty: the provider reads it from the name).
/// A sender written `Name <address>`, as its name and its address: for a provider that takes them apart.
fn named(from: &str) -> (Option<Json>, String) {
    match (from.rfind('<'), from.rfind('>')) {
        (Some(open), Some(close)) if open < close => {
            let name = from
                .get(..open)
                .unwrap_or_default()
                .trim()
                .trim_matches('"')
                .trim();
            let address = from.get(open + 1..close).unwrap_or_default().trim().to_owned();
            ((!name.is_empty()).then(|| json!(name)), address)
        }
        _ => (None, from.trim().to_owned()),
    }
}

fn files(files: &[crate::files::FileData], (name, content, kind): (&str, &str, &str)) -> Option<Json> {
    if files.is_empty() {
        return None;
    }
    Some(Json::Array(
        files
            .iter()
            .map(|f| {
                let mut one = Map::new();
                one.insert(name.to_owned(), json!(f.name));
                one.insert(
                    content.to_owned(),
                    json!(base64::engine::general_purpose::STANDARD.encode(f.bytes.as_slice())),
                );
                if !kind.is_empty() {
                    one.insert(kind.to_owned(), json!(f.media_type));
                }
                Json::Object(one)
            })
            .collect(),
    ))
}
