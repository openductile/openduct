// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What guards a webhook beyond its sign-in: a limit on failed sign-ins, and the refusals the trigger's window shows.
//!
//! **Failed sign-ins.** After `failures` failed sign-ins (a wrong token, password, header or JWT) from one caller
//! address to one webhook within `window`, that address is shut out of that webhook for a cool-off: its calls are
//! answered 429 with `Retry-After`, and not checked. Each cool-off after the first is twice as long, up to
//! [`LONGEST_COOL_OFF`] (or the first, if longer). A sign-in that succeeds clears the address's count. Other
//! addresses are not affected, so a caller trying passwords cannot shut the real sender out - unless they share an
//! address (one office behind one NAT, say).
//!
//! **Bounded.** At most [`MAX_TRACKED`] addresses are counted: an address quiet for an hour, with no cool-off left,
//! is forgotten; a table still full forgets the longest-quiet one that is not shut out.
//!
//! **Each node its own.** In a cluster every node counts on its own; a caller reaching several nodes gets that many
//! tries a window. Refusals are counted by node as well: since it started, and the last few.

use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The longest cool-off, however many came before.
pub const LONGEST_COOL_OFF: Duration = Duration::from_secs(3600);
/// The most caller addresses counted at once, over every webhook of the node.
const MAX_TRACKED: usize = 50_000;
/// The most workflows whose refusals are counted.
const MAX_WORKFLOWS: usize = 10_000;
/// The last refusals kept for each workflow.
const RECENT: usize = 10;

/// The installation's limit on failed sign-ins to a webhook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignInLimits {
    /// Failed sign-ins from one address to one webhook within `window` before it is shut out.
    pub failures: u32,
    pub window: Duration,
    /// The first cool-off; each next one is twice as long.
    pub cool_off: Duration,
}

impl Default for SignInLimits {
    fn default() -> Self {
        Self {
            failures: 10,
            window: Duration::from_secs(60),
            cool_off: Duration::from_secs(60),
        }
    }
}

/// Why a call was refused before it could run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// From an address the webhook does not allow.
    NotAllowed,
    /// Its sign-in was wrong.
    SignIn,
    /// From an address in a cool-off.
    CoolingOff,
}

impl Why {
    fn name(self) -> &'static str {
        match self {
            Self::NotAllowed => "not_allowed",
            Self::SignIn => "sign_in",
            Self::CoolingOff => "cooling_off",
        }
    }
}

/// One address's failed sign-ins to one webhook.
#[derive(Debug, Clone, Copy)]
struct Tries {
    since: Instant,
    failed: u32,
    /// How many cool-offs it has had.
    strikes: u32,
    until: Option<Instant>,
    last: Instant,
}

impl Tries {
    fn cooling(&self, now: Instant) -> Option<Duration> {
        self.until
            .filter(|u| *u > now)
            .map(|u| u.saturating_duration_since(now))
    }

    fn forgotten(&self, now: Instant, after: Duration) -> bool {
        self.cooling(now).is_none() && now.saturating_duration_since(self.last) > after
    }
}

/// A workflow's refusals on this node.
#[derive(Debug, Default)]
struct Refusals {
    counts: [u64; 3],
    recent: VecDeque<(String, Why, i64)>,
}

#[derive(Debug)]
pub(crate) struct Guard {
    limits: SignInLimits,
    tries: Mutex<HashMap<(String, IpAddr), Tries>>,
    refusals: Mutex<HashMap<String, Refusals>>,
    /// When this node started counting (ms).
    since: i64,
}

impl Guard {
    pub(crate) fn new(limits: SignInLimits, since: i64) -> Self {
        Self {
            limits,
            tries: Mutex::default(),
            refusals: Mutex::default(),
            since,
        }
    }

    /// The longest cool-off: an hour, or the first one if longer.
    fn longest(&self) -> Duration {
        LONGEST_COOL_OFF.max(self.limits.cool_off)
    }

    /// How long `ip` must still wait before its calls to `workflow` are checked again; none when it need not.
    pub(crate) fn cooling_off(&self, workflow: &str, ip: IpAddr, now: Instant) -> Option<Duration> {
        let tries = self.tries.lock().ok()?;
        tries.get(&(workflow.to_owned(), ip))?.cooling(now)
    }

