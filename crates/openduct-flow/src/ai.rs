// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The AI steps, in one standard form whatever the model behind them - the chat completions API's - so a workflow
//! keeps working when its model or its provider changes.
//!
//! `ai` takes the standard's chat fields - `model`, `messages` (or the shorthands `system` and `prompt`),
//! `temperature`, `top_p`, `max_tokens`, `stop`, `response_format` (`json`, `json_object`, or `{type: ...}`) - and
//! answers as the standard does: the `text`, `finish_reason`, `model` and `usage` (`prompt_tokens`,
//! `completion_tokens`, `total_tokens`), with the JSON read from the text when JSON was asked for. Beside them, a
//! `transcript` (every message sent, then the answer) and `metrics` (latency, tokens a second).
//!
//! `embed` takes `model` and `input` (a text, or a list of them), as the standard's embeddings API does, and answers
//! with the `embedding` (or `embeddings`), its `dimensions` and the `usage`.
//!
//! Where to send them is the credential's, and nothing here names a provider: its `base_url`, its `api_key`, the
//! header that carries the key (`key_header`: `authorization`, as a bearer token, unless it says otherwise), any
//! other `headers` its service asks for (a JSON record), and its `api` - `chat_completions`, the standard, or
//! `messages`, the other shape some services use (a `system` beside the messages, `max_tokens` required), into which
//! the standard request is translated and from which the answer is translated back.
//!
//! `max_tokens` is the answer's. A `messages` service may let its model think before it answers and count that
//! against the same limit, so a short limit gave a cut answer, or none (found 2026-11-30: 28 words for 400 tokens,
//! and an empty text for 800). So the step asks for no thinking unless it says `thinking: true`; a service that
//! names another way to say so, or takes none, is asked again its way ([`refused`]). A `chat_completions` service
//! has no one word for it: its credential says which it takes ([`standard_no_thinking`]). An answer that still ends
//! at the limit with no text is an error that says what to raise, never an empty success.

use std::collections::BTreeMap;
use std::time::Duration;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::apps::{Credential, MASK, put};
use crate::run::HttpRequest;

/// The longest a model may take to answer.
const TIMEOUT: Duration = Duration::from_secs(180);

fn text(fields: &BTreeMap<String, Value>, name: &str) -> String {
    fields.get(name).map(crate::template::as_text).unwrap_or_default()
}

/// The model a step asks: the one it names, or else its credential's (`field`: `model`, or `embedding_model`). A test
/// run's stand-in for a credential the workspace does not have yet names it so, rather than failing.
fn model_of(credential: &Credential, fields: &BTreeMap<String, Value>, field: &str) -> String {
    let named = text(fields, "model");
    if !named.trim().is_empty() {
        return named;
    }
    // Not `field`: a field the credential lacks reads as nothing here, not as a hidden secret.
    let kept = credential.fields.get(field).cloned().unwrap_or_default();
    if !kept.trim().is_empty() && kept != crate::apps::MASK {
        return kept;
    }
    if credential.kind == "test" {
        return format!("the credential's {}", field.replace('_', " "));
    }
    String::new()
}

fn number(fields: &BTreeMap<String, Value>, name: &str) -> Option<f64> {
    fields
        .get(name)
        .and_then(|v| crate::template::as_text(v).trim().parse::<f64>().ok())
}

fn as_json(value: &Value) -> Json {
    serde_json::from_str(&value.to_json()).unwrap_or(Json::Null)
}

/// The credential's API shape: the standard's, or `messages`.
fn messages_api(credential: &Credential) -> bool {
    credential
        .fields
        .get("api")
        .is_some_and(|a| a.trim() == "messages")
}

/// Whether the step asks for JSON.
/// The words a step may give `thinking`: none (no thinking asked for), `true` (the service's own default), or the
/// name of a mode the service asked for instead.
fn thinking(fields: &BTreeMap<String, Value>) -> Option<Json> {
    let said = text(fields, "thinking");
    match said.trim() {
        "" | "false" | "off" => Some(json!({ "type": "disabled" })),
        "true" | "on" | "default" => None,
        mode if mode.len() <= 32 && mode.chars().all(|c| c.is_ascii_lowercase() || c == '_') => {
            Some(json!({ "type": mode }))
        }
        _ => None,
    }
}

