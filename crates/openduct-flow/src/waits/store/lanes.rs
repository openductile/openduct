// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One at a time (runner/lanes.rs): what a sender sends while a run of theirs waits is set aside here -
//! `parked/<id>` (the event, whose it is and when it came) and `released/<id>` (sent to the workflow's topic again,
//! to run) - until the run that holds the sender has gone on. Every node knows them in memory by their id; an event
//! itself is read again from the log when it is sent. Its `parked/` record, written again with nothing, takes it
//! away once its run has been kept.

use kafka_protocol::records::Record;
use serde_json::{Value as Json, json};

use super::{Inner, Waits};

/// The most events set aside behind one workflow's runs that wait.
pub(crate) const MAX_PARKED: usize = 10_000;

/// An event set aside, as a node keeps it.
#[derive(Debug)]
pub(super) struct Parked {
    workflow: String,
    lane: String,
    /// When the event came (milliseconds since 1970): the order the sender's events run in.
    came: i64,
    /// Where its record is.
    pub(super) at: i64,
    /// When it was sent to run, if it was.
    pub(super) released: Option<i64>,
}

/// A sender now: whether a run of theirs waits, and what is set aside behind it, in the order it came.
#[derive(Debug, Default)]
pub(crate) struct LaneNow {
    pub waiting: bool,
    pub parked: Vec<ParkedNow>,
}

/// An event set aside: its id, and when it was sent to run, if it was.
#[derive(Debug, Clone)]
pub(crate) struct ParkedNow {
    pub id: String,
    pub released: Option<i64>,
}

/// A `parked/` or `released/` record read into what the node keeps.
pub(super) fn fold(inner: &mut Inner, kind: &str, id: String, record: &Record, value: Option<Json>) {
    match (kind, value) {
        ("parked", Some(v)) => {
            let text = |n: &str| v.get(n).and_then(Json::as_str).unwrap_or_default().to_owned();
            let came = v.get("came").and_then(Json::as_i64).unwrap_or(record.timestamp);
            let parked = Parked {
                workflow: text("workflow"),
                lane: text("lane"),
                came,
                at: record.offset,
                released: None,
            };
            inner.parked.insert(id, parked);
        }
        ("parked", None) => {
            inner.parked.remove(&id);
        }
        ("released", _) => {
            if let Some(p) = inner.parked.get_mut(&id) {
                p.released = Some(record.timestamp);
            }
        }
        _ => {}
    }
}

impl Waits {
    /// Whether a run of `workflow` that holds the sender `lane` waits, and what is set aside behind it.
    pub(crate) async fn lane(&self, workflow: &str, lane: &str) -> Result<LaneNow, String> {
        let mut inner = self.inner.lock().await;
        if let Err(e) = self.read(&mut inner).await {
            inner.client = None;
            return Err(e);
        }
        let waiting = inner
            .entries
            .values()
            .any(|e| e.summary.workflow == workflow && e.summary.lane.as_deref() == Some(lane));
        let mut parked: Vec<(&String, &Parked)> = inner
            .parked
            .iter()
            .filter(|(_, p)| p.workflow == workflow && p.lane == lane)
            .collect();
        parked.sort_by(|a, b| (a.1.came, a.0).cmp(&(b.1.came, b.0)));
        Ok(LaneNow {
            waiting,
            parked: parked
                .into_iter()
                .map(|(id, p)| ParkedNow {
                    id: id.clone(),
                    released: p.released,
                })
                .collect(),
        })
    }

    /// Sets an event of the sender `lane` aside as `id` - again, for one sent to run that found the sender's run
    /// waiting once more: then it waits as if never sent.
    pub(crate) async fn park(
        &self,
        workflow: &str,
        lane: &str,
        id: &str,
        came: i64,
        event: &Json,
    ) -> Result<(), String> {
        let mut inner = self.inner.lock().await;
        let parked = self.parking(&mut inner, workflow, lane, id, came, event).await;
        if parked.is_err() {
            inner.client = None;
        }
        parked
    }

    async fn parking(
        &self,
        inner: &mut Inner,
        workflow: &str,
        lane: &str,
        id: &str,
        came: i64,
        event: &Json,
    ) -> Result<(), String> {
        self.read(inner).await?;
        let of_workflow = inner.parked.values().filter(|p| p.workflow == workflow).count();
        if of_workflow >= MAX_PARKED && !inner.parked.contains_key(id) {
            return Err(format!(
                "too many events wait behind this workflow's runs that wait (at most {MAX_PARKED})"
            ));
        }
        let value = json!({ "workflow": workflow, "lane": lane, "came": came, "event": event });
        self.write(inner, &format!("parked/{id}"), Some(&value))
            .await
            .map(drop)
    }

    /// The event set aside as `id`, as it came; none when it is no longer set aside (its run was kept).
    pub(crate) async fn parked_event(&self, id: &str) -> Result<Option<Json>, String> {
        let mut inner = self.inner.lock().await;
        let read = async {
            self.read(&mut inner).await?;
            let Some(at) = inner.parked.get(id).map(|p| p.at) else {
                return Ok(None);
            };
            Ok(self.record_at(&mut inner, at).await?.get("event").cloned())
        }
        .await;
        if read.is_err() {
            inner.client = None;
        }
        read
    }

    /// The event set aside as `id` was sent to run.
    pub(crate) async fn released(&self, id: &str) -> Result<(), String> {
        self.mark(&format!("released/{id}"), Some(&json!({}))).await
    }

    /// The event set aside as `id` has run, and its run was kept: no longer set aside.
    pub(crate) async fn unpark(&self, id: &str) -> Result<(), String> {
        self.mark(&format!("parked/{id}"), None).await
    }

    async fn mark(&self, key: &str, value: Option<&Json>) -> Result<(), String> {
        let mut inner = self.inner.lock().await;
        let written = self.write(&mut inner, key, value).await;
        if written.is_err() {
            inner.client = None;
        }
        written.map(drop)
    }

    /// Keep nothing: the events set aside, written again further on (see `compact`): where the first of them is.
    pub(super) async fn park_again(&self, inner: &mut Inner) -> Result<Option<i64>, String> {
        let mut kept: Vec<(String, i64, bool)> = inner
            .parked
            .iter()
            .map(|(id, p)| (id.clone(), p.at, p.released.is_some()))
            .collect();
        kept.sort_by_key(|(_, at, _)| *at);
        let mut first = None;
        for (id, at, released) in kept {
            let record = self.record_at(inner, at).await?;
            let written = self.write(inner, &format!("parked/{id}"), Some(&record)).await?;
            first.get_or_insert(written);
            if released {
                self.write(inner, &format!("released/{id}"), Some(&json!({})))
                    .await?;
            }
        }
        Ok(first)
    }
}
