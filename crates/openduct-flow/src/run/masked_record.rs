// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0
//! What a step's model calls masked, put in the step's record: counts only, never what was masked.

use super::{Run, Step};

impl Run<'_> {
    /// What a step's model calls masked, put in its record - the newest of its name made since `from`: counts only.
    pub(super) fn put_masked(&mut self, step: &Step, from: usize, tally: &crate::masking::Tally) {
        let masked = tally.counts();
        if masked.is_empty() {
            return;
        }
        let records = self.records.get_mut(from..).unwrap_or_default();
        if let Some(record) = records.iter_mut().rev().find(|r| r.name == step.name) {
            record.masked = masked;
        }
    }
}
