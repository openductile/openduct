// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A sender's quick messages gathered into one run (`gather:` beside a trigger, model/lane.rs). A record of such a
//! trigger does not start a run as it comes: the sender's first opens a window, and each next one of the same sender
//! within `wait` of the last holds it open longer - never past `most` from the first, nor past `max_events`. When it
//! closes, one run starts: in the first record's place, given the last event, all of them in `value.gathered` and
//! their texts in `value.gathered_text`. A record of the sender that is not gathered (a run again) closes the window
//! first, so the sender's records still run in the order they came.
//!
//! Nothing is kept in memory alone. The records wait in the workflow's topic, not committed, and a window's times are
//! the records' own: a runner that stops, or a partition another node takes over, reads them again and gathers them
//! the same way. A gathered run's history names the records it took (runner/keep.rs), so none of them runs again.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use openduct_expr::{Record, Value};
use serde_json::Value as Json;

use super::{Item, Runner, envelope, now_ms};
use crate::model::{Gather, Named};
use crate::run::Event;

/// How long past its time a window closes: an event sent just before reaches the runner first.
const SETTLE_MS: i64 = 300;
/// The most records waiting in one runner's windows: past it, the oldest window closes at once.
const MAX_GATHERING: usize = 5_000;

/// One record of a gathered run: its place, when it came, its event - and, for an event set aside behind a sender's
/// run that waited and sent again, the id it was set aside as (runner/lanes.rs).
#[derive(Debug, Clone)]
pub(super) struct Part {
    pub(super) partition: i32,
    pub(super) offset: i64,
    pub(super) came: i64,
    pub(super) event: Event,
    pub(super) unparked: Option<String>,
}

impl Part {
    pub(super) fn of(item: &Item) -> Self {
        Self {
            partition: item.partition,
            offset: item.offset,
            came: item.at,
            event: item.event.clone(),
            unparked: item.unparked.clone(),
        }
    }
}

struct Window {
    first: i64,
    last: i64,
    gather: Gather,
    items: Vec<Item>,
}

impl Window {
    /// When it closes, by its records' own times.
    fn closes(&self) -> i64 {
        (self.last + millis(self.gather.wait)).min(self.first + millis(self.gather.most))
    }

    fn full(&self) -> bool {
        self.items.len() >= usize::try_from(self.gather.max_events).unwrap_or(usize::MAX)
    }
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX / 4)
}

/// The windows open on a runner, by sender (in a partition); and the records each gathered run holds besides its
/// first, committed with it.
#[derive(Default)]
pub(super) struct Windows {
    open: HashMap<(i32, Bytes), Window>,
    riders: HashMap<(i32, i64), Vec<i64>>,
}

impl Windows {
    /// How long until the next window closes; none when none is open.
    pub(super) fn closes_in(&self) -> Option<Duration> {
        let at = self.open.values().map(Window::closes).min()?;
        let wait = (at + SETTLE_MS - now_ms()).max(0);
        Some(Duration::from_millis(u64::try_from(wait).unwrap_or(0)))
    }

    pub(super) fn clear(&mut self) {
        self.open.clear();
        self.riders.clear();
    }

    /// A gathered run started in `partition` at `offset`: the other records it holds.
    pub(super) fn ride(&mut self, partition: i32, offset: i64, others: Vec<i64>) {
        if !others.is_empty() {
            self.riders.insert((partition, offset), others);
        }
    }

    /// The run in `partition` at `offset` ended: the other records it held, done with it.
    pub(super) fn riders(&mut self, partition: i32, offset: i64) -> Vec<i64> {
        self.riders.remove(&(partition, offset)).unwrap_or_default()
    }

    fn waiting(&self) -> usize {
        self.open.values().map(|w| w.items.len()).sum()
    }

    /// A record taken in, and how its trigger gathers (none: it does not): what may start now, in order - a window of
    /// its sender's it closes (a record of the sender that is not gathered closes it first; one too late for it or
    /// past its most, too), and the record itself when it is not gathered.
    pub(super) fn add(&mut self, item: Item, gather: Option<Gather>) -> Vec<Out> {
        let Some(lane) = item.key.clone().map(|k| (item.partition, k)) else {
            return vec![Out::One(Box::new(item))];
        };
        let mut out = Vec::new();
        let Some(gather) = gather else {
            out.extend(self.close(&lane));
            out.push(Out::One(Box::new(item)));
            return out;
        };
        if self
            .open
            .get(&lane)
            .is_some_and(|w| item.at > w.closes() || w.full())
        {
            out.extend(self.close(&lane));
        }
        let window = self.open.entry(lane.clone()).or_insert_with(|| Window {
            first: item.at,
            last: item.at,
            gather,
            items: Vec::new(),
        });
        window.last = window.last.max(item.at);
        window.items.push(item);
        if window.full() {
            out.extend(self.close(&lane));
        }
        while self.waiting() > MAX_GATHERING {
            let Some(oldest) = self
                .open
                .iter()
                .min_by_key(|(_, w)| w.first)
                .map(|(l, _)| l.clone())
            else {
                break;
            };
            out.extend(self.close(&oldest));
        }
        out
    }

