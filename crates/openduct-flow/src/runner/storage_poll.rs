// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow a folder's poll starts (the `storage` trigger): each scheduled time - queued by every node and claimed by
//! the one member that reads the schedule's partition - is a poll rather than a run, as an app's poll is
//! ([`super::polling`]): what the polls before saw is read from that partition, the folder listed, and each new file's
//! run written with what is seen now, in one batch. A poll cut short writes nothing; the next asks again.

use std::time::{Duration, Instant};

use bytes::Bytes;
use openduct_broker::client::Outgoing;
use serde_json::{Value as Json, json};

use super::polling::{Tick, turn, watching};
use super::{envelope, iso, now_ms};
use crate::app_files::poll::Seen;
use crate::model::Trigger;
use crate::storage::watch::{FilesWatch, Watch};

/// How long one poll may take.
const POLL_TIME: Duration = Duration::from_secs(300);

/// The folder a trigger's polls look at, when a folder's poll starts runs by it.
pub(super) fn polls(trigger: &Trigger) -> Option<&FilesWatch> {
    match trigger {
        Trigger::Storage(w) => match w.as_ref() {
            Watch::Files(f) => Some(f),
            Watch::Channel(_) => None,
        },
        _ => None,
    }
}

/// The poll of a claimed time of a folder's trigger.
pub(super) async fn tick(t: Tick) {
    let done = poll_once(&t).await;
    t.not_kept(done);
}

async fn poll_once(t: &Tick) -> Result<(), String> {
    let Some(watch) = polls(&t.named.trigger) else {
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
    let polled = match tokio::time::timeout(
        POLL_TIME,
        crate::storage::watch::poll(
            t.effects.as_ref(),
            watch,
            before.as_ref().filter(|b| !b.pending),
            slot,
        ),
    )
    .await
    {
        Ok(p) => p,
        Err(_) => Err(format!("the poll took more than {POLL_TIME:?}")),
    };
    let mut client = t.shared.lend().await.map_err(|e| e.to_string())?;
    if !t.still_held(&mut client).await? {
        return Ok(());
    }
    let now = now_ms();
    let place = match &watch.place {
        crate::storage::Place::Root(r) => json!({ "root": r }),
        crate::storage::Place::Credential(c) => json!({ "credential": c }),
    };
    let batch = match polled {
        Ok(found) => {
            let mut batch: Vec<Outgoing> = found
                .runs
                .iter()
                .map(|(id, value)| {
                    let value: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
                    let details = t.details(json!({
                        "trigger": "storage", "place": place, "folder": watch.folder, "id": id, "at": iso(now),
                        "polled": iso(slot),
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
            let mut seen = before.clone().unwrap_or(Seen {
                pending: true,
                ..Seen::default()
            });
            let said = crate::keep_values::failing(&error);
            if seen.failing.as_deref() != Some(said.as_str()) {
                let trigger = json!({ "trigger": "storage", "polled": iso(slot) });
                t.say_failed("poll", trigger, &error, started).await;
            }
            seen.failing = Some(said);
            seen.slot = slot;
            vec![t.seen(&seen, &watching)]
        }
    };
    t.write(&mut client, &batch).await
}
