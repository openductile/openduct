// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow an app's poll starts: each scheduled time - queued by every node and claimed by the one member that
//! reads the schedule's partition, as a schedule's times are - is a poll rather than a run. The poll reads what the
//! polls before saw (the last record of that kind in the schedule's partition), asks the app, and writes each new item
//! (a run) and what is seen now to that partition in one batch: both are kept, or neither. So a restart, or a node's
//! loss, neither runs an item twice nor passes one by: a poll cut short wrote nothing, and the next one asks again
//! from the same place. A poll that fails keeps what was seen as it was, says why in the workflow's history (once,
//! not at every poll), and the next one tries again.
//!
//! A test on the newest item ([`newest`]) asks the app as a first poll would and reads and writes nothing of the
//! partition: the trigger's polls never see it.
//!
//! In a workflow with several triggers each one's times, and what its polls saw, are its own: kept by its name.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use bytes::Bytes;
use kafka_protocol::records::{Record, RecordBatchDecoder};
use openduct_broker::client::{EARLIEST, GroupState, LATEST, Membership, Outgoing, Routed, Shared, records};
use serde_json::{Value as Json, json};

use super::{SCHEDULE_PARTITION, Topics, envelope, iso, named_json, now_ms};
use crate::app_files::poll::{Polling, Seen};
use crate::app_files::{AppDef, triggers::TriggerDef};
use crate::apps::Credential;
use crate::model::{AppTrigger, Named, Trigger, Workflow};
use crate::run::Effects;

/// The key of the record that holds what a workflow's polls have seen; with `/<name>` after it, what the polls of its
/// trigger of that name have seen.
const SEEN_KEY: &str = "poll/seen";
/// How long one poll may take, its requests together.
const POLL_TIME: Duration = Duration::from_secs(300);
/// How long a test on the newest item waits for the app: someone is waiting for it.
const NEWEST_TIME: Duration = Duration::from_secs(60);
/// How far back, at most, the last poll's record is looked for.
const LOOK_BACK: i64 = 65_536;
/// The most bytes one read of the schedule's partition asks for.
const READ_BYTES: i32 = 1024 * 1024;

/// Whether `record` is what a workflow's polls have seen (not an event to run).
pub(super) fn is_seen(record: &Record) -> bool {
    record.key.as_deref().is_some_and(|k| {
        k.strip_prefix(SEEN_KEY.as_bytes())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with(b"/"))
    })
}

/// The key of what the polls of the trigger called `name` (none: the workflow's one trigger) have seen.
fn seen_key(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("{SEEN_KEY}/{name}"),
        None => SEEN_KEY.to_owned(),
    }
}

/// A claimed time's work - a poll, a renewal - rather than a run: whose, of which of its triggers, at what time, and
/// what it reads and writes with.
pub(super) struct Tick {
    pub(super) workflow: Arc<Workflow>,
    pub(super) named: Named,
    pub(super) shared: Arc<Shared>,
    pub(super) effects: Arc<dyn Effects>,
    pub(super) member: Membership,
    pub(super) topics: Arc<Topics>,
    pub(super) slot: i64,
}

impl Tick {
    /// The trigger's name, in a workflow with several.
    pub(super) fn name(&self) -> Option<&str> {
        self.named.name.as_deref()
    }

    /// What its trigger's polls saw before, for one that looks at `watching` now.
    pub(super) async fn seen_before(&self, watching: &str) -> Result<Option<Seen>, String> {
        let mut client = self.shared.lend().await.map_err(|e| e.to_string())?;
        last_seen(&mut client, &self.topics.input, self.name(), watching).await
    }

    /// The details a run it starts is given: `fields`, and its trigger's name.
    pub(super) fn details(&self, fields: Json) -> Json {
        named_json(fields, self.name())
    }

    /// The record of what its poll saw.
    pub(super) fn seen(&self, seen: &Seen, watching: &str) -> Outgoing {
        seen_record(seen, self.name(), watching)
    }

    /// Whether the member that claimed it still holds the schedule's partition: one that lost it meanwhile keeps
    /// nothing.
    pub(super) async fn still_held(&self, client: &mut Routed) -> Result<bool, String> {
        Ok(client.heartbeat(&self.member).await.map_err(|e| e.to_string())? == GroupState::Stable)
    }

