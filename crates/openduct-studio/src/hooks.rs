// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Webhooks: `/hooks/<hook>` takes a delivery from any system - JSON, a form or text - for the workflow whose
//! (random) hook it is, checks its token if the workflow has one (`x-openduct-token`, a bearer token, the header
//! messengers send it in, or `?token=`), keeps it in the workflow's topic and only then answers 202, so a delivery
//! answered is a delivery that runs. A workflow that is off answers 503, and a hook no workflow has 404.
//!
//! A workflow with a respond step answers its caller itself: the hook waits for the run (30 seconds, or as long as
//! its respond steps say, at most 5 minutes), and answers with the status, headers and body - or file - the respond
//! step gave: 500 if the run failed, 202 as before if no respond step ran or the run took longer. A webhook whose
//! trigger says `stream` sends an AI step's or an agent's words as they are written instead (see hook_stream.rs). A
//! webhook whose trigger says `idempotency` answers a repeat of a call as it answered the call (see hook_repeats.rs).
//!
//! A workflow with several triggers has an address for each that takes deliveries: `/hooks/<hook>/<name>`, by the
//! trigger's name - and `/hooks/<hook>` too when it has only one such trigger. Each checks its own token, sign-in and
//! addresses, and its runs say which trigger they came by (`trigger.name`).

use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::header::{HeaderName, HeaderValue};
use hyper::{Response, StatusCode};
use openduct_flow::runner::{self, Topics};
use openduct_flow::{HookStream, Kind, Named, Step, Trigger, Workflow};
use serde_json::{Value, json};

use openduct_flow::ip_range::{IpRange, any_contains};

use crate::State;
use crate::history::end_of;
use crate::hook_guard::Why;
use crate::http::{Answer, Call, Streamed, json as answer_json, problem};
use crate::model::{PRODUCTION, WorkflowRecord};
use crate::workflows::{definition_of, now_ms};

/// Headers a respond step may not set: the hook answers from the studio's own address, so no cookies; and those
/// the server sets itself.
const NOT_SET: &[&str] = &[
    "set-cookie",
    "content-length",
    "transfer-encoding",
    "connection",
    "keep-alive",
    "upgrade",
];

/// The headers a token may come in.
const TOKEN_HEADERS: &[&str] = &["x-openduct-token", "x-telegram-bot-api-secret-token"];

/// A delivery taken in: the workflow it starts, and what its run is given.
pub(crate) struct Taken {
    pub(crate) record: WorkflowRecord,
    pub(crate) workflow: openduct_flow::Workflow,
    pub(crate) value: Value,
    pub(crate) details: Value,
    /// Its webhook's `stream`, when it says one: a webhook's answer as it is written.
    pub(crate) stream: Option<HookStream>,
    /// Its webhook's `idempotency`, when it says one: a call sent again, by its key, answered as the first was.
    pub(crate) idempotency: Option<openduct_flow::Idempotency>,
    /// contract: the workflow and version its answers say they came from - none without a contract.
    pub(crate) stamp: Option<crate::contract::Stamp>,
}

pub(crate) async fn deliver(state: &State, call: &Call, hook: &str) -> Streamed {
    let mut taken = match take(state, call, hook).await {
        Ok(taken) => taken,
        Err(answer) => return answer.map(BodyExt::boxed),
    };
    // contract: every answer says the workflow and version; the run where it is known (a repeat's, the one it repeats).
    let stamp = taken.stamp.clone();
    let mut answer = if let Some(stream) = taken.stream.take() {
        // a webhook's answer as it is written
        crate::hook_stream::answer(state, taken, &stream).await
    } else if let Some(setting) = taken.idempotency.take() {
        // a webhook's repeats taken as one: the setting of the trigger the call was for
        crate::hook_repeats::answered(state, call, taken, &setting)
            .await
            .map(BodyExt::boxed)
    } else {
        answered(state, taken).await.map(BodyExt::boxed)
    };
    let repeat_of = answer
        .headers()
        .get(crate::hook_repeats::REPEAT_OF)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if answer.headers().get(crate::contract::RUN_HEADER).is_none() {
        crate::contract::stamp(&mut answer, stamp.as_ref(), repeat_of.as_deref());
    }
    answer
}

