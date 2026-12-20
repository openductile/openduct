// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `repeat` step: its steps tried again until a condition holds - an answer good enough, a job finished - at most
//! `max` times, a `wait` between tries, and no try started once `within` has passed.

use std::time::Duration;

use openduct_expr::Compiled;
use serde_json::{Map, Value as Json};

use super::{Kind, Reader, Step, duration, text};

/// The most tries a `repeat` step has.
const MAX_TRIES: u32 = 20;
/// The tries a `repeat` step has when it does not say.
const TRIES: u32 = 3;
/// The longest wait between two tries: what a run waits within itself.
const MAX_BETWEEN: Duration = Duration::from_secs(3600);

/// A `repeat` step's settings.
#[derive(Debug, Clone)]
pub struct Repeat {
    /// The steps of each try, run one after another.
    pub steps: Vec<Step>,
    /// After each try: whether it is good - the steps' results of that try read as `steps.<name>`. None for rounds
    /// that do not say: they end once their approval is not asked for a change ([`super::rounds`]).
    pub until: Option<Compiled>,
    /// The most tries, 1 to [`MAX_TRIES`].
    pub max: u32,
    /// The wait before each try after the first.
    pub wait: Duration,
    /// No try starts once this long has passed since the first began; one going is not cut short.
    pub within: Option<Duration>,
    /// A `rounds` step: the name of the approval each round asks, among its steps.
    pub rounds: Option<String>,
}

impl Reader {
    pub(super) fn repeat(&mut self, body: &Json, at: &str) -> Result<Kind, String> {
        const SETTINGS: &[&str] = &["steps", "until", "max", "wait", "within"];
        let s = body
            .as_object()
            .ok_or_else(|| format!("{at}: a set of settings ({})", SETTINGS.join(", ")))?;
        if let Some(other) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}.{other}: not a setting of repeat ({})",
                SETTINGS.join(", ")
            ));
        }
        let steps = self.steps(s.get("steps"), &format!("{at}.steps"))?;
        if steps.is_empty() {
            return Err(format!("{at}.steps: at least one step, tried until it is good"));
        }
        waits_none(&steps, &format!("{at}.steps"))?;
        super::undo::none_inside(&steps, &format!("{at}.steps"), "a repeat")?;
        let until = match s.get("until") {
            None | Some(Json::Null) => {
                return Err(format!(
                    "{at}.until: a condition on what a try gave, as steps.check.body.status == 'done'"
                ));
            }
            Some(given) => Some(self.expression(given, &format!("{at}.until"))?),
        };
        let max = match s.get("max") {
            None | Some(Json::Null) => TRIES,
            Some(n) => n
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=MAX_TRIES).contains(n))
                .ok_or_else(|| format!("{at}.max: a whole number, 1 to {MAX_TRIES}"))?,
        };
        let wait = match s.get("wait") {
            None | Some(Json::Null) => Duration::ZERO,
            given => text(given)
                .and_then(duration)
                .filter(|d| *d <= MAX_BETWEEN)
                .ok_or_else(|| format!("{at}.wait: how long between tries, as 10s or 5m: at most 1h"))?,
        };
        let within = match s.get("within") {
            None | Some(Json::Null) => None,
            given => Some(
                text(given)
                    .and_then(duration)
                    .filter(|d| !d.is_zero() && *d <= crate::run::MAX_RUN)
                    .ok_or_else(|| {
                        format!("{at}.within: how long its tries may go on, as 30s, 10m or 2h: at most 3h")
                    })?,
            ),
        };
        Ok(Kind::Repeat(Box::new(Repeat {
            steps,
            until,
            max,
            wait,
            within,
            rounds: None,
        })))
    }
}

/// Refused inside a `repeat`: a step that waits for a person, a call or a time - its tries are bounded in time, and
/// go on within the run.
fn waits_none(steps: &[Step], at: &str) -> Result<(), String> {
    for step in steps {
        if matches!(step.kind, Kind::Pause(_)) {
            return Err(format!(
                "{at}: {} waits (a form, an approval, a call, a time longer than an hour) - a repeat's tries do not \
                 wait for a person: put it before or after the repeat, or ask in rounds",
                step.name
            ));
        }
        for held in step.kind.held() {
            waits_none(held, at)?;
        }
    }
    Ok(())
}

