// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The send ledger: a key (`once`) taken before a message is sent, and what came of it kept after.
//!
//! A step **takes** its key before it sends: nothing is recorded under it, or the step itself is the one a person
//! asked about (its Run again sends anyway), or the message went to a provider that keeps the key it was sent with
//! and still does. A key **sent** before answers what was recorded, and nothing is sent. A key **being sent** by
//! another run is waited for, a while. A key whose message **may have been sent** - its outcome unclear, or its
//! sender stopped half way - fails the step with what to check, and the step is noted as asked: its Run again, which
//! a person confirms, sends it.
//!
//! After sending, the step **settles** its key: sent (with the message's id and who it went to), uncertain, or let go
//! when nothing went out - back to uncertain when it had been.

use std::time::Duration;

use super::{Entry, Sends, State, Write};

/// How long a key being sent stays the sender's before it counts as stopped half way: well past the longest a
/// message takes to hand over.
const SENDING_FOR: i64 = 10 * 60 * 1000;
/// How long a step waits for another run sending under its key.
const WAIT: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_millis(250);
/// The most steps an entry remembers having asked.
const MOST_ASKED: usize = 20;

/// What a step finds under its key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Found {
    /// It may send: the key is its own now.
    Taken,
    /// Sent before: what was recorded.
    Sent(Entry),
    /// It may have been sent: a person decides.
    Uncertain(Entry),
    /// Another run is sending it now.
    Busy(Entry),
}

/// What step `me` finds under a key holding `found`, at `now`.
pub(crate) fn judge(found: Option<&Entry>, me: &str, now: i64) -> Found {
    let Some(e) = found.filter(|e| e.until > now) else {
        return Found::Taken;
    };
    let keyed = e.keyed_until > now;
    match e.state {
        State::Sent => Found::Sent(e.clone()),
        // A person's Run again of a step that was asked, or a provider that still keeps the key.
        State::Uncertain if keyed || e.asked.iter().any(|a| a == me) => Found::Taken,
        State::Uncertain => Found::Uncertain(e.clone()),
        State::Sending if now - e.at < SENDING_FOR => Found::Busy(e.clone()),
        State::Sending if keyed || e.asked.iter().any(|a| a == me) => Found::Taken,
        State::Sending => Found::Uncertain(e.clone()),
    }
}

/// Who takes a key, and for how long.
#[derive(Debug, Clone)]
pub(crate) struct Taker {
    pub key: String,
    pub me: String,
    pub run: String,
    pub step: String,
    pub provider: String,
    pub keep_for: Duration,
}

fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX / 4)
}

/// Takes `t.key` for `t.me`, waiting a while for another run that is sending it; answers what was found.
pub(crate) async fn take(sends: &dyn Sends, t: &Taker) -> Result<Found, String> {
    let until = tokio::time::Instant::now() + WAIT;
    loop {
        let now = crate::runner::now_ms();
        let me = t.me.clone();
        let taken = Entry {
            key: t.key.clone(),
            state: State::Sending,
            by: t.me.clone(),
            run: t.run.clone(),
            step: t.step.clone(),
            provider: t.provider.clone(),
            message_id: None,
            to: Vec::new(),
            at: now,
            until: now.saturating_add(ms(t.keep_for)),
            keyed_until: 0,
            asked: Vec::new(),
        };
        let before = sends
            .entry(
                &t.key,
                Box::new(move |found| match judge(found, &me, now) {
                    Found::Taken => Write::Put(Entry {
                        // Who was asked before, and a key the provider keeps, stay with it.
                        asked: found.map(|e| e.asked.clone()).unwrap_or_default(),
                        keyed_until: found.map_or(0, |e| e.keyed_until),
                        ..taken
                    }),
                    Found::Uncertain(mut e) if !e.asked.contains(&me) => {
                        e.asked.push(me);
                        if e.asked.len() > MOST_ASKED {
                            e.asked.remove(0);
                        }
                        Write::Put(e)
                    }
                    _ => Write::Leave,
                }),
            )
            .await?;
        match judge(before.as_ref(), &t.me, now) {
            Found::Busy(e) => {
                if tokio::time::Instant::now() >= until {
                    return Ok(Found::Uncertain(e));
                }
                tokio::time::sleep(EVERY).await;
            }
            found => return Ok(found),
        }
    }
}

/// What came of a send.
#[derive(Debug, Clone)]
pub(crate) enum Outcome {
    /// The provider took it: its id, and who it went to (digests).
    Sent {
        message_id: Option<String>,
        to: Vec<String>,
    },
    /// Handed over and never confirmed; `keyed_for`: how long its provider keeps the key it carried.
    Uncertain { keyed_for: Option<Duration> },
    /// Nothing went out.
    NotSent,
}

/// Settles `key`, taken by `me`, as `outcome` says; `keep_for`: how long a key sent is kept.
pub(crate) async fn settle(
    sends: &dyn Sends,
    key: &str,
    me: &str,
    keep_for: Duration,
    outcome: Outcome,
) -> Result<(), String> {
    let now = crate::runner::now_ms();
    let me = me.to_owned();
    sends
        .entry(
            key,
            Box::new(move |found| {
                let Some(e) = found.filter(|e| e.by == me) else {
                    return Write::Leave;
                };
                let mut e = e.clone();
                match outcome {
                    Outcome::Sent { message_id, to } => {
                        e.state = State::Sent;
                        e.message_id = message_id;
                        e.to = to;
                        e.at = now;
                        e.until = now.saturating_add(ms(keep_for));
                        e.asked.clear();
                        Write::Put(e)
                    }
                    Outcome::Uncertain { keyed_for } => {
                        e.state = State::Uncertain;
                        if let Some(kept) = keyed_for {
                            // The key is kept from when it was first sent: a later try does not lengthen it.
                            if e.keyed_until <= now {
                                e.keyed_until = now.saturating_add(ms(kept));
                            }
                        }
                        if !e.asked.contains(&me) {
                            e.asked.push(me);
                        }
                        Write::Put(e)
                    }
                    // Nothing went out: the key is let go, unless it was in doubt before this try.
                    Outcome::NotSent if e.asked.is_empty() && e.keyed_until <= now => Write::Remove,
                    Outcome::NotSent => {
                        e.state = State::Uncertain;
                        Write::Put(e)
                    }
                }
            }),
        )
        .await
        .map(|_| ())
}
