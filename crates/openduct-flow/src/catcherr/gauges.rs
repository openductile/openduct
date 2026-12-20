// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! How many records CatchErr holds and how long the oldest has waited, by state (`held`: to be tried again,
//! `review`: a person must look), for the metrics: totals over the workflows this node keeps the tries of - no
//! workflow named, as every metric (meters.rs). Each workflow's keeper says its own at each look
//! (runner/catcherr.rs); a node that stops keeping one takes its figures away.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::sync::{LazyLock, Mutex};

use super::{HELD, Held, REVIEW};

/// Each workflow's figures, by its id: for `held` and `review`, how many, and when the oldest first failed.
/// Per state, held then review: how many records, and when the oldest first failed.
type ByState = [(u64, Option<i64>); 2];

static KEPT: LazyLock<Mutex<HashMap<String, ByState>>> = LazyLock::new(Mutex::default);

/// What the keeper of `workflow` found CatchErr holds; none: it keeps it no longer.
pub(crate) fn kept(workflow: &str, holding: Option<&[Held]>) {
    let Ok(mut kept) = KEPT.lock() else {
        return;
    };
    let Some(holding) = holding else {
        kept.remove(workflow);
        return;
    };
    let mut figures = [(0u64, None::<i64>); 2];
    for held in holding {
        let i = usize::from(held.state == REVIEW);
        if let Some((count, oldest)) = figures.get_mut(i) {
            *count += 1;
            *oldest = Some(oldest.map_or(held.since, |o| o.min(held.since)));
        }
    }
    kept.insert(workflow.to_owned(), figures);
}

/// The gauges, in the Prometheus text format, as of `now` (milliseconds since 1970).
pub(crate) fn write(out: &mut String, now: i64) {
    let figures: Vec<[(u64, Option<i64>); 2]> = KEPT
        .lock()
        .map(|k| k.values().copied().collect())
        .unwrap_or_default();
    let _ = writeln!(
        out,
        "# HELP openduct_catcherr_held Failed records CatchErr holds: held, to be tried again; review, for a person."
    );
    let _ = writeln!(out, "# TYPE openduct_catcherr_held gauge");
    for (i, state) in [HELD, REVIEW].iter().enumerate() {
        let count: u64 = figures.iter().filter_map(|f| f.get(i)).map(|(c, _)| c).sum();
        let _ = writeln!(out, "openduct_catcherr_held{{state=\"{state}\"}} {count}");
    }
    let _ = writeln!(
        out,
        "# HELP openduct_catcherr_oldest_seconds How long the oldest failed record CatchErr holds has waited since it \
         first failed."
    );
    let _ = writeln!(out, "# TYPE openduct_catcherr_oldest_seconds gauge");
    for (i, state) in [HELD, REVIEW].iter().enumerate() {
        let oldest = figures.iter().filter_map(|f| f.get(i)?.1).min();
        let seconds = oldest.map_or(0, |o| (now - o).max(0) / 1000);
        let _ = writeln!(
            out,
            "openduct_catcherr_oldest_seconds{{state=\"{state}\"}} {seconds}"
        );
    }
}
