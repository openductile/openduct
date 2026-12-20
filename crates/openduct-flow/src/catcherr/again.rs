// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The headers a record run again from its failed step carries - by a person's *Run again* or a try later: the first
//! run's id (its requests' keys are made from it), and the steps its run had ended, so they are not done twice.

use bytes::Bytes;
use serde_json::Value as Json;

use crate::journal::{AGAIN, STEPS};

/// The most a record set aside carries of the steps its run had ended, in bytes as JSON: past it a try runs from its
/// first step, its requests carrying the same keys.
pub const MOST_STEPS: usize = 1024 * 1024;

/// The headers a record run again from its failed step carries: the first run's id (`run`), and the steps its run
/// had ended, as `kept` (the run as its history kept it) has them. A run kept without its values (`keep_runs:
/// steps`), or one that had begun undoing its steps, runs from its first step - its requests carrying the same keys.
#[must_use]
pub fn again_headers(run: Option<Bytes>, kept: Option<&Json>) -> Vec<(String, Bytes)> {
    let Some(run) = run.filter(|r| r.len() <= 64) else {
        return Vec::new();
    };
    let mut headers = vec![(AGAIN.to_owned(), run)];
    let steps = kept
        .filter(|r| r.get("kept").is_none())
        .and_then(ended_steps)
        .map(|s| Json::Array(s).to_string())
        .filter(|s| s.len() <= crate::waits::MAX_STATE);
    if let Some(steps) = steps {
        headers.push((STEPS.to_owned(), Bytes::from(steps.into_bytes())));
    }
    headers
}

/// The steps a failed run had ended, as its record has them: those before the step it failed at (the last one with
/// an error). None for a run that had begun undoing its steps: it runs again from its first step.
#[must_use]
pub fn ended_steps(run: &Json) -> Option<Vec<Json>> {
    let steps = run.get("steps")?.as_array()?;
    if steps
        .iter()
        .any(|s| s.get("undo_of").is_some_and(|u| !u.is_null()))
    {
        return None;
    }
    let failed = steps
        .iter()
        .rposition(|s| s.get("error").is_some_and(|e| !e.is_null()))?;
    Some(steps.get(..failed)?.to_vec())
}

/// The steps a failed run had ended, as the header its record is set aside with: none past [`MOST_STEPS`].
pub(crate) fn steps_header(run: &Json) -> Option<(String, Bytes)> {
    let steps = Json::Array(ended_steps(run)?).to_string();
    (steps.len() <= MOST_STEPS).then(|| (STEPS.to_owned(), Bytes::from(steps.into_bytes())))
}