    /// A poll's runs and what it saw now, written to the schedule's partition in one batch.
    pub(super) async fn write(&self, client: &mut Routed, batch: &[Outgoing]) -> Result<(), String> {
        client
            .produce(&self.topics.input, SCHEDULE_PARTITION, batch, now_ms())
            .await
            .map(|_| ())
            .map_err(|e| format!("cannot keep the poll: {e}"))
    }

    /// A failed poll (`what`: `poll`, or a renewal) in the workflow's history, as a failed run is: why, and when -
    /// `trigger` saying which.
    pub(super) async fn say_failed(&self, what: &str, trigger: Json, error: &str, started: Instant) {
        let error = &crate::unsaid::said(error.to_owned());
        let id = match self.name() {
            Some(name) => format!("{what}-{name}-{}", self.slot),
            None => format!("{what}-{}", self.slot),
        };
        let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let history = json!({
            "status": "failed", "error": error, "ms": ms,
            "steps": [{ "name": what, "kind": what, "attempts": 1, "ms": ms, "result": null, "error": error }],
            "run": id, "at": now_ms(), "event": null, "trigger": self.details(trigger),
        });
        let message = Outgoing {
            key: Some(Bytes::from(id.into_bytes())),
            value: Some(Bytes::from(
                crate::keep_values::in_history(history).to_string().into_bytes(),
            )),
            headers: Vec::new(),
        };
        match self.shared.produce(&self.topics.runs, 0, vec![message]).await {
            Ok(_) => crate::usage::written(self.topics.id()),
            Err(e) => {
                tracing::warn!(workflow = self.workflow.id, error = %e, "a failed poll could not be kept in the history");
            }
        }
    }

    /// Said in the log, when its work could not be kept: the next time asks again.
    pub(super) fn not_kept(&self, done: Result<(), String>) {
        if let Err(e) = done {
            tracing::warn!(
                workflow = self.workflow.id,
                trigger = self.name().unwrap_or_default(),
                error = e,
                "a scheduled poll or renewal could not be kept: the next one tries again"
            );
        }
    }
}

/// The app, its trigger and the workflow's settings for it, when an app's poll starts runs by `trigger`.
pub(super) fn polls(trigger: &Trigger) -> Option<(&'static AppDef, &'static TriggerDef, &AppTrigger)> {
    let Trigger::App(t) = trigger else {
        return None;
    };
    let (app, def) = t.definition()?;
    def.polls()?;
    Some((app, def, t))
}

/// One poll at a time for each workflow on this node: two times claimed together poll one after the other.
pub(super) fn turn(id: &str) -> Arc<tokio::sync::Mutex<()>> {
    static TURNS: OnceLock<std::sync::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = OnceLock::new();
    let turns = TURNS.get_or_init(Default::default);
    let mut held = turns.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    Arc::clone(held.entry(id.to_owned()).or_default())
}

/// The polls of workflow `id` on this node held back until the guard is dropped: for a change made to it that
/// [`carry_seen`] follows, so no poll runs between the two.
pub async fn hold_polls(id: &str) -> tokio::sync::OwnedMutexGuard<()> {
    turn(id).lock_owned().await
}

/// A credential a polled trigger signs in with renamed - `before` the trigger (called `name`, in a workflow with
/// several) as it was, `after` as it is now: the same account under another name, so what the polls had seen is kept
/// as seen by the trigger as it is now, and the next poll goes on from there. Not a first poll, which would pass by
/// what came in since the last one. Nothing when the trigger looks where it did, or no poll kept what it saw, or the
/// last that did looked elsewhere; true when kept. Made after the workflow is started again as it is now, its polls
/// held ([`hold_polls`]) from before it was saved.
pub async fn carry_seen(
    client: &mut Routed,
    id: &str,
    name: Option<&str>,
    before: &Trigger,
    after: &Trigger,
) -> Result<bool, String> {
    let (was, now) = (watching(before), watching(after));
    if was == now || was.is_empty() {
        return Ok(false);
    }
    let input = Topics::of(id).input;
    let Some((_, seen)) = last_seen_at(client, &input, name).await? else {
        return Ok(false);
    };
    if !seen.watching.is_empty() && seen.watching != was {
        return Ok(false);
    }
    client
        .produce(
            &input,
            SCHEDULE_PARTITION,
            &[seen_record(&seen, name, &now)],
            now_ms(),
        )
        .await
        .map_err(|e| format!("cannot keep what the polls saw: {e}"))?;
    Ok(true)
}

