// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A step's `retry`: how many times it is tried, and how long it waits before the second try (twice as long before
//! each one after, at most 5 minutes). An agent's tool takes it as a step does.

use std::time::Duration;

use serde_json::{Map, Value as Json};

use super::{duration, text};

/// `retry: {attempts: 3, wait: 2s}` among a step's (or a tool's) settings: its tries (1 when it has none) and the
/// first wait (1s when it says none).
pub(super) fn read(fields: &Map<String, Json>, at: &str) -> Result<(u32, Duration), String> {
    let (mut attempts, mut wait) = (1, Duration::from_secs(1));
    if let Some(retry) = fields.get("retry") {
        let r = retry
            .as_object()
            .ok_or_else(|| format!("{at}.retry: {{attempts: 3, wait: 2s}}"))?;
        attempts = r
            .get("attempts")
            .and_then(Json::as_u64)
            .filter(|n| (1..=10).contains(n))
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("{at}.retry.attempts: 1 to 10"))?;
        if let Some(w) = text(r.get("wait")) {
            wait = duration(w).ok_or_else(|| format!("{at}.retry.wait: as 2s or 1m"))?;
        }
    }
    Ok((attempts, wait))
}

/// `retry: {after_may_have_arrived: true}`: the step is tried again even when its request changes something and may
/// have arrived, so it may do twice what it asked ([`crate::delivery`]). Without it, such a step is not tried again.
pub(super) fn after_may_have_arrived(fields: &Map<String, Json>, at: &str) -> Result<bool, String> {
    match fields.get("retry").and_then(|r| r.get("after_may_have_arrived")) {
        None => Ok(false),
        Some(Json::Bool(again)) => Ok(*again),
        Some(_) => Err(format!(
            "{at}.retry.after_may_have_arrived: true (tried again even when its request may have arrived, so it may \
             be done twice) or false"
        )),
    }
}