/// How a `chat_completions` service is told not to think, when its step asks for no thinking (as every step does
/// unless it says `thinking: true`): the field of the request and what it holds. The standard has no one word for
/// it, so the way is the credential's - its `no_thinking`: `reasoning_effort` (`"reasoning_effort": "none"`),
/// `reasoning` (`"reasoning": {"effort": "none"}`), `enable_thinking` (`"chat_template_kwargs": {"enable_thinking":
/// false}`, as servers that fill a model's own template take it), `thinking` (`"thinking": {"type": "disabled"}`),
/// `think` (`"think": false`) or `none`. A credential that says nothing sends nothing - a service that does not know
/// the word would refuse the request - but for the built-in choice of a model on this machine (`provider: ollama`),
/// whose service takes `reasoning_effort`: a model that thinks there spends the answer's `max_tokens` on it, and
/// gave structured answers and tool calls back empty or malformed.
fn standard_no_thinking(
    credential: &Credential,
    fields: &BTreeMap<String, Value>,
) -> Result<Option<(&'static str, Json)>, String> {
    if !matches!(text(fields, "thinking").trim(), "" | "false" | "off") {
        return Ok(None);
    }
    let named = credential
        .fields
        .get("no_thinking")
        .map(|way| way.trim())
        .filter(|way| !way.is_empty());
    let built_in = match credential.fields.get("provider").map(|p| p.trim()) {
        Some("ollama") => "reasoning_effort",
        _ => "none",
    };
    Ok(match named.unwrap_or(built_in) {
        "reasoning_effort" => Some(("reasoning_effort", json!("none"))),
        "reasoning" => Some(("reasoning", json!({ "effort": "none" }))),
        "enable_thinking" => Some(("chat_template_kwargs", json!({ "enable_thinking": false }))),
        "thinking" => Some(("thinking", json!({ "type": "disabled" }))),
        "think" => Some(("think", json!(false))),
        "none" => None,
        _ => {
            return Err(
                "the credential's no_thinking: reasoning_effort, reasoning, enable_thinking, thinking, think or none"
                    .to_owned(),
            );
        }
    })
}

fn wants_json(fields: &BTreeMap<String, Value>) -> bool {
    let by_format = match fields.get("response_format").map(as_json) {
        Some(Json::String(s)) => matches!(s.as_str(), "json" | "json_object"),
        Some(Json::Object(o)) => o
            .get("type")
            .and_then(Json::as_str)
            .is_some_and(|t| t.starts_with("json")),
        _ => false,
    };
    by_format
        || fields
            .get("json")
            .is_some_and(|v| crate::template::as_text(v).trim() == "true")
}

