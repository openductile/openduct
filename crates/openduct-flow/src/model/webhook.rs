// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The webhook trigger's settings: how callers sign in (a token, or a credential), the addresses it takes calls from,
//! its answer as it is written (`stream`), and its repeats taken as one (`idempotency`).

use serde_json::{Map, Value as Json};

use super::{Trigger, hook_idempotency, hook_stream, text};

const SETTINGS: &[&str] = &["token", "credential", "allow_from", "stream", "idempotency"];

/// `webhook:` as written.
pub(super) fn read(settings: &Map<String, Json>) -> Result<Trigger, String> {
    if let Some(k) = settings.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "webhook.{k}: not a setting of webhook ({})",
            SETTINGS.join(", ")
        ));
    }
    let allow_from = crate::ip_range::list(settings.get("allow_from"), "webhook.allow_from")?;
    let stream = hook_stream::read(settings.get("stream"))?;
    let idempotency = hook_idempotency::read(settings.get("idempotency"))?;
    if stream.is_some() && idempotency.is_some() {
        return Err("webhook: stream or idempotency - a streamed answer is not given again".to_owned());
    }
    let token = text(settings.get("token")).map(str::to_owned);
    // A credential not chosen yet: none.
    let credential = text(settings.get("credential"))
        .map(|c| c.trim().to_owned())
        .filter(|c| !c.is_empty());
    if token.is_some() && credential.is_some() {
        return Err("webhook: a token or a credential - callers sign in one way".to_owned());
    }
    Ok(Trigger::Webhook {
        token,
        credential,
        allow_from,
        stream,
        idempotency,
    })
}
