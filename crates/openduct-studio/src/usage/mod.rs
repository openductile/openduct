// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The installation's usage, by day and workspace (`GET /api/installation/usage`): runs by how they ended, AI calls
//! and their tokens, bytes in and out. Counts only - never a value - so they are kept whatever the installation keeps
//! of its runs.
//!
//! **Added up from the histories.** Each run is kept in its workflow's history with what it used; the counts are
//! added from there as runs are kept (tally.rs), so they always equal the history. One node adds them up - the one
//! that reads connectors, in a cluster - and keeps them on the broker in a topic of their own
//! (`__openduct.usage`, compacted): each day's counts for each workspace, and how far each history was read, written
//! together, so a restart loses nothing and counts nothing twice. Every node reads them from there.
//!
//! Days are kept 400 days; older ones are let go.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::StatusCode;
use openduct_broker::client::{ClientError, Outgoing, Routed};
use openduct_flow::runner::{Topics, iso};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::State;
use crate::history::{between, end_of};
use crate::http::{Answer, json, problem};
use crate::workflows::now_ms;

mod tally;

use tally::{Counts, Days, KEPT_DAYS, day_of, day_shift, first_kept, fold, is_day};

/// Where the counts are kept.
const TOPIC: &str = "__openduct.usage";
/// How often the counting node reads the histories written since.
const EVERY: Duration = Duration::from_secs(10);
/// How often it reads every history, for runs another node of a cluster kept.
const ALL_EVERY: Duration = Duration::from_secs(300);
/// The most keys written at once: a long catch-up is written in parts, each with how far it read.
const MOST_KEYS: usize = 400;
/// The days shown when none are asked for.
const SHOWN_DAYS: i64 = 31;

#[derive(Debug, Default)]
struct Inner {
    /// Its own connection to the broker: the counts are read and written apart from the node's other work.
    client: Option<Routed>,
    days: Days,
    /// How far each workflow's history is counted: the offset of its next run.
    read: BTreeMap<String, i64>,
    /// How far the kept counts are read.
    next: i64,
    /// When the counts last caught up with the histories.
    counted_at: Option<i64>,
    /// When every history was last read.
    all_read: Option<Instant>,
}

/// The counts, and whether this node adds them up.
#[derive(Debug)]
pub(crate) struct Usage {
    broker: String,
    counts: bool,
    inner: Mutex<Inner>,
}

impl Usage {
    /// The kept counts read; `counts`: this node adds them up.
    pub(crate) async fn open(broker: &str, counts: bool) -> Result<Self, String> {
        let mut client = connect(broker).await?;
        make_topic(&mut client).await?;
        let mut inner = Inner::default();
        load(&mut client, &mut inner).await?;
        inner.client = Some(client);
        Ok(Self {
            broker: broker.to_owned(),
            counts,
            inner: Mutex::new(inner),
        })
    }
}

async fn connect(broker: &str) -> Result<Routed, String> {
    Routed::connect(broker, Duration::from_secs(10))
        .await
        .map_err(|e| format!("cannot reach the broker: {e}"))
}

async fn make_topic(client: &mut Routed) -> Result<(), String> {
    let have = client
        .topics()
        .await
        .map_err(|e| format!("cannot list topics: {e}"))?;
    if have.iter().any(|t| t.name == TOPIC) {
        return Ok(());
    }
    match client
        .create_topic_with(TOPIC, 1, None, &[("cleanup.policy", "compact")])
        .await
    {
        Ok(()) | Err(ClientError::Refused { code: 36, .. }) => Ok(()),
        Err(e) => Err(format!("cannot make the topic {TOPIC}: {e}")),
    }
}

/// Reads what was kept since the last read: each key's newest value, a key without one let go.
async fn load(client: &mut Routed, inner: &mut Inner) -> Result<(), String> {
    let end = end_of(client, TOPIC).await?;
    for (offset, record) in between(client, TOPIC, inner.next, end).await? {
        inner.next = offset + 1;
        let Some(key) = record.key.as_deref().map(String::from_utf8_lossy) else {
            continue;
        };
        let value: Option<Value> = record.value.as_ref().and_then(|v| serde_json::from_slice(v).ok());
        if let Some(rest) = key.strip_prefix("day/")
            && let Some((day, workspace)) = rest.split_once('/')
        {
            let at = (day.to_owned(), workspace.to_owned());
            match value.and_then(|v| serde_json::from_value::<Counts>(v).ok()) {
                Some(counts) => inner.days.insert(at, counts),
                None => inner.days.remove(&at),
            };
        } else if let Some(workflow) = key.strip_prefix("read/") {
            match value.and_then(|v| v.get("next").and_then(Value::as_i64)) {
                Some(next) => inner.read.insert(workflow.to_owned(), next),
                None => inner.read.remove(workflow),
            };
        } else if key == "counted" {
            inner.counted_at = value.and_then(|v| v.get("at").and_then(Value::as_i64));
        }
    }
    inner.next = inner.next.max(end);
    Ok(())
}

