// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Who an input names, and the test list they are checked against.
//!
//! An app's definition marks the inputs that name a person reached (`recipient: phone | email | chat | attendees`);
//! what such an input is given - one value, several separated by commas or semicolons, a list, records with an
//! `email` or a `phone` - is read here into recipients, each of a kind. A recipient is allowed when the test list
//! names it: a phone number by its digits with the country code (`+1 555 0100`, `0015550100` and `15550100` are the
//! same; `555-0100`, without one, is no number the list can vouch for), an e-mail address (its case aside) or its
//! domain, a chat by its id.

use std::collections::BTreeSet;

use openduct_expr::Value;

/// The kinds of recipient an input may be marked as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A phone number: a text message, a call, a WhatsApp message.
    Phone,
    /// An e-mail address (with or without a name before it: `Ada <ada@example.com>`).
    Email,
    /// A chat, a channel or a user of a messenger, by its id.
    Chat,
    /// A calendar event's attendees: e-mail addresses, or records with one. Those not on the list are taken off the
    /// event, not held.
    Attendees,
}

/// What `recipient:` may say.
pub const KINDS: &str = "phone, email, chat or attendees";

impl Kind {
    /// The kind `word` names.
    pub fn read(word: &str) -> Option<Self> {
        Some(match word {
            "phone" => Self::Phone,
            "email" => Self::Email,
            "chat" => Self::Chat,
            "attendees" => Self::Attendees,
            _ => return None,
        })
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Phone => "phone",
            Self::Email => "email",
            Self::Chat => "chat",
            Self::Attendees => "attendees",
        }
    }
}

/// One recipient: its kind, and what names it as the input gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recipient {
    pub kind: Kind,
    pub given: String,
}

/// The most recipients read from one input: more are not looked at (and are not on the list).
const MOST: usize = 500;

/// The recipients an input marked `kind` names in `value`.
pub fn named(kind: Kind, value: &Value) -> Vec<Recipient> {
    let mut out = Vec::new();
    gather(kind, value, &mut out, 0);
    out.truncate(MOST);
    out
}

fn gather(kind: Kind, value: &Value, out: &mut Vec<Recipient>, depth: usize) {
    if depth > 3 || out.len() >= MOST {
        return;
    }
    match value {
        Value::Null => {}
        Value::List(items) => {
            for item in items.iter() {
                gather(kind, item, out, depth + 1);
            }
        }
        // A record names its person by the field its kind reads: an attendee's `email`, a contact's `phone`.
        Value::Record(fields) => {
            let names: &[&str] = match kind {
                Kind::Phone => &[
                    "phone",
                    "phone_number",
                    "number",
                    "mobile",
                    "mobiles",
                    "msisdn",
                    "to",
                ],
                Kind::Email | Kind::Attendees => &["email", "email_address", "address", "to"],
                Kind::Chat => &[
                    "id",
                    "chat_id",
                    "channel",
                    "channel_id",
                    "room_id",
                    "user",
                    "user_id",
                ],
            };
            match names.iter().find_map(|n| fields.get(*n)) {
                Some(found) => gather(kind, found, out, depth + 1),
                // One the guard cannot read is no one on the list: held, never let through.
                None => out.push(Recipient {
                    kind,
                    given: value.to_json(),
                }),
            }
        }
        other => {
            let text = crate::template::as_text(other);
            let text = text.trim();
            // A list written as JSON text, as an input of kind list may come.
            if text.starts_with('[')
                && let Ok(list) = Value::parse_json(text)
            {
                gather(kind, &list, out, depth + 1);
                return;
            }
            // A chat's id holds no commas; numbers and addresses may come several to a text.
            let parts: Vec<&str> = if kind == Kind::Chat {
                vec![text]
            } else {
                text.split([',', ';']).collect()
            };
            for part in parts.into_iter().map(str::trim).filter(|p| !p.is_empty()) {
                out.push(Recipient {
                    kind,
                    given: part.to_owned(),
                });
            }
        }
    }
}

/// A phone number's digits with its country code: `+1 (555) 010-0100` and `0015550100100` are `15550100100`. A
/// number written without one - no `+`, no `00` - is taken as its digits, as a service that wants "digits only, with
/// the country code" is given it. None when it is not a number.
pub fn phone(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text.strip_prefix("tel:").unwrap_or(text);
    if text.is_empty()
        || !text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '.' | '(' | ')'))
        || text.chars().skip(1).any(|c| c == '+')
    {
        return None;
    }
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let digits = if text.starts_with('+') {
        digits
    } else {
        digits.strip_prefix("00").map(str::to_owned).unwrap_or(digits)
    };
    (digits.len() >= 3 && digits.len() <= 15).then_some(digits)
}

