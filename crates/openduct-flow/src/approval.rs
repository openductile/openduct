// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A person's yes before an agent's call runs: some tools act where a mistake cannot be taken back, so each of their
//! calls is shown to a person first - what would run, and where - and runs only when approved. A refusal, or no
//! answer in time, goes back to the model as the call's result. The people are asked through the studio
//! ([`Approver`]); a run with nobody to ask (a test run, a preview) does not run such a call.

use std::time::Duration;

/// How long a person has to approve an agent's call.
pub const APPROVAL_TIME: Duration = Duration::from_secs(900);

/// What a person is asked before an agent's call runs.
#[derive(Debug, Clone)]
pub struct Ask {
    pub workflow: String,
    /// The tool the agent called.
    pub tool: String,
    /// The kind of step the tool runs.
    pub kind: String,
    /// What would run, as a person reads it.
    pub what: String,
    /// Where: `this machine`, a server's host, a page's address.
    pub place: String,
}

/// Where the people who approve are asked: the studio's.
pub trait Approver: Send + Sync + std::fmt::Debug {
    /// Asks; answers true (approved) or false (refused), or fails when nobody can be asked.
    fn ask<'a>(&'a self, ask: Ask) -> crate::agent::Pending<'a>;
}