/// Which of a workflow's triggers a call to one of its addresses is for, and the rest of the address after it, by
/// what follows the hook (`rest`): its one trigger; of several, the one `rest` begins with the name of - or the only
/// one of them `takes` is true for. None: the address is no trigger's.
pub(crate) fn addressed<'w>(
    workflow: &'w Workflow,
    rest: &str,
    takes: impl Fn(&Trigger) -> bool,
) -> Option<(&'w Named, String)> {
    if !workflow.several() {
        return workflow
            .triggers
            .first()
            .filter(|t| takes(&t.trigger))
            .map(|t| (t, rest.to_owned()));
    }
    let (first, after) = rest.split_once('/').unwrap_or((rest, ""));
    let mut taking = workflow.triggers_where(&takes);
    if let Some(named) = workflow
        .triggers_where(&takes)
        .find(|t| t.name.as_deref() == Some(first))
    {
        return Some((named, after.to_owned()));
    }
    match (taking.next(), taking.next()) {
        (Some(only), None) => Some((only, rest.to_owned())),
        _ => None,
    }
}

/// Whether a trigger takes deliveries at `/hooks/`: a webhook, or an app's.
pub(crate) fn hooked(trigger: &Trigger) -> bool {
    matches!(trigger, Trigger::Webhook { .. }) || crate::app_hooks::takes_deliveries(trigger)
}

/// The delivery checked and read; or the answer its caller gets at once.
async fn take(state: &State, call: &Call, hook: &str) -> Result<Taken, Answer> {
    let found = state
        .model
        .workflows
        .all()
        .await
        .into_iter()
        .map(|(_, w)| w)
        .find(|w| w.hook == hook && w.deleted.is_none());
    let Some(record) = found else {
        return Err(problem(StatusCode::NOT_FOUND, "no such webhook"));
    };
    let definition = definition_of(state, &record).await;
    let Ok(workflow) = crate::custom_apps::workflow(&record.workspace, &definition, Some(&record.id)) else {
        return Err(problem(StatusCode::NOT_FOUND, "no such webhook"));
    };
    // After the hook: the trigger's name, of several, and the rest of the address.
    let after = call
        .path
        .trim_start_matches('/')
        .splitn(3, '/')
        .nth(2)
        .unwrap_or_default();
    // One trigger alone: an app's that polls says it takes no deliveries. Of several, only those that do have one.
    let several = workflow.several();
    let found = addressed(&workflow, after, |t| match t {
        Trigger::App(_) if !several => true,
        t => hooked(t),
    });
    let Some((named, rest)) = found else {
        return Err(problem(StatusCode::NOT_FOUND, "no such webhook"));
    };
    // app triggers: an app's own delivery, checked against the app's signature.
    if let Trigger::App(t) = &named.trigger {
        return Err(crate::app_hooks::deliver(state, call, &record, t, named).await);
    }
    let Trigger::Webhook {
        token,
        credential,
        allow_from,
        stream,
        idempotency,
    } = &named.trigger
    else {
        return Err(problem(StatusCode::NOT_FOUND, "no such webhook"));
    };
    if !record.active {
        return Err(problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "the workflow is a draft",
        ));
    }
    let (claims, hidden) = match guarded(
        state,
        call,
        &record,
        token.as_deref(),
        credential.as_deref(),
        allow_from,
    ) {
        Ok(signed) => signed,
        Err(answer) => return Err(answer),
    };
    let value = if call.content_type.contains("json") {
        call.body.clone()
    } else if call.content_type.starts_with("application/x-www-form-urlencoded") {
        Value::Object(form(&String::from_utf8_lossy(&call.raw)))
    } else if call.content_type.starts_with("multipart/form-data") {
        let mut fields = multipart(&call.content_type, &call.raw);
        // files: the form's files kept, each given to the run as its field's value.
        let kept = crate::run_files::uploads(
            state,
            &record.workspace,
            &call.content_type,
            &call.raw,
            &mut fields,
        )
        .await;
        if let Err(e) = kept {
            return Err(problem(StatusCode::UNPROCESSABLE_ENTITY, &e));
        }
        Value::Object(fields)
    } else {
        Value::String(String::from_utf8_lossy(&call.raw).into_owned())
    };
    // contract: the input checked before anything runs - 422 with every problem.
    if let Some(mut refused) = crate::contract::refused(&workflow, &value) {
        let stamp = crate::contract::Stamp::of(&workflow, &record);
        crate::contract::stamp(&mut refused, stamp.as_ref(), None);
        return Err(refused);
    }
    let shown: serde_json::Map<String, Value> = call
        .headers
        .iter()
        .filter(|(k, _)| {
            !matches!(k.as_str(), "authorization" | "cookie")
                && !TOKEN_HEADERS.contains(&k.as_str())
                && hidden.as_deref() != Some(k.as_str())
        })
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    let query: serde_json::Map<String, Value> = form(&call.query)
        .into_iter()
        .filter(|(k, _)| k != "token")
        .collect();
    let mut details = json!({
        "trigger": "webhook", "method": call.method.as_str(), "path": format!("/{rest}"),
        "query": Value::Object(query), "headers": shown, "at": runner::iso(now_ms()),
    });
    if let (Some(claims), Some(fields)) = (claims, details.as_object_mut()) {
        fields.insert("jwt".to_owned(), claims);
    }
    // Who sent it, when its trigger says: one sender's runs in order, gathered, one at a time (model/lane.rs).
    let details = named.keyed(&value, runner::named_json(details, named.name.as_deref()));
    let (stream, idempotency) = (stream.clone(), idempotency.clone());
    let stamp = crate::contract::Stamp::of(&workflow, &record);
    Ok(Taken {
        record,
        workflow,
        value,
        details,
        stream,
        idempotency,
        stamp,
    })
}

