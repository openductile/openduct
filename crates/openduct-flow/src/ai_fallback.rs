// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A fallback model: another model an AI step or an agent asks when its own fails for its own reasons - it cannot be
//! reached, it is busy or down (429, 5xx, a timeout), it turns the key or the model away (401, 403, 404), or it
//! refuses to answer (a content filter). A wrong answer is not one of them, nor a request the step got wrong (400,
//! 422): those fail the step as they did.
//!
//! `fallback` names one model or a list of up to three, each a credential (an `ai` one, any service) and, when the
//! credential's own model is not the one, its `model`: `fallback: backup`, `fallback: {credential: backup, model:
//! small-2}`, or `fallback: [{credential: backup}, {credential: local, model: small-1}]`. They are tried in order;
//! the step's record says which answered and why the one before did not.

use std::collections::BTreeMap;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::apps::Credential;
use crate::run::Effects;

/// The most fallback models a step names.
pub(crate) const MAX_FALLBACKS: usize = 3;

/// A fallback: its credential, by name, and the model it asks (none: the credential's).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fallback {
    pub credential: String,
    pub model: Option<String>,
}

/// The fallbacks a `fallback` setting names, or what is wrong with it.
pub(crate) fn read(given: &Json, at: &str) -> Result<Vec<Fallback>, String> {
    let one = |item: &Json, at: &str| -> Result<Fallback, String> {
        let said = || format!("{at}: a credential's name, or {{credential, model}}");
        match item {
            Json::String(name) if !name.trim().is_empty() => Ok(Fallback {
                credential: name.trim().to_owned(),
                model: None,
            }),
            Json::Object(o) => {
                if let Some(k) = o.keys().find(|k| !matches!(k.as_str(), "credential" | "model")) {
                    return Err(format!(
                        "{at}.{k}: not a setting of a fallback (credential, model)"
                    ));
                }
                let credential = o
                    .get("credential")
                    .and_then(Json::as_str)
                    .map(str::trim)
                    .filter(|c| !c.is_empty())
                    .ok_or_else(|| format!("{at}.credential: the fallback model's credential (an ai one)"))?;
                let model = match o.get("model") {
                    None | Some(Json::Null) => None,
                    Some(Json::String(m)) if m.trim().is_empty() => None,
                    Some(Json::String(m)) if m.len() <= 200 => Some(m.trim().to_owned()),
                    Some(_) => return Err(format!("{at}.model: the model's name")),
                };
                Ok(Fallback {
                    credential: credential.to_owned(),
                    model,
                })
            }
            _ => Err(said()),
        }
    };
    let list = match given {
        Json::Null => return Ok(Vec::new()),
        Json::Array(items) => items
            .iter()
            .enumerate()
            .map(|(i, item)| one(item, &format!("{at}[{i}]")))
            .collect::<Result<Vec<_>, _>>()?,
        item => vec![one(item, at)?],
    };
    if list.len() > MAX_FALLBACKS {
        return Err(format!("{at}: at most {MAX_FALLBACKS} fallback models"));
    }
    Ok(list)
}

/// The fallbacks a worked-out `fallback` field names.
pub(crate) fn of_value(value: &Value) -> Result<Vec<Fallback>, String> {
    let json: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
    read(&json, "fallback")
}

/// A fallback's credential, checked to be one a model is asked with.
pub(crate) fn credential(effects: &dyn Effects, fallback: &Fallback) -> Result<Credential, String> {
    let credential = effects
        .credential(&fallback.credential)
        .map_err(|e| format!("fallback: {e}"))?;
    if !matches!(credential.kind.as_str(), "ai" | "test") {
        return Err(format!(
            "fallback: {} is a {} credential: a fallback model takes an ai one",
            fallback.credential, credential.kind
        ));
    }
    Ok(credential)
}

/// Why a model's answer is one a fallback should be asked for instead: it is busy, down, or turned the request away
/// for its own reasons, or it refused to answer. `None` for an answer to keep - a good one, or a request the step got
/// wrong, which another model would refuse too - and for a test run's.
pub(crate) fn reason(answer: &Json) -> Option<String> {
    if answer.get("test").is_some() {
        return None;
    }
    let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
    let body = answer.get("body").cloned().unwrap_or(Json::Null);
    let said = || {
        let text = body
            .pointer("/error/message")
            .or_else(|| body.get("error"))
            .or_else(|| body.get("message"))
            .map(|m| m.as_str().map_or_else(|| m.to_string(), str::to_owned))
            .unwrap_or_default();
        let text: String = text.chars().take(200).collect();
        if text.is_empty() {
            String::new()
        } else {
            format!(": {text}")
        }
    };
    match status {
        401 | 403 | 404 | 408 | 409 | 429 | 500..=599 => {
            return Some(format!("it answered {status}{}", said()));
        }
        200..=299 => {}
        _ => return None,
    }
    let filtered = body.pointer("/choices/0/finish_reason").and_then(Json::as_str) == Some("content_filter")
        || body
            .pointer("/choices/0/message/refusal")
            .and_then(Json::as_str)
            .is_some_and(|r| !r.trim().is_empty())
        || body.get("stop_reason").and_then(Json::as_str) == Some("refusal");
    filtered.then(|| "it refused to answer".to_owned())
}

