// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Whole runs held in this node's memory, in Keep nothing, for whoever waits for one: a webhook's caller its answer,
//! a chat its reply, an MCP client its tool's answer. Their history keeps the run's outline; the reader that finds
//! that outline takes the whole run from here instead ([`whole`]) - once: a run held is given to one reader, then
//! gone. One nobody takes is forgotten after [`HELD_FOR`]; at most [`MOST`] runs and [`MOST_BYTES`] are held, the
//! oldest let go first. Nothing of it is written anywhere, and a restart forgets it all.
//!
//! A run is held on the node that ran it: in a cluster, a caller waiting on another node is given its outline.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value as Json;

/// How long a run nobody took is held.
pub const HELD_FOR: Duration = Duration::from_secs(10 * 60);
/// The most runs held at once.
pub const MOST: usize = 10_000;
/// The most bytes (as JSON) held at once.
pub const MOST_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Default)]
struct Held {
    runs: HashMap<String, (Json, Instant, usize)>,
    order: VecDeque<String>,
    bytes: usize,
}

fn held() -> std::sync::MutexGuard<'static, Held> {
    static HELD: OnceLock<Mutex<Held>> = OnceLock::new();
    HELD.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn key(history: &str, run: &str) -> String {
    format!("{history}\u{0}{run}")
}

impl Held {
    fn forget_old(&mut self, now: Instant) {
        while let Some(first) = self.order.front() {
            let gone = match self.runs.get(first) {
                Some((_, at, _)) => now.duration_since(*at) >= HELD_FOR,
                None => true,
            };
            if !gone && self.runs.len() <= MOST && self.bytes <= MOST_BYTES {
                return;
            }
            if let Some(k) = self.order.pop_front()
                && let Some((_, _, size)) = self.runs.remove(&k)
            {
                self.bytes = self.bytes.saturating_sub(size);
            }
        }
    }
}

/// Holds run `run` of the history `history` whole, for the one who waits for it.
pub fn hold(history: &str, run: &str, whole: Json) {
    let size = whole.to_string().len();
    if size > MOST_BYTES {
        return;
    }
    let k = key(history, run);
    let mut h = held();
    if let Some((_, _, old)) = h.runs.insert(k.clone(), (whole, Instant::now(), size)) {
        h.bytes = h.bytes.saturating_sub(old);
    }
    h.bytes += size;
    h.order.push_back(k);
    h.forget_old(Instant::now());
}

/// Run `run` of `history`, whole, taken: given once.
pub fn take(history: &str, run: &str) -> Option<Json> {
    let mut h = held();
    h.forget_old(Instant::now());
    let (whole, _, size) = h.runs.remove(&key(history, run))?;
    h.bytes = h.bytes.saturating_sub(size);
    Some(whole)
}

/// What a run's history says when a link's token was taken out of it ([`crate::files::share::hide`]): the run whole
/// is held here too, for whoever waits for its answer.
pub const LINKS_HIDDEN: &str = "links_hidden";

/// `kept`, a run as `history` kept it, for one who waits for it: the whole run when the history kept its outline in
/// Keep nothing, or kept it with a link's token taken out, and this node holds it; else as it was kept.
pub fn whole(history: &str, kept: Json) -> Json {
    let hidden = kept.get(LINKS_HIDDEN).and_then(Json::as_bool) == Some(true);
    if !crate::runs::outline::kept_nothing(&kept) && !hidden {
        return kept;
    }
    let Some(run) = kept.get("run").and_then(Json::as_str) else {
        return kept;
    };
    take(history, run).unwrap_or(kept)
}

/// Lets every run held go: what turning keeping off does at once.
pub fn forget_all() {
    let mut h = held();
    h.runs.clear();
    h.order.clear();
    h.bytes = 0;
}

/// How many runs are held now.
pub fn count() -> usize {
    held().runs.len()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_run_held_is_given_once_and_only_for_its_history() {
        let history = "__openduct.flow.held-once.runs";
        hold(
            history,
            "1-1",
            json!({ "run": "1-1", "steps": [{ "result": "secret" }] }),
        );
        let outline = json!({ "run": "1-1", "kept": "nothing", "steps": [] });
        assert_eq!(whole("__openduct.flow.other.runs", outline.clone()), outline);
        assert_eq!(whole(history, outline.clone())["steps"][0]["result"], "secret");
        assert_eq!(whole(history, outline.clone()), outline, "given once");
    }

    #[test]
    fn a_run_kept_whole_is_read_as_it_was_kept() {
        let history = "__openduct.flow.held-whole.runs";
        hold(history, "2-1", json!({ "run": "2-1", "held": true }));
        let kept = json!({ "run": "2-1", "kept": "steps" });
        assert_eq!(whole(history, kept.clone()), kept);
        assert!(take(history, "2-1").is_some());
    }

    #[test]
    fn a_run_kept_with_a_link_s_token_hidden_is_given_whole_to_the_one_who_waits() {
        let history = "__openduct.flow.held-link.runs";
        let token = format!("odl_{}", "x".repeat(43));
        let url = |t: &str| format!("https://f.example/links/{t}/a.png");
        hold(
            history,
            "4-1",
            json!({ "run": "4-1", "steps": [{ "result": { "url": url(&token) } }] }),
        );
        let kept =
            json!({ "run": "4-1", "links_hidden": true, "steps": [{ "result": { "url": url("odl_•••") } }] });
        assert_eq!(
            whole(history, kept.clone())["steps"][0]["result"]["url"],
            url(&token)
        );
        assert_eq!(whole(history, kept.clone()), kept, "given once");
    }

    #[test]
    fn too_large_a_run_is_not_held() {
        let history = "__openduct.flow.held-large.runs";
        hold(history, "3-1", json!({ "text": "x".repeat(MOST_BYTES + 1) }));
        assert!(take(history, "3-1").is_none());
    }
}