    /// A failed sign-in from `ip` to `workflow`: the cool-off it starts, when it is one too many.
    pub(crate) fn failed(&self, workflow: &str, ip: IpAddr, now: Instant) -> Option<Duration> {
        let mut tries = self.tries.lock().ok()?;
        let key = (workflow.to_owned(), ip);
        if !tries.contains_key(&key) && tries.len() >= MAX_TRACKED && !self.make_room(&mut tries, now) {
            return None;
        }
        let t = tries.entry(key).or_insert(Tries {
            since: now,
            failed: 0,
            strikes: 0,
            until: None,
            last: now,
        });
        if let Some(left) = t.cooling(now) {
            return Some(left);
        }
        if now.saturating_duration_since(t.since) > self.limits.window {
            t.since = now;
            t.failed = 0;
        }
        t.failed = t.failed.saturating_add(1);
        t.last = now;
        if t.failed < self.limits.failures {
            return None;
        }
        t.strikes = t.strikes.saturating_add(1);
        let doubled = 2u32.checked_pow(t.strikes - 1).unwrap_or(u32::MAX);
        let cool_off = self.limits.cool_off.saturating_mul(doubled).min(self.longest());
        t.until = now
            .checked_add(cool_off)
            .or_else(|| now.checked_add(LONGEST_COOL_OFF));
        t.failed = 0;
        t.since = now;
        Some(cool_off)
    }

    /// A sign-in that succeeded: the address's count is cleared.
    pub(crate) fn succeeded(&self, workflow: &str, ip: IpAddr) {
        if let Ok(mut tries) = self.tries.lock() {
            tries.remove(&(workflow.to_owned(), ip));
        }
    }

    /// Room for one more address: the forgotten ones go, then the longest-quiet one not shut out. False when every
    /// address counted is shut out.
    fn make_room(&self, tries: &mut HashMap<(String, IpAddr), Tries>, now: Instant) -> bool {
        let after = self.longest().max(self.limits.window);
        tries.retain(|_, t| !t.forgotten(now, after));
        if tries.len() < MAX_TRACKED {
            return true;
        }
        let quietest = tries
            .iter()
            .filter(|(_, t)| t.cooling(now).is_none())
            .min_by_key(|(_, t)| t.last)
            .map(|(k, _)| k.clone());
        match quietest {
            Some(k) => {
                tries.remove(&k);
                true
            }
            None => false,
        }
    }

    /// A call refused before it could run: counted for the workflow's trigger, never in a run's record.
    pub(crate) fn refused(&self, workflow: &str, ip: IpAddr, why: Why, at: i64) {
        let Ok(mut all) = self.refusals.lock() else { return };
        if !all.contains_key(workflow) && all.len() >= MAX_WORKFLOWS {
            return;
        }
        let r = all.entry(workflow.to_owned()).or_default();
        if let Some(c) = r.counts.get_mut(why as usize) {
            *c = c.saturating_add(1);
        }
        if r.recent.len() >= RECENT {
            r.recent.pop_front();
        }
        r.recent.push_back((ip.to_string(), why, at));
    }

    /// What the trigger's window shows: this node's refusals of the workflow's calls, and the addresses shut out now.
    pub(crate) fn shown(&self, workflow: &str, now: Instant) -> Value {
        let (counts, recent) = self
            .refusals
            .lock()
            .ok()
            .and_then(|all| {
                all.get(workflow).map(|r| {
                    let recent: Vec<Value> = r
                        .recent
                        .iter()
                        .rev()
                        .map(|(address, why, at)| json!({ "address": address, "why": why.name(), "at": at }))
                        .collect();
                    (r.counts, recent)
                })
            })
            .unwrap_or_default();
        let mut shut_out: Vec<Value> = self
            .tries
            .lock()
            .map(|tries| {
                tries
                    .iter()
                    .filter(|((w, _), _)| w == workflow)
                    .filter_map(|((_, ip), t)| {
                        t.cooling(now)
                            .map(|left| json!({ "address": ip.to_string(), "seconds": seconds(left) }))
                    })
                    .collect()
            })
            .unwrap_or_default();
        shut_out.sort_by_key(|v| std::cmp::Reverse(v["seconds"].as_u64()));
        shut_out.truncate(RECENT);
        json!({
            "since": self.since,
            "not_allowed": counts[0], "sign_in": counts[1], "cooling_off": counts[2],
            "recent": recent,
            "shut_out": shut_out,
        })
    }
}

