// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow a feed's new items start (see [`crate::web::trigger`]): each scheduled time - queued by every node and
//! claimed by the one member that reads the schedule's partition - is a poll of the feed. As an app's poll (see
//! [`super::polling`]), it reads what the polls before saw from that partition, asks the feed, and writes a run for
//! each new item and what is seen now in one batch: both kept, or neither. A poll that fails keeps what was seen,
//! says why in the workflow's history once, and the next one asks again.

use std::time::{Duration, Instant};

use bytes::Bytes;
use openduct_broker::client::Outgoing;
use serde_json::{Value as Json, json};

use super::polling::{Tick, turn, watching};
use super::{envelope, iso, now_ms};
use crate::app_files::poll::Seen;
use crate::model::Trigger;
use crate::web::FeedTrigger;

/// How long one poll may take.
const POLL_TIME: Duration = Duration::from_secs(120);

/// The feed, when a feed's new items start runs by `trigger`.
pub(super) fn polls(trigger: &Trigger) -> Option<&FeedTrigger> {
    match trigger {
        Trigger::Feed(t) => Some(t),
        _ => None,
    }
}

/// The poll of a claimed time of a feed's trigger.
pub(super) async fn tick(t: Tick) {
    let done = poll_once(&t).await;
    t.not_kept(done);
}

async fn poll_once(t: &Tick) -> Result<(), String> {
    let Some(feed) = polls(&t.named.trigger) else {
        return Ok(());
    };
    let slot = t.slot;
    let turn = turn(&t.workflow.id);
    let _turn = turn.lock().await;
    // What it looks at now: what was seen where it looked before is not taken for what is seen here.
    let watching = watching(&t.named.trigger);
    let before = t.seen_before(&watching).await?;
    if before.as_ref().is_some_and(|b| b.slot >= slot) {
        return Ok(());
    }
    let started = Instant::now();
    let asked = crate::web::trigger::poll(t.effects.as_ref(), feed, before.as_ref().filter(|b| !b.pending));
    let polled = match tokio::time::timeout(POLL_TIME, asked).await {
        Ok(p) => p,
        Err(_) => Err(format!("the poll took more than {POLL_TIME:?}")),
    };
    let mut client = t.shared.lend().await.map_err(|e| e.to_string())?;
    if !t.still_held(&mut client).await? {
        return Ok(());
    }
    let now = now_ms();
    let batch = match polled {
        Ok(mut found) => {
            found.seen.slot = slot;
            let mut batch: Vec<Outgoing> = found
                .runs
                .iter()
                .map(|(id, value)| {
                    let value: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
                    let details = t.details(json!({
                        "trigger": "feed", "url": feed.url(), "id": id, "at": iso(now), "polled": iso(slot),
                    }));
                    Outgoing {
                        key: None,
                        value: Some(Bytes::from(envelope(&value, &details))),
                        headers: Vec::new(),
                    }
                })
                .collect();
            batch.push(t.seen(&found.seen, &watching));
            batch
        }
        Err(error) => {
            let said = crate::keep_values::failing(&error);
            let mut seen = before.clone().unwrap_or(Seen {
                pending: true,
                ..Seen::default()
            });
            if seen.failing.as_deref() != Some(said.as_str()) {
                let trigger = json!({ "trigger": "feed", "url": feed.url(), "polled": iso(slot) });
                t.say_failed("poll", trigger, &error, started).await;
            }
            seen.failing = Some(said);
            seen.slot = slot;
            vec![t.seen(&seen, &watching)]
        }
    };
    t.write(&mut client, &batch).await
}