/// The conversation, as the standard has it: `[{role, content}]`.
fn messages(fields: &BTreeMap<String, Value>) -> Result<Vec<Json>, String> {
    let mut out = Vec::new();
    let system = text(fields, "system");
    if !system.trim().is_empty() {
        out.push(json!({ "role": "system", "content": system }));
    }
    if let Some(list) = fields.get("messages") {
        let Json::Array(items) = as_json(list) else {
            return Err("messages: a list of {role, content}".to_owned());
        };
        for (i, item) in items.iter().enumerate() {
            let role = item.get("role").and_then(Json::as_str).unwrap_or_default();
            if !matches!(role, "system" | "user" | "assistant") {
                return Err(format!("messages[{i}].role: system, user or assistant"));
            }
            let content = match item.get("content") {
                Some(Json::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => return Err(format!("messages[{i}].content: the message's text")),
            };
            out.push(json!({ "role": role, "content": content }));
        }
    }
    let prompt = text(fields, "prompt");
    if !prompt.trim().is_empty() {
        out.push(json!({ "role": "user", "content": prompt }));
    }
    if !out
        .iter()
        .any(|m| m.get("role").and_then(Json::as_str) == Some("user"))
    {
        return Err("prompt: what to ask the model (or messages with a user message)".to_owned());
    }
    Ok(out)
}

/// Where the credential's service is.
pub(crate) fn base(credential: &Credential) -> Result<String, String> {
    let base = credential
        .fields
        .get("base_url")
        .map(String::as_str)
        .unwrap_or_default()
        .trim();
    if base.is_empty() {
        // A test run reads no secret, and shows where the request would go.
        if credential.fields.is_empty() {
            return Ok(format!("https://{MASK}"));
        }
        return Err("the credential has no base_url: the address of the model's API".to_owned());
    }
    Ok(base.trim_end_matches('/').to_owned())
}

/// The headers the credential's service takes: its key (as `key_header` says), then its own `headers`.
pub(crate) fn headers(credential: &Credential) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let key = credential
        .fields
        .get("api_key")
        .cloned()
        .or_else(|| credential.fields.is_empty().then(|| MASK.to_owned()));
    if let Some(key) = key {
        let header = credential
            .fields
            .get("key_header")
            .map(|h| h.trim().to_ascii_lowercase())
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| "authorization".to_owned());
        let value = if header == "authorization" {
            format!("Bearer {key}")
        } else {
            key
        };
        out.push((header, value));
    }
    if let Some(extra) = credential.fields.get("headers").filter(|h| !h.trim().is_empty()) {
        let Json::Object(extra) =
            serde_json::from_str::<Json>(extra).map_err(|_| "the credential's headers are not JSON")?
        else {
            return Err("the credential's headers: a JSON record of names and values".to_owned());
        };
        for (name, value) in extra {
            let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
            out.push((name.to_ascii_lowercase(), value));
        }
    }
    Ok(out)
}

/// The request that lists the models a credential's service offers: `GET <base_url>/models`, signed as its model's
/// requests are. A read: it changes nothing.
pub fn models_request(credential: &Credential) -> Result<HttpRequest, String> {
    Ok(HttpRequest {
        read: true,
        method: "GET".to_owned(),
        url: format!("{}/models", base(credential)?),
        headers: headers(credential)?,
        query: Vec::new(),
        body: None,
        timeout: Duration::from_secs(20),
    })
}

/// The models in a listing's answer (`{"data": [{"id": ...}, ...]}`, as most services give it): each one's id and,
/// when the service gives one, its name for people; sorted by id.
pub fn models_in(answer: &Value) -> Result<Vec<(String, Option<String>)>, String> {
    let json = as_json(answer);
    let status = json.get("status").and_then(Json::as_u64).unwrap_or(0);
    let body = json.get("body").cloned().unwrap_or(Json::Null);
    if !(200..300).contains(&status) {
        let said = body
            .pointer("/error/message")
            .or_else(|| body.get("error"))
            .or_else(|| body.get("message"))
            .map(|m| m.as_str().map_or_else(|| m.to_string(), str::to_owned))
            .unwrap_or_default();
        return Err(format!("the service answered {status} {said}").trim().to_owned());
    }
    let list = body
        .get("data")
        .or_else(|| body.get("models"))
        .and_then(Json::as_array)
        .ok_or("the service's answer lists no models")?;
    let mut out: Vec<(String, Option<String>)> = list
        .iter()
        .filter_map(|m| {
            let id = m.get("id").or_else(|| m.get("name"))?.as_str()?.to_owned();
            let name = m
                .get("display_name")
                .or_else(|| m.get("displayName"))
                .and_then(Json::as_str)
                .map(str::to_owned);
            Some((id, name))
        })
        .collect();
    out.sort();
    out.dedup_by(|a, b| a.0 == b.0);
    Ok(out)
}

/// A model asked: a read, which a preview sends (its answer is what a preview is for).
fn post(url: String, headers: Vec<(String, String)>, body: &Json, timeout: Duration) -> HttpRequest {
    HttpRequest {
        read: true,
        method: "POST".to_owned(),
        url,
        headers,
        query: Vec::new(),
        body: Some(("application/json".to_owned(), body.to_string().into_bytes())),
        timeout,
    }
}