/// Kept on the workflow's topic and answered 202 at once - or, with a respond step, its run waited for and its answer
/// given.
pub(crate) async fn answered(state: &State, taken: Taken) -> Answer {
    let Taken {
        record,
        workflow,
        value,
        details,
        stamp,
        ..
    } = taken;
    // installation: while runs are held, nobody waits for a run - the delivery is kept, and answered at once.
    let Some(wait) = answers(&workflow.steps).filter(|_| !state.installation.is_held()) else {
        let queued = crate::workflows::queued(state, &record.id, &value, &details).await;
        let run = queued.as_ref().ok().cloned();
        let mut answer = crate::workflows::queued_answer(state, queued);
        crate::contract::stamp(&mut answer, stamp.as_ref(), run.as_deref());
        return answer;
    };
    let (runs, from, run) = match started(state, &record, &value, &details).await {
        Ok(started) => started,
        Err(answer) => return answer,
    };
    let deadline = Instant::now() + wait;
    let mut answer = match kept(
        &state.shared,
        &runs,
        from,
        &run,
        deadline,
        state.stopping.subscribe(),
    )
    .await
    {
        Some(kept) => reply(state, &record.workspace, &kept, &run).await,
        None => answer_json(StatusCode::ACCEPTED, &json!({ "accepted": true, "run": run })),
    };
    crate::contract::stamp(&mut answer, stamp.as_ref(), Some(&run));
    answer
}

/// The delivery kept, for a run its caller waits for: the runs' topic, where its runs ended before, and the run's id.
pub(crate) async fn started(
    state: &State,
    record: &WorkflowRecord,
    value: &Value,
    details: &Value,
) -> Result<(String, i64, String), Answer> {
    started_with(state, record, value, details, Vec::new()).await
}