/// Whole seconds, rounded up: a caller told to wait that long is not refused again for being early.
pub(crate) fn seconds(d: Duration) -> u64 {
    d.as_secs().saturating_add(u64::from(d.subsec_nanos() > 0)).max(1)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn guard() -> Guard {
        Guard::new(
            SignInLimits {
                failures: 3,
                window: Duration::from_secs(60),
                cool_off: Duration::from_secs(60),
            },
            0,
        )
    }

    /// `n` failed sign-ins, a second apart from `at`: the cool-off the last one started.
    fn fail(g: &Guard, who: &str, at: Instant, n: u32) -> Option<Duration> {
        (0..n)
            .map(|i| g.failed("w-1", ip(who), at + Duration::from_secs(u64::from(i))))
            .last()
            .flatten()
    }

    #[test]
    fn too_many_failures_shut_the_address_out_and_only_it() {
        let g = guard();
        let at = Instant::now();
        assert_eq!(fail(&g, "203.0.113.7", at, 2), None);
        assert_eq!(g.cooling_off("w-1", ip("203.0.113.7"), at), None);
        assert_eq!(
            g.failed("w-1", ip("203.0.113.7"), at + Duration::from_secs(2)),
            Some(Duration::from_secs(60))
        );
        let left = g
            .cooling_off("w-1", ip("203.0.113.7"), at + Duration::from_secs(12))
            .unwrap();
        assert_eq!(left, Duration::from_secs(50));
        // Another address, and the same address at another webhook: not affected.
        assert_eq!(g.cooling_off("w-1", ip("198.51.100.1"), at), None);
        assert_eq!(
            g.cooling_off("w-2", ip("203.0.113.7"), at + Duration::from_secs(12)),
            None
        );
        // Once the cool-off is over, the address is checked again.
        assert_eq!(
            g.cooling_off("w-1", ip("203.0.113.7"), at + Duration::from_secs(63)),
            None
        );
    }

    #[test]
    fn failures_spread_wider_than_the_window_do_not_add_up() {
        let g = guard();
        let at = Instant::now();
        assert_eq!(fail(&g, "2001:db8::7", at, 2), None);
        let later = at + Duration::from_secs(120);
        assert_eq!(g.failed("w-1", ip("2001:db8::7"), later), None);
        assert_eq!(g.cooling_off("w-1", ip("2001:db8::7"), later), None);
    }

    #[test]
    fn each_cool_off_is_twice_the_last_up_to_an_hour_and_a_success_clears_them() {
        let g = guard();
        let mut at = Instant::now();
        let mut seen = Vec::new();
        for _ in 0..8 {
            let d = fail(&g, "203.0.113.7", at, 3).unwrap();
            seen.push(d.as_secs());
            // The next try, once the cool-off is over.
            at += d + Duration::from_secs(3);
        }
        assert_eq!(seen, [60, 120, 240, 480, 960, 1920, 3600, 3600]);
        g.succeeded("w-1", ip("203.0.113.7"));
        assert_eq!(fail(&g, "203.0.113.7", at, 3), Some(Duration::from_secs(60)));
        // A success also clears the failures counted so far.
        let g = guard();
        let at = Instant::now();
        fail(&g, "203.0.113.8", at, 2);
        g.succeeded("w-1", ip("203.0.113.8"));
        assert_eq!(fail(&g, "203.0.113.8", at + Duration::from_secs(3), 2), None);
    }

    #[test]
    fn the_table_stays_bounded_and_keeps_those_shut_out() {
        let g = guard();
        let at = Instant::now();
        fail(&g, "203.0.113.7", at, 3);
        // Fill the table with others, each one failure.
        for i in 0..MAX_TRACKED {
            let who = IpAddr::from([10, (i >> 16) as u8, (i >> 8) as u8, i as u8]);
            g.failed("w-1", who, at + Duration::from_secs(5));
        }
        assert!(g.tries.lock().unwrap().len() <= MAX_TRACKED);
        assert!(
            g.cooling_off("w-1", ip("203.0.113.7"), at + Duration::from_secs(6))
                .is_some()
        );
        // Quiet for over an hour, with no cool-off left: forgotten as room is needed.
        let late = at + Duration::from_secs(4000);
        g.failed("w-1", ip("198.51.100.1"), late);
        assert_eq!(g.tries.lock().unwrap().len(), 1);
    }

    #[test]
    fn refusals_are_counted_and_the_last_few_kept() {
        let g = guard();
        let at = Instant::now();
        for i in 0..12 {
            g.refused("w-1", ip("203.0.113.7"), Why::NotAllowed, i);
        }
        g.refused("w-1", ip("198.51.100.1"), Why::SignIn, 100);
        fail(&g, "198.51.100.1", at, 3);
        let shown = g.shown("w-1", at + Duration::from_secs(4));
        assert_eq!(shown["not_allowed"], 12);
        assert_eq!(shown["sign_in"], 1);
        assert_eq!(shown["cooling_off"], 0);
        assert_eq!(shown["recent"].as_array().unwrap().len(), RECENT);
        assert_eq!(
            shown["recent"][0],
            json!({ "address": "198.51.100.1", "why": "sign_in", "at": 100 })
        );
        assert_eq!(
            shown["shut_out"],
            json!([{ "address": "198.51.100.1", "seconds": 58 }])
        );
        assert_eq!(g.shown("w-2", at)["not_allowed"], 0);
    }

    #[test]
    fn retry_after_is_rounded_up() {
        assert_eq!(seconds(Duration::from_millis(1_900)), 2);
        assert_eq!(seconds(Duration::from_secs(60)), 60);
        assert_eq!(seconds(Duration::from_millis(1)), 1);
        assert_eq!(seconds(Duration::ZERO), 1);
    }
}
