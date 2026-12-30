// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A step tried, and tried again after a wait while it fails and has tries left - as its `retry` says, but never a
//! write repeated blindly: a step whose request changes something and may have arrived is not tried again unless a
//! repeat of it is safe ([`crate::delivery`]). A step that fails at its last try says what its requests came to, in
//! its record and in its result (`error_kind`), for the steps after it to read.

use std::time::{Duration, Instant};

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::{Done, Flow, MAX_RESULT, Run, millis};
use crate::delivery::{self, Failure, Watch};
use crate::model::{Kind, Step};

/// The fields of a failed step's result the engine writes itself: what an agent did before it failed does not take
/// their place.
const OWN: &[&str] = &["error", "error_kind", "error_status", "may_send_twice"];

impl Run<'_> {
    /// A step, tried again after a wait while it fails and has tries left - unless its request changes something and
    /// may have arrived; what its model calls mask counted in `tally`.
    pub(super) async fn tries(
        &mut self,
        step: &Step,
        scope: &[(String, Value)],
        tally: &crate::masking::Tally,
    ) -> Result<Flow, (String, String)> {
        let fail = |why: String| (step.name.clone(), why);
        let mut wait = step.retry_wait;
        let started = Instant::now();
        let protected = self.repeat_safe(step);
        for attempt in 1..=step.attempts {
            // What an agent did before it failed is kept for the step's record; what its requests came to, to judge it.
            let did = crate::agent::partial::Slot::default();
            let watch = Watch::default();
            let tried = crate::agent::partial::kept(&did, delivery::watched(&watch, self.once(step, scope)));
            let tried = crate::masking::counted(tally, tried).await;
            // A secret the run was handed is in no error it says ([`crate::unsaid`]).
            match tried.map_err(crate::unsaid::said) {
                Ok(Done::Value(result)) => {
                    if result.size() > MAX_RESULT {
                        return Err(fail(format!("a result of more than {MAX_RESULT} bytes")));
                    }
                    self.record(step, attempt, millis(started.elapsed()), result, None);
                    return Ok(Flow::Next);
                }
                Ok(Done::Logged(result, logs)) => {
                    if result.size() > MAX_RESULT {
                        return Err(fail(format!("a result of more than {MAX_RESULT} bytes")));
                    }
                    self.record(step, attempt, millis(started.elapsed()), result, None);
                    if let Some(last) = self.records.last_mut() {
                        last.logs = logs;
                    }
                    return Ok(Flow::Next);
                }
                // test runs: a sample answer, or a table not made yet, said beside the result.
                Ok(Done::Noted(result, said)) => {
                    self.record(step, attempt, millis(started.elapsed()), result, None);
                    if let Some(last) = self.records.last_mut() {
                        last.test = Some(said);
                    }
                    return Ok(Flow::Next);
                }
                Ok(Done::Skip) => {
                    self.record(step, attempt, millis(started.elapsed()), Value::Bool(false), None);
                    return Ok(Flow::Skip(step.name.clone()));
                }
                Ok(Done::End(None)) => {
                    self.record(step, attempt, millis(started.elapsed()), Value::Null, None);
                    return Ok(Flow::End);
                }
                // Its record is made when the run goes on and the step ends.
                Ok(Done::Pause(waiting)) => return Ok(Flow::Pause(waiting)),
                Ok(Done::End(Some(error))) => {
                    self.record(
                        step,
                        attempt,
                        millis(started.elapsed()),
                        Value::Null,
                        Some(error.clone()),
                    );
                    return Err(fail(error));
                }
                Err(error)
                    if attempt < step.attempts && delivery::again(&error, watch.outcome(), protected) =>
                {
                    tracing::debug!(step = step.name, attempt, error, "a step failed: trying again");
                    tokio::time::sleep(wait).await;
                    wait = wait.saturating_mul(2).min(Duration::from_secs(300));
                }
                Err(error) => {
                    let sent = watch.outcome();
                    // Not tried again though it had tries left, and a next try might have mended it: its request may
                    // have arrived.
                    let held_back = attempt < step.attempts && super::worth_again(&error);
                    let error = delivery::said(sent, error, held_back);
                    // Run again later may send it twice even with a key the service honours: a service keeps a key
                    // only for a while. Only the step's own word says a repeat does no harm.
                    let failure = Failure::of(sent, self.twice_is_fine(step));
                    let mut result = json!({ "error": error });
                    if let Some(fields) = result.as_object_mut() {
                        fields.extend(Failure::fields(failure));
                    }
                    if let (Some(Json::Object(did)), Some(fields)) = (did.take(), result.as_object_mut()) {
                        fields.extend(did.into_iter().filter(|(name, _)| !OWN.contains(&name.as_str())));
                    }
                    let result = Value::from_json(&result);
                    self.record(
                        step,
                        attempt,
                        millis(started.elapsed()),
                        result,
                        Some(error.clone()),
                    );
                    if let Some(last) = self.records.last_mut() {
                        last.failure = failure;
                    }
                    if step.continue_on_error {
                        return Ok(Flow::Next);
                    }
                    // A step that runs this one - another workflow's step, an agent calling it as a tool - fails with
                    // what its requests came to.
                    if let Some(sent) = sent {
                        delivery::note(sent);
                    }
                    return Err(fail(error));
                }
            }
        }
        Ok(Flow::Next)
    }

    /// Whether sending a step's request again is safe though it may have arrived: the step says it may be sent twice
    /// (`retry: {after_may_have_arrived: true}`), or its app says its service honours the key the request carries -
    /// the step's own (a test run and `idempotency_key: false` send none), or one its action names itself.
    pub(super) fn repeat_safe(&self, step: &Step) -> bool {
        if self.twice_is_fine(step) {
            return true;
        }
        let keyed = self.key_for(&step.name).is_some();
        match &step.kind {
            Kind::Defined(d) => {
                let (Some(keys), Some((named, action))) = (&d.app.idempotency, d.app.action(Some(&d.action)))
                else {
                    return false;
                };
                // A step sent `once` carries its once key's own, whether the run keeps a journal or not.
                let once = d.sending.as_ref().is_some_and(|s| s.once.is_some());
                keys.covers(named)
                    && (keyed
                        || once
                        || action
                            .headers
                            .iter()
                            .any(|(h, _)| h.eq_ignore_ascii_case(&keys.header)))
            }
            // Through a provider that keeps the key it is sent: tried again with the same key.
            Kind::Email(mail) => {
                (keyed || mail.sending.once.is_some())
                    && mail.sending.via.is_some_and(|p| p.keeps_key().is_some())
            }
            Kind::Http(http) => {
                let app = http
                    .credential
                    .as_ref()
                    .and_then(|c| self.effects.credential(c).ok());
                let Some(header) = app.as_ref().and_then(super::http::key_header_of) else {
                    return false;
                };
                keyed || http.headers.iter().any(|(h, _)| h.eq_ignore_ascii_case(header))
            }
            _ => false,
        }
    }

    /// Whether the step says its request may be sent twice: `retry: {after_may_have_arrived: true}`.
    pub(super) fn twice_is_fine(&self, step: &Step) -> bool {
        self.more
            .get(&step.name)
            .is_some_and(|m| m.after_may_have_arrived)
    }
}

/// Whether a step's own request changes something by its method: an HTTP step's POST or PATCH, an app's action
/// marked as a write whose method is not idempotent; a device's function, which may move it.
pub(super) fn writes(step: &Step) -> bool {
    match &step.kind {
        Kind::Email(_) => true,
        Kind::Extra(e) => matches!(**e, crate::extra_steps::ExtraStep::Device(_)),
        Kind::Http(http) => !delivery::repeatable(&http.method, false),
        Kind::Defined(d) => d
            .app
            .action(Some(&d.action))
            .is_some_and(|(_, a)| !delivery::repeatable(&a.method, !a.write)),
        _ => false,
    }
}

#[cfg(test)]
#[path = "tries_tests.rs"]
mod tests;