/// The request for an `ai` step.
pub(crate) fn chat_request(
    credential: &Credential,
    fields: &BTreeMap<String, Value>,
) -> Result<HttpRequest, String> {
    let model = model_of(credential, fields, "model");
    if model.trim().is_empty() {
        return Err("model: the model to ask - in the step, or as the credential's model".to_owned());
    }
    let messages = messages(fields)?;
    let json_wanted = wants_json(fields);
    // A whole number: every number in an expression is a decimal, and the APIs take only whole ones here.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // rounded, and kept to the APIs' range
    let max_tokens = number(fields, "max_tokens").map_or(1024, |n| n.round().clamp(1.0, 1_000_000.0) as u64);
    let stop: Option<Json> = fields.get("stop").map(as_json).filter(|s| !s.is_null());
    let base = base(credential)?;
    let headers = headers(credential)?;
    if messages_api(credential) {
        // The standard's system messages are this API's `system`; the rest are its messages.
        let mut system: Vec<String> = messages
            .iter()
            .filter(|m| m.get("role").and_then(Json::as_str) == Some("system"))
            .filter_map(|m| m.get("content").and_then(Json::as_str).map(str::to_owned))
            .collect();
        if json_wanted {
            system.push("Answer with one JSON value and nothing else.".to_owned());
        }
        let turns: Vec<Json> = messages
            .into_iter()
            .filter(|m| m.get("role").and_then(Json::as_str) != Some("system"))
            .collect();
        let mut body = json!({ "model": model, "max_tokens": max_tokens, "messages": turns });
        if !system.is_empty() {
            put(&mut body, "system", json!(system.join("\n\n")));
        }
        if let Some(t) = number(fields, "temperature") {
            put(&mut body, "temperature", json!(t));
        }
        if let Some(p) = number(fields, "top_p") {
            put(&mut body, "top_p", json!(p));
        }
        if let Some(stop) = stop {
            let list = if stop.is_array() { stop } else { json!([stop]) };
            put(&mut body, "stop_sequences", list);
        }
        if let Some(mode) = thinking(fields) {
            put(&mut body, "thinking", mode);
        }
        return Ok(post(format!("{base}/messages"), headers, &body, TIMEOUT));
    }
    let mut body = json!({ "model": model, "messages": messages, "max_tokens": max_tokens });
    if let Some(t) = number(fields, "temperature") {
        put(&mut body, "temperature", json!(t));
    }
    if let Some(p) = number(fields, "top_p") {
        put(&mut body, "top_p", json!(p));
    }
    if let Some(stop) = stop {
        put(&mut body, "stop", stop);
    }
    if json_wanted {
        put(&mut body, "response_format", json!({ "type": "json_object" }));
    }
    if let Some((field, said)) = standard_no_thinking(credential, fields)? {
        put(&mut body, field, said);
    }
    Ok(post(format!("{base}/chat/completions"), headers, &body, TIMEOUT))
}

/// The tokens a `messages` service read for an answer, from the answer's `usage`. Its `input_tokens` is only what it
/// read afresh: what it read from its cache and what it wrote to it are reported beside it
/// (`cache_read_input_tokens`, `cache_creation_input_tokens`), and a service that keeps a conversation's start in its
/// cache reports most of a later turn there. All three are tokens in - what a step used, and what its limit is on.
/// The standard shape's `prompt_tokens` holds its cached part already (`prompt_tokens_details.cached_tokens` is a
/// part of it), as the responses shape's `input_tokens` does. None when the service reports no tokens in.
pub(crate) fn messages_tokens_in(usage: &Json) -> Option<u64> {
    let afresh = usage.get("input_tokens").and_then(Json::as_u64)?;
    let cached = ["cache_read_input_tokens", "cache_creation_input_tokens"]
        .iter()
        .filter_map(|field| usage.get(*field).and_then(Json::as_u64))
        .fold(0u64, u64::saturating_add);
    Some(afresh.saturating_add(cached))
}

