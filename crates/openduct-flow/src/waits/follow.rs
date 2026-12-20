// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A question asked in a messenger, followed up by its workflow's runner, with the workspace's credentials: a
//! reminder sent when the runs that wait say it is due ([`super::store`]), once - what it sent written down, so an
//! event given twice sends nothing more - and, when the run goes on, the question's message (and its reminders'
//! copies) changed to say what it came to ([`crate::messenger_wait::follow`]).

use serde_json::Value as Json;

use super::Waits;
use super::store::Claim;
use crate::messenger_wait::follow::{self, Copy};
use crate::run::Effects;

/// Sends reminder `n` of the run waiting at `token`, unless it has its answer or was reminded already.
pub(crate) async fn remind(
    effects: &dyn Effects,
    waits: &Waits,
    token: &str,
    n: usize,
) -> Result<(), String> {
    let Some(waiting) = waits.reminder(token, n).await? else {
        return Ok(());
    };
    let Some(asked) = waiting.asked.as_deref() else {
        return Ok(());
    };
    let Some(reminder) = asked.reminders.get(n) else {
        return Ok(());
    };
    let copies = match follow::remind(effects, asked, waiting.sent.as_ref(), reminder, token).await {
        Ok(copies) => copies,
        Err(e) => {
            // Written down all the same: a reminder that cannot be sent is not tried again and again.
            tracing::warn!(
                error = e,
                step = waiting.step.as_str(),
                "a reminder could not be sent"
            );
            Vec::new()
        }
    };
    let copies: Vec<Json> = copies
        .iter()
        .filter_map(|c| serde_json::to_value(c).ok())
        .collect();
    waits.reminded(token, n, &copies).await
}

/// The question of a run going on, changed to say what it came to (`claim`): its message and its reminders' copies.
pub(crate) async fn closed(effects: &dyn Effects, waits: &Waits, waiting: &super::Waiting, claim: &Claim) {
    let Some(asked) = waiting.asked.as_deref().filter(|a| a.update) else {
        return;
    };
    let copies: Vec<Copy> = waits
        .copies(&waiting.token)
        .await
        .into_iter()
        .filter_map(|c| serde_json::from_value(c).ok())
        .collect();
    let status = follow::status(&asked.kind, &claim.by, &claim.answer, claim.at, asked.zone());
    follow::closed(
        effects,
        asked,
        waiting.sent.as_ref(),
        &copies,
        &status,
        &waiting.token,
    )
    .await;
}
