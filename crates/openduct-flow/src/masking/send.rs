// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A request to a model, masked on its way and its answer put back ([`send`]); and what a step's calls masked,
//! counted for its record ([`Tally`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use serde_json::Value as Json;

use super::Masker;
use crate::run::{Effects, HttpRequest};

/// How many values of each kind a step's model calls masked, summed over its calls: a value sent in three calls
/// counts three times. Counts only - never a value.
#[derive(Debug, Clone, Default)]
pub(crate) struct Tally(Arc<Mutex<BTreeMap<&'static str, u64>>>);

impl Tally {
    fn add(&self, counts: &BTreeMap<&'static str, u64>) {
        if let Ok(mut held) = self.0.lock() {
            for (kind, n) in counts {
                *held.entry(kind).or_insert(0) += n;
            }
        }
    }

    /// The counts so far.
    pub(crate) fn counts(&self) -> BTreeMap<&'static str, u64> {
        self.0.lock().map(|held| held.clone()).unwrap_or_default()
    }
}

tokio::task_local! {
    static TALLY: Tally;
}

/// Runs `work` - a step - with what its model calls mask counted in `tally`.
pub(crate) async fn counted<F: Future>(tally: &Tally, work: F) -> F::Output {
    TALLY.scope(tally.clone(), work).await
}

/// A model's request, masked - with what masked it, to put the answer back - unless the installation turned masking
/// off or nothing in it needed masking. A body that is not JSON (a recording sent as a form) goes as it is.
pub(crate) fn masked(effects: &dyn Effects, mut request: HttpRequest) -> (HttpRequest, Option<Masker>) {
    if !effects.model_calls_masked() {
        return (request, None);
    }
    let Some((kind, bytes)) = &request.body else {
        return (request, None);
    };
    if !kind.contains("json") {
        return (request, None);
    }
    let Ok(mut body) = serde_json::from_slice::<Json>(bytes) else {
        return (request, None);
    };
    let mut masker = Masker::new();
    masker.mask_json(&mut body);
    if masker.is_empty() {
        return (request, None);
    }
    let counts = masker.counts();
    // Counts alone: what was masked never reaches a log.
    tracing::debug!(masked = ?counts, "a model's request masked");
    let _ = TALLY.try_with(|tally| tally.add(&counts));
    request.body = Some((kind.clone(), body.to_string().into_bytes()));
    (request, Some(masker))
}

/// A model's answer (`{status, headers, body}`) with its body's placeholders put back. A test run's answer (`{test,
/// request}`) is left as it is: the request it shows is the masked one, as the model would have been sent it.
pub(crate) fn restored(masker: Option<&Masker>, answer: Value) -> Value {
    let Some(masker) = masker else {
        return answer;
    };
    let Ok(mut json) = serde_json::from_str::<Json>(&answer.to_json()) else {
        return answer;
    };
    match json.get_mut("body") {
        Some(body) => masker.restore_json(body),
        None => return answer,
    }
    Value::from_json(&json)
}

/// A request to a model: masked, sent, and its answer put back.
pub(crate) async fn send(effects: &dyn Effects, request: HttpRequest) -> Result<Value, String> {
    let (request, masker) = masked(effects, request);
    let answer = effects.http(request).await?;
    Ok(restored(masker.as_ref(), answer))
}
