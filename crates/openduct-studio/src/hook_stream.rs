// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook's answer sent as an AI step or an agent writes it (`stream:` on the webhook trigger): as server-sent
//! events, or as the text alone, in chunks.
//!
//! The run's step tells what it writes to whoever listens on this node ([`openduct_flow::chat::listen`], the chat's
//! channel, with its limits); this hands it on to the caller, then how the run ended. A run on another node of a
//! cluster has no listener here, and an agent with a guard is never streamed: those are answered whole when the run is
//! done. The caller is held as long as an answer without streaming would be (30 seconds, or as long as a respond step
//! or the stream says), at most five minutes.
//!
//! **Events** (`text/event-stream`) are sent at once: `start` (the run's id), `text` as the step writes, `reset` when
//! it starts its text again (an agent's next turn, a retry), and one last event - `answer` (the step's whole text, and
//! a respond step's status and body when one answered), `error` (the run failed), or `accepted` (the hold time ran
//! out: the run goes on).
//!
//! **Text** (`text/plain`, chunked) waits for the step's first words: a run that ends before them is answered as
//! without streaming. Each start again is a blank line; how it ended is the `x-openduct-outcome` trailer (`done`,
//! `failed`, `accepted`), for a caller that asks for trailers (`TE: trailers`).

use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Body, Frame};
use hyper::header::{HeaderMap, HeaderValue};
use hyper::{Response, StatusCode};
use openduct_flow::HookStream;
use openduct_flow::chat::{Listening, Partial};
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};

use crate::State;
use crate::hooks::{Taken, answers, kept, reply, started};
use crate::http::{Streamed, json as answer_json};

/// How often an events answer says it is still there while nothing is written.
const PING: Duration = Duration::from_secs(15);
/// The trailer a text answer ends with.
const OUTCOME: &str = "x-openduct-outcome";

/// The caller's answer, as the trigger's `stream` says.
pub(crate) async fn answer(state: &State, taken: Taken, stream: &HookStream) -> Streamed {
    // installation: while runs are held, the delivery is kept and answered at once - nobody waits for its words.
    if state.installation.is_held() {
        let (record, value, details) = (taken.record, taken.value, taken.details);
        return crate::workflows::queue(state, &record.id, &value, &details)
            .await
            .map(BodyExt::boxed);
    }
    let Taken {
        record,
        workflow,
        value,
        mut details,
        ..
    } = taken;
    // Listened for before the run can start, so its first words are heard.
    let reply_id = crate::model::new_id();
    let listening = openduct_flow::chat::listen(&reply_id);
    if let Some(fields) = details.as_object_mut() {
        fields.insert("stream".to_owned(), json!(stream.step));
        fields.insert("reply".to_owned(), json!(reply_id));
    }
    // The longest a respond step or the stream says; 30 seconds when neither does.
    let hold = [answers(&workflow.steps), stream.within]
        .into_iter()
        .flatten()
        .max()
        .unwrap_or(openduct_flow::RESPOND_WITHIN)
        .min(openduct_flow::MAX_RESPOND_WITHIN);
    let (runs, from, run) = match started(state, &record, &value, &details).await {
        Ok(started) => started,
        Err(answer) => return answer.map(BodyExt::boxed),
    };
    let (sender, heard) = mpsc::channel(64);
    let shared = std::sync::Arc::clone(&state.shared);
    let waited = run.clone();
    let deadline = Instant::now() + hold;
    let stopping = state.stopping.subscribe();
    tokio::spawn(follow(
        Some(listening),
        async move { kept(&shared, &runs, from, &waited, deadline, stopping).await },
        sender,
    ));
    if stream.events {
        return events(run, stream.step.clone(), heard);
    }
    let step = stream.step.clone();
    let workspace = record.workspace.clone();
    text(run.clone(), step.clone(), heard, |record| async move {
        match record {
            None => answer_json(StatusCode::ACCEPTED, &json!({ "accepted": true, "run": run })),
            // A respond step's answer, as without streaming; else the step's text.
            Some(record) if failed(&record) || responded(&record).is_some() => {
                reply(state, &workspace, &record, &run).await
            }
            Some(record) => {
                let mut answer =
                    Response::new(http_body_util::Full::new(Bytes::from(text_of(&record, &step))));
                answer.headers_mut().insert(
                    hyper::header::CONTENT_TYPE,
                    HeaderValue::from_static("text/plain; charset=utf-8"),
                );
                answer
            }
        }
        .map(BodyExt::boxed)
    })
    .await
}

