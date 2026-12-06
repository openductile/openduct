// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps that each live in a module of their own, run through one place: a message said in the chat during a run
//! ([`crate::chat::during`]), the studio's own API ([`crate::own_api`]).

use openduct_expr::{Env, Value};

use crate::run::Effects;
use crate::template::Template;

/// One of these steps.
#[derive(Debug, Clone)]
pub enum ExtraStep {
    /// A message to the person in the chat the run came from (`chat_message: {say}`).
    ChatSay(Template),
    /// The studio's own API: workflows, runs, metrics; a run started, a workflow turned on or off (`openduct`).
    OwnApi(Box<crate::own_api::OwnApi>),
}

impl ExtraStep {
    /// What a run's record calls it.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::ChatSay(_) => "chat_message",
            Self::OwnApi(_) => "openduct",
        }
    }

    /// Whether it reaches something outside the workflow that can fail for a moment.
    pub fn reaches_outside(&self) -> bool {
        match self {
            Self::ChatSay(_) => false,
            Self::OwnApi(_) => true,
        }
    }
}

impl ExtraStep {
    /// Runs the step: its result.
    pub(crate) async fn run(
        &self,
        effects: &dyn Effects,
        _files: &crate::files::RunFiles,
        details: &Value,
        env: &Env<'_>,
    ) -> Result<Value, String> {
        match self {
            Self::ChatSay(text) => {
                let said = text.render(env).map_err(|e| format!("say: {e}"))?;
                let said = crate::chat::cut(said.trim(), crate::chat::during::MAX_SAID);
                Ok(Value::from_json(&crate::chat::during::say(details, &said)))
            }
            Self::OwnApi(step) => crate::own_api::run(effects, step, env).await,
        }
    }
}
