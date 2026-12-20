// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where a workspace's send ledger and suppression list are kept: the studio's, the same on every node; or - for a
//! program that runs workflows with no studio - this process's memory ([`MemorySends`]), kept while it runs.
//!
//! Each record is changed in its turn: the store hands the change what the record holds and writes what the change
//! answers, one writer at a time for that record, so two runs taking the same key on two nodes cannot both take it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::{Entry, Pending, Suppressed};

/// What a change does to the record it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write<T> {
    /// Leaves it as it is.
    Leave,
    /// Writes this in its place.
    Put(T),
    /// Takes it away.
    Remove,
}

/// A change of one record, worked out in its turn from what it holds.
pub type Change<'a, T> = Box<dyn FnOnce(Option<&T>) -> Write<T> + Send + 'a>;

/// A workspace's send ledger and suppression list.
pub trait Sends: Send + Sync + std::fmt::Debug {
    /// What its digests are made with: the workspace's own ([`super::digest`]).
    fn salt(&self) -> String;
    /// Changes the ledger's entry under `key` (a digest) in its turn; answers what it held before.
    fn entry<'a>(&'a self, key: &'a str, change: Change<'a, Entry>) -> Pending<'a, Option<Entry>>;
    /// The list's records of these digests (soft bounces counted included).
    fn listed<'a>(&'a self, digests: &'a [String]) -> Pending<'a, Vec<Suppressed>>;
    /// Changes the list's record of the address `digest` in its turn; answers what it holds after.
    fn list<'a>(&'a self, digest: &'a str, change: Change<'a, Suppressed>)
    -> Pending<'a, Option<Suppressed>>;
}

/// The most keys and addresses memory keeps, each: past it, the oldest are let go.
const MOST: usize = 100_000;

/// A ledger and a list kept in this process's memory.
#[derive(Debug, Default)]
pub struct MemorySends {
    salt: String,
    entries: Mutex<HashMap<String, Entry>>,
    listed: Mutex<HashMap<String, Suppressed>>,
}

impl MemorySends {
    /// An empty ledger and list whose digests are made with `salt`.
    #[must_use]
    pub fn new(salt: &str) -> Self {
        Self {
            salt: salt.to_owned(),
            ..Self::default()
        }
    }
}

/// Applies `change` to `map[key]`; answers what it held before and what it holds after.
fn changed<T: Clone>(
    map: &mut HashMap<String, T>,
    key: &str,
    change: Change<'_, T>,
    at: impl Fn(&T) -> i64,
) -> (Option<T>, Option<T>) {
    let before = map.get(key).cloned();
    match change(before.as_ref()) {
        Write::Leave => {}
        Write::Put(value) => {
            if map.len() >= MOST && !map.contains_key(key) {
                let oldest = map.iter().min_by_key(|(_, v)| at(v)).map(|(k, _)| k.clone());
                if let Some(oldest) = oldest {
                    map.remove(&oldest);
                }
            }
            map.insert(key.to_owned(), value);
        }
        Write::Remove => {
            map.remove(key);
        }
    }
    let after = map.get(key).cloned();
    (before, after)
}

impl Sends for MemorySends {
    fn salt(&self) -> String {
        self.salt.clone()
    }

    fn entry<'a>(&'a self, key: &'a str, change: Change<'a, Entry>) -> Pending<'a, Option<Entry>> {
        Box::pin(async move {
            let now = crate::runner::now_ms();
            let mut entries = self
                .entries
                .lock()
                .map_err(|_| "the send ledger is unavailable")?;
            entries.retain(|_, e| e.until > now);
            Ok(changed(&mut entries, key, change, |e| e.at).0)
        })
    }

    fn listed<'a>(&'a self, digests: &'a [String]) -> Pending<'a, Vec<Suppressed>> {
        Box::pin(async move {
            let listed = self
                .listed
                .lock()
                .map_err(|_| "the suppression list is unavailable")?;
            Ok(digests.iter().filter_map(|d| listed.get(d).cloned()).collect())
        })
    }

    fn list<'a>(
        &'a self,
        digest: &'a str,
        change: Change<'a, Suppressed>,
    ) -> Pending<'a, Option<Suppressed>> {
        Box::pin(async move {
            let mut listed = self
                .listed
                .lock()
                .map_err(|_| "the suppression list is unavailable")?;
            Ok(changed(&mut listed, digest, change, |s| s.at).1)
        })
    }
}

/// The ledger and list of a program that runs workflows with no studio: this process's, kept while it runs.
pub(crate) fn in_memory() -> Arc<dyn Sends> {
    static HELD: OnceLock<Arc<MemorySends>> = OnceLock::new();
    Arc::clone(HELD.get_or_init(|| Arc::new(MemorySends::new("")))) as Arc<dyn Sends>
}