/// As [`started`], the event carrying `headers`.
pub(crate) async fn started_with(
    state: &State,
    record: &WorkflowRecord,
    value: &Value,
    details: &Value,
    headers: Vec<(String, Bytes)>,
) -> Result<(String, i64, String), Answer> {
    let runs = Topics::of(&record.id).runs;
    let id = record.id.clone();
    let topic = runs.clone();
    // Where the runs end now: this delivery's run comes after.
    let from = state
        .with_client(|client| {
            Box::pin(async move {
                runner::prepare(client, &id).await?;
                end_of(client, &topic).await
            })
        })
        .await
        .map_err(|e| problem(StatusCode::SERVICE_UNAVAILABLE, &e))?;
    let run = crate::workflows::queued_with(state, &record.id, value, details, headers)
        .await
        .map_err(|e| problem(StatusCode::SERVICE_UNAVAILABLE, &e))?;
    Ok((runs, from, run))
}

/// The record of run `run`, kept on `runs` from offset `next` on; none when `deadline` comes first, or the studio
/// stops (`stopping`).
pub(crate) async fn kept(
    shared: &openduct_broker::client::Shared,
    runs: &str,
    mut next: i64,
    run: &str,
    deadline: Instant,
    mut stopping: tokio::sync::watch::Receiver<bool>,
) -> Option<Value> {
    loop {
        // Waits with every other reader of the node, in one request (Shared::fetch): answered the moment a run is
        // kept, so the caller hears as soon as its run is done - not at the next look.
        let from = [(0, next)];
        let fetched = tokio::select! {
            fetched = tokio::time::timeout_at(deadline.into(), shared.fetch(runs, &from)) => fetched,
            _ = stopping.wait_for(|s| *s) => return None,
        };
        let found = match fetched {
            Ok(Ok(fetched)) => fetched
                .into_iter()
                .filter(|f| f.partition == 0)
                .flat_map(|f| crate::history::records_from(f.batches, &mut next))
                .collect::<Vec<_>>(),
            // The broker did not answer this once: looked at again, until the caller's time is up.
            Ok(Err(_)) => {
                tokio::time::sleep(Duration::from_millis(150)).await;
                Vec::new()
            }
            Err(_) => Vec::new(),
        };
        for r in found {
            if r.key.as_deref() == Some(run.as_bytes()) {
                let kept = r
                    .value
                    .as_ref()
                    .and_then(|v| serde_json::from_slice(v).ok())
                    .unwrap_or(Value::Null);
                // Keep nothing: the whole run, from this node's memory.
                return Some(openduct_flow::keep_values::held::whole(runs, kept));
            }
        }
        if Instant::now() >= deadline {
            return None;
        }
    }
}

/// Webhook guards and sign-ins: the caller's address one the trigger allows, not in a cool-off, and signed in as the
/// trigger says (its token, or its credential: a JWT's claims go to the run, and a header credential's header is kept
/// from its record). Refusals are counted for the trigger's window; failed sign-ins, for the cool-off.
fn guarded(
    state: &State,
    call: &Call,
    record: &WorkflowRecord,
    token: Option<&str>,
    credential: Option<&str>,
    allow_from: &[IpRange],
) -> Result<(Option<Value>, Option<String>), Answer> {
    let guard = &state.hook_guard;
    let from = crate::caller::caller(call.peer, &call.headers, &state.trusted_proxies);
    if !allow_from.is_empty() && !any_contains(allow_from, from) {
        guard.refused(&record.id, from, Why::NotAllowed, now_ms());
        return Err(problem(
            StatusCode::FORBIDDEN,
            "this webhook takes no calls from this address",
        ));
    }
    if token.is_none() && credential.is_none() {
        return Ok((None, None));
    }
    let now = Instant::now();
    if let Some(left) = guard.cooling_off(&record.id, from, now) {
        guard.refused(&record.id, from, Why::CoolingOff, now_ms());
        return Err(cooling_off(left));
    }
    let mut signed = (None, None);
    let wrong = if let Some(name) = credential {
        // credential sharing: a delivery acts as no one, so it is checked with no one's personal credential.
        let Some(credential) = state.vault.usable(&record.workspace, PRODUCTION, name, None) else {
            return Err(problem(
                StatusCode::SERVICE_UNAVAILABLE,
                "the workflow's credential is missing",
            ));
        };
        match crate::hook_sign_in::check(&credential, &call.headers, std::time::SystemTime::now()) {
            Ok(claims) => {
                signed = (claims, crate::hook_sign_in::hidden_header(&credential));
                None
            }
            Err(refused) if refused.is_callers() => Some(refused.answer()),
            // The credential cannot check anyone: not the caller's failure.
            Err(refused) => return Err(refused.answer()),
        }
    } else {
        let header = |name: &str| {
            call.headers
                .iter()
                .find(|(k, _)| k == name)
                .map(|(_, v)| v.as_str())
        };
        let given = TOKEN_HEADERS
            .iter()
            .find_map(|h| header(h))
            .or_else(|| header("authorization").and_then(|a| a.strip_prefix("Bearer ")))
            .or_else(|| query_value(&call.query, "token"))
            .unwrap_or_default();
        (!same(given.as_bytes(), token.unwrap_or_default().as_bytes())).then(|| {
            problem(
                StatusCode::UNAUTHORIZED,
                "the webhook's token is missing or wrong",
            )
        })
    };
    match wrong {
        None => {
            guard.succeeded(&record.id, from);
            Ok(signed)
        }
        Some(answer) => {
            guard.refused(&record.id, from, Why::SignIn, now_ms());
            guard.failed(&record.id, from, now);
            Err(answer)
        }
    }
}

