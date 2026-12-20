// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's action, checked by its workspace's guard before anything is sent: whom its marked inputs reach, held whole
//! when one is not on the test list; a calendar event's attendees not on it taken off; the service told to send no
//! invitation; the text and subject marked `[TEST]`.

use openduct_expr::{Record, Value};
use serde_json::{Value as Json, json};

use super::recipients::{Kind, named};
use super::{Guard, MARK, NOT_ON_THE_LIST, held, identities, say};
use crate::app_files::{Action, AppDef};
use crate::apps::Credential;

/// What the guard makes of an action about to be sent.
#[derive(Debug)]
pub(crate) enum Checked {
    /// Sent, with these inputs: marked, attendees not on the list taken off, invitations off.
    Go(Value),
    /// Held: the step's result, and nothing sent.
    Held(Value),
}

/// The inputs a test send's `[TEST]` mark goes at the start of: its text and its subject (an event's title).
const MARKED: &[&str] = &[
    "text", "message", "body", "content", "caption", "html", "subject", "title", "summary",
];

/// `inputs` of `action` (of `app`, sent with `credential`) as `guard` lets them go - or the held step's result.
pub(crate) fn check(
    guard: Option<&Guard>,
    app: &AppDef,
    action: &Action,
    credential: &Credential,
    inputs: Value,
) -> Checked {
    let Some(guard) = guard else {
        return Checked::Go(inputs);
    };
    let Value::Record(given) = &inputs else {
        return Checked::Go(inputs);
    };
    // Reading reaches no one.
    if !action.write {
        return Checked::Go(inputs);
    }
    let marked: Vec<(&str, Kind)> = action
        .inputs
        .iter()
        .filter_map(|i| i.recipient.map(|k| (i.name.as_str(), k)))
        .collect();
    if !guard.holds() {
        // Where sends are not held: one to a test customer is said, for the daily check.
        let reached = marked.iter().any(|(name, kind)| {
            given
                .get(*name)
                .is_some_and(|v| named(*kind, v).iter().any(|r| guard.identities.named(r)))
        });
        if reached {
            say(identities::FIELD, Value::Bool(true));
        }
        return Checked::Go(inputs);
    }
    // An action of a service that reaches people, which marks no one: the guard cannot tell whom it reaches, so it
    // is held, unless the workspace's admin allowed its host.
    if marked.is_empty() {
        return match unchecked(guard, app, action, credential, &inputs) {
            Some(held) => Checked::Held(held),
            None => Checked::Go(inputs),
        };
    }
    let mut fields: Record = (**given).clone();
    let mut blocked: Vec<String> = Vec::new();
    let (mut removed, mut checked) = (0usize, 0usize);
    for (name, kind) in &marked {
        let Some(value) = given.get(*name) else {
            continue;
        };
        if *kind == Kind::Attendees {
            let (kept, taken) = attendees_kept(guard, value);
            removed += taken;
            fields.insert((*name).to_owned(), kept);
            continue;
        }
        for r in named(*kind, value) {
            checked += 1;
            if !guard.allows(&r) && !blocked.contains(&r.given) {
                blocked.push(r.given);
            }
        }
    }
    // Its recipients left empty, the service sends to whom it knows (a reservation's guest, an invoice's customer):
    // no one the guard can check, so held as an action that marks no one is.
    if checked == 0 && marked.iter().any(|(_, kind)| *kind != Kind::Attendees) {
        return match held_unless_allowed(guard, app, action, credential, &inputs) {
            Some(held) => Checked::Held(held),
            None => Checked::Go(inputs),
        };
    }
    if !blocked.is_empty() {
        return Checked::Held(held(
            would_send(app, action, credential, &inputs),
            &blocked,
            NOT_ON_THE_LIST,
        ));
    }
    // The switch that has the service tell the people named (a calendar's invitations): off, whatever was given.
    for input in action.inputs.iter().filter(|i| i.notifies) {
        fields.insert(input.name.clone(), Value::Bool(false));
    }
    if guard.mark && (!marked.is_empty() || super::raw::reaches_people(app)) {
        for name in MARKED {
            if let Some(Value::Text(t)) = fields.get(*name)
                && !t.trim().is_empty()
                && !t.starts_with(MARK.trim_end())
            {
                let text = format!("{MARK}{t}");
                fields.insert((*name).to_owned(), Value::text(text.as_str()));
            }
        }
    }
    if removed > 0 {
        say("attendees_removed", Value::from_json(&json!(removed)));
    }
    Checked::Go(Value::record(fields))
}

