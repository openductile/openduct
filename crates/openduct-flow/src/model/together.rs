// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps that go at the same time: a `parallel` step's named branches, and a `for_each` whose items go `at_once`.
//! What goes at once cannot wait for a person or a time (a run waits as a whole), and holds nothing more that goes at
//! once: a run has at most [`MAX_AT_ONCE`] steps going at the same time.

use serde_json::{Map, Value as Json};

use super::{Kind, Reader, Step};

/// The most branches a `parallel` step has, and the most items a `for_each` has going at once.
const MAX_AT_ONCE: usize = 10;

/// One of a `parallel` step's branches: its name, and its steps, run one after another.
#[derive(Debug, Clone)]
pub struct Branch {
    pub name: String,
    pub steps: Vec<Step>,
}

impl Reader {
    /// A `parallel` step's settings: `branches`, each a name and its steps.
    pub(super) fn parallel(&mut self, body: &Json, at: &str) -> Result<Kind, String> {
        let wanted = || format!("{at}.branches: 2 to {MAX_AT_ONCE} branches, each a name and its steps");
        let s = body
            .as_object()
            .ok_or_else(|| format!("{at}: a set of settings (branches)"))?;
        if let Some(other) = s.keys().find(|k| k.as_str() != "branches") {
            return Err(format!("{at}.{other}: not a setting of parallel (branches)"));
        }
        let Some(Json::Object(given)) = s.get("branches") else {
            return Err(wanted());
        };
        if !(2..=MAX_AT_ONCE).contains(&given.len()) {
            return Err(wanted());
        }
        let mut branches = Vec::with_capacity(given.len());
        for (name, steps) in given {
            let place = format!("{at}.branches.{name}");
            if !name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                || name.len() > 64
            {
                return Err(format!(
                    "{place}: a branch's name is letters, digits and '_', starting with a letter"
                ));
            }
            // A branch with no steps yet (one being built) gives an empty result.
            let steps = self.steps(Some(steps), &place)?;
            super::undo::none_inside(&steps, &place, "a parallel step's branches")?;
            goes_alone(&steps, &place)?;
            branches.push(Branch {
                name: name.clone(),
                steps,
            });
        }
        Ok(Kind::Parallel(branches))
    }
}

/// A `for_each`'s `at_once`: how many of its items go at the same time - 1, one after another, when not given.
pub(super) fn at_once(s: &Map<String, Json>, at: &str) -> Result<usize, String> {
    match s.get("at_once") {
        None | Some(Json::Null) => Ok(1),
        Some(n) => n
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (1..=MAX_AT_ONCE).contains(n))
            .ok_or_else(|| {
                format!("{at}.at_once: how many items go at once, a whole number, 1 to {MAX_AT_ONCE}")
            }),
    }
}

/// Refused, for steps that go at the same time as others (`at`): a step that waits - the run waits as a whole - and
/// more steps that go at once.
pub(super) fn goes_alone(steps: &[Step], at: &str) -> Result<(), String> {
    for step in steps {
        match &step.kind {
            Kind::Pause(_) => {
                return Err(format!(
                    "{at}: {} waits (a form, an approval, a time, a call) - steps that go at the same time as others \
                     cannot wait: put it before or after them",
                    step.name
                ));
            }
            Kind::Parallel(_) => {
                return Err(format!(
                    "{at}: {} is a parallel step - steps that go at the same time as others hold no more that do",
                    step.name
                ));
            }
            Kind::ForEach { at_once, .. } if *at_once > 1 => {
                return Err(format!(
                    "{at}: {}'s items go at once - steps that go at the same time as others hold no more that do",
                    step.name
                ));
            }
            _ => {}
        }
        for held in step.kind.held() {
            goes_alone(held, at)?;
        }
    }
    Ok(())
}

/// Refused, for a step whose steps go at the same time: trying it again as a whole, and going on when it fails -
/// each of its steps says so for itself.
pub(super) fn tried_as_one(fields: &Map<String, Json>, kind: &Kind, at: &str) -> Result<(), String> {
    if !matches!(kind, Kind::Parallel(_)) {
        return Ok(());
    }
    if fields.contains_key("retry") {
        return Err(format!(
            "{at}.retry: a parallel step is not tried again as a whole - give the steps in its branches retry"
        ));
    }
    if fields.contains_key("on_error") {
        return Err(format!(
            "{at}.on_error: a parallel step fails when a branch fails - give the steps in its branches on_error: \
             continue"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use crate::model::{Kind, Workflow};

    fn read(steps: &str) -> Result<Workflow, String> {
        Workflow::parse(&format!("name: w\ntrigger: manual\nsteps:\n{steps}"))
    }

    #[test]
    fn a_parallel_step_has_named_branches_each_with_its_steps() {
        let w = read(
            "  - name: both\n    parallel:\n      branches:\n        prices: [{ name: price, set: { a: \"1\" } }]\n        \
             stock: [{ name: stock, set: { b: \"2\" } }, { name: more, set: { c: \"3\" } }]\n",
        )
        .unwrap();
        let Some(Kind::Parallel(branches)) = w.steps.first().map(|s| &s.kind) else {
            panic!("a parallel step")
        };
        let names: Vec<_> = branches
            .iter()
            .map(|b| (b.name.as_str(), b.steps.len()))
            .collect();
        assert_eq!(names, [("prices", 1), ("stock", 2)]);
    }

    #[test]
    fn what_goes_at_once_is_refused_where_it_cannot_be_kept_to() {
        let refused = |steps: &str, says: &str| {
            let e = read(steps).unwrap_err();
            assert!(e.contains(says), "{e}");
        };
        refused(
            "  - name: both\n    parallel:\n      branches:\n        a: [{ name: x, set: { a: \"1\" } }]\n",
            "2 to 10 branches",
        );
        refused(
            "  - name: both\n    parallel:\n      branches:\n        a: [{ name: ok, approval: { title: Fine? } }]\n        \
             b: [{ name: y, set: { a: \"1\" } }]\n",
            "ok waits",
        );
        refused(
            "  - name: both\n    parallel:\n      branches:\n        a:\n          - name: inner\n            parallel:\n              \
             branches: { c: [{ name: x, set: { a: \"1\" } }], d: [{ name: y, set: { a: \"1\" } }] }\n        \
             b: [{ name: z, set: { a: \"1\" } }]\n",
            "inner is a parallel step",
        );
        refused(
            "  - name: both\n    retry: { attempts: 2 }\n    parallel:\n      branches:\n        \
             a: [{ name: x, set: { a: \"1\" } }]\n        b: [{ name: y, set: { a: \"1\" } }]\n",
            "both).retry: a parallel step is not tried again as a whole",
        );
        refused(
            "  - name: each\n    for_each: { items: value.list, at_once: 11, steps: [{ name: x, set: { a: \"1\" } }] }\n",
            "each).for_each.at_once: how many items go at once, a whole number, 1 to 10",
        );
        refused(
            "  - name: each\n    for_each:\n      items: value.list\n      at_once: 3\n      steps: [{ name: w, wait: { for: 2h } }]\n",
            "w waits",
        );
        refused(
            "  - name: both\n    parallel:\n      branches:\n        a: [{ name: x, set: { a: \"1\" } }]\n        \
             a b: [{ name: y, set: { a: \"1\" } }]\n",
            "a branch's name is letters",
        );
        // One at a time, a loop's items may wait, as before.
        assert!(
            read("  - name: each\n    for_each:\n      items: value.list\n      steps: [{ name: ok, approval: { title: Fine? } }]\n")
                .is_ok()
        );
    }
}
