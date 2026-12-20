// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `rounds` step: rounds of changes in one run - make the thing, ask a person about it, and again with what they
//! said, until they approve (or answer with nothing to change), at most `max` rounds. Its steps hold the approval each
//! round asks: each round's is a wait of its own, at an address of its own, so an earlier round's buttons were
//! answered already and say so. A round's steps read `round` (1, 2, ...) and `rounds.last`: the answer the round
//! before got - its `comment` the change asked for - null in the first. It runs as a `repeat` does
//! ([`super::Repeat`]), each round in its own place in the run, so a run that waited, or was cut short, takes the
//! rounds that had ended from its journal.

use std::time::Duration;

use serde_json::Value as Json;

use super::{Kind, Reader, Repeat, Step};
use crate::waits::PauseOn;

/// The most rounds.
const MAX_ROUNDS: u32 = 20;
/// The rounds when it does not say.
const ROUNDS: u32 = 5;

impl Reader {
    pub(super) fn rounds(&mut self, body: &Json, at: &str) -> Result<Kind, String> {
        const SETTINGS: &[&str] = &["steps", "until", "max"];
        let s = body
            .as_object()
            .ok_or_else(|| format!("{at}: a set of settings ({})", SETTINGS.join(", ")))?;
        if let Some(other) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}.{other}: not a setting of rounds ({})",
                SETTINGS.join(", ")
            ));
        }
        let steps = self.steps(s.get("steps"), &format!("{at}.steps"))?;
        let ask = asked_in(&steps).ok_or_else(|| {
            format!(
                "{at}.steps: the steps of a round - make the thing, then an approval that asks a person about it \
                 (one of the round's own steps, not inside an if)"
            )
        })?;
        super::undo::none_inside(&steps, &format!("{at}.steps"), "rounds")?;
        let until = match s.get("until") {
            None | Some(Json::Null) => None,
            Some(given) => Some(self.expression(given, &format!("{at}.until"))?),
        };
        let max = match s.get("max") {
            None | Some(Json::Null) => ROUNDS,
            Some(n) => n
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=MAX_ROUNDS).contains(n))
                .ok_or_else(|| format!("{at}.max: a whole number of rounds, 1 to {MAX_ROUNDS}"))?,
        };
        Ok(Kind::Repeat(Box::new(Repeat {
            steps,
            until,
            max,
            wait: Duration::ZERO,
            within: None,
            rounds: Some(ask),
        })))
    }
}

/// The approval a round asks: the last of its own steps that is one.
fn asked_in(steps: &[Step]) -> Option<String> {
    steps
        .iter()
        .rev()
        .find(|s| matches!(&s.kind, Kind::Pause(p) if matches!(&p.on, PauseOn::Form(f) if f.is_approval())))
        .map(|s| s.name.clone())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use crate::model::{Kind, Workflow};

    fn read(rounds: &str) -> Result<Workflow, String> {
        Workflow::parse(&format!(
            "name: w\ntrigger: manual\nsteps:\n  - name: draft\n    rounds:\n{rounds}"
        ))
    }

    const ROUND: &str = "      steps:\n        - name: make\n          set: { text: \"{{ rounds.last.comment }}\" }\n        \
                         - name: ok\n          approval: { title: Good?, comment: true }\n";

    #[test]
    fn rounds_ask_their_approval_until_it_is_not_asked_for_a_change() {
        let w = read(ROUND).unwrap();
        let Some(Kind::Repeat(r)) = w.steps.first().map(|s| &s.kind) else {
            panic!("rounds are a repeat")
        };
        assert_eq!(
            (r.rounds.as_deref(), r.max, r.until.is_none()),
            (Some("ok"), 5, true)
        );
        let w = read(&format!(
            "{ROUND}      max: 3\n      until: \"{{{{ steps.ok.approved }}}}\"\n"
        ))
        .unwrap();
        let Some(Kind::Repeat(r)) = w.steps.first().map(|s| &s.kind) else {
            panic!("rounds are a repeat")
        };
        assert_eq!((r.max, r.until.is_some()), (3, true));
        // The approval inside is a step that waits: its run has an address for it.
        assert_eq!(crate::waits::steps_that_wait(&w), ["ok"]);
    }

    #[test]
    fn rounds_without_an_approval_or_with_what_they_cannot_do_are_refused() {
        let says = |rounds: &str, what: &str| {
            let e = read(rounds).unwrap_err();
            assert!(e.contains(what), "{e}");
        };
        says(
            "      steps: [{ name: make, set: { a: \"1\" } }]\n",
            "an approval that asks a person about it",
        );
        says(
            &format!("{ROUND}      max: 0\n"),
            "rounds.max: a whole number of rounds, 1 to 20",
        );
        says(
            &format!("{ROUND}      wait: 1m\n"),
            "rounds.wait: not a setting of rounds",
        );
        let e = Workflow::parse(&format!(
            "name: w\ntrigger: manual\nsteps:\n  - name: draft\n    retry: {{ attempts: 2 }}\n    rounds:\n{ROUND}"
        ))
        .unwrap_err();
        assert!(e.contains("rounds step goes round again itself"), "{e}");
    }
}
