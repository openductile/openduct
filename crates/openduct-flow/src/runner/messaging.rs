// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The scheduled times of the messaging triggers, each claimed by the one member that reads the schedule's partition
//! and taken as work rather than as a run:
//!
//! - a mailbox's poll (the `mailbox` trigger): what the polls before saw is read from that partition, the server asked
//!   for the messages after it, and each new message's run written with what is seen now, in one batch - as an app's
//!   poll is ([`super::polling`]). A poll cut short writes nothing; the next asks again.
//! - a renewal of an app's webhook registration that runs out (Microsoft Graph's subscriptions): the app's `renew`
//!   requests, made once in the cluster at each time, and the address registered again when the app no longer has it
//!   ([`crate::app_files::hook::renew`]).

use std::time::{Duration, Instant};

use bytes::Bytes;
use openduct_broker::client::Outgoing;
use serde_json::{Value as Json, json};

use super::polling::{Tick, turn, watching};
use super::{envelope, iso, now_ms};
use crate::app_files::poll::Seen;
use crate::mailbox::MailWatch;
use crate::model::Trigger;

/// How long one poll, or one renewal, may take.
const WORK_TIME: Duration = Duration::from_secs(300);

/// The mailbox a trigger's polls ask, when a mailbox's new messages start runs by it.
pub(super) fn polls(trigger: &Trigger) -> Option<&MailWatch> {
    match trigger {
        Trigger::Mailbox(w) => Some(w),
        _ => None,
    }
}

/// The work of a claimed time of a mailbox's trigger (a poll), or of an app's webhook whose registration runs out (a
/// renewal).
pub(super) async fn tick(t: Tick) {
    let done = if crate::app_files::hook::renews(&t.named.trigger) {
        renew_once(&t).await
    } else {
        poll_once(&t).await
    };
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
    // A time already polled for, or passed by a later poll (a time queued late, or one a mailbox's news asked for).
    if before.as_ref().is_some_and(|b| b.slot >= slot) {
        return Ok(());
    }
    let started = Instant::now();
    let polled = match tokio::time::timeout(
        WORK_TIME,
        crate::mailbox::watch::poll(t.effects.as_ref(), watch, before.as_ref(), slot),
    )
    .await
    {
        Ok(p) => p,
        Err(_) => Err(format!("the poll took more than {WORK_TIME:?}")),
    };
    let mut client = t.shared.lend().await.map_err(|e| e.to_string())?;
    if !t.still_held(&mut client).await? {
        return Ok(());
    }
    let now = now_ms();
    let batch = match polled {
        Ok(found) => {
            let mut batch: Vec<Outgoing> = found
                .runs
                .iter()
                .map(|(id, value)| {
                    let value: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
                    let details = t.details(json!({
                        "trigger": "mailbox", "credential": watch.credential, "folder": watch.folder, "id": id,
                        "at": iso(now), "polled": iso(slot),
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
                let trigger = json!({ "trigger": "mailbox", "polled": iso(slot) });
                t.say_failed("poll", trigger, &error, started).await;
            }
            seen.failing = Some(said);
            seen.slot = slot;
            vec![t.seen(&seen, &watching)]
        }
    };
    t.write(&mut client, &batch).await
}

async fn renew_once(t: &Tick) -> Result<(), String> {
    let Trigger::App(app_trigger) = &t.named.trigger else {
        return Ok(());
    };
    let Some((app, def)) = app_trigger.definition() else {
        return Ok(());
    };
    let turn = turn(&t.workflow.id);
    let _turn = turn.lock().await;
    let started = Instant::now();
    let renewed = tokio::time::timeout(
        WORK_TIME,
        crate::app_files::hook::renew(
            t.effects.as_ref(),
            app,
            def,
            &app_trigger.settings,
            &app_trigger.credential,
            &crate::app_files::hook::registered_as(&t.workflow.id, t.name()),
        ),
    )
    .await
    .unwrap_or_else(|_| Err(format!("the renewal took more than {WORK_TIME:?}")));
    if let Err(error) = renewed {
        let trigger = json!({ "trigger": "app", "app": app_trigger.app, "when": app_trigger.when, "polled": iso(t.slot) });
        t.say_failed("renew", trigger, &error, started).await;
        return Err(error);
    }
    Ok(())
}
