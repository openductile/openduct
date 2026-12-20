// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A trigger's events lined up by who sent them. Written beside a webhook's or an app's own settings:
//!
//! - `key:` who sent an event (a formula over it): one sender's runs go one after another, in the order their events
//!   came, while other senders' go at once. A messaging app's trigger has one of its own - the sender, or the chat.
//! - `gather:` a sender's quick messages gathered into one run. The first event opens a window; each event of the
//!   same sender within `wait` holds it open longer, never past `most` from the first, nor past `max_events`. The run
//!   is given the last event, with all of them in `value.gathered` and their texts in `value.gathered_text`.
//! - `one_at_a_time:` a run of a sender that waits - for a person, a time - still holds the sender: what the sender
//!   sends meanwhile runs after it.
//!
//! ```yaml
//! trigger:
//!   whatsapp:
//!     when: new_message
//!     credential: shop
//!     gather: { wait: 4s, most: 30s, max_events: 20 }
//!     one_at_a_time: true
//! ```
//!
//! The runner does the rest (`runner/gather.rs`, `runner/lanes.rs`); here the settings are read and checked.

use std::time::Duration;

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json};

use super::{Kind, Step, Trigger, duration, text};
use crate::template::Template;

/// How long a window waits for the sender's next event, how long it stays open at most, and how many events it
/// holds, unless the trigger says.
pub(super) const WAIT: Duration = Duration::from_secs(4);
pub(super) const MOST: Duration = Duration::from_secs(30);
pub(super) const MAX_EVENTS: u32 = 20;
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_MOST: Duration = Duration::from_secs(600);
const MOST_EVENTS: u32 = 100;
/// The longest key kept as it is: a longer one is kept as its digest.
pub(super) const MAX_KEY_BYTES: usize = 200;

/// The settings read here, from beside a trigger's own.
pub(super) const SETTINGS: &[&str] = &["key", "gather", "one_at_a_time"];

/// A formula over an event, compared by what is written.
#[derive(Debug, Clone)]
pub struct Formula {
    source: String,
    template: Template,
}

impl PartialEq for Formula {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Eq for Formula {}

impl Formula {
    /// The formula as written.
    pub fn source(&self) -> &str {
        &self.source
    }

    fn written(source: &str) -> Self {
        Self {
            source: source.to_owned(),
            // Compiled with the rest of the file ([`compile`]).
            template: Template::text(""),
        }
    }
}

/// How a trigger's events are lined up: none of it written, each event on its own.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Lane {
    /// Who sent an event; none: its app's own (a messaging app's sender), or none at all.
    pub key: Option<Formula>,
    pub gather: Option<Gather>,
    pub one_at_a_time: bool,
}

/// A sender's quick messages gathered into one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gather {
    /// How long the window waits for the sender's next event.
    pub wait: Duration,
    /// How long it stays open at most, from the first event.
    pub most: Duration,
    /// The most events one run gathers.
    pub max_events: u32,
    /// An event's text, for `value.gathered_text`; none: its app's own, or its `text`, `body`, `message` or `content`.
    pub text: Option<Formula>,
}

impl Default for Gather {
    fn default() -> Self {
        Self {
            wait: WAIT,
            most: MOST,
            max_events: MAX_EVENTS,
            text: None,
        }
    }
}

/// The lane settings taken from beside a trigger's own (`settings`, as written): all of them for a webhook or an app
/// (`lines_up`); for another kind, whose `key` may be its own setting, the rest.
pub(super) fn take(settings: &mut Map<String, Json>, lines_up: bool) -> Map<String, Json> {
    SETTINGS
        .iter()
        .filter(|k| lines_up || **k != "key")
        .filter_map(|k| settings.remove(*k).map(|v| ((*k).to_owned(), v)))
        .collect()
}