/// 429 for an address in a cool-off, with how long it has left.
fn cooling_off(left: Duration) -> Answer {
    let seconds = crate::hook_guard::seconds(left);
    let mut answer = problem(
        StatusCode::TOO_MANY_REQUESTS,
        &format!("too many failed sign-ins from this address: try again in {seconds} seconds"),
    );
    answer
        .headers_mut()
        .insert(hyper::header::RETRY_AFTER, HeaderValue::from(seconds));
    answer
}

/// How long the caller waits, when any of these steps (a branch's, a loop's or a case's included) answers it: the
/// longest a respond step says, or 30 seconds.
pub(crate) fn answers(steps: &[Step]) -> Option<Duration> {
    steps
        .iter()
        .filter_map(|s| match &s.kind {
            Kind::Respond(r) => Some(r.within.unwrap_or(openduct_flow::RESPOND_WITHIN)),
            Kind::If { then, otherwise, .. } => answers(then).max(answers(otherwise)),
            Kind::ForEach { steps, .. } => answers(steps),
            Kind::Parallel(branches) => branches.iter().filter_map(|b| answers(&b.steps)).max(),
            Kind::Repeat(r) => answers(&r.steps),
            Kind::Switch { cases, otherwise } => cases
                .iter()
                .filter_map(|c| answers(&c.steps))
                .max()
                .max(answers(otherwise)),
            Kind::Ai(ai) => ai.routes().filter_map(answers).max(), // more AI steps: a category's steps
            _ => None,
        })
        .max()
        .map(|d| d.min(openduct_flow::MAX_RESPOND_WITHIN))
}

/// The answer a finished run gives its caller: its last respond step's - a body, or a file's bytes.
pub(crate) async fn reply(state: &State, workspace: &str, kept: &Value, run: &str) -> Answer {
    if kept["status"] == "failed" {
        return problem(StatusCode::INTERNAL_SERVER_ERROR, "the workflow failed");
    }
    let Some(given) = given_of(kept) else {
        return answer_json(StatusCode::ACCEPTED, &json!({ "accepted": true, "run": run }));
    };
    given_answer(state, workspace, given).await
}

/// What a finished run's last respond step gave.
pub(crate) fn given_of(kept: &Value) -> Option<&Value> {
    kept["steps"]
        .as_array()
        .and_then(|steps| {
            steps
                .iter()
                .rev()
                .find(|s| s["kind"] == "respond" && s["error"].is_null())
        })
        .map(|s| &s["result"])
}

