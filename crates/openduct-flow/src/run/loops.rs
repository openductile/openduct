// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a loop's steps give, item by item.

use openduct_expr::{Record, Value};

use super::Run;
use crate::model::{Kind, Step};

impl Run<'_> {
    /// Forgets what the steps inside a loop gave for the items before: each item's steps see only their own, and a
    /// step that does not run for this item (a branch not taken, a where that stopped first) gives nothing, not the
    /// last item's answer.
    pub(super) fn forget_inside(&mut self, steps: &[Step]) {
        for step in steps {
            self.steps.shift_remove(&step.name);
            match &step.kind {
                Kind::If { then, otherwise, .. } => {
                    self.forget_inside(then);
                    self.forget_inside(otherwise);
                }
                Kind::ForEach { steps, .. } => self.forget_inside(steps),
                Kind::Parallel(_) | Kind::Repeat(_) => {
                    for held in step.kind.held() {
                        self.forget_inside(held);
                    }
                }
                Kind::Switch { cases, otherwise } => {
                    for case in cases {
                        self.forget_inside(&case.steps);
                    }
                    self.forget_inside(otherwise);
                }
                _ => {}
            }
        }
    }

    /// What one item's steps gave, by name: the loop's result for the item.
    pub(super) fn of_item(&self, steps: &[Step]) -> Value {
        let of_item: Record = steps
            .iter()
            .filter_map(|s| self.steps.get(&s.name).map(|v| (s.name.clone(), v.clone())))
            .collect();
        Value::record(of_item)
    }
}
