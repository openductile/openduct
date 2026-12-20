// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A step's answer held against the shape kept of it ([`crate::shape_change`]), as the step ends and before any step
//! after it reads the answer: a field the workflow reads that went missing or changed kind is said in the step's
//! record, and stops the run there when that is what the workflow does about it.

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::{Flow, Run, RunRecord, StepRecord};
use crate::model::Step;
use crate::shape_change::{EVENT, Mode};

impl Run<'_> {
    /// `flow` as `step` left it - or, its answer having changed shape where a change stops the run, the run failed
    /// at this step. A step taken as it was from before a wait or a crash was compared when it ran.
    pub(super) async fn shape_checked(
        &mut self,
        step: &Step,
        flow: Result<Flow, (String, String)>,
    ) -> Result<Flow, (String, String)> {
        let (Ok(Flow::Next), Some(of), false) = (&flow, self.watch.of(&step.name), self.undoing) else {
            return flow;
        };
        let ran_now = self
            .records
            .iter()
            .rev()
            .find(|r| r.name == step.name)
            .is_some_and(|r| r.ended != 0 && r.error.is_none());
        let (true, Some(answer)) = (ran_now, self.steps.get(&step.name).cloned()) else {
            return flow;
        };
        let changed = self
            .shape
            .lock()
            .await
            .check(self.effects, self.workflow, &step.name, of, &answer)
            .await;
        let Some(changed) = changed else {
            return flow;
        };
        let says = changed.says();
        let stop = changed.mode == Mode::Stop;
        if let Some(record) = self.records.iter_mut().rev().find(|r| r.name == step.name) {
            record.shape_change = Some(changed.to_value());
            if stop {
                record.error = Some(says.clone());
            }
        }
        if stop {
            return Err((step.name.clone(), says));
        }
        flow
    }

    /// What started the run held against the shape kept of it, before its first step: what changed, and - where a
    /// change stops the run - why it failed.
    pub(super) async fn event_shape_checked(&mut self) -> (Option<Value>, Option<String>) {
        let Some(of) = self.watch.of(EVENT) else {
            return (None, None);
        };
        // A run going on from a wait or a crash was compared when it started.
        if self.segment.journal.front().is_some() {
            return (None, None);
        }
        let changed = self
            .shape
            .lock()
            .await
            .check(self.effects, self.workflow, EVENT, of, &self.event.value)
            .await;
        match changed {
            None => (None, None),
            Some(changed) => (
                Some(changed.to_value()),
                (changed.mode == Mode::Stop).then(|| changed.says()),
            ),
        }
    }
}

fn as_json(change: &Value) -> Json {
    serde_json::from_str(&change.to_json()).unwrap_or(Json::Null)
}

/// A step's `shape_change` in its JSON: what changed, in words and field by field.
pub(super) fn into_step(record: &StepRecord, step: &mut Json) {
    if let (Some(change), Some(fields)) = (&record.shape_change, step.as_object_mut()) {
        fields.insert("shape_change".to_owned(), as_json(change));
    }
}

impl RunRecord {
    /// Whether an answer it read, or what started it, had changed shape.
    #[must_use]
    pub fn changed(&self) -> bool {
        self.shape_change.is_some() || self.steps.iter().any(|s| s.shape_change.is_some())
    }

    /// `changed: true` in a run's JSON, with what changed in what started it. Nothing for a run that found
    /// everything as it was, so old readers see what they always saw.
    pub(super) fn shape_into(&self, out: &mut Json) {
        if let (true, Some(fields)) = (self.changed(), out.as_object_mut()) {
            fields.insert("changed".to_owned(), json!(true));
            if let Some(change) = &self.shape_change {
                fields.insert("shape_change".to_owned(), as_json(change));
            }
        }
    }
}