/// What of an answer's tokens in a service read from its cache, and what it wrote to it - both among the tokens in
/// ([`messages_tokens_in`]). The `messages` shape says both (`cache_read_input_tokens`, `cache_creation_input_tokens`);
/// the standard shape says what was read (`prompt_tokens_details.cached_tokens`, or `prompt_cache_hit_tokens` as some
/// services write it), and nothing written, which such services do not charge more for.
pub(crate) fn cache_tokens(usage: &Json) -> (u64, u64) {
    let read = usage
        .get("cache_read_input_tokens")
        .or_else(|| usage.pointer("/prompt_tokens_details/cached_tokens"))
        .or_else(|| usage.get("prompt_cache_hit_tokens"))
        .and_then(Json::as_u64)
        .unwrap_or(0);
    let written = usage
        .get("cache_creation_input_tokens")
        .and_then(Json::as_u64)
        .unwrap_or(0);
    (read, written)
}

/// `usage` with what of its tokens in came from the service's cache, and went to it, when either did.
pub(crate) fn with_cache(mut usage: Json, (read, written): (u64, u64)) -> Json {
    if read > 0 {
        crate::apps::put(&mut usage, "cache_read_tokens", json!(read));
    }
    if written > 0 {
        crate::apps::put(&mut usage, "cache_write_tokens", json!(written));
    }
    usage
}

/// Whether a service refused a request for its cache marks: it is asked again without them.
pub(crate) fn refused_cache(answer: &Value) -> bool {
    let json = as_json(answer);
    json.get("status").and_then(Json::as_u64) == Some(400)
        && json
            .get("body")
            .is_some_and(|b| b.to_string().contains("cache_control"))
}

