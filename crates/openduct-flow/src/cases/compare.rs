// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Two versions of a workflow on the same cases: for each case whether the new version is better, the same or
//! worse - first by what was expected of the run, then by whether the goal was met, then by the goal's measure -
//! and one verdict for the lot. The new version is worse when any case is.

use rust_decimal::Decimal;
use serde_json::Value as Json;

use super::CaseRun;
use super::checks::{same, shown};
use crate::runs::goal::{Compare, Goal, Measured, Status};

/// What of `expected` is not in `got`: fields of a record one by one, anything else whole. Each difference is one
/// line beginning with where it is.
pub(crate) fn differences(at: &str, expected: &Json, got: &Json, into: &mut Vec<String>) {
    match (expected, got) {
        (Json::Object(fields), Json::Object(_)) => {
            for (name, value) in fields {
                match got.get(name) {
                    Some(have) => differences(&format!("{at}.{name}"), value, have, into),
                    None => into.push(format!(
                        "{at}.{name}: expected {}, and it is not there",
                        shown(value)
                    )),
                }
            }
        }
        (Json::Array(a), Json::Array(b)) if a.len() == b.len() => {
            for (i, (value, have)) in a.iter().zip(b.iter()).enumerate() {
                differences(&format!("{at}[{i}]"), value, have, into);
            }
        }
        _ if same(expected, got) => {}
        _ => into.push(format!("{at}: expected {}, got {}", shown(expected), shown(got))),
    }
}

/// How the new version did on a case, against the old.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Better,
    Same,
    Worse,
}

impl Verdict {
    pub fn word(self) -> &'static str {
        match self {
            Self::Better => "better",
            Self::Same => "same",
            Self::Worse => "worse",
        }
    }

    /// By a pair of "is it good": good now and not before is better.
    fn of(old: bool, new: bool) -> Self {
        match (old, new) {
            (false, true) => Self::Better,
            (true, false) => Self::Worse,
            _ => Self::Same,
        }
    }
}

/// One case, compared.
#[derive(Debug, Clone)]
pub struct CaseCompared {
    pub name: String,
    pub verdict: Verdict,
    /// Why, in one line.
    pub why: String,
}

/// Every case compared.
#[derive(Debug, Clone)]
pub struct Compared {
    pub cases: Vec<CaseCompared>,
}

/// What a measured goal is held by: its share when the target is one, else its number.
fn held(goal: &Goal, measured: &Measured) -> Option<Decimal> {
    if goal.target.percent {
        let of = measured.of.filter(|of| !of.is_zero())?;
        measured.value?.checked_div(of)?.checked_mul(Decimal::ONE_HUNDRED)
    } else {
        measured.value
    }
}

/// The measures of one case, old and new, compared by the goal's own direction.
fn by_measure(goal: &Goal, old: &Measured, new: &Measured) -> Option<(Verdict, String)> {
    let (was, is) = (held(goal, old)?, held(goal, new)?);
    let said = |n: Decimal| {
        format!(
            "{}{}",
            n.round_dp(2).normalize(),
            if goal.target.percent { "%" } else { "" }
        )
    };
    let verdict = match goal.target.compare {
        _ if was == is => Verdict::Same,
        Compare::AtLeast => Verdict::of(was >= is, is >= was),
        Compare::AtMost => Verdict::of(was <= is, is <= was),
        Compare::Exactly => {
            let (far_was, far_is) = ((was - goal.target.number).abs(), (is - goal.target.number).abs());
            Verdict::of(far_was <= far_is, far_is <= far_was)
        }
    };
    (verdict != Verdict::Same).then(|| {
        (
            verdict,
            format!("the measure went from {} to {}", said(was), said(is)),
        )
    })
}

