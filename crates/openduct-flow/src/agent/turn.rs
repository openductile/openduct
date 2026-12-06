// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One turn's request, sent: the conversation and the tools put in the model's request ([`super::wire`]), the run's
//! files given with the run's input ([`crate::ai_media`]), streamed to a chat when it shows the agent as it writes,
//! asked again without a setting the model refused - and, when the model fails for its own reasons, asked of the
//! next model the step names as its fallback, which answers the turns after it too.

use std::time::Duration;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::ai_media::Given;
use crate::apps::Credential;
use crate::run::Effects;

use super::{ToolSpec, wire};

/// A model the agent may ask: the step's own, or one of its fallbacks.
#[derive(Debug, Clone)]
pub(crate) struct Model {
    /// The credential's name, as the step gives it.
    pub(crate) name: String,
    pub(crate) credential: Credential,
    /// The model the step names; empty: the credential's.
    pub(crate) model: String,
}

/// What every turn's request shares, and what changes from turn to turn: the model asked, the settings it refused.
pub(crate) struct Asker<'a> {
    pub(crate) models: Vec<Model>,
    pub(crate) current: usize,
    pub(crate) temperature: Option<f64>,
    thinking: Option<String>,
    pub(crate) max_tokens: u64,
    pub(crate) json: bool,
    pub(crate) given: &'a [Given],
    /// The chat's reply this agent's answer is streamed to.
    pub(crate) stream: Option<&'a str>,
    /// Each time a fallback took over: from which model, to which, and why.
    pub(crate) fell_back: Vec<Json>,
    /// What `model` answers with no models at all - which `new` is never given.
    none: Model,
}

impl<'a> Asker<'a> {
    pub(crate) fn new(models: Vec<Model>, temperature: Option<f64>, max_tokens: u64, json: bool) -> Self {
        Self {
            models,
            current: 0,
            temperature,
            thinking: None,
            max_tokens,
            json,
            given: &[],
            stream: None,
            fell_back: Vec::new(),
            none: Model {
                name: String::new(),
                credential: Credential {
                    kind: "test".to_owned(),
                    fields: std::collections::BTreeMap::new(),
                },
                model: String::new(),
            },
        }
    }

    /// The model asked now.
    pub(crate) fn model(&self) -> &Model {
        // `current` never passes the last model (see `ask`), and there is always a first.
        match self.models.get(self.current).or_else(|| self.models.first()) {
            Some(model) => model,
            None => &self.none,
        }
    }

    /// One turn: the model's answer (`{status, headers, body}`, or a test run's `{test, request}`). A model that
    /// fails for its own reasons - no answer, a refusal of the request or a busy service - hands the turn to the
    /// next fallback; a fallback, once it answers, keeps the turns after.
    pub(crate) async fn ask(
        &mut self,
        effects: &dyn Effects,
        conversation: &[Json],
        tools: &[ToolSpec],
        answer_now: bool,
        left: Duration,
    ) -> Result<Json, String> {
        loop {
            let outcome = self.ask_one(effects, conversation, tools, answer_now, left).await;
            let because = match &outcome {
                Ok(answer) => crate::ai_fallback::reason(answer),
                Err(e) => Some(format!("it could not be reached: {e}")),
            };
            match because {
                Some(because) if self.current + 1 < self.models.len() => {
                    let from = self.model();
                    let from = json!({ "credential": from.name, "model": from.model });
                    self.current += 1;
                    let to = self.model();
                    self.fell_back.push(json!({
                        "from": from, "to": { "credential": to.name, "model": to.model }, "because": because,
                    }));
                    // What the first model refused is not the next one's to refuse.
                    self.thinking = None;
                }
                _ => return outcome,
            }
        }
    }

    async fn ask_one(
        &mut self,
        effects: &dyn Effects,
        conversation: &[Json],
        tools: &[ToolSpec],
        answer_now: bool,
        left: Duration,
    ) -> Result<Json, String> {
        let mut temperature = self.temperature;
        let mut answer = self
            .send(effects, conversation, tools, answer_now, left, temperature)
            .await?;
        // A model that refuses an optional setting is asked again without it, as the ai step does; one that wants
        // "no thinking" said another way is asked again its way, and that way is kept for the turns that follow.
        let no_temperature =
            crate::ai::refused_settings(&answer).contains(&"temperature") && temperature.is_some();
        let other_thinking = crate::ai::refused_thinking(&answer);
        if no_temperature || other_thinking.is_some() {
            if no_temperature {
                temperature = None;
                if self.current == 0 {
                    self.temperature = None;
                }
            }
            if other_thinking.is_some() {
                self.thinking = other_thinking;
            }
            answer = self
                .send(effects, conversation, tools, answer_now, left, temperature)
                .await?;
        }
        Ok(serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null))
    }

    async fn send(
        &self,
        effects: &dyn Effects,
        conversation: &[Json],
        tools: &[ToolSpec],
        answer_now: bool,
        left: Duration,
        temperature: Option<f64>,
    ) -> Result<Value, String> {
        let model = self.model();
        let mut request = wire::request(&wire::Asked {
            credential: &model.credential,
            model: &model.model,
            max_tokens: self.max_tokens,
            temperature,
            thinking: self.thinking.as_deref(),
            conversation,
            tools,
            answer_now,
            json: self.json,
            timeout: left,
        })?;
        crate::ai_media::fill_marked(&mut request, &model.credential, self.given).await?;
        match self.stream {
            Some(reply) => crate::chat::ask_streaming(effects, request, &model.credential, reply).await,
            // Personal data and secrets masked on the way - what its tools gave back among them - and put back in
            // the answer and the arguments of the tools it calls.
            None => crate::masking::send(effects, request).await,
        }
    }
}
