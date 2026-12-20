// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! CatchErr's records tried again later, then handed to a person, and how long the oldest has waited.
//!
//! A failed run's record is set aside to its workflow's CatchErr (`<id>.failed`) as before, and with it, in its
//! headers, where it stands: `held`, with the time of its next try, or `review` - a person must look - with why: its
//! tries are spent, tries later are not set, or no try can mend its error ([`later`]). A try is the record run again
//! from the step it failed at, its requests carrying the first run's keys, as *Run again* does.
//!
//! The member of the workflow's group that reads its schedule's partition keeps the tries (runner/catcherr.rs): it
//! reads CatchErr, queues each try that is due to that partition (`catcherr/<offset>/<try>`), where it is claimed
//! before it runs as a scheduled time is - so a try runs once, on one node - and marks the record as gone from
//! CatchErr (`done/<offset>`). A try that fails is set aside again, a try more on its count; one that ends well leaves
//! nothing behind. A person's *Run again* and *Mark resolved* mark the records they take the same way, and a try
//! that comes while runs are on hold puts its record back (`back/<offset>`).
//!
//! The studio reads the same records ([`holding`]) to show what is left, by state and age.

use std::collections::BTreeMap;

use bytes::Bytes;
use kafka_protocol::records::Record;
use openduct_broker::client::Outgoing;
use serde_json::{Map, Value as Json, json};

use crate::delivery::{Delivery, Failure};

pub mod again; // the headers a record run again from its failed step carries
pub(crate) mod gauges; // how many it holds and the oldest's age, for the metrics
mod setting; // `catcherr:` as a workflow says it

pub(crate) use setting::read;
pub use setting::{CatchErr, FIRST, MOST, MOST_TRIES, RunAgain, TIMES, written};

/// The headers a record set aside carries its place in CatchErr in: `held` or `review`; how many tries later it has
/// had; when its next try is (milliseconds since 1970); why a person must look; and when it first failed.
pub const STATE: &str = "openduct-catcherr-state";
pub const TRIES: &str = "openduct-catcherr-tries";
pub const NEXT: &str = "openduct-catcherr-next";
pub const WHY: &str = "openduct-catcherr-why";
pub const SINCE: &str = "openduct-catcherr-since";

/// The key of a try's record in the workflow's own topic: `catcherr/<offset>/<try>`.
pub const TRY_KEY: &str = "catcherr/";
/// The key of a mark in CatchErr: `done/<offset>` - the record there left it (tried, run again or resolved).
pub const DONE_KEY: &str = "done/";
/// The key of a record put back in CatchErr: `back/<offset>` - its try came while runs were on hold.
pub const BACK_KEY: &str = "back/";

/// The states a record in CatchErr is in.
pub const HELD: &str = "held";
pub const REVIEW: &str = "review";

/// Why a record waits for a person when it has no word of its own: one set aside before tries later were kept.
const BY_HAND: Option<&str> = None;

/// Where a record set aside stands in CatchErr.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub state: &'static str,
    /// The tries later it has had.
    pub tries: u32,
    /// When its next try is, in milliseconds since 1970: only a held one has one.
    pub next: Option<i64>,
    /// Why a person must look: none when tries later are not set.
    pub why: Option<String>,
    /// When it first failed, before any try.
    pub since: i64,
}

impl Placed {
    /// Its headers on the record set aside.
    pub(crate) fn headers(&self) -> Vec<(String, Bytes)> {
        let text = |s: String| Bytes::from(s.into_bytes());
        let mut headers = vec![
            (STATE.to_owned(), Bytes::from_static(self.state.as_bytes())),
            (TRIES.to_owned(), text(self.tries.to_string())),
            (SINCE.to_owned(), text(self.since.to_string())),
        ];
        headers.extend(self.next.map(|n| (NEXT.to_owned(), text(n.to_string()))));
        headers.extend(self.why.clone().map(|w| (WHY.to_owned(), text(w))));
        headers
    }

    /// What the workflow that looks after failures reads of it, in `trigger`: `state`, `tries`, `next_try` and `why`.
    pub(crate) fn fields(&self) -> Map<String, Json> {
        let mut fields = Map::new();
        fields.insert("state".to_owned(), json!(self.state));
        fields.insert("tries".to_owned(), json!(self.tries));
        fields.insert(
            "next_try".to_owned(),
            self.next.map_or(Json::Null, |n| json!(crate::runner::iso(n))),
        );
        fields.insert(
            "why".to_owned(),
            self.why.clone().map_or(Json::Null, Json::String),
        );
        fields
    }
}

/// Refuses tries later where nothing would take them: a workflow whose one trigger reads a topic of its own (another
/// topic, or another workflow's failures) has no runner of its own topic to try its records again.
pub(crate) fn check(triggers: &[crate::model::Named], setting: Option<&CatchErr>) -> Result<(), String> {
    if setting.is_some_and(|s| s.run_again.is_some())
        && let [only] = triggers
        && only.trigger.reads_apart()
    {
        return Err("catcherr.run_again: a workflow started by a topic or by another workflow's failures runs its                     failed records again by hand (Run again)"
            .to_owned());
    }
    Ok(())
}

