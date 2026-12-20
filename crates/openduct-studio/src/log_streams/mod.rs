// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Log streaming: the audit log's entries and finished runs, sent as they happen to places the installation's admin
//! sets - a webhook (each event signed with HMAC-SHA256), syslog (RFC 5424, framed by octet counting, over TCP or
//! TLS) or Sentry (an envelope to a project's DSN).
//!
//! - **Each destination has its own queue**, bounded ([`QUEUE`] events): an event that finds it full is dropped and
//!   counted, so a slow or dead destination never holds up a request or a run, nor fills the memory.
//! - **Each event is tried [`ATTEMPTS`] times**, waiting twice as long each time (from 1 s, at most 30 s), in order;
//!   then it is counted as failed with the reason, and the next one is tried.
//! - **Each node sends what happened on it**: the requests it answered, the runs it ran; a change made on one node
//!   reaches the others' destinations within [`LOOK_AGAIN`].
//! - **Nothing secret**: an audit entry is what the audit log keeps (no password, token or field value); a run is
//!   its workflow, status, failed step and error - not its records. The webhook's secret and Sentry's DSN are
//!   sealed, and never shown back.

mod deliver;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use hyper::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::State;
use crate::api::{changing, signed_in, text};
use crate::http::{Answer, Call, json, problem};
use crate::model::{SCHEMA, new_id, now};

pub(crate) use deliver::Sender;

/// Where the destinations are kept, by id.
pub(crate) const LOG_STREAMS: &str = "__openduct.model.log-streams";
/// The most destinations an installation has.
const MOST: usize = 10;
/// The most events waiting for one destination.
pub(crate) const QUEUE: usize = 1000;
/// How many times an event is tried.
pub(crate) const ATTEMPTS: u32 = 5;
/// The first wait before trying again, and the longest.
#[cfg(not(test))]
pub(crate) const FIRST_WAIT: Duration = Duration::from_secs(1);
#[cfg(test)]
pub(crate) const FIRST_WAIT: Duration = Duration::from_millis(10);
pub(crate) const LONGEST_WAIT: Duration = Duration::from_secs(30);
/// How often each node looks for destinations another node changed.
const LOOK_AGAIN: Duration = Duration::from_secs(15);
/// The largest event sent; a larger one is cut to what says what it is.
pub(crate) const MOST_EVENT: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Webhook,
    Syslog,
    Sentry,
}

/// What a destination is sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Events {
    /// Every entry of the audit log.
    Audit,
    /// Every finished run.
    Runs,
    /// The runs that failed.
    FailedRuns,
}

/// A place events go to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Destination {
    pub schema: u32,
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub on: bool,
    pub events: Vec<Events>,
    /// A webhook's address; a syslog server's host.
    #[serde(default)]
    pub address: String,
    /// A syslog server's port.
    #[serde(default)]
    pub port: u16,
    /// Syslog over TLS (RFC 5425).
    #[serde(default)]
    pub tls: bool,
    /// The CA a syslog server's certificate is checked against (PEM), if not the system's.
    #[serde(default)]
    pub ca: String,
    /// The webhook's signing secret, or Sentry's DSN: sealed.
    #[serde(default)]
    pub sealed: String,
    pub updated: u64,
    pub by: String,
    #[serde(default)]
    pub deleted: Option<u64>,
}

impl Destination {
    fn wants(&self, kind: Events, failed: bool) -> bool {
        self.events.contains(&kind)
            || (kind == Events::Runs && failed && self.events.contains(&Events::FailedRuns))
    }
}

/// How a destination has done since this node started.
#[derive(Debug, Default)]
pub(crate) struct Stats {
    pub sent: AtomicU64,
    pub dropped: AtomicU64,
    pub failed: AtomicU64,
    pub last_error: Mutex<Option<String>>,
}

struct Worker {
    destination: Destination,
    queue: mpsc::Sender<Value>,
}

/// The destinations' queues on this node.
#[derive(Default)]
pub(crate) struct Streams {
    workers: RwLock<Vec<Worker>>,
    stats: Mutex<HashMap<String, Arc<Stats>>>,
    /// What the workers were made from: ids and when each was changed.
    made_from: Mutex<String>,
    /// Finished runs, before they are told which workspace and workflow they are of.
    runs: Mutex<Option<mpsc::Sender<Value>>>,
    /// Who this node is, in syslog's HOSTNAME.
    pub(crate) node: String,
}

impl std::fmt::Debug for Streams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Streams").finish_non_exhaustive()
    }
}

fn seal_bound(id: &str) -> String {
    format!("__log-streams/{id}")
}

