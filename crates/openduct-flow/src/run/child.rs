// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `run_workflow` step: another workflow of the workspace run for a record, inside this run - its files shared, its
//! requests' keys made from this run's, its steps written to this run's journal (each in its place under the step),
//! so a run cut short takes what the other workflow had done when it runs again.
//!
//! Where this run may stop to wait, a step of that workflow that waits - a form, an approval, a call, a time, an
//! agent's tool a person approves first - stops this run too, at the step that ran it: the wait is this run's, listed
//! and answered as its own, at the step's address; what that workflow had done is kept with this run's steps. The
//! answer is handed down to the step that waited, and both go on from there. A workflow run by one run by another
//! waits the same way, as deep as workflows run one inside another.

use std::sync::Arc;

use openduct_expr::{Env, Record, Value};
use serde_json::{Value as Json, json};

use super::{Done, Event, MAX_DEPTH, Outcome, Run, depth_of, pause, replay, run_with};
use crate::model::Workflow;
use crate::waits::Waiting;

/// What the step that runs another workflow hands it as it begins.
#[derive(Debug)]
pub(super) struct Handed {
    /// The step's name: the workflow it runs - not one an agent runs as a tool - may wait.
    pub(super) step: String,
    /// What that workflow had done before, taken by the step's first try.
    pub(super) journal: Option<replay::Journal>,
    /// The answer to what it waited for, taken by the step's first try.
    pub(super) answer: Option<pause::Answer>,
}

impl pause::Answer {
    /// The answer as the workflow a step ran takes it: for the step inside it that waited.
    fn inward(self) -> Option<Self> {
        let mut within = self.within.into_iter();
        let step = within.next()?;
        Some(Self {
            step,
            within: within.collect(),
            ..self
        })
    }
}

impl Run<'_> {
    /// Runs the workflow `workflow` (for the step called `name`), given `input` or this run's value: its outcome,
    /// the result of its last step and every step's result - or, when it stops to wait, this run's wait.
    pub(super) async fn child(
        &self,
        name: &str,
        workflow: &str,
        (input, once): (Option<&openduct_expr::Compiled>, Option<&crate::contract::Once>),
        env: &Env<'_>,
    ) -> Result<Done, String> {
        let depth = depth_of(&self.event.details);
        if depth >= MAX_DEPTH {
            return Err(format!(
                "workflows run one inside another at most {MAX_DEPTH} deep"
            ));
        }
        let definition = self.effects.workflow(workflow).await?;
        let json: Json = serde_json::from_str(&definition.to_json()).map_err(|e| e.to_string())?;
        // Named by its name (a folder of files, in a test): the workflow keeps the id its own name gives.
        let id = workflow.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        let inner =
            Workflow::from_json(&json, id.then_some(workflow)).map_err(|e| format!("{workflow}: {e}"))?;
        let value = match input {
            Some(expr) => expr.evaluate(env).map_err(|e| format!("input: {e}"))?,
            None => self.event.value.clone(),
        };
        // Its contract: the input checked before anything runs, naming the caller; and a key's first answer.
        let given: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
        if let Some(contract) = &inner.contract
            && let Err(problems) = contract.check_input(&given)
        {
            return Err(format!(
                "{} does not take this input - {} (called by {} at {name})",
                inner.name,
                problems.join("; "),
                self.name
            ));
        }
        let keyed = match once {
            None => None,
            Some(once) => {
                match crate::contract::once::first_answer(self.effects, &inner.id, once, env, &given).await? {
                    (_, Some(answer)) => return Ok(Done::Value(answer)),
                    (keyed, None) => Some(keyed),
                }
            }
        };
        let event = Event {
            value,
            details: Value::from_json(&json!({ "trigger": "workflow", "depth": depth + 1 })),
        };
        // Run by the step itself, not as an agent's tool: what it had done before, and the answer it waited for.
        let (journal, answer, own) = match self.child_kept.lock() {
            Ok(mut slot) => match slot.as_mut() {
                Some(handed) if handed.step == name => (
                    handed.journal.take().unwrap_or_default(),
                    handed.answer.take().and_then(pause::Answer::inward),
                    true,
                ),
                _ => (replay::Journal::default(), None, false),
            },
            Err(_) => (replay::Journal::default(), None, false),
        };
        let mut segment = self
            .segment
            .inside(own.then_some(name), &inner, self.effects, journal, answer);
        segment.place = replay::place_in(&self.place, name, "run");
        // An agent's tool: the agent's step is what a run cut short goes on from - whole, or run again whole - so what
        // the workflow does is not written to the run's journal, where it would come before the agent's own record and
        // set aside every step from the agent's on. Its requests' keys are made as before.
        if !own {
            segment.progress = None;
        }
        let mut record = Box::pin(run_with(
            &inner,
            &event,
            self.effects,
            segment,
            Arc::clone(&self.files),
        ))
        .await; // files
        if let Outcome::Failed { at, error } = &record.outcome {
            return Err(format!("{} failed at {at}: {error}", inner.name));
        }
        // It waits: this run waits with it, at this step.
        if let Outcome::Waiting { waiting, .. } = &record.outcome {
            let within = std::iter::once(waiting.step.clone())
                .chain(waiting.within.iter().cloned())
                .collect();
            let waiting = Waiting {
                step: name.to_owned(),
                within,
                ..(**waiting).clone()
            };
            if let Ok(mut held) = self.child_paused.lock() {
                *held = std::mem::take(&mut record.steps);
            }
            return Ok(Done::Pause(Box::new(waiting)));
        }
        let mut steps = Record::new();
        for s in &record.steps {
            steps.insert(s.name.clone(), s.result.clone());
        }
        let mut out = Record::new();
        out.insert(
            "status".to_owned(),
            Value::text(if matches!(record.outcome, Outcome::Skipped { .. }) {
                "skipped"
            } else {
                "done"
            }),
        );
        out.insert(
            "result".to_owned(),
            record.steps.last().map_or(Value::Null, |s| s.result.clone()),
        );
        out.insert("steps".to_owned(), Value::record(steps));
        // A workflow with a contract gives its answer as a webhook or an assistant gets it (its respond step's body, or
        // its last step's result), and says which it is and which version answered: the rules at the time.
        if inner.contract.is_some() {
            let answer = crate::contract::answer_of(&record.steps);
            out.insert("answer".to_owned(), Value::from_json(&answer));
            out.insert(
                "workflow".to_owned(),
                Value::from_json(&json!({ "id": inner.id, "name": inner.name })),
            );
            out.insert(
                "version".to_owned(),
                self.effects
                    .workflow_version(workflow)
                    .await
                    .unwrap_or(Value::Null),
            );
        }
        let answer = Value::record(out);
        if let Some(keyed) = keyed {
            crate::contract::once::keep_answer(self.effects, keyed, &answer).await;
        }
        Ok(Done::Value(answer))
    }

    /// After the step that runs another workflow: its hand-over put away and - when this run waits with that
    /// workflow - what that workflow did before it stopped put with this run's steps, under the step.
    pub(super) fn held_by_child(&mut self, waits: bool) {
        if let Ok(slot) = self.child_kept.get_mut() {
            *slot = None;
        }
        let held = self
            .child_paused
            .get_mut()
            .map(std::mem::take)
            .unwrap_or_default();
        if !waits {
            return;
        }
        let offset = self.records.len();
        for mut record in held {
            // traces: under the steps it was under, in this run's list.
            record.parent = record.parent.map(|p| p.saturating_add(offset));
            self.records.push(record);
        }
    }
}