/// What the polls before of the trigger called `name` saw: the last such record in the schedule's partition (none: no
/// poll has kept one), for a trigger that looks at `watching` now (see [`seen_for`]).
pub(super) async fn last_seen(
    client: &mut Routed,
    topic: &str,
    name: Option<&str>,
    watching: &str,
) -> Result<Option<Seen>, String> {
    Ok(seen_for(
        last_seen_at(client, topic, name).await?.map(|(_, seen)| seen),
        watching,
    ))
}

/// What a polled trigger looks at, as a hash: the app and its event, the search, table, folder, feed or mailbox, and
/// the credential that signs in - never how often it asks, nor how many items one poll takes. What its polls have seen
/// counts only while this stays the same.
pub(crate) fn watching(trigger: &Trigger) -> String {
    use crate::storage::Watch;
    let what = match trigger {
        Trigger::App(a) => json!(["app", a.app, a.when, a.credential, a.settings]),
        Trigger::Rows(r) => {
            json!([
                "rows",
                format!("{:?}", r.db),
                r.credential,
                r.table,
                r.cursor,
                r.key,
                r.condition
            ])
        }
        Trigger::Feed(f) => json!(["feed", f.url, f.agent]),
        Trigger::Mailbox(m) => json!([
            "mailbox",
            m.credential,
            m.folder,
            m.unseen,
            m.from,
            m.to,
            m.subject
        ]),
        // A place and a pattern as their derived Debug says them: plain data, so the same settings say the same.
        Trigger::Storage(w) => match w.as_ref() {
            Watch::Files(f) => json!([
                "files",
                format!("{:?}", f.place),
                f.folder,
                format!("{:?}", f.pattern),
                f.recursive,
                f.changed,
                f.bucket,
                f.folder_id,
                f.drive
            ]),
            Watch::Channel(c) => json!(["channel", c.credential, c.channel]),
        },
        _ => return String::new(),
    };
    crate::app_files::poll::hash(&what.to_string())
}

/// What the polls before saw, for a trigger that looks at `watching` now. One changed to look elsewhere - another
/// search, table, folder, feed or account - polls as a first poll again: it notes what is there and takes nothing,
/// rather than take as new all it finds there that it had not seen where it looked before. Its time stays, so a time
/// already polled for is still not polled again.
pub(super) fn seen_for(before: Option<Seen>, watching: &str) -> Option<Seen> {
    let before = before?;
    // RETIRE after 0.3: a record kept before polls said what they looked at is taken as looking at the same, so an
    // upgrade does not start every trigger again from now and pass by what came meanwhile.
    if before.watching.is_empty() || before.watching == watching {
        return Some(before);
    }
    Some(Seen {
        slot: before.slot,
        pending: true,
        watching: watching.to_owned(),
        ..Seen::default()
    })
}

/// Where the last record of what the polls of the trigger called `name` saw is in the schedule's partition, and what
/// it says.
pub(crate) async fn last_seen_at(
    client: &mut Routed,
    topic: &str,
    name: Option<&str>,
) -> Result<Option<(i64, Seen)>, String> {
    let key = seen_key(name);
    let end = client
        .list_offset(topic, SCHEDULE_PARTITION, LATEST)
        .await
        .map_err(|e| e.to_string())?;
    let start = client
        .list_offset(topic, SCHEDULE_PARTITION, EARLIEST)
        .await
        .map_err(|e| e.to_string())?;
    let mut back = 64;
    loop {
        let from = (end - back).max(start).max(0);
        if let Some(seen) = seen_between(client, topic, &key, from, end).await? {
            return Ok(Some(seen));
        }
        if from <= start || back >= LOOK_BACK {
            if from > start {
                tracing::warn!(
                    topic,
                    "what the polls before saw is not in the last {LOOK_BACK} records: from now"
                );
            }
            return Ok(None);
        }
        back *= 8;
    }
}