/// `key`, `gather` and `one_at_a_time` as written beside a trigger of `kind`.
pub(super) fn read(kind: &str, s: &Map<String, Json>, trigger: &Trigger) -> Result<Lane, String> {
    if s.is_empty() {
        return Ok(Lane::default());
    }
    if !matches!(trigger, Trigger::Webhook { .. } | Trigger::App(_)) {
        let first = s.keys().next().map_or("key", String::as_str);
        return Err(format!(
            "{kind}.{first}: only a webhook's or an app's events are lined up by who sent them"
        ));
    }
    let key = match s.get("key") {
        None | Some(Json::Null) => None,
        Some(Json::String(k)) if crate::template::is_worked_out(k) => Some(Formula::written(k.trim())),
        Some(_) => {
            return Err(format!(
                "{kind}.key: who sent an event, as a formula over it in {{{{ }}}} - {{{{ value.from }}}}"
            ));
        }
    };
    let gather = match s.get("gather") {
        None | Some(Json::Null | Json::Bool(false)) => None,
        Some(Json::Bool(true)) => Some(Gather::default()),
        Some(Json::Object(g)) => Some(gather(kind, g)?),
        Some(_) => {
            return Err(format!(
                "{kind}.gather: {{ wait: 4s, most: 30s, max_events: 20 }} - or true for those"
            ));
        }
    };
    let one_at_a_time = match s.get("one_at_a_time") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(_) => return Err(format!("{kind}.one_at_a_time: true or false")),
    };
    let lane = Lane {
        key,
        gather,
        one_at_a_time,
    };
    if (lane.gather.is_some() || lane.one_at_a_time) && lane.key.is_none() && own_key(trigger).is_none() {
        let what = if lane.gather.is_some() {
            "gather"
        } else {
            "one_at_a_time"
        };
        return Err(format!(
            "{kind}.{what}: needs who sent each event - a key, as key: '{{{{ value.from }}}}'"
        ));
    }
    if let (
        Trigger::Webhook {
            stream, idempotency, ..
        },
        Some(_),
    ) = (trigger, &lane.gather)
        && (stream.is_some() || idempotency.is_some())
    {
        return Err(format!(
            "{kind}.gather: a gathered call has no run of its own: not with stream or idempotency"
        ));
    }
    Ok(lane)
}

fn gather(kind: &str, g: &Map<String, Json>) -> Result<Gather, String> {
    if let Some(k) = g
        .keys()
        .find(|k| !["wait", "most", "max_events", "text"].contains(&k.as_str()))
    {
        return Err(format!(
            "{kind}.gather.{k}: not a setting (wait, most, max_events, text)"
        ));
    }
    let span = |name: &str, default: Duration, longest: Duration| match text(g.get(name)) {
        None => Ok(default),
        Some(t) => duration(t)
            .filter(|d| *d >= Duration::from_secs(1) && *d <= longest)
            .ok_or_else(|| {
                format!(
                    "{kind}.gather.{name}: a time, as 4s or 1m: 1s to {}s",
                    longest.as_secs()
                )
            }),
    };
    let wait = span("wait", WAIT, LONGEST_WAIT)?;
    let most = span("most", MOST.max(wait), LONGEST_MOST)?;
    if most < wait {
        return Err(format!(
            "{kind}.gather.most: at least its wait - how long the window stays open at most"
        ));
    }
    let max_events = match g.get("max_events") {
        None | Some(Json::Null) => MAX_EVENTS,
        Some(n) => n
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (2..=MOST_EVENTS).contains(n))
            .ok_or_else(|| format!("{kind}.gather.max_events: 2 to {MOST_EVENTS}"))?,
    };
    let text = match g.get("text") {
        None | Some(Json::Null) => None,
        Some(Json::String(t)) if crate::template::is_worked_out(t) => Some(Formula::written(t.trim())),
        Some(_) => {
            return Err(format!(
                "{kind}.gather.text: an event's text, as a formula in {{{{ }}}} - {{{{ value.message.text }}}}"
            ));
        }
    };
    Ok(Gather {
        wait,
        most,
        max_events,
        text,
    })
}

