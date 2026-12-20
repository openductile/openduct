// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `run_workflow` step's key: a second call with the same key and the same input gets the first answer without
//! the workflow running again, so a caller's retry cannot decide twice; the same key with another input is refused.
//!
//! ```yaml
//! - name: slot
//!   run_workflow: { workflow: booking-rules, input: "{{ value }}", key: "{{ value.lead_id }}", for: 24h }
//! ```
//!
//! The answer is kept where agents' memories are, under the workflow and a digest of the key - never the key or the
//! input themselves - for `for` (24 hours unless it says, at most 7 days). Its steps are not kept: the call made
//! again gets the first call's `status`, `result`, `answer`, `workflow` and `version`, and `again: true`. Two calls at the very
//! same moment may both run: a key holds a retry, not a race. Where an installation keeps no values, a key is refused.

use std::time::Duration;

use openduct_expr::{Env, Record, Value};
use serde_json::Value as Json;

use crate::run::Effects;

#[cfg(test)]
#[path = "once_tests.rs"]
mod tests;

/// How long a key's answer is kept, unless the step says: and at most.
pub const KEEP: Duration = Duration::from_secs(24 * 3600);
pub const MOST: Duration = Duration::from_secs(7 * 24 * 3600);

/// A `run_workflow` step's `key:` and `for:`.
#[derive(Debug, Clone)]
pub struct Once {
    pub key: crate::Template,
    pub keep: Duration,
}

/// A call's key worked out: where its answer is kept, a digest of the input it is for, and for how long.
#[derive(Debug)]
pub(crate) struct Keyed {
    at: String,
    input: String,
    keep: Duration,
}

/// The key of a call to `workflow` with `input`, and the answer kept under it from before: none the first time. The
/// same key with another input is refused.
pub(crate) async fn first_answer(
    effects: &dyn Effects,
    workflow: &str,
    once: &Once,
    env: &Env<'_>,
    input: &Json,
) -> Result<(Keyed, Option<Value>), String> {
    crate::keep_values::needed_for("a run_workflow step's key")?; // Keep nothing
    let key = once.key.render(env).map_err(|e| format!("key: {e}"))?;
    if key.trim().is_empty() {
        return Err("key: it came to nothing: a key names the request, as {{ value.lead_id }}".to_owned());
    }
    let keyed = Keyed {
        at: format!("contract/{workflow}/{}", digest(key.trim())),
        input: digest(&input.to_string()),
        keep: once.keep,
    };
    let kept = effects.recall(&keyed.at).await?;
    let Value::Record(kept) = kept else {
        return Ok((keyed, None));
    };
    if !matches!(kept.get("input"), Some(Value::Text(t)) if **t == *keyed.input) {
        return Err(
            "key: this key was given before with another input: the first answer stands, and a new \
                    request takes a new key"
                .to_owned(),
        );
    }
    let mut answer = match kept.get("answer") {
        Some(Value::Record(r)) => (**r).clone(),
        _ => Record::new(),
    };
    answer.insert("steps".to_owned(), Value::record(Record::new()));
    answer.insert("again".to_owned(), Value::Bool(true));
    Ok((keyed, Some(Value::record(answer))))
}

/// Keeps a call's answer under its key, without its steps. One too large to keep is not kept: the call made again
/// runs again.
pub(crate) async fn keep_answer(effects: &dyn Effects, keyed: Keyed, answer: &Value) {
    let mut kept = match answer {
        Value::Record(r) => (**r).clone(),
        _ => return,
    };
    kept.shift_remove("steps");
    let mut record = Record::new();
    record.insert("input".to_owned(), Value::text(keyed.input));
    record.insert("answer".to_owned(), Value::record(kept));
    let _ = effects
        .remember(&keyed.at, Some(Value::record(record)), keyed.keep)
        .await;
}

fn digest(text: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