/// How far a workflow's own topic may be cut in the schedule's partition without taking away what any of its
/// triggers' polls saw last: the place of the earliest of those last records (none: no poll has kept one). Looks back
/// at most [`LOOK_BACK`] records from the end.
pub(crate) async fn seen_floor(client: &mut Routed, topic: &str) -> Result<Option<i64>, String> {
    let end = client
        .list_offset(topic, SCHEDULE_PARTITION, LATEST)
        .await
        .map_err(|e| e.to_string())?;
    let start = client
        .list_offset(topic, SCHEDULE_PARTITION, EARLIEST)
        .await
        .map_err(|e| e.to_string())?;
    let mut at = (end - LOOK_BACK).max(start).max(0);
    let mut last: HashMap<Vec<u8>, i64> = HashMap::new();
    while at < end {
        let fetched = client
            .fetch(topic, &[(SCHEDULE_PARTITION, at)], 0, READ_BYTES)
            .await
            .map_err(|e| e.to_string())?;
        let Some(answer) = fetched.into_iter().find(|f| f.partition == SCHEDULE_PARTITION) else {
            break;
        };
        if answer.error_code != 0 {
            return Err(format!("{topic} answered with error code {}", answer.error_code));
        }
        let (mut batches, before) = (answer.batches, at);
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            let from_here = at;
            for record in set.records.iter().filter(|r| r.offset >= from_here) {
                at = record.offset + 1;
                if let (true, Some(key)) = (is_seen(record), record.key.as_deref()) {
                    last.insert(key.to_vec(), record.offset);
                }
            }
        }
        if at == before {
            break;
        }
    }
    Ok(last.into_values().min())
}

/// The last record of what was seen (kept under `key`) from `from` up to `end`, and where it is.
async fn seen_between(
    client: &mut Routed,
    topic: &str,
    key: &str,
    from: i64,
    end: i64,
) -> Result<Option<(i64, Seen)>, String> {
    let mut at = from;
    let mut found = None;
    while at < end {
        let fetched = client
            .fetch(topic, &[(SCHEDULE_PARTITION, at)], 0, READ_BYTES)
            .await
            .map_err(|e| e.to_string())?;
        let Some(answer) = fetched.into_iter().find(|f| f.partition == SCHEDULE_PARTITION) else {
            break;
        };
        if answer.error_code != 0 {
            return Err(format!("{topic} answered with error code {}", answer.error_code));
        }
        let mut batches = answer.batches;
        let before = at;
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            let from_here = at;
            for record in set.records.iter().filter(|r| r.offset >= from_here) {
                at = record.offset + 1;
                if record.key.as_deref() == Some(key.as_bytes())
                    && let Some(seen) = record
                        .value
                        .as_ref()
                        .and_then(|v| serde_json::from_slice::<Json>(v).ok())
                        .and_then(|j| serde_json::from_value::<Seen>(j.get("seen")?.clone()).ok())
                {
                    found = Some((record.offset, seen));
                }
            }
        }
        if at == before {
            break;
        }
    }
    Ok(found)
}

/// The record of what a poll of the trigger called `name`, that looks at `watching`, saw.
pub(super) fn seen_record(seen: &Seen, name: Option<&str>, watching: &str) -> Outgoing {
    let seen = Seen {
        watching: watching.to_owned(),
        ..seen.clone()
    };
    Outgoing {
        key: Some(Bytes::from(seen_key(name).into_bytes())),
        value: Some(Bytes::from(json!({ "seen": seen }).to_string().into_bytes())),
        headers: Vec::new(),
    }
}

/// The credential a workflow's poll of `app` signs in with: refused, saying why, when it is of a kind the app does not
/// take.
fn credential_for(effects: &dyn Effects, app: &AppDef, settings: &AppTrigger) -> Result<Credential, String> {
    let credential = effects.credential(&settings.credential)?;
    if credential.kind != "test" && app.sign_in(&credential.kind).is_none() {
        let kinds: Vec<&str> = app.sign_ins.iter().map(|s| s.id.as_str()).collect();
        return Err(format!(
            "{} is a {} credential: {} takes {}",
            settings.credential,
            credential.kind,
            app.name,
            kinds.join(" or ")
        ));
    }
    Ok(credential)
}

/// What a test on the newest item found.
#[derive(Debug, Clone, PartialEq)]
pub enum Newest {
    /// The workflow's trigger does not check an app for new items.
    NotPolled,
    /// The app lists nothing now.
    Nothing,
    /// The newest item, as a run gets it, and the details of a run it starts.
    Found { value: Json, details: Json },
}

