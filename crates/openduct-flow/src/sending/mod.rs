// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! E-mail sent once, and never again to an address that bounced or complained.
//!
//! - **One step over any provider.** An `email` step sends through the mail server its credential names (`via:
//!   smtp`, the default) or through a provider's API (`via: postmark`, `resend`, `ses`, `sendgrid`, `mailgun`,
//!   `brevo`, `mailjet`), with the same fields: changing provider changes a credential, not a workflow ([`via`]).
//! - **Sent once.** With `once: <key>`, the workspace's **send ledger** is asked first: a key sent before answers what
//!   was recorded (`already_sent: true`) and sends nothing. A key is taken by one run at a time, on every node, and
//!   kept for `once_for` (30 days unless the step says) ([`ledger`]).
//! - **An unclear outcome is a question, not a second e-mail.** A message that was handed over and never confirmed -
//!   a timeout after the request left, a mail server that went quiet after `DATA` - may have been sent. A provider
//!   that keeps the key it is sent (Resend) is tried again with the same key; any other is marked uncertain, is not
//!   tried again, and goes to CatchErr asking a person, whose Run again sends it anyway.
//! - **Bounces and complaints suppressed.** The workspace's **suppression list** holds the addresses not to mail
//!   (hard bounces, complaints, unsubscribes, a person's own), fed by the providers' delivery events through a
//!   `suppression` step and by hand in the studio. Every send step leaves them out (`suppressed: [{to, reason}]`) and
//!   the run goes on, unless the step says `on_suppressed: fail`. Soft bounces are counted, and an address is
//!   suppressed after a few in a row ([`events`]).
//!
//! Neither keeps a record's values: the ledger holds digests of its keys and addresses, never the text, so it works
//! in Keep nothing too; the list keeps an address as written only where the installation keeps values
//! ([`crate::keep_values`]), and its digest always.

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use crate::model::Tree;
use crate::template::Template;

pub mod domain;
pub mod events; // delivery events read; the suppression step
pub(crate) mod ledger; // the send ledger: once
pub mod meters; // what was sent, held back and suppressed, as totals
pub mod store; // where the ledger and the list are kept
pub(crate) mod via; // the providers an email step sends through

pub use store::{MemorySends, Sends, Write};

#[cfg(test)]
mod tests;

/// How long a key is kept unless the step says.
pub const ONCE_FOR: Duration = Duration::from_secs(30 * 24 * 3600);
/// The longest a key may be kept.
pub const MOST_ONCE_FOR: Duration = Duration::from_secs(400 * 24 * 3600);
/// The longest a `once` key may be, as written.
pub const MAX_ONCE: usize = 512;
/// The words a step's error carries when its message may have been sent: a person checks, and its Run again sends
/// it anyway. A step with tries left does not try again on them.
pub const MAY_HAVE_BEEN_SENT: &str = "may have been sent";

/// What a step does when a recipient is on the suppression list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OnSuppressed {
    /// The others are sent to, and the run goes on (the default).
    #[default]
    Continue,
    /// The step fails, sending nothing.
    Fail,
}

/// What an `email` step, or an app's action that sends e-mail, says beyond its message: how it sends it, and how
/// often.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// The provider it goes through: none for the credential's mail server.
    pub via: Option<via::Provider>,
    /// The key it is sent once under.
    pub once: Option<Template>,
    pub once_for: Duration,
    pub on_suppressed: OnSuppressed,
    /// Who it is from, for a provider (a mail server's credential says it).
    pub from: Option<Template>,
    /// A provider's own template, filled with `values`.
    pub template: Option<Template>,
    pub values: Option<Tree>,
    /// A provider's stream of mail: Postmark's message stream, an SES configuration set.
    pub stream: Option<Template>,
    /// Names and values kept with the message at the provider, to find it by.
    pub tags: Option<Tree>,
}

/// The settings an `email` step reads beside its message.
pub const EMAIL_SETTINGS: &[&str] = &[
    "via",
    "once",
    "once_for",
    "on_suppressed",
    "from",
    "template",
    "values",
    "stream",
    "tags",
];
/// The settings an app's step that sends e-mail reads beside its action's inputs.
pub const APP_SETTINGS: &[&str] = &["once", "once_for", "on_suppressed"];

/// How a step's settings are read: its templates and its values, as the workflow's reader reads them.
pub(crate) struct Readers<T, R>
where
    T: Fn(&Json, &str) -> Result<Template, String>,
    R: Fn(&Json, &str) -> Result<Tree, String>,
{
    pub template: T,
    pub tree: R,
}