/// What the caller is told next.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Heard {
    /// More of the step's text.
    Text(String),
    /// The step starts its text again: an agent's next turn, or a retry.
    Reset,
    /// The run's record; none when the hold time ran out first.
    Done(Option<Value>),
}

/// Hands on what the step writes, then the run's record (`kept`), until the caller goes.
pub(crate) async fn follow(
    listening: Option<Listening>,
    kept: impl Future<Output = Option<Value>>,
    out: mpsc::Sender<Heard>,
) {
    // Listened for as long as this follows: dropped, it stops listening.
    let receiver = listening.as_ref().map(|l| l.receiver.clone());
    follow_from(receiver, kept, out).await;
    drop(listening);
}

/// [`follow`], from what the step has said so far.
async fn follow_from(
    mut receiver: Option<watch::Receiver<Partial>>,
    kept: impl Future<Output = Option<Value>>,
    out: mpsc::Sender<Heard>,
) {
    tokio::pin!(kept);
    let (mut attempt, mut told) = (0u32, 0usize);
    loop {
        let changed = async {
            match receiver.as_mut() {
                Some(r) => r.changed().await.is_ok(),
                None => std::future::pending().await,
            }
        };
        let more = tokio::select! {
            record = &mut kept => {
                let _ = out.send(Heard::Done(record)).await;
                return;
            }
            () = out.closed() => return,
            more = changed => more,
        };
        let Some(r) = receiver.as_mut().filter(|_| more) else {
            receiver = None;
            continue;
        };
        let said = {
            let partial = r.borrow_and_update();
            let mut said = Vec::new();
            if partial.attempt != attempt {
                attempt = partial.attempt;
                if told > 0 {
                    said.push(Heard::Reset);
                }
                told = 0;
            }
            if let Some(new) = partial.text.get(told..).filter(|t| !t.is_empty()) {
                said.push(Heard::Text(new.to_owned()));
                told = partial.text.len();
            }
            said
        };
        for h in said {
            if out.send(h).await.is_err() {
                return;
            }
        }
    }
}

/// The streamed step's whole text in the run's record: an AI step's `text`, an agent's answer.
pub(crate) fn text_of(record: &Value, step: &str) -> String {
    let result = record["steps"]
        .as_array()
        .and_then(|steps| steps.iter().rev().find(|s| s["name"] == step))
        .map(|s| &s["result"]);
    match result {
        Some(Value::String(t)) => t.clone(),
        Some(r) => r["text"]
            .as_str()
            .or_else(|| r["answer"].as_str())
            .unwrap_or_default()
            .to_owned(),
        None => String::new(),
    }
}

/// A respond step's status and body in the run's record, when one answered.
fn responded(record: &Value) -> Option<(Value, Value)> {
    let step = record["steps"]
        .as_array()?
        .iter()
        .rev()
        .find(|s| s["kind"] == "respond" && s["error"].is_null())?;
    let result = step.get("result")?;
    Some((
        result.get("status").cloned().unwrap_or(Value::Null),
        result.get("body").cloned().unwrap_or(Value::Null),
    ))
}

/// Whether the run's record says it failed.
fn failed(record: &Value) -> bool {
    record.get("status").and_then(Value::as_str) == Some("failed")
}

/// What is left to send of `whole` after `told`: its rest; or all of it, again, when `told` is not how it begins.
fn rest<'w>(whole: &'w str, told: &str) -> (bool, &'w str) {
    match whole.strip_prefix(told) {
        Some(rest) => (false, rest),
        None => (true, whole),
    }
}

struct Parts(mpsc::Receiver<Frame<Bytes>>);

impl Body for Parts {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.get_mut().0.poll_recv(cx).map(|f| f.map(Ok))
    }
}