/// The newest item `workflow`'s trigger finds in its app now, for a test or a preview to run on: the app asked once,
/// as a first poll asks it, through `effects` (the requests only read; a sign-in's token that ran out is renewed and
/// kept, as a poll renews it), and the newest item read in full and shaped as a poll shapes it. Nothing else is kept:
/// what the trigger's polls have seen is not read or written, so a live trigger goes on from where it was, and the
/// item is the caller's to show and let go. Of several triggers, the one called `name` - or the first that polls an
/// app.
pub async fn newest(
    workflow: &Workflow,
    name: Option<&str>,
    effects: &dyn Effects,
) -> Result<Newest, String> {
    let named = match name {
        Some(_) => workflow.trigger_named(name),
        None => workflow.triggers.iter().find(|t| polls(&t.trigger).is_some()),
    };
    let Some((app, def, settings)) = named.and_then(|t| polls(&t.trigger)) else {
        return Ok(Newest::NotPolled);
    };
    let now = now_ms();
    let asked = async {
        let credential = credential_for(effects, app, settings)?;
        let polling = Polling::newest(app, def, credential, &settings.settings, &workflow.id, now)?;
        crate::app_files::poll::poll(effects, polling, &settings.credential, now).await
    };
    let polled = match tokio::time::timeout(NEWEST_TIME, asked).await {
        Ok(p) => p?,
        Err(_) => return Err(format!("{} did not answer within {NEWEST_TIME:?}", app.name)),
    };
    // What a first poll would see now is let go with `polled.seen`: only the item is wanted.
    let Some((id, value)) = polled.runs.into_iter().last() else {
        return Ok(Newest::Nothing);
    };
    let value: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
    // The details a poll gives the run it starts, so a step that reads `trigger` reads what it will when live.
    let details = named_json(
        json!({
            "trigger": "app", "app": app.id, "when": settings.when, "id": id, "at": iso(now), "polled": iso(now),
        }),
        named.and_then(|t| t.name.as_deref()),
    );
    Ok(Newest::Found { value, details })
}

/// The poll of a claimed time of an app's polled trigger.
pub(super) async fn tick(t: Tick) {
    let done = poll_once(&t).await;
    t.not_kept(done);
}

async fn poll_once(t: &Tick) -> Result<(), String> {
    let Some((app, def, settings)) = polls(&t.named.trigger) else {
        return Ok(());
    };
    let slot = t.slot;
    let turn = turn(&t.workflow.id);
    let _turn = turn.lock().await;
    // What it looks at now: what was seen where it looked before is not taken for what is seen here.
    let watching = watching(&t.named.trigger);
    let before = t.seen_before(&watching).await?;
    // A time already polled for, or passed by a later poll (a node that queued it late, a takeover that reads it
    // again): nothing to do.
    if before.as_ref().is_some_and(|b| b.slot >= slot) {
        return Ok(());
    }
    let started = Instant::now();
    let effects = t.effects.as_ref();
    let asked = async {
        let credential = credential_for(effects, app, settings)?;
        let polling = Polling::new(
            app,
            def,
            credential,
            &settings.settings,
            &t.workflow.id,
            before.as_ref().filter(|b| !b.pending),
            settings.max_items,
            now_ms(),
        )?;
        crate::app_files::poll::poll(effects, polling, &settings.credential, slot).await
    };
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
        Ok(found) => {
            let mut batch: Vec<Outgoing> = found
                .runs
                .iter()
                .map(|(id, value)| {
                    let value: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
                    let details = t.details(json!({
                        "trigger": "app", "app": app.id, "when": settings.when, "id": id, "at": iso(now),
                        "polled": iso(slot),
                    }));
                    // Who sent it: one sender's runs in order, in this partition with the rest (model/lane.rs).
                    let details = t.named.keyed(&value, details);
                    let key = details
                        .get("key")
                        .and_then(Json::as_str)
                        .map(|k| Bytes::from(k.as_bytes().to_vec()));
                    Outgoing {
                        key,
                        value: Some(Bytes::from(envelope(&value, &details))),
                        headers: Vec::new(),
                    }
                })
                .collect();
            batch.push(t.seen(&found.seen, &watching));
            batch
        }
        Err(error) => {
            // What was seen stays as it was; a first poll that failed leaves the next one the first.
            let mut seen = before.clone().unwrap_or(Seen {
                pending: true,
                ..Seen::default()
            });
            let said = crate::keep_values::failing(&error);
            if seen.failing.as_deref() != Some(said.as_str()) {
                let trigger =
                    json!({ "trigger": "app", "app": app.id, "when": settings.when, "polled": iso(slot) });
                t.say_failed("poll", trigger, &error, started).await;
            }
            seen.failing = Some(said);
            seen.slot = slot;
            vec![t.seen(&seen, &watching)]
        }
    };
    t.write(&mut client, &batch).await
}

#[cfg(test)]
#[path = "polling_tests.rs"]
mod tests;
