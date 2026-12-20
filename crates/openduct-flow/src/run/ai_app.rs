// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An `ai` or `embed` step in a run (and the model steps that are not a conversation, [`crate::ai_make`]; a video's,
//! [`super::video`]) (see [`crate::ai`]): its fields worked out, the run's files it names given to the
//! model ([`crate::ai_media`]), its request sent - streamed when a chat shows it as it is written - and asked again
//! without a setting the model refused. When the model fails for its own reasons, the step's fallback models are
//! asked in turn ([`crate::ai_fallback`]).

use std::collections::BTreeMap;

use openduct_expr::{Env, Value};

use super::{Done, Run, millis, tree};
use crate::ai_media::Given;
use crate::apps::Credential;
use crate::model::{App, Step};

type Fields = BTreeMap<String, Value>;

impl Run<'_> {
    pub(super) async fn app_step(&self, step: &Step, app: &App, env: &Env<'_>) -> Result<Done, String> {
        let credential = self.effects.credential(&app.credential)?;
        let spec = crate::apps::app(app.app).ok_or("no such app")?;
        if credential.kind != "test" && !spec.credentials.contains(&credential.kind.as_str()) {
            return Err(format!(
                "{} is a {} credential: {} takes {}",
                app.credential,
                credential.kind,
                app.app,
                spec.credentials.join(" or ")
            ));
        }
        let mut fields = Fields::new();
        for (name, value) in &app.fields {
            fields.insert(
                name.clone(),
                tree(value, env).map_err(|e| format!("{name}: {e}"))?,
            );
        }
        // make_video: asked for, then waited on - between its checks, a workflow's own run waits on the log.
        if app.app == "make_video" {
            return self.make_video(step, &credential, &fields).await;
        }
        // transcribe, make_image and speak: not a conversation, each its own request
        if crate::ai_make::KINDS.contains(&app.app) {
            let made = crate::ai_make::run(app.app, self.effects, &self.files, &credential, &fields).await?;
            return Ok(Done::Value(made));
        }
        // The files the model is given beside the prompt, read once for every request below.
        let given = match fields.remove("files") {
            Some(named) => crate::ai_media::read(self.effects, &self.files, &named).await?,
            None => Vec::new(),
        };
        let fallbacks = match fields.remove("fallback") {
            Some(named) => crate::ai_fallback::of_value(&named)?,
            None => Vec::new(),
        };
        let asked = std::time::Instant::now();
        let mut because = String::new();
        let mut at: usize = 0;
        let (credential, fields, answer, ignored) = loop {
            let (credential, mut these) = match at.checked_sub(1).and_then(|f| fallbacks.get(f)) {
                Some(fallback) => (
                    crate::ai_fallback::credential(self.effects, fallback)?,
                    crate::ai_fallback::fields_for(&fields, fallback),
                ),
                None => (credential.clone(), fields.clone()),
            };
            let outcome = self.ask(step, app, &credential, &mut these, &given).await;
            let reason = match &outcome {
                Ok((answer, _)) => {
                    crate::ai_fallback::reason(&serde_json::from_str(&answer.to_json()).unwrap_or_default())
                }
                Err(e) => Some(format!("it could not be reached: {e}")),
            };
            match reason {
                Some(reason) if at < fallbacks.len() => {
                    because = reason;
                    at += 1;
                }
                _ => {
                    let (answer, ignored) = outcome?;
                    break (credential, these, answer, ignored);
                }
            }
        };
        let ms = millis(asked.elapsed());
        let mut result = crate::apps::answer(app.app, &credential, &fields, answer, ms)?;
        if let Value::Record(record) = &mut result {
            let record = std::sync::Arc::make_mut(record);
            if let Some(Value::Record(metrics)) = record.get_mut("metrics") {
                let metrics = std::sync::Arc::make_mut(metrics);
                if !ignored.is_empty() {
                    let names = ignored.iter().map(|s| Value::text(*s)).collect();
                    metrics.insert("ignored_settings".to_owned(), Value::list(names));
                }
                if let Some(fallback) = at.checked_sub(1).and_then(|f| fallbacks.get(f)) {
                    let said = crate::ai_fallback::record(fallback, &because);
                    metrics.insert("fallback".to_owned(), Value::from_json(&said));
                }
            }
            if !given.is_empty() {
                record.insert(
                    "files".to_owned(),
                    Value::from_json(&crate::ai_media::described(&given)),
                );
            }
        }
        Ok(Done::Value(result))
    }

    /// One model asked: the answer, streamed when a chat shows this step as it is written, and asked again without a
    /// setting the model refused. The answer, and the settings left out.
    async fn ask(
        &self,
        step: &Step,
        app: &App,
        credential: &Credential,
        fields: &mut Fields,
        given: &[Given],
    ) -> Result<(Value, Vec<&'static str>), String> {
        let request = async |fields: &Fields| {
            let mut request = crate::apps::request(app.app, credential, fields)?;
            crate::ai_media::attach(&mut request, credential, given).await?;
            Ok::<_, String>(request)
        };
        // chat trigger: the step a chat shows as it is made asks for its answer as events
        let mut answer = match crate::chat::streams(&self.event.details, &step.name, app.app) {
            Some(reply) => {
                crate::chat::ask_streaming(self.effects, request(fields).await?, credential, &reply).await?
            }
            // Personal data and secrets masked on the way, and put back in the answer (a streamed one too).
            None => crate::masking::send(self.effects, request(fields).await?).await?,
        };
        // A model that refuses an optional sampling setting, or the way thinking is said, is asked again with it put
        // right: once for each.
        let mut ignored = Vec::new();
        for _ in 0..crate::ai::REFUSALS {
            if app.app != "ai" {
                break;
            }
            let more = crate::ai::refused(&answer, fields, &ignored);
            if more.is_empty() {
                break;
            }
            ignored.extend(more);
            answer = crate::masking::send(self.effects, request(fields).await?).await?;
        }
        Ok((answer, ignored))
    }
}