/// Reads the sending settings of a step at `at` from its settings `s`; `email`: an `email` step's (all of them),
/// else an app's step's (`once`, `once_for`, `on_suppressed`).
pub(crate) fn read<T, R>(
    s: &Map<String, Json>,
    at: &str,
    email: bool,
    readers: &Readers<T, R>,
) -> Result<Settings, String>
where
    T: Fn(&Json, &str) -> Result<Template, String>,
    R: Fn(&Json, &str) -> Result<Tree, String>,
{
    let template = |name: &str| {
        s.get(name)
            .map(|v| (readers.template)(v, &format!("{at}.{name}")))
            .transpose()
    };
    let tree = |name: &str| {
        s.get(name)
            .map(|v| (readers.tree)(v, &format!("{at}.{name}")))
            .transpose()
    };
    let once_for = match s.get("once_for") {
        None | Some(Json::Null) => ONCE_FOR,
        Some(Json::String(t)) => crate::model::duration(t)
            .filter(|d| *d >= Duration::from_secs(60) && *d <= MOST_ONCE_FOR)
            .ok_or_else(|| format!("{at}.once_for: from 1m to 400d, as 30d or 12h"))?,
        Some(_) => return Err(format!("{at}.once_for: how long a key is kept, as 30d")),
    };
    if s.contains_key("once_for") && !s.contains_key("once") {
        return Err(format!("{at}.once_for: goes with once, the key it keeps"));
    }
    let on_suppressed = match s.get("on_suppressed").and_then(Json::as_str) {
        None => OnSuppressed::Continue,
        Some("continue") => OnSuppressed::Continue,
        Some("fail") => OnSuppressed::Fail,
        Some(other) => {
            return Err(format!(
                "{at}.on_suppressed: continue (the others are sent to) or fail, not {other:?}"
            ));
        }
    };
    let mut settings = Settings {
        once: template("once")?,
        once_for,
        on_suppressed,
        ..Settings::default()
    };
    if !email {
        return Ok(settings);
    }
    settings.via = match s.get("via") {
        None | Some(Json::Null) => None,
        Some(Json::String(name)) if name == "smtp" => None,
        Some(Json::String(name)) => Some(via::Provider::named(name).ok_or_else(|| {
            format!(
                "{at}.via: smtp (the credential's mail server) or {}, not {name:?}",
                via::NAMES.join(", ")
            )
        })?),
        Some(_) => return Err(format!("{at}.via: the provider's name, as postmark")),
    };
    settings.from = template("from")?;
    settings.template = template("template")?;
    settings.values = tree("values")?;
    settings.stream = template("stream")?;
    settings.tags = tree("tags")?;
    if settings.values.is_some() && settings.template.is_none() {
        return Err(format!("{at}.values: go with template, the one they fill in"));
    }
    match settings.via {
        None => {
            for name in ["template", "stream", "tags"] {
                if s.contains_key(name) {
                    return Err(format!(
                        "{at}.{name}: a provider's: set via (postmark, resend, ses, ...) to use it"
                    ));
                }
            }
        }
        Some(provider) => provider.check(&settings, at)?,
    }
    Ok(settings)
}

/// What addresses and keys are digested to: the first 32 hexadecimal digits of the SHA-256 of `text` with the
/// workspace's `salt`, so a digest says nothing of the text, nor of another workspace's.
#[must_use]
pub fn digest(salt: &str, text: &str) -> String {
    let named = format!("openduct-send\n{salt}\n{text}");
    let d = ring::digest::digest(&ring::digest::SHA256, named.as_bytes());
    d.as_ref().iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// An address as it is compared: the mailbox alone (no name), in small letters.
#[must_use]
pub fn address_of(written: &str) -> String {
    let written = written.trim();
    let bare = match (written.rfind('<'), written.rfind('>')) {
        (Some(open), Some(close)) if open < close => written.get(open + 1..close).unwrap_or(written),
        _ => written,
    };
    bare.trim().to_lowercase()
}

/// The digest of an address, as the ledger and the list keep it.
#[must_use]
pub fn address_digest(salt: &str, written: &str) -> String {
    digest(salt, &format!("address:{}", address_of(written)))
}

/// Why an address is on the suppression list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The mailbox does not exist, or never takes mail.
    HardBounce,
    /// The person marked a message as spam.
    Complaint,
    /// The person asked for no more.
    Unsubscribe,
    /// Bounced softly (a full mailbox, a server away) too many times in a row.
    SoftBounces,
    /// Put there by a person.
    Manual,
}