/// An `ai` step's result from the answer, in the standard's form.
pub(crate) fn chat_answer(
    credential: &Credential,
    fields: &BTreeMap<String, Value>,
    body: &Json,
    ms: u64,
) -> Result<Value, String> {
    let (text, finish, prompt_tokens, completion_tokens) = if messages_api(credential) {
        let text: String = body
            .get("content")
            .and_then(Json::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| p.get("type").and_then(Json::as_str) == Some("text"))
                    .filter_map(|p| p.get("text").and_then(Json::as_str))
                    .collect::<Vec<_>>()
                    .join("")
            })
            .unwrap_or_default();
        let finish = match body.get("stop_reason").and_then(Json::as_str) {
            Some("max_tokens") => "length",
            Some("tool_use") => "tool_calls",
            Some("refusal") => "content_filter",
            _ => "stop",
        };
        (
            text,
            finish.to_owned(),
            body.get("usage").and_then(messages_tokens_in),
            body.pointer("/usage/output_tokens").and_then(Json::as_u64),
        )
    } else {
        (
            body.pointer("/choices/0/message/content")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            body.pointer("/choices/0/finish_reason")
                .and_then(Json::as_str)
                .unwrap_or("stop")
                .to_owned(),
            body.pointer("/usage/prompt_tokens").and_then(Json::as_u64),
            body.pointer("/usage/completion_tokens").and_then(Json::as_u64),
        )
    };
    if text.is_empty() && finish == "stop" {
        return Err("the model gave no text".to_owned());
    }
    if text.is_empty() && finish == "length" {
        return Err(format!(
            "the model reached max_tokens ({}) before it wrote any of its answer: raise max_tokens",
            completion_tokens.map_or_else(|| "its limit".to_owned(), |c| c.to_string())
        ));
    }
    crate::meters::ai_call(prompt_tokens, completion_tokens);
    let total = prompt_tokens.zip(completion_tokens).map(|(p, c)| p + c);
    #[allow(clippy::cast_precision_loss)] // tokens and milliseconds, far below 2^52
    let rate = completion_tokens
        .filter(|_| ms > 0)
        .map(|c| ((c as f64) * 1000.0 / ms as f64 * 10.0).round() / 10.0);
    let mut transcript = messages(fields)?;
    transcript.push(json!({ "role": "assistant", "content": text }));
    let api = if messages_api(credential) {
        "messages"
    } else {
        "chat_completions"
    };
    let mut result = json!({
        "text": text,
        "finish_reason": finish,
        "model": body.get("model").cloned().unwrap_or_else(|| json!(crate::apps::field(fields, "model"))),
        "usage": with_cache(
            json!({ "prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens, "total_tokens": total }),
            body.get("usage").map(cache_tokens).unwrap_or_default(),
        ),
        "transcript": transcript,
        "metrics": { "latency_ms": ms, "tokens_per_second": rate, "api": api },
    });
    if wants_json(fields) {
        // Models sometimes wrap JSON in a fenced block: what is inside it is the answer.
        let inner = text
            .trim()
            .trim_start_matches("```json")
            .trim_start_matches("```")
            .trim_end_matches("```")
            .trim();
        let parsed: Json = serde_json::from_str(inner).map_err(|_| {
            format!(
                "the model's answer is not JSON: {}",
                text.chars().take(200).collect::<String>()
            )
        })?;
        put(&mut result, "json", parsed);
    }
    Ok(Value::from_json(&result))
}

/// The request for an `embed` step.
pub(crate) fn embed_request(
    credential: &Credential,
    fields: &BTreeMap<String, Value>,
) -> Result<HttpRequest, String> {
    if messages_api(credential) {
        return Err(
            "embeddings go to a chat_completions-style API: this credential's api is messages".to_owned(),
        );
    }
    let model = model_of(credential, fields, "embedding_model");
    if model.trim().is_empty() {
        return Err(
            "model: the embedding model - in the step, or as the credential's embedding model".to_owned(),
        );
    }
    let input = fields.get("input").map(as_json).unwrap_or(Json::Null);
    let input = match input {
        Json::String(_) => input,
        Json::Array(items) if items.iter().all(Json::is_string) && !items.is_empty() => Json::Array(items),
        _ => return Err("input: a text, or a list of texts".to_owned()),
    };
    let mut body = json!({ "model": model, "input": input });
    // A shorter vector, from the models that make one (OpenAI's text-embedding-3 and later, and services that pass
    // `dimensions` on): left out, the model's own length.
    let dimensions = fields
        .get("dimensions")
        .map(crate::template::as_text)
        .filter(|d| !d.trim().is_empty());
    if let Some(d) = dimensions {
        let most = u64::from(crate::tables::MAX_DIMENSIONS);
        let n = d
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| (1..=most).contains(n))
            .ok_or_else(|| format!("dimensions: a whole number from 1 to {most}, not {d:?}"))?;
        put(&mut body, "dimensions", json!(n));
    }
    Ok(post(
        format!("{}/embeddings", base(credential)?),
        headers(credential)?,
        &body,
        Duration::from_secs(60),
    ))
}

/// An `embed` step's result: the vector for one text, or the vectors for a list, in order.
pub(crate) fn embed_answer(fields: &BTreeMap<String, Value>, body: &Json, ms: u64) -> Result<Value, String> {
    let mut data: Vec<&Json> = body
        .get("data")
        .and_then(Json::as_array)
        .map(|d| d.iter().collect())
        .ok_or("the answer has no embeddings")?;
    data.sort_by_key(|d| d.get("index").and_then(Json::as_u64).unwrap_or(0));
    let vectors: Vec<Json> = data.iter().filter_map(|d| d.get("embedding").cloned()).collect();
    let dimensions = vectors.first().and_then(Json::as_array).map_or(0, Vec::len);
    let usage = body.get("usage").cloned().unwrap_or(Json::Null);
    let one = matches!(fields.get("input"), Some(Value::Text(_)));
    let mut result = json!({ "dimensions": dimensions, "usage": usage, "metrics": { "latency_ms": ms } });
    if one {
        put(
            &mut result,
            "embedding",
            vectors.into_iter().next().unwrap_or(Json::Null),
        );
    } else {
        put(&mut result, "embeddings", Json::Array(vectors));
    }
    Ok(Value::from_json(&result))
}