/// The held result of an action that marks no recipient, of an app whose service reaches people (messaging, e-mail,
/// chat, notifications); none for any other app's, or one whose host (or app id) the workspace allows.
fn unchecked(
    guard: &Guard,
    app: &AppDef,
    action: &Action,
    credential: &Credential,
    inputs: &Value,
) -> Option<Value> {
    if !super::raw::reaches_people(app) {
        return None;
    }
    held_unless_allowed(guard, app, action, credential, inputs)
}

/// What an action that names no one would have sent, held - none when the workspace allows its host (or app id).
fn held_unless_allowed(
    guard: &Guard,
    app: &AppDef,
    action: &Action,
    credential: &Credential,
    inputs: &Value,
) -> Option<Value> {
    let shown = would_send(app, action, credential, inputs);
    let host = shown
        .get("url")
        .and_then(|u| u.as_str())
        .and_then(|u| reqwest::Url::parse(u).ok())
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase));
    let allowed = guard.raw_hosts.iter().any(|h| {
        h.eq_ignore_ascii_case(&app.id)
            || host
                .as_deref()
                .is_some_and(|host| crate::app_files::host_matches(h, host))
    });
    if allowed {
        return None;
    }
    let why = format!(
        "{}'s action names no one the send guard can check: allow {} (allow_raw) to let it go",
        app.name,
        host.as_deref().unwrap_or(app.id.as_str())
    );
    Some(held(shown, &[], &why))
}

/// The attendees on the test list (or test customers), and how many were taken off.
fn attendees_kept(guard: &Guard, value: &Value) -> (Value, usize) {
    let allowed = |v: &Value| {
        let found = named(Kind::Attendees, v);
        !found.is_empty() && found.iter().all(|r| guard.allows(r))
    };
    match value {
        Value::List(items) => {
            let kept: Vec<Value> = items.iter().filter(|v| allowed(v)).cloned().collect();
            let taken = items.len() - kept.len();
            (Value::list(kept), taken)
        }
        Value::Null => (Value::Null, 0),
        Value::Record(_) if allowed(value) => (value.clone(), 0),
        Value::Record(_) => (Value::Null, 1),
        other => {
            let all = named(Kind::Attendees, other);
            let kept: Vec<&str> = all
                .iter()
                .filter(|r| guard.allows(r))
                .map(|r| r.given.as_str())
                .collect();
            let taken = all.len() - kept.len();
            if taken == 0 {
                return (other.clone(), 0);
            }
            // A list written as JSON text stays a list.
            let text = crate::template::as_text(other);
            if text.trim_start().starts_with('[') {
                let list: Vec<Value> = kept.iter().map(|k| Value::text(*k)).collect();
                return (Value::list(list), taken);
            }
            (Value::text(kept.join(", ").as_str()), taken)
        }
    }
}

/// What an action would have sent, as a test run shows it: its request made with the credential's secrets as •••.
fn would_send(app: &AppDef, action: &Action, credential: &Credential, inputs: &Value) -> Json {
    let given: Json = serde_json::from_str(&inputs.to_json()).unwrap_or(Json::Null);
    if let Some(tool) = &action.mcp {
        return json!({ "tool": tool, "arguments": given });
    }
    let masked = masked(app, credential);
    let shown = match crate::app_files::request(app, action, &masked, inputs, &Value::Null) {
        Ok(request) => super::raw::shown(&request),
        Err(_) => json!({ "app": app.id, "inputs": given }),
    };
    // Whatever a secret was made into on its way (a signature, a header of its own name) is not shown either.
    let mut text = shown.to_string();
    for (name, value) in &credential.fields {
        if value.len() >= 4 && masked.fields.get(name).is_some_and(|m| m == crate::apps::MASK) {
            text = text.replace(value.as_str(), crate::apps::MASK);
        }
    }
    serde_json::from_str(&text).unwrap_or(shown)
}

/// The credential with every secret its sign-in names (and its kind's, and any token kept beside them) as •••.
fn masked(app: &AppDef, credential: &Credential) -> Credential {
    let mut out = credential.masked();
    let secret = |name: &str| {
        crate::app_files::TOKEN_FIELDS.contains(&name)
            || app
                .sign_in(&credential.kind)
                .is_some_and(|s| s.fields.iter().any(|f| f.name == name && f.secret))
    };
    for (name, value) in out.fields.iter_mut() {
        if secret(name) && !value.is_empty() {
            *value = crate::apps::MASK.to_owned();
        }
    }
    out
}
