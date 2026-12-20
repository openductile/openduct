// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps that live in modules of their own ([`crate::extra_steps`]), run with what this run has.

use openduct_expr::{Env, Value};

use super::Run;
use crate::extra_steps::ExtraStep;

impl Run<'_> {
    /// Runs one of those steps: its result.
    pub(super) async fn extra(&self, step: &ExtraStep, env: &Env<'_>) -> Result<Value, String> {
        step.run(
            self.effects,
            &self.files,
            &self.event.details,
            (self.workflow, &self.at),
            env,
        )
        .await
    }
}