/// The optional sampling settings a model refused (`temperature is deprecated for this model`), so the step can ask
/// again without them: a workflow written for one model keeps working on another that takes fewer settings.
pub(crate) fn refused_settings(answer: &Value) -> Vec<&'static str> {
    let json = as_json(answer);
    if json.get("status").and_then(Json::as_u64) != Some(400) {
        return Vec::new();
    }
    let said = json
        .get("body")
        .map(|b| {
            b.pointer("/error/message")
                .and_then(Json::as_str)
                .map_or_else(|| b.to_string(), str::to_owned)
        })
        .unwrap_or_default()
        .to_lowercase();
    let refusing = [
        "deprecated",
        "not supported",
        "unsupported",
        "does not support",
        "not allowed",
        "cannot be",
    ]
    .iter()
    .any(|w| said.contains(w));
    if !refusing {
        return Vec::new();
    }
    ["temperature", "top_p"]
        .into_iter()
        .filter(|s| said.contains(s))
        .collect()
}

/// How many times a step asks again after a refusal of the request's settings: once for the sampling settings, once
/// for the way thinking is said. A service that refuses both says so one answer at a time - the first names one,
/// the answer to the request put right names the other - so a step that asked again only once failed on the second.
pub(crate) const REFUSALS: usize = 2;

/// What a model's service refused of the request, taken out of `fields` so the step can ask again: a sampling
/// setting it no longer takes is left out ([`refused_settings`]), and a way of saying "no thinking" it does not take
/// is replaced by the one its answer names - or, when it names none, by its own default. Each kind is put right
/// once: `before` is what earlier answers to this request had changed, and a setting the request does not hold is
/// not one to leave out. Nothing changed: the answer is the step's.
pub(crate) fn refused(
    answer: &Value,
    fields: &mut BTreeMap<String, Value>,
    before: &[&'static str],
) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if before.iter().all(|b| *b == "thinking") {
        for setting in refused_settings(answer) {
            if fields.remove(setting).is_some() {
                changed.push(setting);
            }
        }
    }
    if !before.contains(&"thinking")
        && let Some(mode) = refused_thinking(answer)
    {
        fields.insert("thinking".to_owned(), Value::text(mode.as_str()));
        changed.push("thinking");
    }
    changed
}

/// A 400 about `thinking` - or about the field a `chat_completions` service was told "no thinking" in
/// ([`standard_no_thinking`]): the mode its message names instead (`send "thinking": {"type": "between_tools"}`), or
/// `default` when it names none - nothing is said of thinking then, and the service does as it does by itself.
pub(crate) fn refused_thinking(answer: &Value) -> Option<String> {
    let json = as_json(answer);
    if json.get("status").and_then(Json::as_u64) != Some(400) {
        return None;
    }
    let said = json.get("body").map(|b| {
        b.pointer("/error/message")
            .and_then(Json::as_str)
            .map_or_else(|| b.to_string(), str::to_owned)
    })?;
    const NAMED: [&str; 6] = [
        "thinking",
        "reasoning_effort",
        "chat_template_kwargs",
        "'reasoning'",
        "\"reasoning\"",
        "`reasoning`",
    ];
    let lower = said.to_lowercase();
    if !NAMED.iter().any(|field| lower.contains(field)) {
        return None;
    }
    // The first `{"type": "<mode>"}` after the word, when it is not the one that was refused.
    let named = said.split("\"type\"").skip(1).find_map(|rest| {
        let mode: String = rest
            .trim_start_matches([':', ' '])
            .trim_start_matches('"')
            .chars()
            .take_while(|c| c.is_ascii_lowercase() || *c == '_')
            .collect();
        (!mode.is_empty() && mode != "disabled" && mode.len() <= 32).then_some(mode)
    });
    Some(named.unwrap_or_else(|| "default".to_owned()))
}

#[cfg(test)]
#[path = "ai_tests.rs"]
mod tests;