    /// The windows whose time has come at `now`, the oldest first: each one run's records.
    pub(super) fn due(&mut self, now: i64) -> Vec<Out> {
        let mut due: Vec<(i64, (i32, Bytes))> = self
            .open
            .iter()
            .filter(|(_, w)| w.closes() + SETTLE_MS <= now)
            .map(|(lane, w)| (w.first, lane.clone()))
            .collect();
        due.sort_by_key(|(first, _)| *first);
        due.iter().filter_map(|(_, lane)| self.close(lane)).collect()
    }

    fn close(&mut self, lane: &(i32, Bytes)) -> Option<Out> {
        self.open.remove(lane).map(|w| Out::Gathered(w.items))
    }
}

/// What may start: a record's own run, or one run of a window's records.
pub(super) enum Out {
    One(Box<Item>),
    Gathered(Vec<Item>),
}

impl Runner {
    /// A record taken in: gathered with its sender's others, or waiting to start - behind its sender's window, if one
    /// is open.
    pub(super) fn place(&mut self, item: Item) {
        let gather = self.gathers(&item);
        for out in self.windows.add(item, gather) {
            self.ready(out);
        }
    }

    /// Closes the windows whose time has come, the oldest first: each one run.
    pub(super) fn close_due(&mut self) {
        for out in self.windows.due(now_ms()) {
            self.ready(out);
        }
    }

    /// How a record is gathered, when its trigger gathers: not a scheduled time, a run again, an answer a run waited
    /// for, nor another workflow's failure.
    fn gathers(&self, item: &Item) -> Option<Gather> {
        if item.claimed || item.again.is_some() || item.hops > 0 || crate::waits::is_resume(&item.event) {
            return None;
        }
        self.workflow.started_by(&item.event.details)?.lane.gather.clone()
    }

    /// What may start, waiting its turn.
    fn ready(&mut self, out: Out) {
        match out {
            Out::One(item) => self.held.push_back(*item),
            Out::Gathered(items) => {
                let named = items
                    .first()
                    .and_then(|i| self.workflow.started_by(&i.event.details));
                if let Some(item) = gathered(items, named) {
                    self.held.push_back(item);
                }
            }
        }
    }
}

/// The one run of a window's records: in the first's place, given what [`merged`] makes of them all.
pub(super) fn gathered(items: Vec<Item>, named: Option<&Named>) -> Option<Item> {
    let parts: Vec<Part> = items.iter().map(Part::of).collect();
    let mut first = items.into_iter().next()?;
    first.event = merged(&parts, named);
    first.original = Some(original_of(&first.event));
    first.parts = parts;
    Some(first)
}

/// What a gathered run is given: the last event, with all of them in `gathered` and their texts, one to a line, in
/// `gathered_text`; the last one's details, naming the records gathered (`trigger.gathered`).
pub(super) fn merged(parts: &[Part], named: Option<&Named>) -> Event {
    let Some(last) = parts.last() else {
        return Event {
            value: Value::Null,
            details: Value::Null,
        };
    };
    let texts: Vec<String> = parts
        .iter()
        .filter_map(|p| named.and_then(|n| n.text_of(&p.event.value, &p.event.details)))
        .collect();
    let mut value = match &last.event.value {
        Value::Record(fields) => (**fields).clone(),
        other => Record::from_iter([("value".to_owned(), other.clone())]),
    };
    value.insert(
        "gathered".to_owned(),
        Value::list(parts.iter().map(|p| p.event.value.clone()).collect()),
    );
    value.insert("gathered_text".to_owned(), Value::text(texts.join("\n")));
    let mut details = match &last.event.details {
        Value::Record(fields) => (**fields).clone(),
        _ => Record::new(),
    };
    details.insert(
        "gathered".to_owned(),
        Value::list(
            parts
                .iter()
                .map(|p| Value::text(format!("{}-{}", p.partition, p.offset)))
                .collect(),
        ),
    );
    Event {
        value: Value::Record(Arc::new(value)),
        details: Value::Record(Arc::new(details)),
    }
}

/// An event as it would have come: what a run that fails sets aside, to run again as it was.
pub(super) fn original_of(event: &Event) -> Bytes {
    let json = |v: &Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
    Bytes::from(envelope(&json(&event.value), &json(&event.details)))
}

#[cfg(test)]
#[path = "gather_tests.rs"]
mod tests;
