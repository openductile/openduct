// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a form or an approval came to, once it has its answer or its timeout: so a late press on an old button - in
//! a messenger, in an e-mail - gets a page that says so in plain words (approved by whom and when, or expired and
//! nothing done), never an answer taken and never an address that seems never to have been. Kept in memory, as long
//! as the waits' records are, read again from the log on a restart (where the installation keeps no values, the log
//! keeps nothing once the run went on: the page then says only that the request is closed).

use std::collections::HashMap;

use serde_json::Value as Json;

use super::{Entry, Head, Inner, RETENTION};

/// The most closed requests remembered: past it, the oldest are forgotten first.
const MOST: usize = 200_000;

/// What a form or an approval came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Closed {
    pub workflow: String,
    pub run: String,
    pub step: String,
    /// `approval` or `form`.
    pub kind: String,
    pub title: String,
    /// `answer`, or `timeout` when nobody answered in time.
    pub by: String,
    /// An approval's decision: `approved`, `rejected`, or a choice's name.
    pub decision: String,
    /// Who answered, signed in.
    pub answered_by: Option<String>,
    /// When it was answered or expired.
    pub at: i64,
    /// The only people an approval lets answer (none: anyone in its workspace).
    pub approvers: Vec<String>,
    /// The time zone its times are shown in.
    pub zone: String,
}

/// What a node keeps of a waiting form or approval, to say what it came to.
#[derive(Debug, Clone, Default)]
pub(super) struct About {
    approvers: Vec<String>,
    zone: String,
    decision: String,
    answered_by: Option<String>,
}

impl About {
    pub(super) fn of(head: &Head) -> Self {
        let approvers = head
            .waiting
            .form
            .as_ref()
            .and_then(|f| f.pointer("/approval/approvers"))
            .and_then(Json::as_array)
            .map(|a| a.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        Self {
            approvers,
            zone: head
                .waiting
                .asked
                .as_ref()
                .map(|a| a.zone.clone())
                .unwrap_or_default(),
            ..Self::default()
        }
    }
}

/// A claim read: what was decided, and by whom.
pub(super) fn claimed(entry: &mut Entry, claim: &Json) {
    let answer = claim.get("answer").unwrap_or(&Json::Null);
    entry.about.decision = answer
        .get("decision")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    entry.about.answered_by = answer
        .get("answered_by")
        .and_then(Json::as_str)
        .map(str::to_owned);
}

/// What an entry came to, once it has its answer.
fn of(entry: &Entry) -> Option<Closed> {
    let (by, at, _) = entry.claim.clone()?;
    matches!(entry.summary.kind.as_str(), "form" | "approval").then(|| Closed {
        workflow: entry.summary.workflow.clone(),
        run: entry.summary.run.clone(),
        step: entry.summary.step.clone(),
        kind: entry.summary.kind.clone(),
        title: entry.summary.title.clone(),
        by,
        decision: entry.about.decision.clone(),
        answered_by: entry.about.answered_by.clone(),
        at,
        approvers: entry.about.approvers.clone(),
        zone: entry.about.zone.clone(),
    })
}

/// A run gone on: what its form or approval came to is kept.
pub(super) fn done(inner: &mut Inner, token: &str, entry: &Entry) {
    if let Some(closed) = of(entry) {
        inner.closed.insert(token.to_owned(), closed);
    }
}

/// Forgets what closed longer ago than the waits' records are kept, and the oldest past [`MOST`].
pub(super) fn forget(closed: &mut HashMap<String, Closed>, now: i64) {
    let kept = i64::try_from(RETENTION.as_millis()).unwrap_or(i64::MAX);
    closed.retain(|_, c| c.at >= now.saturating_sub(kept));
    if closed.len() > MOST {
        let mut ats: Vec<i64> = closed.values().map(|c| c.at).collect();
        ats.sort_unstable();
        let cut = ats.get(closed.len() - MOST).copied().unwrap_or(i64::MIN);
        closed.retain(|_, c| c.at >= cut);
    }
}

impl super::Waits {
    /// What the form or approval at `token` came to, once it has its answer: none while it waits, or when nothing
    /// is known of it.
    pub async fn closed(&self, token: &str) -> Result<Option<Closed>, String> {
        let mut inner = self.inner.lock().await;
        if let Err(e) = self.read(&mut inner).await {
            inner.client = None;
            return Err(e);
        }
        if let Some(entry) = inner.entries.get(token) {
            return Ok(of(entry));
        }
        Ok(inner.closed.get(token).cloned())
    }
}