/// What a catch-up changed and has yet to write: days' keys, histories read, days let go.
#[derive(Default)]
struct Changed {
    days: BTreeSet<(String, String)>,
    read: BTreeSet<String>,
    gone: Vec<(String, String)>,
}

impl Changed {
    fn len(&self) -> usize {
        self.days.len() + self.read.len() + self.gone.len()
    }
}

/// Writes what changed - the days' counts with how far each history was read - in one batch, so they are kept
/// together or not at all.
async fn write(client: &mut Routed, inner: &mut Inner, changed: &mut Changed) -> Result<(), String> {
    let at = |key: String, value: Option<Value>| Outgoing {
        key: Some(Bytes::from(key.into_bytes())),
        value: value.map(|v| Bytes::from(v.to_string().into_bytes())),
        headers: Vec::new(),
    };
    let mut messages: Vec<Outgoing> = Vec::with_capacity(changed.len() + 1);
    for key in std::mem::take(&mut changed.days) {
        let counts = inner.days.get(&key).map(|c| json!(c));
        messages.push(at(format!("day/{}/{}", key.0, key.1), counts));
    }
    for (day, workspace) in std::mem::take(&mut changed.gone) {
        messages.push(at(format!("day/{day}/{workspace}"), None));
    }
    for workflow in std::mem::take(&mut changed.read) {
        let next = inner.read.get(&workflow).copied().unwrap_or(0);
        messages.push(at(format!("read/{workflow}"), Some(json!({ "next": next }))));
    }
    let now = now_ms();
    messages.push(at("counted".to_owned(), Some(json!({ "at": now }))));
    let offset = client
        .produce(TOPIC, 0, &messages, now)
        .await
        .map_err(|e| format!("cannot keep the usage counts: {e}"))?;
    inner.next = inner
        .next
        .max(offset + i64::try_from(messages.len()).unwrap_or(0));
    inner.counted_at = Some(now);
    Ok(())
}

/// Adds the runs kept since the last look to the counts, and keeps them: in the histories of `workflows` (each with
/// its workspace).
async fn add_up(
    client: &mut Routed,
    inner: &mut Inner,
    workflows: &[(String, String)],
) -> Result<(), String> {
    let now = now_ms();
    let mut changed = Changed::default();
    for (id, workspace) in workflows {
        let topic = Topics::of(id).runs;
        // A workflow that never ran has no history.
        let Ok(end) = end_of(client, &topic).await else {
            continue;
        };
        let from = inner.read.get(id).copied().unwrap_or(0);
        if end <= from {
            continue;
        }
        for (_, record) in between(client, &topic, from, end).await? {
            let run: Option<Value> = record.value.as_ref().and_then(|v| serde_json::from_slice(v).ok());
            if let Some(key) = run.and_then(|r| fold(&mut inner.days, workspace, &r, now)) {
                changed.days.insert(key);
            }
        }
        inner.read.insert(id.clone(), end);
        changed.read.insert(id.clone());
        if changed.len() >= MOST_KEYS {
            write(client, inner, &mut changed).await?;
        }
    }
    // Days older than those kept are let go.
    let first = first_kept(now);
    let old: Vec<(String, String)> = inner
        .days
        .keys()
        .take_while(|(day, _)| *day < first)
        .cloned()
        .collect();
    for key in old {
        inner.days.remove(&key);
        changed.days.remove(&key);
        changed.gone.push(key);
    }
    if changed.len() > 0 {
        write(client, inner, &mut changed).await?;
    } else {
        inner.counted_at = Some(now);
    }
    Ok(())
}