/// The fields of a step's request for a fallback: its own, with the fallback's model (or none, for its credential's).
pub(crate) fn fields_for(fields: &BTreeMap<String, Value>, fallback: &Fallback) -> BTreeMap<String, Value> {
    let mut out = fields.clone();
    match &fallback.model {
        Some(m) => {
            out.insert("model".to_owned(), Value::text(m.as_str()));
        }
        None => {
            out.remove("model");
        }
    }
    out
}

/// What a step's record says of a fallback that answered: which, and why the model before it did not.
pub(crate) fn record(fallback: &Fallback, because: &str) -> Json {
    json!({ "credential": fallback.credential, "model": fallback.model, "because": because })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_fallback_is_a_name_a_record_or_a_list_of_up_to_three() {
        assert_eq!(
            read(&json!("backup"), "s.fallback").unwrap(),
            vec![Fallback {
                credential: "backup".into(),
                model: None
            }]
        );
        let list = read(
            &json!([{ "credential": "a", "model": "small-1" }, "b"]),
            "s.fallback",
        )
        .unwrap();
        assert_eq!(list[0].model.as_deref(), Some("small-1"));
        assert_eq!(list[1].credential, "b");
        assert!(read(&Json::Null, "s").unwrap().is_empty());
        assert_eq!(
            read(&json!(["a", "b", "c", "d"]), "s.fallback").unwrap_err(),
            "s.fallback: at most 3 fallback models"
        );
        assert_eq!(
            read(&json!({ "credential": "a", "temperature": 1 }), "s.fallback").unwrap_err(),
            "s.fallback.temperature: not a setting of a fallback (credential, model)"
        );
        assert!(
            read(&json!({ "model": "x" }), "s.fallback")
                .unwrap_err()
                .contains(".credential")
        );
        assert!(
            read(&json!(3), "s.fallback")
                .unwrap_err()
                .contains("a credential's name")
        );
        assert!(
            read(&json!([""]), "s.fallback")
                .unwrap_err()
                .starts_with("s.fallback[0]")
        );
    }

    #[test]
    fn only_a_model_s_own_failure_or_refusal_asks_a_fallback() {
        let answer = |status: u64, body: Json| json!({ "status": status, "body": body });
        let busy = answer(429, json!({ "error": { "message": "slow down" } }));
        assert_eq!(reason(&busy).unwrap(), "it answered 429: slow down");
        assert!(
            reason(&answer(503, json!("down")))
                .unwrap()
                .starts_with("it answered 503")
        );
        assert!(reason(&answer(401, json!({}))).is_some());
        assert!(reason(&answer(404, json!({ "error": { "message": "no such model" } }))).is_some());
        // The step's own mistake: another model would refuse it too.
        assert!(reason(&answer(400, json!({ "error": { "message": "bad schema" } }))).is_none());
        assert!(reason(&answer(422, json!({}))).is_none());
        // A good answer, wrong or not, is kept.
        let fine = answer(
            200,
            json!({ "choices": [{ "finish_reason": "stop", "message": { "content": "42" } }] }),
        );
        assert!(reason(&fine).is_none());
        let filtered = answer(200, json!({ "choices": [{ "finish_reason": "content_filter" }] }));
        assert_eq!(reason(&filtered).unwrap(), "it refused to answer");
        let refused = answer(
            200,
            json!({ "choices": [{ "message": { "refusal": "I can't help with that." } }] }),
        );
        assert!(reason(&refused).is_some());
        assert!(reason(&answer(200, json!({ "stop_reason": "refusal" }))).is_some());
        assert!(reason(&json!({ "test": "not sent" })).is_none());
    }

    #[test]
    fn a_fallback_s_fields_name_its_model_or_none() {
        let fields: BTreeMap<String, Value> = [
            ("model".to_owned(), Value::text("big-1")),
            ("prompt".to_owned(), Value::text("Hi")),
        ]
        .into();
        let named = fields_for(
            &fields,
            &Fallback {
                credential: "b".into(),
                model: Some("small-1".into()),
            },
        );
        assert_eq!(
            named.get("model").map(Value::to_json).as_deref(),
            Some("\"small-1\"")
        );
        let own = fields_for(
            &fields,
            &Fallback {
                credential: "b".into(),
                model: None,
            },
        );
        assert!(!own.contains_key("model") && own.contains_key("prompt"));
    }
}