fn one(old: &CaseRun, new: &CaseRun, goals: Option<(&Goal, &Goal)>) -> CaseCompared {
    let name = new.name.clone();
    let compared = |verdict, why: String| CaseCompared {
        name: name.clone(),
        verdict,
        why,
    };
    // What was expected of the run comes first.
    match Verdict::of(old.passed, new.passed) {
        Verdict::Better => return compared(Verdict::Better, "it failed before and passes now".to_owned()),
        Verdict::Worse => {
            let first = new.differed.first().cloned().unwrap_or_default();
            return compared(Verdict::Worse, format!("it passed before and fails now: {first}"));
        }
        Verdict::Same => {}
    }
    // Then whether the goal was met, and by how much - only when both versions hold their runs to the same target.
    if let (Some(was), Some(is), Some((old_goal, new_goal))) = (&old.goal, &new.goal, goals) {
        if old_goal.target != new_goal.target {
            return compared(
                Verdict::Same,
                "the goal's target changed between the versions, so the measures are not compared".to_owned(),
            );
        }
        let met = |m: &Measured| m.status == Status::Met;
        match Verdict::of(met(was), met(is)) {
            Verdict::Better => return compared(Verdict::Better, format!("the goal is met now: {}", is.says)),
            Verdict::Worse => {
                return compared(Verdict::Worse, format!("the goal was met before: {}", is.says));
            }
            Verdict::Same => {}
        }
        if let Some((verdict, why)) = by_measure(new_goal, was, is) {
            return compared(verdict, why);
        }
    }
    let why = if new.passed { "" } else { "it fails in both" };
    compared(Verdict::Same, why.to_owned())
}

/// Compares the runs of the same cases on two versions; `goals` are the two versions' goals when both have one.
pub fn compare(old: &[CaseRun], new: &[CaseRun], goals: Option<(&Goal, &Goal)>) -> Compared {
    let cases = new
        .iter()
        .filter_map(|n| old.iter().find(|o| o.name == n.name).map(|o| one(o, n, goals)))
        .collect();
    Compared { cases }
}

impl Compared {
    pub fn count(&self, verdict: Verdict) -> usize {
        self.cases.iter().filter(|c| c.verdict == verdict).count()
    }

    /// The new version is worse when any case is; better when some are and none is worse.
    pub fn verdict(&self) -> Verdict {
        if self.count(Verdict::Worse) > 0 {
            Verdict::Worse
        } else if self.count(Verdict::Better) > 0 {
            Verdict::Better
        } else {
            Verdict::Same
        }
    }

    /// The one line that says it.
    pub fn says(&self) -> String {
        let counts = format!(
            "{} better, {} the same, {} worse of {} case{}",
            self.count(Verdict::Better),
            self.count(Verdict::Same),
            self.count(Verdict::Worse),
            self.cases.len(),
            if self.cases.len() == 1 { "" } else { "s" }
        );
        match self.verdict() {
            Verdict::Worse => format!("The new version is worse: {counts}."),
            Verdict::Better => format!("The new version is better: {counts}."),
            Verdict::Same => format!("The new version is the same: {counts}."),
        }
    }

    /// A plain table: case, verdict, why.
    pub fn table(&self) -> String {
        let width = self.cases.iter().map(|c| c.name.len()).max().unwrap_or(4).max(4);
        let mut out = format!("{:width$}  new version  why\n", "case");
        for case in &self.cases {
            let line = format!("{:width$}  {:11}  {}", case.name, case.verdict.word(), case.why);
            out.push_str(line.trim_end());
            out.push('\n');
        }
        out.push_str(&self.says());
        out.push('\n');
        out
    }

    pub fn to_json(&self) -> Json {
        serde_json::json!({
            "verdict": self.verdict().word(),
            "says": self.says(),
            "better": self.count(Verdict::Better),
            "same": self.count(Verdict::Same),
            "worse": self.count(Verdict::Worse),
            "cases": self.cases.iter().map(|c| serde_json::json!({ "case": c.name, "verdict": c.verdict.word(), "why": c.why })).collect::<Vec<_>>(),
        })
    }
}
