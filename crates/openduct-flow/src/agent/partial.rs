// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an agent did before it failed. A step that fails gives its run an error, and nothing else; an agent may by
//! then have asked its model several times and run tools that changed something. So the turns, calls and transcript
//! made up to the failure are handed here ([`keep`]), and the run puts them in the failed step's record beside its
//! error ([`Slot::take`]) - as a step that ended well has them. A computer step's model is an agent of its own: the
//! actions it did on a desktop before it failed are kept the same way.

use std::sync::{Arc, Mutex};

use serde_json::Value as Json;

/// Where a step's try keeps what its agent did before it failed.
#[derive(Debug, Clone, Default)]
pub(crate) struct Slot(Arc<Mutex<Option<Json>>>);

impl Slot {
    /// What the agent of this try did before it failed, if it failed.
    pub(crate) fn take(&self) -> Option<Json> {
        self.0.lock().ok().and_then(|mut held| held.take())
    }
}

tokio::task_local! {
    static SLOT: Slot;
}

/// Runs `work` - one try of a step - with what its agent did before failing kept in `slot`.
pub(crate) async fn kept<F: Future>(slot: &Slot, work: F) -> F::Output {
    SLOT.scope(slot.clone(), work).await
}

/// An agent failed after doing `record`; `None`: it ended well, and what an agent it used as a tool left is let go.
pub(crate) fn keep(record: Option<Json>) {
    let _ = SLOT.try_with(|slot| {
        if let Ok(mut held) = slot.0.lock() {
            *held = record;
        }
    });
}
