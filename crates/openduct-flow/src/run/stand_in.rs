// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A step answered by a kept case, or by a recording, in place of running ([`crate::cases`]): its result is the
//! answer given for it by name, its record says so, and the steps after it go on as they would. A step the case
//! makes fail fails in the case's words, at once - no tries, no waiting - and the workflow's own handling of a
//! failed step (`on_error`, the run's end) takes over. Branches and loops are never stood in for: their steps are.

use openduct_expr::{Record, Value};
use serde_json::json;

use super::{Flow, Run};
use crate::cases::Stand;
use crate::model::{Kind, Step};

/// What a step's record says of an answer a case gave.
pub(crate) const GIVEN: &str = "the case's answer: this step was not run";

impl Run<'_> {
    /// The case's answer for `step` taken as its result, when the run's effects hold one.
    pub(super) async fn stood_in(
        &mut self,
        step: &Step,
        scope: &[(String, Value)],
    ) -> Result<Option<Flow>, (String, String)> {
        if matches!(
            step.kind,
            Kind::If { .. }
                | Kind::ForEach { .. }
                | Kind::Switch { .. }
                | Kind::Parallel(_)
                | Kind::Repeat(_)
        ) {
            return Ok(None);
        }
        let Some(stand) = self.effects.stand_in(&step.name) else {
            return Ok(None);
        };
        let mut note = Record::new();
        note.insert("note".to_owned(), Value::text(GIVEN));
        match stand {
            Stand::Gives(result) => {
                self.record(step, 1, 0, result.clone(), None);
                if let Some(last) = self.records.last_mut() {
                    last.test = Some(Value::record(note));
                }
                // An AI step that sorts: the steps of the category the answer names run, as after a real answer.
                if let Kind::Ai(ai) = &step.kind {
                    let given = serde_json::from_str(&result.to_json()).unwrap_or_default();
                    for route in ai.routes_given(&given) {
                        match self.steps_of(ai.steps_of(route), scope).await? {
                            Flow::Next => {}
                            other => return Ok(Some(other)),
                        }
                    }
                }
                Ok(Some(Flow::Next))
            }
            Stand::Fails(error, kind) => {
                // What its request came to, as the case says: a write that may have arrived may be sent twice
                // unless the step says that does no harm, as in a real run.
                let failure = kind.map(|delivery| crate::delivery::Failure {
                    delivery,
                    may_send_twice: delivery.may_have_arrived()
                        && super::tries::writes(step)
                        && !self.twice_is_fine(step),
                });
                let mut result = json!({ "error": error });
                if let Some(fields) = result.as_object_mut() {
                    fields.extend(crate::delivery::Failure::fields(failure));
                }
                self.record(step, 1, 0, Value::from_json(&result), Some(error.clone()));
                if let Some(last) = self.records.last_mut() {
                    last.test = Some(Value::record(note));
                    last.failure = failure;
                }
                if step.continue_on_error {
                    Ok(Some(Flow::Next))
                } else {
                    Err((step.name.clone(), error))
                }
            }
        }
    }
}