impl Reason {
    /// The word a workflow and the studio read it by.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Self::HardBounce => "hard_bounce",
            Self::Complaint => "complaint",
            Self::Unsubscribe => "unsubscribe",
            Self::SoftBounces => "soft_bounces",
            Self::Manual => "manual",
        }
    }

    /// The reason a word names.
    #[must_use]
    pub fn of_word(word: &str) -> Option<Self> {
        [
            Self::HardBounce,
            Self::Complaint,
            Self::Unsubscribe,
            Self::SoftBounces,
            Self::Manual,
        ]
        .into_iter()
        .find(|r| r.word() == word.trim())
    }
}

/// An address the suppression list holds, or counts soft bounces of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suppressed {
    /// The address's digest ([`address_digest`]).
    pub digest: String,
    /// The address as written: kept only where the installation keeps values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    /// Why it is not mailed: none while only its soft bounces are counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    /// What put it there: a provider's events (`postmark`), a person (`manual`), a provider's own list.
    #[serde(default)]
    pub source: String,
    /// When, in milliseconds since 1970.
    pub at: i64,
    /// Its soft bounces in a row since it was last delivered to.
    #[serde(default)]
    pub soft: u32,
}

impl Suppressed {
    /// Whether it is not to be mailed.
    #[must_use]
    pub fn blocks(&self) -> bool {
        self.reason.is_some()
    }

    /// As the studio and a step show it.
    #[must_use]
    pub fn to_json(&self) -> Json {
        serde_json::json!({
            "digest": self.digest,
            "address": self.address,
            "reason": self.reason.map(Reason::word),
            "source": self.source,
            "at": crate::runner::iso(self.at),
            "soft_bounces": self.soft,
        })
    }
}

/// Where a send stands in the ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Taken by a run that is sending it now.
    Sending,
    /// Sent: the provider took it.
    Sent,
    /// Handed over, and never confirmed: it may have been sent.
    Uncertain,
}

/// One key of the send ledger.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The key's digest.
    pub key: String,
    pub state: State,
    /// The step that holds it: its run, its place and its name, as a digest.
    pub by: String,
    /// The run that sent it, and its step.
    #[serde(default)]
    pub run: String,
    #[serde(default)]
    pub step: String,
    /// `smtp`, or the provider's name.
    #[serde(default)]
    pub provider: String,
    /// The id the provider or the mail server gave the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// Who it went to, as digests.
    #[serde(default)]
    pub to: Vec<String>,
    /// When it was taken, or sent, in milliseconds since 1970.
    pub at: i64,
    /// When the key is forgotten.
    pub until: i64,
    /// It went to a provider that keeps the key it was sent with: sending it again with that key is safe until
    /// `keyed_until`.
    #[serde(default)]
    pub keyed_until: i64,
    /// The steps told it may have been sent: a person's Run again of one of them sends it anyway.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asked: Vec<String>,
}

impl Entry {
    /// As the studio and a step show it.
    #[must_use]
    pub fn to_json(&self) -> Json {
        serde_json::json!({
            "key": self.key,
            "state": match self.state {
                State::Sending => "sending",
                State::Sent => "sent",
                State::Uncertain => "uncertain",
            },
            "run": self.run,
            "step": self.step,
            "provider": self.provider,
            "message_id": self.message_id,
            "sent_at": crate::runner::iso(self.at),
            "until": crate::runner::iso(self.until),
            "recipients": self.to.len(),
        })
    }
}

/// What a store answers, in time.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Whether `name` is a setting of a step of `action` that sends e-mail, not one of its inputs.
pub(crate) fn app_setting(action: &crate::app_files::Action, name: &str) -> bool {
    action.sends_email && APP_SETTINGS.contains(&name)
}

/// The sending settings of a step of `action` that sends e-mail (none for any other action).
pub(crate) fn of_app<T, R>(
    action: &crate::app_files::Action,
    s: &Map<String, Json>,
    at: &str,
    template: T,
    tree: R,
) -> Result<Option<Box<Settings>>, String>
where
    T: Fn(&Json, &str) -> Result<Template, String>,
    R: Fn(&Json, &str) -> Result<Tree, String>,
{
    if !action.sends_email {
        return Ok(None);
    }
    read(s, at, false, &Readers { template, tree }).map(|s| Some(Box::new(s)))
}
