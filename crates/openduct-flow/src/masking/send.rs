// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A request to a model, masked on its way and its answer put back ([`send`]); and what a step's calls masked,
//! counted for its record ([`Tally`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use serde_json::Value as Json;

use super::Masker;
use crate::run::{Effects, HttpRequest};

/// How many values of each kind a step's model calls masked, summed over its calls: a value sent in three calls
/// counts three times. Counts only - never a value.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tally(Arc<Mutex<BTreeMap<&'static str, u64>>>);

impl Tally {
    fn add(&self, counts: &BTreeMap<&'static str, u64>) {
        if let Ok(mut held) = self.0.lock() {
            for (kind, n) in counts {
                *held.entry(kind).or_insert(0) += n;
            }
        }
    }

    /// The counts so far.
    pub(crate) fn counts(&self) -> BTreeMap<&'static str, u64> {
        self.0.lock().map(|held| held.clone()).unwrap_or_default()
    }
}

tokio::task_local! {
    static TALLY: Tally;
}

/// Runs `work` - a step - with what its model calls mask counted in `tally`.
pub(crate) async fn counted<F: Future>(tally: &Tally, work: F) -> F::Output {
    TALLY.scope(tally.clone(), work).await
}

/// A model's request, masked - with what masked it, to put the answer back - unless the installation turned masking
/// off or nothing in it needed masking. A body that is not JSON (a recording sent as a form) goes as it is.
pub(crate) fn masked(effects: &dyn Effects, mut request: HttpRequest) -> (HttpRequest, Option<Masker>) {
    if !effects.model_calls_masked() {
        return (request, None);
    }
    let Some((kind, bytes)) = &request.body else {
        return (request, None);
    };
    if !kind.contains("json") {
        return (request, None);
    }
    let Ok(mut body) = serde_json::from_slice::<Json>(bytes) else {
        return (request, None);
    };
    let mut masker = Masker::new();
    masker.mask_json(&mut body);
    if masker.is_empty() {
        return (request, None);
    }
    let counts = masker.counts();
    // Counts alone: what was masked never reaches a log.
    tracing::debug!(masked = ?counts, "a model's request masked");
    let _ = TALLY.try_with(|tally| tally.add(&counts));
    told_of_placeholders(&request.url, &mut body);
    request.body = Some((kind.clone(), body.to_string().into_bytes()));
    (request, Some(masker))
}

/// What a model that calls tools is told when its request was masked. Without it, a model read `[email 1]` as a
/// template's blank and asked for the address instead of looking it up (2026-12-08):
/// the placeholder is the value, as far as its tools are concerned.
pub(crate) const PLACEHOLDERS: &str = "Some values in this conversation are written as placeholders, such as [email 1] \
    or [phone 1]: personal data kept from you. Each stands for a real value. Where one is needed - in a tool's \
    arguments above all - write the placeholder exactly as it is: it is put back before the tool runs.";

/// Adds [`PLACEHOLDERS`] to the instructions of a masked request that offers tools, in its API's shape: the Messages
/// API's `system`, the Responses API's `instructions`, or Chat Completions' first `system` message. A request
/// without tools - an AI step's - goes as it was, and so does one whose shape is not one of these.
fn told_of_placeholders(url: &str, body: &mut Json) {
    let offers_tools = body
        .get("tools")
        .and_then(Json::as_array)
        .is_some_and(|t| !t.is_empty());
    if !offers_tools {
        return;
    }
    let Some(fields) = body.as_object_mut() else {
        return;
    };
    let path = url.split('?').next().unwrap_or(url).trim_end_matches('/');
    if path.ends_with("/messages") {
        match fields.get_mut("system") {
            Some(Json::String(s)) => {
                s.push_str("\n\n");
                s.push_str(PLACEHOLDERS);
            }
            Some(Json::Array(blocks)) => {
                blocks.push(serde_json::json!({ "type": "text", "text": PLACEHOLDERS }))
            }
            None => {
                fields.insert("system".to_owned(), Json::String(PLACEHOLDERS.to_owned()));
            }
            Some(_) => {}
        }
    } else if path.ends_with("/responses") {
        match fields.get_mut("instructions") {
            Some(Json::String(s)) => {
                s.push_str("\n\n");
                s.push_str(PLACEHOLDERS);
            }
            None => {
                fields.insert("instructions".to_owned(), Json::String(PLACEHOLDERS.to_owned()));
            }
            Some(_) => {}
        }
    } else if let Some(Json::Array(messages)) = fields.get_mut("messages") {
        let first_is_system = messages
            .first()
            .and_then(|m| m.get("role"))
            .and_then(Json::as_str)
            == Some("system");
        match messages.first_mut().and_then(|m| m.get_mut("content")) {
            Some(Json::String(s)) if first_is_system => {
                s.push_str("\n\n");
                s.push_str(PLACEHOLDERS);
            }
            Some(Json::Array(parts)) if first_is_system => {
                parts.push(serde_json::json!({ "type": "text", "text": PLACEHOLDERS }));
            }
            _ if !first_is_system => messages.insert(
                0,
                serde_json::json!({ "role": "system", "content": PLACEHOLDERS }),
            ),
            _ => {}
        }
    }
}

/// A model's answer (`{status, headers, body}`) with its body's placeholders put back, and the tool calls it makes
/// with a placeholder that could not be ([`super::REFUSED`]). A test run's answer (`{test, request}`) is left as it
/// is: the request it shows is the masked one, as the model would have been sent it.
pub(crate) fn restored(masker: Option<&Masker>, answer: Value) -> Value {
    let Some(masker) = masker else {
        return answer;
    };
    let Ok(mut json) = serde_json::from_str::<Json>(&answer.to_json()) else {
        return answer;
    };
    let refused = match json.get_mut("body") {
        Some(body) => {
            masker.restore_json(body);
            masker.restore_near(body);
            masker.calls_refused(body)
        }
        None => return answer,
    };
    if let (false, Some(fields)) = (refused.is_empty(), json.as_object_mut()) {
        fields.insert(super::REFUSED.to_owned(), Json::Array(refused));
    }
    Value::from_json(&json)
}

/// A request to a model: masked, sent, and its answer put back - held to the run's caps on what its models cost
/// ([`crate::budget`]).
pub(crate) async fn send(effects: &dyn Effects, request: HttpRequest) -> Result<Value, String> {
    let asked = crate::budget::before(&request)?;
    let (request, masker) = masked(effects, request);
    let answer = effects.http(request).await?;
    crate::budget::after(asked.as_deref(), &answer)?;
    Ok(restored(masker.as_ref(), answer))
}