impl Usage {
    /// Brings the counts up to date: on the counting node, adds the runs kept since (every history now and then, else
    /// those this node wrote to); on another, reads what the counting node kept.
    async fn catch_up(&self, state: &State, every_history: bool) -> Result<(), String> {
        let mut inner = self.inner.lock().await;
        let mut client = match inner.client.take() {
            Some(client) => client,
            None => connect(&self.broker).await?,
        };
        let done = if self.counts {
            self.add_up_now(state, &mut client, &mut inner, every_history)
                .await
        } else {
            load(&mut client, &mut inner).await
        };
        match done {
            Ok(()) => inner.client = Some(client),
            Err(e) if self.counts => {
                // What is in memory may be ahead of what is kept: read again from what is kept, and count on from
                // there - over a new connection.
                let mut fresh = Inner::default();
                if let Ok(mut client) = connect(&self.broker).await
                    && load(&mut client, &mut fresh).await.is_ok()
                {
                    fresh.client = Some(client);
                    *inner = fresh;
                }
                return Err(e);
            }
            Err(e) => return Err(e),
        }
        Ok(())
    }

    async fn add_up_now(
        &self,
        state: &State,
        client: &mut Routed,
        inner: &mut Inner,
        every_history: bool,
    ) -> Result<(), String> {
        let all = every_history || inner.all_read.is_none_or(|at| at.elapsed() >= ALL_EVERY);
        let written = openduct_flow::usage::histories_written();
        let _ = state.model.workflows.refresh().await;
        // Deleted workflows too: their runs were run.
        let workflows: Vec<(String, String)> = state
            .model
            .workflows
            .all()
            .await
            .into_iter()
            .filter(|(id, _)| all || written.contains(id))
            .map(|(id, w)| (id, w.workspace))
            .collect();
        if let Err(e) = add_up(client, inner, &workflows).await {
            // The histories written to are looked at again next time.
            for id in written {
                openduct_flow::usage::written(&id);
            }
            return Err(e);
        }
        if all {
            inner.all_read = Some(Instant::now());
        }
        Ok(())
    }
}

/// The counting node's loop: the histories written to are read every few seconds, every history now and then.
pub(crate) async fn keep_counting(state: Arc<State>) {
    if !state.usage.counts {
        return;
    }
    loop {
        if let Err(e) = state.usage.catch_up(&state, false).await {
            tracing::warn!(
                error = e,
                "the usage counts could not be brought up to date: tried again shortly"
            );
        }
        tokio::time::sleep(EVERY).await;
    }
}

/// `GET /api/installation/usage?from=YYYY-MM-DD&to=YYYY-MM-DD&workspace=<id>`: each day's counts for each workspace
/// in the days asked (the last 31 unless said), and their total. The caller is checked already.
pub(crate) async fn answer(state: &State, query: &str) -> Answer {
    let asked: BTreeMap<String, String> = crate::hooks::form(query)
        .into_iter()
        .filter_map(|(k, v)| v.as_str().map(|v| (k, v.to_owned())))
        .collect();
    let today = day_of(now_ms());
    let to = asked.get("to").cloned().unwrap_or_else(|| today.clone());
    let from = asked
        .get("from")
        .cloned()
        .unwrap_or_else(|| day_shift(&to, 1 - SHOWN_DAYS));
    if !is_day(&from) || !is_day(&to) || from > to {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "days as YYYY-MM-DD, from no later than to",
        );
    }
    if let Err(e) = state.usage.catch_up(state, false).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let workspace = asked.get("workspace").cloned();
    let inner = state.usage.inner.lock().await;
    let mut names: BTreeMap<String, Option<String>> = BTreeMap::new();
    let mut total = Counts::default();
    let mut days = Vec::new();
    for ((day, ws), counts) in inner.days.range((from.clone(), String::new())..) {
        if *day > to {
            break;
        }
        if workspace.as_ref().is_some_and(|w| w != ws) {
            continue;
        }
        if !names.contains_key(ws) {
            let name = state.model.workspaces.get(ws).await.map(|w| w.name);
            names.insert(ws.clone(), name);
        }
        total.add(counts);
        let mut shown = counts.shown();
        if let Some(fields) = shown.as_object_mut() {
            fields.insert("day".to_owned(), json!(day));
            fields.insert(
                "workspace".to_owned(),
                json!({ "id": ws, "name": names.get(ws).cloned().flatten() }),
            );
        }
        days.push(shown);
    }
    json(
        StatusCode::OK,
        &json!({
            "from": from,
            "to": to,
            "kept_days": KEPT_DAYS,
            "counted_to": inner.counted_at.map(iso),
            "days": days,
            "total": total.shown(),
        }),
    )
}