/// The answer a respond step gave, as its caller gets it: its status, headers and body - or file.
pub(crate) async fn given_answer(state: &State, workspace: &str, given: &Value) -> Answer {
    let status = given["status"]
        .as_u64()
        .and_then(|s| u16::try_from(s).ok())
        .and_then(|s| StatusCode::from_u16(s).ok())
        .unwrap_or(StatusCode::OK);
    let mut response = if given["file"].is_object() {
        match crate::run_files::answer_with(state, workspace, &given["file"], given["inline"] == true).await {
            Ok(r) => r,
            Err(e) => {
                return problem(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("the workflow's file: {e}"),
                );
            }
        }
    } else {
        let (body, kind) = match &given["body"] {
            Value::String(text) => (text.clone(), "text/plain; charset=utf-8"),
            Value::Null => (String::new(), "text/plain; charset=utf-8"),
            other => (other.to_string(), "application/json"),
        };
        let mut response = Response::new(Full::new(Bytes::from(body)));
        response
            .headers_mut()
            .insert(hyper::header::CONTENT_TYPE, HeaderValue::from_static(kind));
        response
    };
    *response.status_mut() = status;
    let headers = response.headers_mut();
    if let Some(given) = given["headers"].as_object() {
        for (name, value) in given {
            let lower = name.to_ascii_lowercase();
            if NOT_SET.contains(&lower.as_str()) {
                continue;
            }
            if let (Ok(name), Some(Ok(value))) = (
                HeaderName::try_from(lower),
                value.as_str().map(HeaderValue::from_str),
            ) {
                headers.insert(name, value);
            }
        }
    }
    response
}

fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
}

/// `a=1&b=x%20y` as a record of text.
/// A multipart form's fields (`multipart/form-data`, as Jotform and forms with a file upload send them): each text
/// field by its name - a name given more than once, a list - and a file by its file name only; its bytes are not kept.
/// (A delivery's files are kept by `crate::run_files::uploads`, which gives each field its file.)
pub(crate) fn multipart(content_type: &str, raw: &[u8]) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    let Some(boundary) = content_type
        .split(';')
        .find_map(|p| p.trim().strip_prefix("boundary="))
        .map(|b| b.trim_matches('"'))
        .filter(|b| !b.is_empty())
    else {
        return out;
    };
    let text = String::from_utf8_lossy(raw);
    let delimiter = format!("--{boundary}");
    for part in text.split(delimiter.as_str()).skip(1) {
        if part.starts_with("--") {
            break;
        }
        let part = part.strip_prefix("\r\n").unwrap_or(part);
        let Some((head, body)) = part.split_once("\r\n\r\n") else {
            continue;
        };
        let body = body.strip_suffix("\r\n").unwrap_or(body);
        let Some(disposition) = head
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("content-disposition:"))
        else {
            continue;
        };
        let param = |key: &str| {
            disposition
                .split(';')
                .find_map(|p| p.trim().strip_prefix(key).and_then(|v| v.strip_prefix('=')))
                .map(|v| v.trim_matches('"').to_owned())
        };
        let Some(name) = param("name") else { continue };
        let value = Value::String(param("filename").unwrap_or_else(|| body.to_owned()));
        match out.get_mut(&name) {
            Some(Value::Array(list)) => list.push(value),
            Some(first) => *first = Value::Array(vec![first.take(), value]),
            None => {
                out.insert(name, value);
            }
        }
    }
    out
}

pub(crate) fn form(text: &str) -> serde_json::Map<String, Value> {
    text.split('&')
        .filter(|p| !p.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(k), Value::String(decode(v)))
        })
        .collect()
}