/// The lane's formulas compiled as the file's other fields are (`template` reads one).
pub(super) fn compile(
    lane: &mut Lane,
    at: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<(), String> {
    if let Some(key) = &mut lane.key {
        key.template = template(&Json::String(key.source.clone()), &format!("{at}.key"))?;
    }
    if let Some(text) = lane.gather.as_mut().and_then(|g| g.text.as_mut()) {
        text.template = template(&Json::String(text.source.clone()), &format!("{at}.gather.text"))?;
    }
    Ok(())
}

/// A webhook's run answers its caller (a respond step): its calls are not gathered, each waits for its own answer.
pub(super) fn checked(trigger: &Trigger, lane: &Lane, steps: &[Step]) -> Result<(), String> {
    if lane.gather.is_some() && matches!(trigger, Trigger::Webhook { .. }) && responds(steps) {
        return Err(
            "trigger: webhook.gather: a run that answers its caller (a respond step) is not gathered - each call \
             waits for its own answer"
                .to_owned(),
        );
    }
    Ok(())
}

fn responds(steps: &[Step]) -> bool {
    steps.iter().any(|s| match &s.kind {
        Kind::Respond(_) => true,
        Kind::If { then, otherwise, .. } => responds(then) || responds(otherwise),
        Kind::ForEach { steps, .. } => responds(steps),
        Kind::Parallel(branches) => branches.iter().any(|b| responds(&b.steps)),
        Kind::Repeat(r) => responds(&r.steps),
        Kind::Switch { cases, otherwise } => cases.iter().any(|c| responds(&c.steps)) || responds(otherwise),
        _ => false,
    })
}

/// The app's own key for its trigger's events (a messaging app's sender or chat), if it has one.
fn own_key(trigger: &Trigger) -> Option<&'static openduct_expr::Compiled> {
    match trigger {
        Trigger::App(t) => t.definition()?.1.key.as_ref(),
        _ => None,
    }
}

fn env_names(details: &Value) -> Vec<(String, Value)> {
    vec![("trigger".to_owned(), details.clone())]
}

impl super::Named {
    /// Who sent an event, as its runs are lined up by: the trigger's key, or its app's own; none when there is none,
    /// or it gives nothing. A key longer than [`MAX_KEY_BYTES`] is kept as its digest.
    pub fn key_of(&self, value: &Json, details: &Json) -> Option<String> {
        let (value, details) = (Value::from_json(value), Value::from_json(details));
        let names = env_names(&details);
        let env = Env {
            value: &value,
            message: &Value::Null,
            names: &names,
        };
        let got = match &self.lane.key {
            Some(key) => key.template.value(&env).ok()?,
            None => own_key(&self.trigger)?.evaluate(&env).ok()?,
        };
        let key = crate::template::as_text(&got).trim().to_owned();
        if key.is_empty() {
            return None;
        }
        if key.len() <= MAX_KEY_BYTES {
            return Some(key);
        }
        let digest = ring::digest::digest(&ring::digest::SHA256, key.as_bytes());
        Some(format!(
            "sha256:{}",
            digest
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        ))
    }

    /// An event's details with who sent it (`trigger.key`), when its trigger says: the run sees it, and its event is
    /// written under it - one sender's in one place, in order.
    pub fn keyed(&self, value: &Json, mut details: Json) -> Json {
        if let (Some(key), Some(fields)) = (self.key_of(value, &details), details.as_object_mut()) {
            fields.insert("key".to_owned(), Json::String(key));
        }
        details
    }

    /// An event's text, for a gathered run's `value.gathered_text`: the trigger's `gather.text`, its app's own, or
    /// the event itself when it is text, or its `text`, `body`, `message` or `content`.
    pub(crate) fn text_of(&self, value: &Value, details: &Value) -> Option<String> {
        let names = env_names(details);
        let env = Env {
            value,
            message: &Value::Null,
            names: &names,
        };
        let written = self.lane.gather.as_ref().and_then(|g| g.text.as_ref());
        let own = match &self.trigger {
            Trigger::App(t) => t.definition().and_then(|(_, d)| d.text.as_ref()),
            _ => None,
        };
        let got = match (written, own) {
            (Some(text), _) => text.template.value(&env).ok(),
            (None, Some(own)) => own.evaluate(&env).ok(),
            (None, None) => match value {
                Value::Text(_) => Some(value.clone()),
                Value::Record(fields) => ["text", "body", "message", "content"]
                    .iter()
                    .find_map(|n| fields.get(*n).filter(|v| matches!(v, Value::Text(_))).cloned()),
                _ => None,
            },
        }?;
        let text = crate::template::as_text(&got);
        (!text.trim().is_empty()).then_some(text)
    }
}

#[cfg(test)]
#[path = "lane_tests.rs"]
mod tests;
