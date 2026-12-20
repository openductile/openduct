// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Each finished run, handed to whoever asked when the program started (the studio's log streams): which workflow,
//! which run, how it ended, where it failed and why, how long it took - never its records or its steps' outputs.

use std::sync::OnceLock;

use serde_json::{Value as Json, json};

use crate::run::{Outcome, RunRecord};

/// The most of an error's words handed over.
const MOST_ERROR: usize = 4096;

type Listener = Box<dyn Fn(Json) + Send + Sync>;

static LISTENER: OnceLock<Listener> = OnceLock::new();

/// Says who is handed each finished run: once, when the program starts.
pub fn listen(listener: impl Fn(Json) + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

/// What is said of a finished run of `workflow`.
#[must_use]
pub fn event_of(workflow: &str, run: &str, details: &Json, record: &RunRecord) -> Json {
    let (status, at, error) = match &record.outcome {
        Outcome::Done => ("done", None, None),
        Outcome::Skipped { at } => ("skipped", Some(at.as_str()), None),
        Outcome::Failed { at, error } => ("failed", Some(at.as_str()), Some(error.as_str())),
        Outcome::Waiting { at, .. } => ("waiting", Some(at.as_str()), None),
    };
    let error = error.map(|e| {
        let mut cut: String = e.chars().take(MOST_ERROR).collect();
        if cut.len() < e.len() {
            cut.push('…');
        }
        cut
    });
    json!({
        "workflow": workflow, "run": run, "status": status, "step": at, "error": error, "ms": record.ms,
        "trigger": details.get("trigger").cloned().unwrap_or(Json::Null),
    })
}

/// Hands a finished run over, when someone listens.
pub(crate) fn hand_over(workflow: &str, run: &str, details: &Json, record: &RunRecord) {
    if let Some(listener) = LISTENER.get() {
        listener(event_of(workflow, run, details, record));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_is_said_by_how_it_ended_and_a_long_error_is_cut() {
        let record = |outcome| RunRecord {
            outcome,
            steps: Vec::new(),
            ms: 12,
            trace: None,
            lineage: crate::lineage::Lineage::default(),
            goal: None,
            shape_change: None,
        };
        let details = json!({ "trigger": "manual", "by": "ada@example.com" });
        let done = event_of("w1", "r1", &details, &record(Outcome::Done));
        assert_eq!(
            done,
            json!({ "workflow": "w1", "run": "r1", "status": "done", "step": null, "error": null,
                                 "ms": 12, "trigger": "manual" })
        );
        let failed = event_of(
            "w1",
            "r2",
            &details,
            &record(Outcome::Failed {
                at: "ask".to_owned(),
                error: "x".repeat(5000),
            }),
        );
        assert_eq!(
            (failed["status"].as_str(), failed["step"].as_str()),
            (Some("failed"), Some("ask"))
        );
        assert_eq!(failed["error"].as_str().unwrap().chars().count(), MOST_ERROR + 1);
        assert!(failed.get("by").is_none(), "who asked is not handed over");
    }
}
