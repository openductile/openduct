// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reminders of a run that waits ([`crate::messenger_wait::remind`]), timed as its timeout is: every node looks over
//! the waits each second, and a reminder whose time has come is claimed in the log (`remind/<token>`, the first for
//! each one being the one) and its workflow's runner told, through the workflow's own topic - as an answer is - so it
//! is sent once, by one node, with the workspace's credential. What it sent is written down (`reminded/<token>`:
//! where its copies are, never what they say), so an event given twice sends nothing more, and the copies are changed
//! with the question once it is decided. A reminder is dropped once the question has its answer or its timeout.

use bytes::Bytes;
use openduct_broker::client::Outgoing;
use serde_json::{Value as Json, json};

use super::{Entry, Head, Inner, TELL_AGAIN_MS, Waits, wait_of};
use crate::runner::{PARTITIONS, Topics, envelope, iso, now_ms};

/// Where a run's reminders stand.
#[derive(Debug, Default, Clone)]
pub(super) struct Due {
    /// Each reminder's time, the soonest first.
    pub times: Vec<i64>,
    /// How many are claimed (each the first of its number in the log), when the last was, and where.
    pub claimed: usize,
    pub claimed_at: i64,
    pub last: i64,
    /// How many its runner was told of.
    pub told: usize,
    /// Those sent, by number, and where their copies are.
    pub sent: Vec<usize>,
    pub copies: Vec<Json>,
}

