// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Commands in the studio: what the installation's admin allows of them (`GET /api/commands`), for the builder's
//! choice of program.

use hyper::StatusCode;
use serde_json::json;

use crate::State;
use crate::api::signed_in;
use crate::http::{Answer, Call, json};

/// What is allowed: whether commands run, the programs' and shells' names, and the two switches.
pub(crate) async fn allowed(state: &State, call: &Call) -> Answer {
    if let Err(answer) = signed_in(state, call).await {
        return answer;
    }
    json(
        StatusCode::OK,
        &json!({
            "enabled": state.commands.enabled(),
            "programs": state.commands.programs(),
            "shells": state.commands.shells(),
            "ssh_trust_first_use": state.commands.ssh_trust_first_use,
            "tools_unapproved": state.commands.tools_unapproved,
        }),
    )
}
