// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's recorded exchanges (`apps/<id>/tests/*.yaml`): an action run with a credential and inputs, what each of
//! its requests must send, and what the vendor answered - so a definition is checked with no account and no network.
//! `openduct app test` runs them, and so does CI for every app.
//!
//! ```yaml
//! action: add_customer
//! credential: { key: sk_test_1 }          # its fields; `sign_in:` names which, the first by default
//! input: { email: a@b.example }
//! exchanges:
//!   - sent:                               # each part optional: what is given must match
//!       method: POST
//!       url: https://api.shop.example/v1/customers
//!       headers: { authorization: Bearer sk_test_1, x-debug: null }   # null: not sent at all
//!       body: { email: a@b.example }      # JSON, or a form read as names and values (a multipart one as its parts)
//!     answer: { status: 200, body: { id: cus_1 } }
//! result: { id: cus_1 }                    # or `error:` - words the refusal must hold
//! ```
//!
//! `exchanges: []` with `error:` records an action refused before anything is sent.
//!
//! `at:` (seconds since 1970) is the time the requests are made at, for a sign-in that signs them with it (AWS's):
//! their signatures can then be recorded.

use std::collections::BTreeMap;

use openduct_expr::Value;
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::definition::AppDef;
use crate::apps::Credential;
use crate::run::HttpRequest;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recorded {
    #[serde(default)]
    #[allow(dead_code)]
    description: String,
    action: String,
    #[serde(default)]
    sign_in: Option<String>,
    #[serde(default)]
    credential: BTreeMap<String, String>,
    #[serde(default)]
    input: Option<Json>,
    #[serde(default)]
    at: Option<i64>,
    exchanges: Vec<Exchange>,
    #[serde(default)]
    result: Option<Json>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Exchange {
    #[serde(default)]
    pub(super) sent: Sent,
    pub(super) answer: Answered,
}

#[derive(Deserialize, Default, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Sent {
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    /// Each name's value; a name sent more than once has the list of them.
    query: Option<serde_json::Map<String, Json>>,
    /// Each header's value; null for one that must not be sent.
    #[serde(default)]
    headers: BTreeMap<String, Option<String>>,
    #[serde(default)]
    body: Option<Json>,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Answered {
    #[serde(default = "ok")]
    pub(super) status: u64,
    #[serde(default)]
    pub(super) headers: BTreeMap<String, String>,
    #[serde(default)]
    pub(super) body: Json,
}

fn ok() -> u64 {
    200
}

/// A request's body as a test writes it: JSON as it is, a form as its names and values, a multipart form as its parts
/// (a file part as the run's file: its `{file, name, type, size}`).
fn body_of(r: &HttpRequest) -> Json {
    match &r.body {
        None => Json::Null,
        Some((kind, bytes)) if kind.starts_with("application/x-www-form-urlencoded") => {
            // A name given more than once (`events[]=a&events[]=b`) is a list of its values.
            let mut pairs = serde_json::Map::new();
            for (k, v) in url_pairs(bytes) {
                match pairs.get_mut(&k) {
                    Some(Json::Array(list)) => list.push(Json::String(v)),
                    Some(first) => *first = Json::Array(vec![first.take(), Json::String(v)]),
                    None => {
                        pairs.insert(k, Json::String(v));
                    }
                }
            }
            Json::Object(pairs)
        }
        // A form's parts as they are written: a field left empty is no part, nor an empty item of a list.
        Some((kind, bytes)) if kind == super::uploads::MULTIPART_BODY => {
            let mut parts: Json = serde_json::from_slice(bytes).unwrap_or(Json::Null);
            if let Json::Object(fields) = &mut parts {
                fields.retain(|_, v| !v.is_null());
                for v in fields.values_mut() {
                    if let Json::Array(items) = v {
                        items.retain(|i| !i.is_null());
                    }
                }
            }
            parts
        }
        Some((_, bytes)) => serde_json::from_slice(bytes)
            .unwrap_or_else(|_| Json::String(String::from_utf8_lossy(bytes).into_owned())),
    }
}

fn url_pairs(bytes: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(bytes);
    reqwest::Url::parse(&format!("http://form/?{text}"))
        .map(|u| {
            u.query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether two values are the same as a service reads them: numbers by their value (`100` is `100.0`), records
/// whatever the order of their fields.
pub(super) fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => x.as_f64() == y.as_f64(),
        (Json::Array(x), Json::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q)),
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

pub(super) fn compare(r: &HttpRequest, sent: &Sent, at: &str) -> Result<(), String> {
    let differ = |what: &str, got: &dyn std::fmt::Display, want: &dyn std::fmt::Display| {
        Err(format!(
            "{at}.sent.{what}: it sent {got}, the recording has {want}"
        ))
    };
    if let Some(m) = &sent.method
        && !m.eq_ignore_ascii_case(&r.method)
    {
        return differ("method", &r.method, m);
    }
    if let Some(u) = &sent.url
        && u != &r.url
    {
        return differ("url", &r.url, u);
    }
    if let Some(q) = &sent.query {
        // A name sent twice (page=1&page=2) is the list of both: not a query recorded with one of them.
        let got = super::query::shown(&r.query);
        if &got != q {
            return differ("query", &Json::Object(got), &Json::Object(q.clone()));
        }
    }
    for (name, want) in &sent.headers {
        let got = r
            .headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str());
        if got != want.as_deref() {
            return differ(
                &format!("headers.{name}"),
                &got.unwrap_or("nothing"),
                &want.as_deref().unwrap_or("nothing"),
            );
        }
    }
    if let Some(want) = &sent.body {
        let got = body_of(r);
        if !same(&got, want) {
            return differ("body", &got, want);
        }
    }
    Ok(())
}

/// Runs one recorded test of `app` (`text`, read from `source`): every request as recorded, the result (or the
/// refusal) as recorded. What differs is said, with where.
pub fn check(app: &AppDef, text: &str, source: &str) -> Result<(), String> {
    let json = crate::yaml::to_json(text).map_err(|e| format!("{source}: {e}"))?;
    // app triggers: a recording of a trigger's poll, delivery or registration.
    if json.get("trigger").is_some() {
        return super::recorded_triggers::check(app, json, source);
    }
    // app generator: a recording of an action that calls a tool of the app's MCP server.
    if json.get("call").is_some() {
        return super::mcp_action::check_recorded(app, json, source);
    }
    let t: Recorded = serde_json::from_value(json).map_err(|e| format!("{source}: {e}"))?;
    let (_, action) = app
        .action(Some(&t.action))
        .ok_or_else(|| format!("{source}: action: {} has no action {}", app.name, t.action))?;
    let kind = match &t.sign_in {
        Some(s) if app.sign_in(s).is_none() => {
            return Err(format!("{source}: sign_in: {} has no sign-in {s}", app.name));
        }
        Some(s) => s.clone(),
        None => app.sign_ins.first().map(|s| s.id.clone()).unwrap_or_default(),
    };
    let credential = Credential {
        kind,
        fields: t.credential.clone(),
    };
    let input = t.input.clone().unwrap_or_else(|| json!({}));
    if let Json::Object(given) = &input {
        for k in given.keys() {
            if !action.inputs.iter().any(|i| &i.name == k) {
                return Err(format!("{source}: input.{k}: not an input of {}", t.action));
            }
        }
        for i in action.inputs.iter().filter(|i| i.required) {
            if !given.contains_key(&i.name) {
                return Err(format!("{source}: input.{}: {} needs it", i.name, t.action));
            }
        }
    }
    let inputs = Value::from_json(&input);
    let refused = |e: String| -> Result<(), String> {
        match &t.error {
            Some(want) if e.contains(want.as_str()) => Ok(()),
            Some(want) => Err(format!(
                "{source}: it was refused \"{e}\", the recording says \"{want}\""
            )),
            None => Err(format!("{source}: {e}")),
        }
    };
    let inputs = match super::one_line::given(app, action, &inputs) {
        Ok(inputs) => inputs,
        Err(e) => return refused(e),
    };
    // No exchange: the action is refused before anything is sent (an input that came empty, a file it refuses).
    if t.exchanges.is_empty() {
        return match super::header_row::first_request(app, action, &credential, &inputs) {
            Err(e) => refused(e),
            Ok(_) => Err(format!(
                "{source}: exchanges: none recorded, but the action sends a request"
            )),
        };
    }
    let time = || match t.at {
        Some(at) => {
            chrono::DateTime::from_timestamp(at, 0).ok_or_else(|| format!("{source}: at: {at} is no time"))
        }
        None => Ok(chrono::Utc::now()),
    };
    // Rows by column names: the first exchange reads the header row, and the request after it is the action's own or
    // the one for a row that has the key.
    let (action, inputs, read) = match (&action.header_row, t.exchanges.first()) {
        (Some(h), Some(ex)) => {
            let request =
                match super::header_row::first_request_at(app, action, &credential, &inputs, time()?) {
                    Ok(r) => r,
                    Err(e) => return refused(e),
                };
            compare(&request, &ex.sent, &format!("{source}: exchanges[0]"))?;
            let answered = Value::from_json(&json!({
                "status": ex.answer.status, "headers": ex.answer.headers, "body": ex.answer.body,
            }));
            let given = super::answer(app, &h.read, &credential, &inputs, &answered, &Value::Null)
                .and_then(|rows| super::header_row::given(app, h, &inputs, &rows.result));
            match given {
                Ok(inputs) => (h.chosen(action, &inputs), inputs, 1),
                Err(e) => return refused(e),
            }
        }
        _ => (action, inputs, 0),
    };
    let mut page = Value::Null;
    let mut items: Vec<Value> = Vec::new();
    let mut result: Option<Value> = None;
    // messaging: the request at hand - the action's own, then each that follows it - and what it reads.
    let (first, mut step, mut inputs) = (action, 0usize, inputs);
    let (original, mut answers) = (inputs.clone(), Vec::new());
    // Too many requests: a run waits and sends the same request again, so the next exchange is that request.
    let mut tries = 0;
    for (i, ex) in t.exchanges.iter().enumerate().skip(read) {
        let at = format!("{source}: exchanges[{i}]");
        if let Some(done) = result.take_if(|_| step < first.then.len()) {
            answers.push(done);
            inputs = super::follow_ups::with_previous(&original, &answers);
            step += 1;
        }
        let action = step
            .checked_sub(1)
            .and_then(|s| first.then.get(s))
            .unwrap_or(first);
        if result.is_some() {
            return Err(format!("{at}: the action had finished: there was no request {i}"));
        }
        let request = match super::engine::request_at(app, action, &credential, &inputs, &page, time()?) {
            Ok(r) => r,
            Err(e) => return refused(e),
        };
        compare(&request, &ex.sent, &at)?;
        // A file's answer is the file a run keeps: its name, type and size (its bytes, the recorded body).
        let body = if action.file && ex.answer.status < 400 {
            kept_file(&request.url, &ex.answer.headers, &ex.answer.body)
        } else {
            ex.answer.body.clone()
        };
        let answered = Value::from_json(&json!({
            "status": ex.answer.status, "headers": ex.answer.headers, "body": body,
        }));
        if super::again::wait_before_again(&answered, tries).is_some() {
            tries += 1;
            continue;
        }
        tries = 0;
        let got = match super::answer(app, action, &credential, &inputs, &answered, &page) {
            Ok(g) => g,
            Err(e) => return refused(e),
        };
        if action.items.is_none() {
            // A request that waits on a job is asked again - the next exchange - until its result says it is done.
            match super::follow_ups::done(action, &got.result) {
                Ok(true) => result = Some(got.result),
                Ok(false) => {}
                Err(e) => return refused(e),
            }
            continue;
        }
        items.extend(got.items);
        if matches!(got.next, Value::Null) {
            result = Some(Value::list(std::mem::take(&mut items)));
        } else {
            page = got.next;
        }
    }
    let Some(result) = result else {
        return Err(format!(
            "{source}: the action asked again (another page, or work not yet done): the recording has no answer for it"
        ));
    };
    // messaging: every request that follows the action's own is recorded too.
    if step < first.then.len() && t.error.is_none() {
        return Err(format!(
            "{source}: the action makes {} more requests: the recording has no answer for them",
            first.then.len() - step
        ));
    }
    if let Some(want) = &t.error {
        return Err(format!(
            "{source}: it succeeded; the recording says it is refused (\"{want}\")"
        ));
    }
    if let Some(want) = &t.result {
        let got: Json = serde_json::from_str(&result.to_json()).unwrap_or(Json::Null);
        if !same(&got, want) {
            return Err(format!(
                "{source}: result: it gave {got}, the recording has {want}"
            ));
        }
    }
    Ok(())
}

/// The file a run keeps of a recorded answer: named as its answer or address names it, typed as it says, sized by
/// its recorded body.
fn kept_file(url: &str, headers: &BTreeMap<String, String>, body: &Json) -> Json {
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };
    let name = crate::files::steps::file_name(&header("content-disposition"), url);
    let mut kind = header("content-type");
    if kind.is_empty() {
        kind = crate::files::steps::guess_type(&name).to_owned();
    }
    let size = match body {
        Json::String(t) => t.len(),
        other => other.to_string().len(),
    };
    json!({ "name": name, "type": kind, "size": size })
}