// forms-and-resume: also a form's answer's.
pub(crate) fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            other => out.push(other),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Equal, in a time that does not depend on where they differ.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_multipart_form_reads_field_by_field_and_a_file_by_its_name() {
        let raw = "--XyZ\r\nContent-Disposition: form-data; name=\"q3_email\"\r\n\r\nada@example.com\r\n\
                   --XyZ\r\nContent-Disposition: form-data; name=\"size\"\r\n\r\nM\r\n\
                   --XyZ\r\nContent-Disposition: form-data; name=\"size\"\r\n\r\nL\r\n\
                   --XyZ\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"tote.jpg\"\r\n\
                   Content-Type: image/jpeg\r\n\r\n\u{1}\u{2}binary\r\n--XyZ--\r\n";
        let fields = multipart("multipart/form-data; boundary=XyZ", raw.as_bytes());
        assert_eq!(
            Value::Object(fields),
            serde_json::json!({ "q3_email": "ada@example.com", "size": ["M", "L"], "photo": "tote.jpg" })
        );
        assert!(multipart("multipart/form-data", raw.as_bytes()).is_empty());
    }

    #[test]
    fn the_caller_waits_as_long_as_the_longest_respond_step_says() {
        let steps = |yaml: &str| {
            openduct_flow::Workflow::parse(&format!("name: W\ntrigger: webhook\nsteps:\n{yaml}"))
                .map(|w| answers(&w.steps))
                .map_err(|e| e.to_string())
        };
        assert_eq!(steps("  - set: { a: 1 }\n"), Ok(None));
        assert_eq!(
            steps("  - respond: { body: ok }\n"),
            Ok(Some(openduct_flow::RESPOND_WITHIN))
        );
        assert_eq!(
            steps(
                "  - if:\n      when: value.a\n      then: [{ respond: { within: 2m } }]\n      else: [{ respond: { within: 45s } }]\n"
            ),
            Ok(Some(Duration::from_secs(120)))
        );
        assert_eq!(
            steps("  - for_each:\n      items: value.a\n      steps: [{ respond: { within: 5m } }]\n"),
            Ok(Some(Duration::from_secs(300)))
        );
    }

    #[test]
    fn each_of_several_triggers_has_its_own_address_and_one_alone_the_hook_s_too() {
        let parse = |text: &str| openduct_flow::Workflow::parse(text).unwrap_or_else(|e| panic!("{e}"));
        let at = |w: &openduct_flow::Workflow, rest: &str| {
            addressed(w, rest, hooked).map(|(t, rest)| (t.name.clone().unwrap_or_default(), rest))
        };
        let pair = |name: &str, rest: &str| Some((name.to_owned(), rest.to_owned()));
        // One trigger alone: the whole address after the hook is the run's path, as always.
        let one = parse("name: W\ntrigger: webhook\n");
        assert_eq!(at(&one, "orders/7"), pair("", "orders/7"));
        // Two webhooks: each by its name, the rest after it the run's path; the hook alone is neither's.
        let two = parse(
            "name: W\ntriggers:\n  - { name: shop, webhook: {} }\n  - { name: desk, webhook: {} }\n  \
             - { name: beat, schedule: { every: 1h } }\n",
        );
        assert_eq!(at(&two, "shop"), pair("shop", ""));
        assert_eq!(at(&two, "desk/tickets/9"), pair("desk", "tickets/9"));
        assert_eq!(at(&two, ""), None, "two webhooks: the hook alone is neither's");
        assert_eq!(at(&two, "beat"), None, "a schedule takes no deliveries");
        assert_eq!(at(&two, "other"), None);
        // One webhook beside a schedule: by its name, and at the hook alone too.
        let alone = parse(
            "name: W\ntriggers:\n  - { name: shop, webhook: {} }\n  - { name: beat, schedule: { every: 1h } }\n",
        );
        assert_eq!(at(&alone, "shop/x"), pair("shop", "x"));
        assert_eq!(at(&alone, ""), pair("shop", ""));
        assert_eq!(at(&alone, "orders/7"), pair("shop", "orders/7"));
    }

    #[test]
    fn a_form_and_a_query_read_as_text_and_tokens_compare_whole() {
        let fields = form("name=Ada+Lovelace&city=S%C3%A3o%20Paulo&bad=%zz");
        assert_eq!(fields.get("name"), Some(&json!("Ada Lovelace")));
        assert_eq!(fields.get("city"), Some(&json!("São Paulo")));
        assert_eq!(fields.get("bad"), Some(&json!("%zz")));
        assert_eq!(query_value("a=1&token=abc", "token"), Some("abc"));
        assert!(same(b"abc", b"abc") && !same(b"abc", b"abd") && !same(b"abc", b"ab"));
    }
}