fn streamed(kind: &'static str, run: &str, receiver: mpsc::Receiver<Frame<Bytes>>) -> Streamed {
    let mut response = Response::new(Parts(receiver).boxed());
    let headers = response.headers_mut();
    headers.insert(hyper::header::CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(hyper::header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert("x-accel-buffering", HeaderValue::from_static("no"));
    if let Ok(run) = HeaderValue::from_str(run) {
        headers.insert("x-openduct-run", run);
    }
    response
}

fn event(name: &str, data: &Value) -> Frame<Bytes> {
    Frame::data(Bytes::from(format!("event: {name}\ndata: {data}\n\n")))
}

/// The answer as events, sent at once.
pub(crate) fn events(run: String, step: String, mut heard: mpsc::Receiver<Heard>) -> Streamed {
    let (sender, receiver) = mpsc::channel(64);
    let response = streamed("text/event-stream; charset=utf-8", &run, receiver);
    tokio::spawn(async move {
        if sender.send(event("start", &json!({ "run": run }))).await.is_err() {
            return;
        }
        let mut ping = tokio::time::interval(PING);
        ping.tick().await;
        let mut told = String::new();
        loop {
            // None: a while with nothing written.
            let next = tokio::select! {
                h = heard.recv() => Some(h),
                () = sender.closed() => return,
                _ = ping.tick() => None,
            };
            let frames = match next {
                None => vec![Frame::data(Bytes::from_static(b": still here\n\n"))],
                Some(Some(Heard::Text(t))) => {
                    let frame = event("text", &json!({ "text": t }));
                    told.push_str(&t);
                    vec![frame]
                }
                Some(Some(Heard::Reset)) => {
                    told.clear();
                    vec![event("reset", &json!({}))]
                }
                Some(Some(Heard::Done(record))) => {
                    for f in ended(record.as_ref(), &run, &step, &told) {
                        if sender.send(f).await.is_err() {
                            return;
                        }
                    }
                    return;
                }
                Some(None) => return,
            };
            for f in frames {
                if sender.send(f).await.is_err() {
                    return;
                }
            }
        }
    });
    response
}

/// The last events: what is left of the step's text, then how the run ended.
fn ended(record: Option<&Value>, run: &str, step: &str, told: &str) -> Vec<Frame<Bytes>> {
    let Some(record) = record else {
        return vec![event("accepted", &json!({ "run": run }))];
    };
    if failed(record) {
        return vec![event(
            "error",
            &json!({ "run": run, "error": "the workflow failed" }),
        )];
    }
    let whole = text_of(record, step);
    let mut out = Vec::new();
    let (again, left) = rest(&whole, told);
    if again && !told.is_empty() {
        out.push(event("reset", &json!({})));
    }
    if !left.is_empty() {
        out.push(event("text", &json!({ "text": left })));
    }
    let mut answer = json!({ "run": run, "text": whole });
    if let (Some((status, body)), Some(fields)) = (responded(record), answer.as_object_mut()) {
        fields.insert("status".to_owned(), status);
        fields.insert("body".to_owned(), body);
    }
    out.push(event("answer", &answer));
    out
}

/// The answer as text, once the step's first words come; until then, as without streaming (`whole`).
pub(crate) async fn text<W, F>(
    run: String,
    step: String,
    mut heard: mpsc::Receiver<Heard>,
    whole: W,
) -> Streamed
where
    W: FnOnce(Option<Value>) -> F,
    F: Future<Output = Streamed>,
{
    let first = loop {
        match heard.recv().await {
            Some(Heard::Text(t)) => break t,
            Some(Heard::Reset) => {}
            Some(Heard::Done(record)) => return whole(record).await,
            None => return whole(None).await,
        }
    };
    let (sender, receiver) = mpsc::channel(64);
    let mut response = streamed("text/plain; charset=utf-8", &run, receiver);
    response
        .headers_mut()
        .insert(hyper::header::TRAILER, HeaderValue::from_static(OUTCOME));
    tokio::spawn(async move {
        let mut told = first.clone();
        if sender.send(Frame::data(Bytes::from(first))).await.is_err() {
            return;
        }
        // A start again, said as a blank line before its first words.
        let mut again = false;
        loop {
            let next = tokio::select! {
                h = heard.recv() => h,
                () = sender.closed() => return,
            };
            let (said, outcome) = match next {
                Some(Heard::Text(t)) => {
                    told.push_str(&t);
                    (t, None)
                }
                Some(Heard::Reset) => {
                    again = !told.is_empty() || again;
                    told.clear();
                    continue;
                }
                Some(Heard::Done(Some(record))) if !failed(&record) => {
                    let whole = text_of(&record, &step);
                    let (restarted, left) = rest(&whole, &told);
                    again = again || (restarted && !told.is_empty());
                    (left.to_owned(), Some("done"))
                }
                Some(Heard::Done(Some(_))) => (String::new(), Some("failed")),
                Some(Heard::Done(None)) | None => (String::new(), Some("accepted")),
            };
            if !said.is_empty() {
                let said = if std::mem::take(&mut again) {
                    format!("\n\n{said}")
                } else {
                    said
                };
                if sender.send(Frame::data(Bytes::from(said))).await.is_err() {
                    return;
                }
            }
            if let Some(outcome) = outcome {
                let mut trailers = HeaderMap::new();
                trailers.insert(OUTCOME, HeaderValue::from_static(outcome));
                let _ = sender.send(Frame::trailers(trailers)).await;
                return;
            }
        }
    });
    response
}

#[cfg(test)]
#[path = "hook_stream_tests.rs"]
mod tests;