/// The try a run is, as its details say (`catcherr: {tries, since}`): how many tries later it is, and when its record
/// first failed; none for any other run.
#[must_use]
pub fn tried(details: &Json) -> Option<(u32, i64)> {
    let of = details.get("catcherr")?;
    let tries = u32::try_from(of.get("tries")?.as_u64()?).ok()?;
    Some((tries, of.get("since")?.as_i64()?))
}

/// The record in CatchErr a run is a try of, by its place there, as its details say; none for any other run.
pub(crate) fn try_record(details: &openduct_expr::Value) -> Option<i64> {
    let openduct_expr::Value::Record(fields) = details else {
        return None;
    };
    let openduct_expr::Value::Record(of) = fields.get("catcherr")? else {
        return None;
    };
    crate::template::as_text(of.get("of")?).parse().ok()
}

/// Where the record of a run that failed (`details` say whether it was a try) goes in CatchErr, as `setting` says.
pub(crate) fn place(
    setting: Option<&CatchErr>,
    details: &Json,
    (failure, error): (Option<Failure>, &str),
    now: i64,
) -> Placed {
    let (tries, since) = tried(details).unwrap_or((0, now));
    let review = |why: Option<String>| Placed {
        state: REVIEW,
        tries,
        next: None,
        why,
        since,
    };
    let Some(run_again) = setting.and_then(|s| s.run_again.as_ref()) else {
        return review(BY_HAND.map(str::to_owned));
    };
    if let Err(why) = later(failure, error) {
        return review(Some(why.to_owned()));
    }
    match run_again.wait_before(tries + 1) {
        Some(wait) => Placed {
            state: HELD,
            tries,
            next: Some(now.saturating_add(i64::try_from(wait.as_millis()).unwrap_or(i64::MAX))),
            why: None,
            since,
        },
        None => review(Some(format!(
            "tried again {tries} time{}: a person must look",
            if tries == 1 { "" } else { "s" }
        ))),
    }
}

/// Whether a try later may go otherwise than the run that failed: a 429, a 5xx, a timeout, a network fault - or why
/// not. No try mends a credential that is not connected or was refused, a 4xx the service will answer again, a
/// failure in the workflow itself (a formula, a check, a stop), or a write that may have arrived (it could be sent
/// twice): those go to a person.
pub(crate) fn later(failure: Option<Failure>, error: &str) -> Result<(), &'static str> {
    if !crate::run::worth_again(error) {
        return Err(
            "its credential is not connected, or the service refused it: connect it or change it, then run it again",
        );
    }
    let Some(failure) = failure else {
        return if ["timed out", "timeout", "took longer than"]
            .iter()
            .any(|w| error.contains(w))
        {
            Ok(())
        } else {
            Err("it failed in the workflow itself, not at a service: a try later would fail the same")
        };
    };
    if failure.may_send_twice {
        return Err("its request may have arrived: trying it again may send it twice");
    }
    match failure.delivery {
        Delivery::NotSent | Delivery::MayHaveArrived(_) => Ok(()),
        Delivery::Answered(s) if s >= 500 || matches!(s, 408 | 409 | 423 | 425 | 429) => Ok(()),
        Delivery::Answered(_) => Err("the service refused it, and would answer the same again"),
    }
}

/// A record CatchErr holds, as its records say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// Where it is in CatchErr.
    pub offset: i64,
    /// When it was set aside.
    pub at: i64,
    pub state: &'static str,
    pub tries: u32,
    pub next: Option<i64>,
    pub why: Option<String>,
    pub since: i64,
}

/// CatchErr's records read in order: those still held, the ones gone kept a while should one be put back.
#[derive(Debug, Default)]
pub struct Fold {
    pub held: BTreeMap<i64, Held>,
    gone: BTreeMap<i64, Held>,
}

/// How many records gone from CatchErr are kept to put back: a try held back comes soon after its mark.
const GONE_KEPT: usize = 1_000;

impl Fold {
    /// One more of CatchErr's records: a record set aside, a mark, or a record put back.
    pub fn add(&mut self, record: &Record) {
        let key = record.key.as_deref().map(String::from_utf8_lossy);
        let marked = |prefix: &str| {
            key.as_deref()
                .and_then(|k| k.strip_prefix(prefix))
                .and_then(|o| o.parse::<i64>().ok())
        };
        if let Some(offset) = marked(DONE_KEY) {
            self.left(offset);
        } else if let Some(offset) = marked(BACK_KEY) {
            if let Some(mut held) = self.gone.remove(&offset) {
                // Its try came while runs were on hold: due again as soon as they go on.
                held.next = held.next.map(|_| record.timestamp);
                self.held.insert(offset, held);
            }
        } else if !is_mark(record) {
            self.held.insert(record.offset, held_of(record));
        }
    }