impl Due {
    /// What a run's record says of its reminders: their times.
    pub(super) fn of(head: &Head) -> Self {
        Self {
            times: head
                .waiting
                .asked
                .as_ref()
                .map(|a| a.reminders.iter().map(|r| r.at).collect())
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    /// The reminder to claim now, if one is due: none once the wait has its answer.
    pub(super) fn next(&self, answered: bool, now: i64) -> Option<usize> {
        if answered {
            return None;
        }
        self.times
            .get(self.claimed)
            .is_some_and(|at| *at <= now)
            .then_some(self.claimed)
    }

    /// The reminder claimed whose runner was never told (a node lost between the two), when it is time to tell again.
    fn untold(&self, answered: bool, now: i64) -> Option<usize> {
        (!answered && self.told < self.claimed && self.claimed_at + TELL_AGAIN_MS <= now).then_some(self.told)
    }

    /// As an `again/` record keeps it.
    pub(super) fn again(&self) -> Json {
        json!({ "claimed": self.claimed, "told": self.told, "sent": self.sent, "copies": self.copies })
    }
}

/// A `remind/`, `remind_told/` or `reminded/` record read into what the node keeps.
pub(super) fn fold(entry: &mut Entry, kind: &str, value: &Json, offset: i64, at: i64) {
    let n = value
        .get("n")
        .and_then(Json::as_u64)
        .and_then(|n| usize::try_from(n).ok());
    let Some(n) = n else {
        return;
    };
    let due = &mut entry.remind;
    match kind {
        "remind" if n == due.claimed => {
            due.claimed += 1;
            due.claimed_at = at;
            due.last = offset;
        }
        "remind_told" => due.told = due.told.max(n + 1),
        "reminded" if !due.sent.contains(&n) => {
            due.sent.push(n);
            if let Some(Json::Array(copies)) = value.get("copies") {
                due.copies.extend(copies.iter().cloned());
            }
        }
        _ => {}
    }
}

/// An `again/` record's reminders read back.
pub(super) fn fold_again(entry: &mut Entry, again: Option<&Json>) {
    let Some(v) = again.filter(|v| v.is_object()) else {
        return;
    };
    let count = |name: &str| {
        v.get(name)
            .and_then(Json::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    };
    let due = &mut entry.remind;
    due.claimed = due.claimed.max(count("claimed"));
    due.told = due.told.max(count("told"));
    if let Some(Json::Array(sent)) = v.get("sent") {
        for n in sent
            .iter()
            .filter_map(Json::as_u64)
            .filter_map(|n| usize::try_from(n).ok())
        {
            if !due.sent.contains(&n) {
                due.sent.push(n);
            }
        }
    }
    if due.copies.is_empty()
        && let Some(Json::Array(copies)) = v.get("copies")
    {
        due.copies.clone_from(copies);
    }
}

/// Whether an event is a reminder's, for its workflow's runner: its token and number.
pub(crate) fn reminder_of(details: &openduct_expr::Value) -> Option<(String, usize)> {
    let openduct_expr::Value::Record(d) = details else {
        return None;
    };
    if d.get("trigger").map(crate::template::as_text).as_deref() != Some("remind") {
        return None;
    }
    let token = d
        .get("token")
        .map(crate::template::as_text)
        .filter(|t| super::super::is_token(t))?;
    let n = d
        .get("n")
        .map(crate::template::as_text)
        .and_then(|n| n.parse().ok())?;
    Some((token, n))
}

impl Waits {
    /// Claims the reminders whose time has come and tells their runners; tells again one never told.
    pub(super) async fn remind_due(&self, inner: &mut Inner, now: i64) -> Result<usize, String> {
        let due: Vec<(String, usize)> = inner
            .entries
            .iter()
            .filter_map(|(t, e)| e.remind.next(e.claim.is_some(), now).map(|n| (t.clone(), n)))
            .collect();
        let untold: Vec<(String, usize)> = inner
            .entries
            .iter()
            .filter_map(|(t, e)| e.remind.untold(e.claim.is_some(), now).map(|n| (t.clone(), n)))
            .collect();
        let mut count = 0;
        for (token, n) in due {
            let mine = self
                .write(
                    inner,
                    &format!("remind/{token}"),
                    Some(&json!({ "n": n, "at": now })),
                )
                .await?;
            let won = inner
                .entries
                .get(&token)
                .is_some_and(|e| e.remind.claimed > n && e.remind.last == mine);
            if won {
                self.tell_reminder(inner, &token, n).await?;
                count += 1;
            }
        }
        for (token, n) in untold {
            self.tell_reminder(inner, &token, n).await?;
            count += 1;
        }
        Ok(count)
    }

    /// Tells a waiting run's workflow that its reminder `n` is due: an event on its own topic, keyed by the token.
    async fn tell_reminder(&self, inner: &mut Inner, token: &str, n: usize) -> Result<(), String> {
        let Some(workflow) = inner.entries.get(token).map(|e| e.summary.workflow.clone()) else {
            return Ok(());
        };
        let topic = Topics::of(&workflow).input;
        let message = Outgoing {
            key: Some(Bytes::from(token.as_bytes().to_vec())),
            value: Some(Bytes::from(envelope(
                &Json::Null,
                &json!({ "trigger": "remind", "token": token, "n": n, "at": iso(now_ms()) }),
            ))),
            headers: Vec::new(),
        };
        let client = self.client(inner).await?;
        if let Err(e) = client
            .produce(
                &topic,
                crate::runner::lane_of(token, PARTITIONS),
                &[message],
                now_ms(),
            )
            .await
        {
            inner.client = None;
            return Err(format!("cannot tell the run its reminder is due: {e}"));
        }
        self.write(inner, &format!("remind_told/{token}"), Some(&json!({ "n": n })))
            .await
            .map(drop)
    }

    /// The waiting run's record, for its reminder `n` to be sent: none once it has its answer, is gone, or the
    /// reminder was sent already.
    pub(crate) async fn reminder(&self, token: &str, n: usize) -> Result<Option<super::Waiting>, String> {
        let mut inner = self.inner.lock().await;
        let found = async {
            self.read(&mut inner).await?;
            let Some(entry) = inner.entries.get(token) else {
                return Ok(None);
            };
            if entry.claim.is_some() || entry.remind.sent.contains(&n) || n >= entry.remind.claimed {
                return Ok(None);
            }
            let at = entry.at;
            let head: Head = serde_json::from_value(wait_of(self.record_at(&mut inner, at).await?))
                .map_err(|e| format!("a run that waits does not read: {e}"))?;
            Ok(Some(head.waiting))
        }
        .await;
        if found.is_err() {
            inner.client = None;
        }
        found
    }

    /// Reminder `n` of the run waiting at `token` is sent: where its copies are.
    pub(crate) async fn reminded(&self, token: &str, n: usize, copies: &[Json]) -> Result<(), String> {
        let mut inner = self.inner.lock().await;
        let written = self
            .write(
                &mut inner,
                &format!("reminded/{token}"),
                Some(&json!({ "n": n, "copies": copies })),
            )
            .await;
        if written.is_err() {
            inner.client = None;
        }
        written.map(drop)
    }

    /// Where the reminders of the run waiting at `token` sent their copies.
    pub(crate) async fn copies(&self, token: &str) -> Vec<Json> {
        let inner = self.inner.lock().await;
        inner
            .entries
            .get(token)
            .map(|e| e.remind.copies.clone())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reminder_is_due_at_its_time_once_and_never_once_answered() {
        let due = Due {
            times: vec![100, 200],
            ..Due::default()
        };
        assert_eq!(due.next(false, 99), None);
        assert_eq!(due.next(false, 100), Some(0));
        assert_eq!(due.next(true, 100), None, "answered first: dropped");
        let one_claimed = Due {
            claimed: 1,
            claimed_at: 100,
            ..due.clone()
        };
        assert_eq!(one_claimed.next(false, 150), None);
        assert_eq!(one_claimed.next(false, 250), Some(1));
        // Claimed but its runner never told: told again after a while, not before.
        assert_eq!(one_claimed.untold(false, 101), None);
        assert_eq!(one_claimed.untold(false, 100 + TELL_AGAIN_MS), Some(0));
        assert_eq!(one_claimed.untold(true, 100 + TELL_AGAIN_MS), None);
        let all = Due {
            claimed: 2,
            told: 2,
            ..due
        };
        assert_eq!(all.next(false, 1_000), None);
        assert_eq!(all.untold(false, 1_000_000), None);
    }

    #[test]
    fn only_a_reminder_event_with_a_token_and_a_number_is_one() {
        let event = |d: Json| openduct_expr::Value::from_json(&d);
        let token = "a".repeat(22);
        assert_eq!(
            reminder_of(&event(json!({ "trigger": "remind", "token": token, "n": 1 }))),
            Some((token.clone(), 1))
        );
        assert_eq!(
            reminder_of(&event(json!({ "trigger": "resume", "token": token, "n": 1 }))),
            None
        );
        assert_eq!(
            reminder_of(&event(json!({ "trigger": "remind", "token": "x", "n": 1 }))),
            None
        );
        assert_eq!(
            reminder_of(&event(json!({ "trigger": "remind", "token": token }))),
            None
        );
    }
}
