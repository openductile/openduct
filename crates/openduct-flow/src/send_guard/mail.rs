// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `email` step (and an approval's question sent by e-mail), checked by its workspace's guard: every address of
//! its `to`, `cc` and `bcc` on the test list - sent, its subject and text marked `[TEST]`; any one not on it - held
//! whole.

use openduct_expr::Value;

use super::recipients::{Kind, Recipient};
use super::{Guard, MARK, NOT_ON_THE_LIST, held, identities, say};
use crate::run::EmailRequest;

/// `request` as `guard` lets it go, or the held step's result.
pub(crate) fn checked(guard: Option<&Guard>, mut request: EmailRequest) -> Result<EmailRequest, Value> {
    let Some(guard) = guard else {
        return Ok(request);
    };
    let all: Vec<Recipient> = request
        .to
        .iter()
        .chain(&request.cc)
        .chain(&request.bcc)
        .map(|a| Recipient {
            kind: Kind::Email,
            given: a.clone(),
        })
        .collect();
    if !guard.holds() {
        if all.iter().any(|r| guard.identities.named(r)) {
            say(identities::FIELD, Value::Bool(true));
        }
        return Ok(request);
    }
    let mut blocked: Vec<String> = Vec::new();
    for r in all {
        if !guard.allows(&r) && !blocked.contains(&r.given) {
            blocked.push(r.given);
        }
    }
    if !blocked.is_empty() {
        let mut shown = request.clone();
        shown.credential = shown.credential.masked();
        let would_send = serde_json::from_str(&crate::email::shown("held", &shown).to_json())
            .ok()
            .and_then(|mut v: serde_json::Value| v.get_mut("email").map(serde_json::Value::take))
            .unwrap_or(serde_json::Value::Null);
        return Err(held(would_send, &blocked, NOT_ON_THE_LIST));
    }
    if guard.mark {
        request.subject = marked(&request.subject);
        request.text = request.text.as_deref().map(marked);
        request.html = request.html.as_deref().map(marked);
    }
    Ok(request)
}

/// A text marked a test's, once.
fn marked(text: &str) -> String {
    if text.starts_with(MARK.trim_end()) {
        text.to_owned()
    } else {
        format!("{MARK}{text}")
    }
}