impl Streams {
    pub(crate) fn new(node: &str) -> Self {
        Self {
            node: node.to_owned(),
            ..Self::default()
        }
    }

    pub(crate) fn stats_of(&self, id: &str) -> Arc<Stats> {
        self.stats
            .lock()
            .map(|mut s| Arc::clone(s.entry(id.to_owned()).or_default()))
            .unwrap_or_default()
    }

    /// An event for the destinations that take its kind: queued, or dropped and counted where the queue is full.
    pub(crate) fn send(&self, kind: Events, failed: bool, event: &Value) {
        let Ok(workers) = self.workers.read() else {
            return;
        };
        for w in workers.iter().filter(|w| w.destination.wants(kind, failed)) {
            if let Err(mpsc::error::TrySendError::Full(_)) = w.queue.try_send(event.clone()) {
                self.stats_of(&w.destination.id)
                    .dropped
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// An audit entry, as written.
    pub(crate) fn audit(&self, entry: &Value) {
        if self.workers.read().is_ok_and(|w| w.is_empty()) {
            return;
        }
        self.send(
            Events::Audit,
            false,
            &json!({ "type": "audit", "node": self.node, "entry": entry }),
        );
    }

    /// A finished run, from the runner: told which workspace and workflow it is of before it is sent.
    pub(crate) fn run_finished(&self, run: Value) {
        if self.workers.read().is_ok_and(|w| w.is_empty()) {
            return;
        }
        if let Ok(runs) = self.runs.lock()
            && let Some(queue) = runs.as_ref()
        {
            let _ = queue.try_send(run);
        }
    }

    /// The workers made again from the destinations kept, if they changed: a destination unchanged keeps its
    /// worker (its order, its connection); a changed one's old queue is let go (its events still sent).
    pub(crate) async fn reload(&self, state: &State) {
        let _ = state.model.log_streams.refresh().await;
        let all = destinations(state).await;
        let made_from: String = all.iter().map(|d| format!("{}@{};", d.id, d.updated)).collect();
        if self.made_from.lock().is_ok_and(|m| *m == made_from) {
            return;
        }
        let mut old = self
            .workers
            .write()
            .map(|mut w| std::mem::take(&mut *w))
            .unwrap_or_default();
        let mut workers = Vec::new();
        for d in all.into_iter().filter(|d| d.on) {
            if let Some(at) = old
                .iter()
                .position(|w| w.destination.id == d.id && w.destination.updated == d.updated)
            {
                workers.push(old.swap_remove(at));
                continue;
            }
            let secret = state
                .vault
                .open(&seal_bound(&d.id), &d.sealed)
                .and_then(|f| f.get("value").cloned());
            let (queue, waiting) = mpsc::channel(QUEUE);
            let sender = Sender::new(&d, secret, &self.node);
            tokio::spawn(work(sender, waiting, self.stats_of(&d.id)));
            workers.push(Worker {
                destination: d,
                queue,
            });
        }
        if let Ok(mut held) = self.workers.write() {
            *held = workers;
        }
        if let Ok(mut m) = self.made_from.lock() {
            *m = made_from;
        }
    }
}

/// A destination's queue, sent in order: each event tried [`ATTEMPTS`] times, then counted as failed.
pub(crate) async fn work(mut sender: Sender, mut waiting: mpsc::Receiver<Value>, stats: Arc<Stats>) {
    while let Some(event) = waiting.recv().await {
        let mut wait = FIRST_WAIT;
        for attempt in 1..=ATTEMPTS {
            match sender.deliver(&event).await {
                Ok(()) => {
                    stats.sent.fetch_add(1, Ordering::Relaxed);
                    break;
                }
                Err(e) if attempt == ATTEMPTS => {
                    stats.failed.fetch_add(1, Ordering::Relaxed);
                    tracing::warn!(error = e, "an event could not be streamed");
                    if let Ok(mut last) = stats.last_error.lock() {
                        *last = Some(e);
                    }
                }
                Err(_) => {
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(LONGEST_WAIT);
                }
            }
        }
    }
}

/// Keeps this node's destinations as they are kept in the cluster's model, and tells finished runs where they were.
pub(crate) async fn keep_streaming(state: Arc<State>) {
    let (runs, mut finished) = mpsc::channel::<Value>(QUEUE);
    if let Ok(mut held) = state.streams.runs.lock() {
        *held = Some(runs);
    }
    let streams = Arc::clone(&state.streams);
    openduct_flow::run_events::listen(move |run| streams.run_finished(run));
    let told = Arc::clone(&state);
    tokio::spawn(async move {
        while let Some(mut run) = finished.recv().await {
            let id = run
                .get("workflow")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let failed = run.get("status").and_then(Value::as_str) == Some("failed");
            if let Some(w) = told.model.workflows.get(&id).await
                && let Some(fields) = run.as_object_mut()
            {
                fields.insert("workflow".to_owned(), json!({ "id": id, "name": w.name }));
                fields.insert("workspace".to_owned(), json!(w.workspace));
            }
            let event = json!({ "type": "run", "node": told.streams.node, "run": run });
            told.streams.send(Events::Runs, failed, &event);
        }
    });
    loop {
        state.streams.reload(&state).await;
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

async fn destinations(state: &State) -> Vec<Destination> {
    let mut all: Vec<Destination> = state
        .model
        .log_streams
        .all()
        .await
        .into_iter()
        .map(|(_, d)| d)
        .filter(|d| d.deleted.is_none())
        .collect();
    all.sort_by(|a, b| a.name.cmp(&b.name));
    all
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "log-streams"]) => list(state, call).await,
        (&Method::POST, ["api", "log-streams"]) => save(state, call, None).await,
        (&Method::PUT, ["api", "log-streams", id]) => save(state, call, Some(id)).await,
        (&Method::DELETE, ["api", "log-streams", id]) => remove(state, call, id).await,
        (&Method::POST, ["api", "log-streams", id, "try"]) => try_one(state, call, id).await,
        _ => return None,
    })
}

async fn installation_admin(state: &State, call: &Call, change: bool) -> Result<String, Answer> {
    let (user, _) = if change {
        changing(state, call).await?
    } else {
        signed_in(state, call).await?
    };
    if user.admin {
        Ok(user.id)
    } else {
        Err(problem(
            StatusCode::FORBIDDEN,
            "log streaming is the installation's admin's to set",
        ))
    }
}

fn shown(state: &State, d: &Destination) -> Value {
    let stats = state.streams.stats_of(&d.id);
    let last_error = stats.last_error.lock().ok().and_then(|e| e.clone());
    json!({
        "id": d.id, "name": d.name, "kind": d.kind, "on": d.on, "events": d.events,
        "address": d.address, "port": d.port, "tls": d.tls, "ca": !d.ca.is_empty(),
        "secret": !d.sealed.is_empty(), "updated": d.updated,
        "sent": stats.sent.load(Ordering::Relaxed), "dropped": stats.dropped.load(Ordering::Relaxed),
        "failed": stats.failed.load(Ordering::Relaxed), "last_error": last_error,
    })
}

/// `GET /api/log-streams`: the destinations, with how each has done on this node; secrets never.
async fn list(state: &State, call: &Call) -> Answer {
    if let Err(answer) = installation_admin(state, call, false).await {
        return answer;
    }
    let _ = state.model.log_streams.refresh().await;
    let all: Vec<Value> = destinations(state)
        .await
        .iter()
        .map(|d| shown(state, d))
        .collect();
    json(
        StatusCode::OK,
        &json!({ "destinations": all, "queue": QUEUE, "attempts": ATTEMPTS }),
    )
}

/// The destination a request describes, checked; `secret` the new secret, if one is given.
pub(crate) fn checked(
    body: &Value,
    old: Option<Destination>,
) -> Result<(Destination, Option<String>), String> {
    let mut d = old.unwrap_or(Destination {
        schema: SCHEMA,
        id: new_id(),
        name: String::new(),
        kind: Kind::Webhook,
        on: true,
        events: vec![Events::Audit],
        address: String::new(),
        port: 0,
        tls: true,
        ca: String::new(),
        sealed: String::new(),
        updated: 0,
        by: String::new(),
        deleted: None,
    });
    if body.get("name").is_some() {
        d.name = text(body, "name").trim().to_owned();
    }
    if d.name.is_empty() || d.name.chars().count() > 60 {
        return Err("name: 1 to 60 characters".to_owned());
    }
    if let Some(kind) = body.get("kind") {
        d.kind = serde_json::from_value(kind.clone()).map_err(|_| "kind: webhook, syslog or sentry")?;
    }
    if let Some(on) = body.get("on") {
        d.on = on.as_bool().ok_or("on: true or false")?;
    }
    if let Some(events) = body.get("events") {
        let mut events: Vec<Events> = serde_json::from_value(events.clone())
            .map_err(|_| "events: a list of audit, runs, failed_runs")?;
        events.sort();
        events.dedup();
        d.events = events;
    }
    if d.events.is_empty() {
        return Err("events: at least one of audit, runs, failed_runs".to_owned());
    }
    if body.get("address").is_some() {
        d.address = text(body, "address").trim().to_owned();
    }
    if let Some(port) = body.get("port") {
        d.port = port
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .filter(|p| *p > 0)
            .ok_or("port: 1 to 65535")?;
    }
    if let Some(tls) = body.get("tls") {
        d.tls = tls.as_bool().ok_or("tls: true or false")?;
    }
    if body.get("ca").is_some() {
        d.ca = text(body, "ca").trim().to_owned();
    }
    let secret = Some(text(body, "secret").trim().to_owned()).filter(|s| !s.is_empty());
    if secret.as_ref().is_some_and(|s| s.len() > 1024) {
        return Err("secret: at most 1024 characters".to_owned());
    }
    deliver::check(&d, secret.as_deref())?;
    Ok((d, secret))
}

/// `POST /api/log-streams`, `PUT /api/log-streams/<id>`: a destination made or changed; an empty secret keeps it.
async fn save(state: &State, call: &Call, id: Option<&str>) -> Answer {
    let by = match installation_admin(state, call, true).await {
        Ok(by) => by,
        Err(answer) => return answer,
    };
    let _ = state.model.log_streams.refresh().await;
    let all = destinations(state).await;
    let old = match id {
        Some(id) => match all.iter().find(|d| d.id == id) {
            Some(d) => Some(d.clone()),
            None => return problem(StatusCode::NOT_FOUND, "no such destination"),
        },
        None if all.len() >= MOST => {
            return problem(StatusCode::CONFLICT, &format!("at most {MOST} destinations"));
        }
        None => None,
    };
    let had_secret = old.as_ref().is_some_and(|d| !d.sealed.is_empty());
    let (mut d, secret) = match checked(&call.body, old) {
        Ok(found) => found,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    if d.kind == Kind::Sentry && secret.is_none() && !had_secret {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "secret: the Sentry project's DSN",
        );
    }
    if let Some(secret) = secret {
        let fields: BTreeMap<String, String> = [("value".to_owned(), secret)].into();
        d.sealed = match state.vault.seal(&seal_bound(&d.id), &fields) {
            Ok(s) => s,
            Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
        };
    }
    d.updated = now();
    d.by = by;
    if let Err(e) = state.model.log_streams.put(&d.id, &d).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.streams.reload(state).await;
    json(
        if id.is_some() {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        },
        &shown(state, &d),
    )
}

async fn remove(state: &State, call: &Call, id: &str) -> Answer {
    if let Err(answer) = installation_admin(state, call, true).await {
        return answer;
    }
    let Some(mut d) = destinations(state).await.into_iter().find(|d| d.id == id) else {
        return problem(StatusCode::NOT_FOUND, "no such destination");
    };
    d.deleted = Some(now());
    d.sealed = String::new();
    d.updated = now();
    if let Err(e) = state.model.log_streams.put(id, &d).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.streams.reload(state).await;
    json(StatusCode::OK, &json!({ "removed": id }))
}

/// `POST /api/log-streams/<id>/try`: one event sent at once, once; what came of it.
async fn try_one(state: &State, call: &Call, id: &str) -> Answer {
    if let Err(answer) = installation_admin(state, call, true).await {
        return answer;
    }
    let Some(d) = destinations(state).await.into_iter().find(|d| d.id == id) else {
        return problem(StatusCode::NOT_FOUND, "no such destination");
    };
    let secret = state
        .vault
        .open(&seal_bound(&d.id), &d.sealed)
        .and_then(|f| f.get("value").cloned());
    let mut sender = Sender::new(&d, secret, &state.streams.node);
    let event = json!({ "type": "test", "node": state.streams.node,
                        "said": "A test from OpenDuct's log streaming: this destination is reached." });
    match sender.deliver(&event).await {
        Ok(()) => json(StatusCode::OK, &json!({ "sent": true })),
        Err(e) => problem(StatusCode::BAD_GATEWAY, &e),
    }
}

/// Who this node is, as syslog's HOSTNAME and the events' `node` say: the host people reach it by (from its public
/// address `public`), and the address it listens on.
pub(crate) fn node_name(public: &str, addr: std::net::SocketAddr) -> String {
    let host = public
        .split("://")
        .nth(1)
        .unwrap_or_default()
        .split('/')
        .next()
        .unwrap_or_default();
    if host.is_empty() || host == addr.to_string() {
        addr.to_string()
    } else {
        format!("{host}/{addr}")
    }
}