/// Refused, for a `repeat` step: trying it again as a whole, and going on when it fails - it tries its steps again
/// itself, and each of its steps says for itself whether a failure stops it.
pub(super) fn tried_itself(fields: &Map<String, Json>, kind: &Kind, at: &str) -> Result<(), String> {
    let Kind::Repeat(r) = kind else {
        return Ok(());
    };
    let what = if r.rounds.is_some() { "rounds" } else { "a repeat" };
    if fields.contains_key("retry") {
        return Err(format!(
            "{at}.retry: {what} step goes round again itself - raise its max, or give the steps in it retry"
        ));
    }
    if fields.contains_key("on_error") {
        return Err(format!(
            "{at}.on_error: {what} step fails when a step of a try fails - give that step on_error: continue, and \
             until can read its error"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use crate::model::{Kind, Workflow};

    fn read(repeat: &str) -> Result<Workflow, String> {
        Workflow::parse(&format!(
            "name: w\ntrigger: manual\nsteps:\n  - name: again\n    repeat:\n{repeat}"
        ))
    }

    #[test]
    fn a_repeat_step_tries_its_steps_until_a_condition_holds() {
        let w = read(
            "      steps: [{ name: check, set: { ok: \"true\" } }]\n      until: steps.check.ok\n      \
             max: 5\n      wait: 2s\n      within: 1m\n",
        )
        .unwrap();
        let Some(Kind::Repeat(r)) = w.steps.first().map(|s| &s.kind) else {
            panic!("a repeat step")
        };
        assert_eq!(
            (r.max, r.wait.as_secs(), r.within.map(|d| d.as_secs())),
            (5, 2, Some(60))
        );
        let fewest =
            read("      steps: [{ name: check, set: { ok: \"true\" } }]\n      until: steps.check.ok\n")
                .unwrap();
        let Some(Kind::Repeat(r)) = fewest.steps.first().map(|s| &s.kind) else {
            panic!("a repeat step")
        };
        assert_eq!((r.max, r.wait.as_secs(), r.within), (3, 0, None));
    }

    #[test]
    fn a_repeat_step_says_what_is_wrong_and_where() {
        let says = |repeat: &str, wanted: &str| {
            let e = read(repeat).unwrap_err();
            assert!(e.contains(wanted), "{e}");
        };
        let one = "      steps: [{ name: check, set: { ok: \"true\" } }]\n";
        says(
            &format!("{one}      until: steps.check.ok\n      max: 21\n"),
            "(again).repeat.max: a whole number, 1 to 20",
        );
        says(
            &format!("{one}      max: 2\n"),
            "(again).repeat.until: a condition",
        );
        says(
            &format!("{one}      until: \"true\"\n      wait: 2h\n"),
            "repeat.wait: how long between tries",
        );
        says(
            &format!("{one}      until: \"true\"\n      within: 4h\n"),
            "repeat.within",
        );
        says(
            &format!("{one}      until: \"true\"\n      tries: 2\n"),
            "repeat.tries: not a setting of repeat",
        );
        says(
            "      until: \"true\"\n      steps: []\n",
            "repeat.steps: at least one step",
        );
        says(
            "      until: \"true\"\n      steps: [{ name: ask, approval: { title: Ok? } }]\n",
            "(again).repeat.steps: ask waits",
        );
        let e = Workflow::parse(
            "name: w\ntrigger: manual\nsteps:\n  - name: again\n    retry: { attempts: 2 }\n    repeat:\n      \
             steps: [{ name: check, set: { ok: \"true\" } }]\n      until: \"true\"\n",
        )
        .unwrap_err();
        assert!(
            e.contains("(again).retry: a repeat step goes round again itself"),
            "{e}"
        );
    }
}