/// An e-mail address as it is compared: the address in `Name <address>`, lower case. None when it is not one.
pub fn email(text: &str) -> Option<String> {
    let text = text.trim();
    let inner = match (text.rfind('<'), text.rfind('>')) {
        (Some(open), Some(close)) if open < close => text.get(open + 1..close).unwrap_or_default(),
        _ => text,
    };
    let address = inner.trim().trim_start_matches("mailto:").to_lowercase();
    let (local, domain) = address.split_once('@')?;
    (!local.is_empty() && domain.contains('.') && !address.contains(char::is_whitespace)).then_some(address)
}

/// A domain as the list keeps it: lower case, without a leading `@`.
fn domain(text: &str) -> Option<String> {
    let d = text.trim().trim_start_matches('@').to_lowercase();
    (d.contains('.') && !d.contains(char::is_whitespace) && !d.contains('@')).then_some(d)
}

/// Whom an app's input says it names (`recipient:`), read at `at`.
pub(crate) fn marked(source: Option<&str>, at: &str) -> Result<Option<Kind>, String> {
    source
        .map(|r| Kind::read(r).ok_or_else(|| format!("{at}: recipient is {KINDS}")))
        .transpose()
}

/// A workspace's test list: the phone numbers, e-mail addresses and domains, and chats its runs may reach.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowed {
    phones: BTreeSet<String>,
    emails: BTreeSet<String>,
    domains: BTreeSet<String>,
    chats: BTreeSet<String>,
}

/// The most entries of each kind a test list holds.
pub const MOST_LISTED: usize = 200;

impl Allowed {
    /// The list, each entry checked: a phone number with its country code (`+15550100`), an e-mail address, a domain
    /// (`example.com`: every address at it), a chat's id.
    pub fn new(
        phones: &[String],
        emails: &[String],
        domains: &[String],
        chats: &[String],
    ) -> Result<Self, String> {
        let mut out = Self::default();
        let too_many = [phones, emails, domains, chats]
            .iter()
            .any(|l| l.len() > MOST_LISTED);
        if too_many {
            return Err(format!("at most {MOST_LISTED} of each kind on the test list"));
        }
        for p in phones {
            let t = p.trim();
            if !(t.starts_with('+') || t.starts_with("00")) {
                return Err(format!(
                    "{p:?}: a phone number on the test list is written with its country code (+1 555 0100)"
                ));
            }
            out.phones
                .insert(phone(t).ok_or_else(|| format!("{p:?} is not a phone number"))?);
        }
        for e in emails {
            out.emails
                .insert(email(e).ok_or_else(|| format!("{e:?} is not an e-mail address"))?);
        }
        for d in domains {
            out.domains
                .insert(domain(d).ok_or_else(|| format!("{d:?} is not a domain (example.com)"))?);
        }
        for c in chats {
            let c = c.trim();
            if c.is_empty() || c.len() > 200 {
                return Err("a chat's id: 1 to 200 characters".to_owned());
            }
            out.chats.insert(c.to_lowercase());
        }
        Ok(out)
    }

    /// Whether the list names nothing.
    pub fn is_empty(&self) -> bool {
        self.phones.is_empty() && self.emails.is_empty() && self.domains.is_empty() && self.chats.is_empty()
    }

    /// Whether `r` is on the list.
    pub fn allows(&self, r: &Recipient) -> bool {
        match r.kind {
            Kind::Phone => phone(&r.given).is_some_and(|p| self.phones.contains(&p)),
            Kind::Email | Kind::Attendees => email(&r.given).is_some_and(|e| {
                self.emails.contains(&e) || e.split_once('@').is_some_and(|(_, d)| self.domains.contains(d))
            }),
            Kind::Chat => self.chats.contains(&r.given.trim().to_lowercase()),
        }
    }

    /// The list as the studio shows it.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "phones": self.phones.iter().map(|p| format!("+{p}")).collect::<Vec<_>>(),
            "emails": self.emails, "domains": self.domains, "chats": self.chats,
        })
    }
}

/// The names of inputs that, unmarked, look like they name a person reached: what `openduct app check` asks to be
/// marked on the actions of a service that reaches people.
const LOOKS_LIKE: &[&str] = &[
    "to",
    "cc",
    "bcc",
    "recipient",
    "recipients",
    "receiver",
    "chat_id",
    "phone",
    "phone_number",
    "mobile",
    "to_number",
    "to_email",
    "attendees",
];

/// The actions of `app` that send (or, of a service that reaches people, change anything) with an input that looks
/// like it names a person, and is not marked: `send_sms (to)`.
pub fn unmarked(app: &crate::app_files::AppDef) -> Vec<String> {
    let reaches = super::raw::reaches_people(app);
    app.actions
        .iter()
        .filter(|(name, a)| a.write && (reaches || name.starts_with("send")))
        .filter_map(|(name, a)| {
            let inputs: Vec<&str> = a
                .inputs
                .iter()
                .filter(|i| i.recipient.is_none() && LOOKS_LIKE.contains(&i.name.as_str()))
                .map(|i| i.name.as_str())
                .collect();
            (!inputs.is_empty() && !a.inputs.iter().any(|i| i.recipient.is_some()))
                .then(|| format!("{name} ({})", inputs.join(", ")))
        })
        .collect()
}