    /// The record at `offset` left CatchErr (its try queued): kept a while, should it be put back.
    pub(crate) fn left(&mut self, offset: i64) {
        if let Some(held) = self.held.remove(&offset) {
            self.gone.insert(offset, held);
            while self.gone.len() > GONE_KEPT {
                self.gone.pop_first();
            }
        }
    }

    /// The records still held, oldest first. With `trying` false (tries later turned off since), a held one waits
    /// for a person too.
    pub fn holding(&self, trying: bool) -> Vec<Held> {
        self.held
            .values()
            .cloned()
            .map(|mut h| {
                if !trying && h.state == HELD {
                    h.state = REVIEW;
                    h.next = None;
                }
                h
            })
            .collect()
    }
}

/// The records CatchErr still holds, of its records `records` in order, oldest first.
#[must_use]
pub fn holding(records: &[Record], trying: bool) -> Vec<Held> {
    let mut fold = Fold::default();
    for record in records {
        fold.add(record);
    }
    fold.holding(trying)
}

/// Whether a record of CatchErr is a mark rather than a record set aside: set aside, a record's key is its run's id.
#[must_use]
pub fn is_mark(record: &Record) -> bool {
    record
        .key
        .as_deref()
        .is_some_and(|k| k.starts_with(DONE_KEY.as_bytes()) || k.starts_with(BACK_KEY.as_bytes()))
}

/// A record's place in CatchErr, as its headers say; one set aside before tries were kept waits for a person.
fn held_of(record: &Record) -> Held {
    let header = |name: &str| header(record, name);
    let number = |name: &str| header(name).and_then(|v| v.parse::<i64>().ok());
    let next = number(NEXT);
    Held {
        offset: record.offset,
        at: record.timestamp,
        state: if header(STATE).as_deref() == Some(HELD) && next.is_some() {
            HELD
        } else {
            REVIEW
        },
        tries: number(TRIES).and_then(|t| u32::try_from(t).ok()).unwrap_or(0),
        next,
        why: header(WHY),
        since: number(SINCE).unwrap_or(record.timestamp),
    }
}

/// A header of `record`, as text.
#[must_use]
pub fn header(record: &Record, name: &str) -> Option<String> {
    record
        .headers
        .iter()
        .find(|(k, _)| k.as_str() == name)
        .and_then(|(_, v)| v.as_ref())
        .map(|v| String::from_utf8_lossy(v).into_owned())
}

/// The mark that the record at `offset` left CatchErr: `why` is `tried`, `run_again` or `resolved`, with a person's
/// note and who they are, when there is one.
#[must_use]
pub fn mark(offset: i64, why: &str, note: Option<&str>, by: Option<&str>) -> Outgoing {
    let value = json!({ "why": why, "note": note, "by": by, "at": crate::runner::now_ms() });
    Outgoing {
        key: Some(Bytes::from(format!("{DONE_KEY}{offset}").into_bytes())),
        value: Some(Bytes::from(value.to_string().into_bytes())),
        headers: Vec::new(),
    }
}

/// The record that puts the record at `offset` back in CatchErr: its try came while runs were on hold.
pub(crate) fn put_back(offset: i64) -> Outgoing {
    Outgoing {
        key: Some(Bytes::from(format!("{BACK_KEY}{offset}").into_bytes())),
        value: Some(Bytes::from_static(b"{\"why\":\"runs were on hold\"}")),
        headers: Vec::new(),
    }
}

/// The record a try is made from: `record` as CatchErr holds it (the event as it came), its details saying which
/// try it is, of which record, and since when it fails.
pub(crate) fn try_value(record: &Record, held: &Held) -> Option<Bytes> {
    let mut envelope: Json = serde_json::from_slice(record.value.as_deref()?).ok()?;
    let details = envelope
        .as_object_mut()?
        .entry("details")
        .or_insert_with(|| json!({}));
    if let Some(fields) = details.as_object_mut() {
        fields.insert(
            "catcherr".to_owned(),
            json!({ "tries": held.tries + 1, "since": held.since, "of": held.offset }),
        );
    }
    Some(Bytes::from(envelope.to_string().into_bytes()))
}

/// The record a try's record names in its key, and which try it is: `catcherr/<offset>/<try>`.
pub(crate) fn try_of(record: &Record) -> Option<(i64, u32)> {
    let rest = std::str::from_utf8(record.key.as_deref()?)
        .ok()?
        .strip_prefix(TRY_KEY)?;
    let (offset, n) = rest.split_once('/')?;
    Some((offset.parse().ok()?, n.parse().ok()?))
}

/// The key of try `n` of the record at `offset`.
pub(crate) fn try_key(offset: i64, n: u32) -> Bytes {
    Bytes::from(format!("{TRY_KEY}{offset}/{n}").into_bytes())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
