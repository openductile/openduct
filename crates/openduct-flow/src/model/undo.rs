// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What undoes a step: its `undo`, a step or a list of them, run when a later step makes the run fail. Each step that
//! had ended and has one is undone in turn, the last first ([`crate::run`]'s undo).

use serde_json::Value as Json;

use super::{Kind, Reader, Step};

/// The most steps that undo one step.
const MAX_UNDO: usize = 5;

impl Reader {
    /// A step's `undo`: none, or 1 to [`MAX_UNDO`] plain steps, run one after another.
    pub(super) fn undo(&mut self, given: Option<&Json>, at: &str) -> Result<Vec<Step>, String> {
        let wanted = || format!("{at}: a step, or a list of 1 to {MAX_UNDO} steps, that undoes this one");
        let steps = match given {
            None | Some(Json::Null) => return Ok(Vec::new()),
            Some(one @ Json::Object(_)) => vec![self.step(one, &format!("{at}[0]"))?],
            Some(list @ Json::Array(items)) if (1..=MAX_UNDO).contains(&items.len()) => {
                self.steps(Some(list), at)?
            }
            Some(_) => return Err(wanted()),
        };
        for step in &steps {
            if matches!(step.kind, Kind::Pause(_)) {
                return Err(format!(
                    "{at}: {} waits (a form, an approval, a call, a time) - an undo does not wait: it runs as the \
                     run fails",
                    step.name
                ));
            }
            if !step.kind.held().is_empty() {
                return Err(format!(
                    "{at}: {} holds steps of its own - an undo's steps are plain steps, run one after another",
                    step.name
                ));
            }
            if !step.undo.is_empty() {
                return Err(format!(
                    "{at}: {} has an undo of its own - nothing undoes an undo",
                    step.name
                ));
            }
        }
        Ok(steps)
    }
}

/// Refused, for the steps a loop, a repeat or a parallel step holds (`at`): an `undo` of their own - what ran there
/// ran many times, or at the same time as others; the step that holds them may have one.
pub(super) fn none_inside(steps: &[Step], at: &str, holder: &str) -> Result<(), String> {
    for step in steps {
        if !step.undo.is_empty() {
            return Err(format!(
                "{at}: {} has an undo - a step in {holder} is not undone by itself: give the undo to the step that \
                 holds it",
                step.name
            ));
        }
        for held in step.kind.held() {
            none_inside(held, at, holder)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use crate::model::Workflow;

    fn read(steps: &str) -> Result<Workflow, String> {
        Workflow::parse(&format!("name: w\ntrigger: manual\nsteps:\n{steps}"))
    }

    #[test]
    fn a_step_names_what_undoes_it() {
        let w = read(
            "  - name: pay\n    http: { method: POST, url: 'https://x/pay' }\n    undo:\n      name: refund\n      \
             http: { method: POST, url: 'https://x/refund' }\n  - name: two\n    set: { a: '1' }\n    undo:\n      \
             - { name: one_back, set: { a: '0' } }\n      - { name: two_back, set: { a: '0' } }\n",
        )
        .unwrap();
        let undo: Vec<Vec<&str>> = w
            .steps
            .iter()
            .map(|s| s.undo.iter().map(|u| u.name.as_str()).collect())
            .collect();
        assert_eq!(undo, [vec!["refund"], vec!["one_back", "two_back"]]);
    }

    #[test]
    fn an_undo_that_cannot_be_kept_to_is_refused_where_it_is_written() {
        let says = |steps: &str, wanted: &str| {
            let e = read(steps).unwrap_err();
            assert!(e.contains(wanted), "{e}");
        };
        says(
            "  - name: a\n    set: { a: '1' }\n    undo: { name: ask, approval: { title: Ok? } }\n",
            "(a).undo: ask waits",
        );
        says(
            "  - name: a\n    set: { a: '1' }\n    undo: { name: b, if: { when: 'true', then: [] } }\n",
            "(a).undo: b holds steps of its own",
        );
        says(
            "  - name: a\n    set: { a: '1' }\n    undo: []\n",
            "(a).undo: a step, or a list of 1 to 5 steps",
        );
        says(
            "  - name: a\n    set: { a: '1' }\n    undo: { name: a, set: { a: '0' } }\n",
            "another step has this name",
        );
        says(
            "  - name: each\n    for_each:\n      items: value.items\n      steps:\n        - name: a\n          \
             set: { a: '1' }\n          undo: { name: b, set: { a: '0' } }\n",
            "(each).for_each.steps: a has an undo - a step in a loop is not undone by itself",
        );
        says(
            "  - name: both\n    parallel:\n      branches:\n        x:\n          - name: a\n            \
             set: { a: '1' }\n            undo: { name: b, set: { a: '0' } }\n        y: []\n",
            "a step in a parallel step's branches is not undone by itself",
        );
    }
}
