// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The effects of a workspace's runs, by who they act as: no one (the workspace's credentials and those shared with
//! it), or a person (their personal credentials and those shared with them too - credential sharing).

use std::sync::Arc;

use crate::State;

impl State {
    /// The effects of a workspace's runs: its own credentials and files, and nothing of any other workspace.
    pub(crate) fn effects_for(&self, workspace: &str) -> Result<Arc<dyn openduct_flow::Effects>, String> {
        self.effects_made(workspace, true, None)
    }

    /// A workspace's effects, with its send guard or (`guarded` false: the studio's own alerts to its people) without.
    pub(crate) fn effects_of(
        &self,
        workspace: &str,
        guarded: bool,
    ) -> Result<Arc<dyn openduct_flow::Effects>, String> {
        self.effects_made(workspace, guarded, None)
    }

    /// The effects of a workspace's runs acting as person `by`, who may use their personal credentials and those
    /// shared with them (credential sharing); `None` uses no one's.
    pub(crate) fn effects_as(
        &self,
        workspace: &str,
        by: Option<&str>,
    ) -> Result<Arc<dyn openduct_flow::Effects>, String> {
        self.effects_made(workspace, true, by)
    }
}
