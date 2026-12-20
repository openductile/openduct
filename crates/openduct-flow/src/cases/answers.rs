// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a case's steps give in place of running: an answer the case holds for a step by its name, or a failure in
//! the case's words. A step with neither runs as any test run's step does, on its own stand-in.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Mutex;

use openduct_expr::Value;
use serde_json::Value as Json;

/// What stands in for a step.
#[derive(Debug, Clone)]
pub enum Stand {
    /// The step's result.
    Gives(Value),
    /// The step fails, in these words - its request not sent, answered, or one that may have arrived, when said.
    Fails(String, Option<crate::delivery::Delivery>),
}

/// How a step's stand-ins are given.
#[derive(Debug)]
enum Given {
    /// The same each time the step runs (in a loop too).
    Always(Stand),
    /// One for each time the step runs, in order: a recording's.
    InOrder(Mutex<VecDeque<Stand>>),
}

/// The stand-ins of one run, by step name.
#[derive(Debug, Default)]
pub struct Answers {
    by_step: BTreeMap<String, Given>,
    /// The model's recorded turns, by the agent step they are for.
    turns: BTreeMap<String, std::sync::Arc<Vec<crate::agent::recorded::Turn>>>,
    /// The records intake steps keep while the case plays a conversation, and the recorded answers they have used.
    held: crate::intake::Held,
}

impl Answers {
    /// A case's: each answer the same every time its step runs.
    pub fn of_case(case: &super::Case) -> Self {
        let mut answers = Self::default();
        for (step, value) in &case.answers {
            answers.always(step, Stand::Gives(Value::from_json(value)));
        }
        for (step, why) in &case.fails {
            let kind = case.fails_as.get(step).copied();
            answers.always(step, Stand::Fails(why.clone(), kind));
        }
        // What a kept run recorded for a step, each time it ran, in order.
        for (step, results) in &case.recorded {
            answers.in_order(step, results.clone());
        }
        for (step, turns) in &case.turns {
            answers
                .turns
                .insert(step.clone(), std::sync::Arc::new(turns.clone()));
        }
        answers
    }

    /// `step` gives `stand` every time it runs.
    pub fn always(&mut self, step: &str, stand: Stand) {
        self.by_step.insert(step.to_owned(), Given::Always(stand));
    }

    /// `step` gives `stands` one after another: a recorded run's results and failures, as it gave them.
    pub fn stands_in_order(&mut self, step: &str, stands: Vec<Stand>) {
        self.by_step
            .insert(step.to_owned(), Given::InOrder(Mutex::new(stands.into())));
    }

    /// `step` runs as it would: no answer stands in for it.
    pub fn forget(&mut self, step: &str) {
        self.by_step.remove(step);
        self.turns.remove(step);
    }

    /// Where the case's intake steps hold their records, from one message of a conversation to the next.
    pub fn held(&self) -> &crate::intake::Held {
        &self.held
    }

    /// The model's recorded turns for the agent step `step`.
    pub fn turns(&self, step: &str) -> Option<std::sync::Arc<Vec<crate::agent::recorded::Turn>>> {
        self.turns.get(step).cloned()
    }

    /// `step` gives `results` one after another, as a recorded run's step did each time it ran.
    pub fn in_order(&mut self, step: &str, results: Vec<Json>) {
        let queue = results
            .iter()
            .map(|r| Stand::Gives(Value::from_json(r)))
            .collect();
        self.by_step
            .insert(step.to_owned(), Given::InOrder(Mutex::new(queue)));
    }

    /// What stands in for `step` now; none when the step runs as it would.
    pub fn stand_in(&self, step: &str) -> Option<Stand> {
        match self.by_step.get(step)? {
            Given::Always(stand) => Some(stand.clone()),
            Given::InOrder(queue) => Some(
                queue
                    .lock()
                    .ok()
                    .and_then(|mut q| q.pop_front())
                    .unwrap_or_else(|| {
                        Stand::Fails(
                            format!(
                                "the recording has no more answers for the step {step}: it ran more often than when it was recorded"
                            ),
                            None,
                        )
                    }),
            ),
        }
    }
}
