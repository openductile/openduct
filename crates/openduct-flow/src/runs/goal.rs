// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a workflow is for, with a number: a `goal` says in plain words what each run should achieve, the formula
//! that measures it from the run's own steps, and the target it is held to. A run that ends well is measured once,
//! at its end, and its record says whether the goal was met - "412 of 415 invoices paid in full (99.3%) - target at
//! least 95%: met".
//!
//! ```yaml
//! goal:
//!   what: Every invoice of the month is paid in full
//!   measure: "{{ steps.tally.paid }}"
//!   of: "{{ steps.tally.invoices }}"   # optional: "412 of 415", and a share
//!   target: at least 95%               # at least / at most / exactly; a % only with `of`
//!   unit: invoices paid in full
//!   on_missed: tell-finance            # optional: the workflow a run that missed is sent to
//! ```
//!
//! The check is a formula and a comparison, never a model's opinion. A missed goal does not fail the run - a failed
//! run is set aside to run again, and would repeat what it sent - it is said in the run's record, counted in the
//! workflow's metrics, and, with `on_missed`, sent to the workflow that looks after failures (see
//! [`super::failures`]).
//!
//! The measured numbers are kept with the run as its counts and times are, in an installation that keeps no record
//! values too: a measure is a count or a share of the run's records, never a record's own value.

use openduct_expr::{Env, Value};
use rust_decimal::Decimal;
use serde_json::{Map, Value as Json, json};

use crate::template::Template;

/// The longest `what`, and the longest `unit`, in characters.
const MAX_WHAT: usize = 200;
const MAX_UNIT: usize = 60;
/// The settings a goal takes.
const SETTINGS: &[&str] = &["what", "measure", "of", "target", "unit", "on_missed"];

/// How a measured number is held to its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compare {
    AtLeast,
    AtMost,
    Exactly,
}

impl Compare {
    fn words(self) -> &'static str {
        match self {
            Self::AtLeast => "at least",
            Self::AtMost => "at most",
            Self::Exactly => "exactly",
        }
    }

    fn holds(self, measured: Decimal, target: Decimal) -> bool {
        match self {
            Self::AtLeast => measured >= target,
            Self::AtMost => measured <= target,
            Self::Exactly => measured == target,
        }
    }
}

/// A goal's target: `at least 95%`, `at most 3`, `exactly 0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Target {
    pub compare: Compare,
    pub number: Decimal,
    /// The target is a share of `of` (`95%`), not the measured number itself.
    pub percent: bool,
}

impl Target {
    /// Reads `at least 95%`.
    fn read(text: &str) -> Result<Self, String> {
        let wrong = || {
            format!(
                "goal.target: {text:?} is not a target - write at least, at most or exactly, then a number, as \
                 \"at least 95%\" or \"at most 3\""
            )
        };
        let said = text.trim().to_lowercase();
        let (compare, rest) = [Compare::AtLeast, Compare::AtMost, Compare::Exactly]
            .into_iter()
            .find_map(|c| said.strip_prefix(c.words()).map(|rest| (c, rest.trim())))
            .ok_or_else(wrong)?;
        let (digits, percent) = match rest.strip_suffix('%') {
            Some(digits) => (digits.trim(), true),
            None => (rest, false),
        };
        let number = openduct_expr::Value::parse_json(digits)
            .ok()
            .and_then(|v| match v {
                Value::Number(n) => Some(n),
                _ => None,
            })
            .ok_or_else(wrong)?;
        if percent && !(Decimal::ZERO..=Decimal::ONE_HUNDRED).contains(&number) {
            return Err(format!("goal.target: {text:?} - a share is between 0% and 100%"));
        }
        Ok(Self {
            compare,
            number,
            percent,
        })
    }

    /// As it is written: `at least 95%`.
    pub fn words(&self) -> String {
        format!(
            "{} {}{}",
            self.compare.words(),
            self.number.normalize(),
            if self.percent { "%" } else { "" }
        )
    }
}

/// A workflow's goal, as read.
#[derive(Debug, Clone)]
pub struct Goal {
    /// What each run should achieve, in plain words.
    pub what: String,
    measure: Template,
    of: Option<Template>,
    pub target: Target,
    /// What is counted, in a few words: "invoices paid in full".
    pub unit: Option<String>,
    /// The workflow a run that missed its goal is sent to, by id: one whose trigger is `failed` with no workflow
    /// named.
    pub on_missed: Option<String>,
    /// As it was written, for comparing one goal with another.
    source: Json,
}

impl PartialEq for Goal {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

impl Eq for Goal {}

/// How a run's goal came out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Met,
    Missed,
    /// The measure gave no number (a step it reads did not run, or gave text).
    NotMeasured,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Self::Met => "met",
            Self::Missed => "missed",
            Self::NotMeasured => "not_measured",
        }
    }
}

/// A run's goal, measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measured {
    pub status: Status,
    pub what: String,
    pub value: Option<Decimal>,
    pub of: Option<Decimal>,
    /// `value` as a share of `of`, in percent.
    pub share: Option<Decimal>,
    pub target: String,
    pub unit: Option<String>,
    /// The whole of it in one sentence.
    pub says: String,
    /// Why it was not measured, in words that hold no value of the run's.
    pub why: Option<String>,
    /// The formula's own words when it could not be worked out: they can quote a value, so an outline leaves them
    /// out.
    pub error: Option<String>,
}

impl Measured {
    /// As a run's record keeps it.
    pub fn to_json(&self) -> Json {
        let number = |n: Option<Decimal>| {
            n.and_then(|n| serde_json::from_str::<Json>(&n.normalize().to_string()).ok())
                .unwrap_or(Json::Null)
        };
        let mut out = Map::new();
        out.insert("status".to_owned(), json!(self.status.word()));
        out.insert("what".to_owned(), json!(self.what));
        out.insert("value".to_owned(), number(self.value));
        if self.of.is_some() {
            out.insert("of".to_owned(), number(self.of));
            out.insert("share".to_owned(), number(self.share));
        }
        out.insert("target".to_owned(), json!(self.target));
        if let Some(unit) = &self.unit {
            out.insert("unit".to_owned(), json!(unit));
        }
        out.insert("says".to_owned(), json!(self.says));
        if let Some(why) = &self.why {
            out.insert("why".to_owned(), json!(why));
        }
        if let Some(error) = &self.error {
            out.insert("error".to_owned(), json!(error));
        }
        Json::Object(out)
    }
}

/// A run's goal as an outline keeps it (a history that keeps only steps, or nothing; a workflow that hides its
/// values): the numbers and the sentence, without the formula's own words for why it could not be worked out.
pub(crate) fn in_outline(goal: &Json) -> Json {
    let mut kept = goal.clone();
    if let Some(fields) = kept.as_object_mut() {
        fields.remove("error");
    }
    kept
}

/// Reads a workflow's `goal`; `template` reads a formula as the workflow's other fields are read.
pub(crate) fn read(
    setting: Option<&Json>,
    id: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<Option<Goal>, String> {
    let s = match setting {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Object(s)) => s,
        Some(_) => {
            return Err(
                "goal: what the workflow is for, how it is measured and its target - what, measure, target"
                    .to_owned(),
            );
        }
    };
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "goal.{k}: not a setting of a goal ({})",
            SETTINGS.join(", ")
        ));
    }
    let words = |name: &str, most: usize, needed: &str| -> Result<Option<String>, String> {
        match s.get(name) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::String(t)) if t.trim().is_empty() => Ok(None),
            Some(Json::String(t)) => {
                let t = t.trim();
                if t.chars().count() > most || crate::template::is_worked_out(t) {
                    return Err(format!(
                        "goal.{name}: {needed}, in plain words (no formula), at most {most} characters"
                    ));
                }
                Ok(Some(t.to_owned()))
            }
            Some(_) => Err(format!("goal.{name}: {needed}, in plain words")),
        }
    };
    let what = words("what", MAX_WHAT, "what each run should achieve")?
        .ok_or("goal.what: what each run should achieve, in plain words")?;
    let unit = words("unit", MAX_UNIT, "what is counted")?;
    let formula = |name: &str, needed: &str| -> Result<Option<Template>, String> {
        match s.get(name) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::String(t)) if crate::template::is_worked_out(t) => {
                template(&json!(t), &format!("goal.{name}")).map(Some)
            }
            Some(_) => Err(format!(
                "goal.{name}: {needed}, as a formula that gives a number: \"{{{{ steps.tally.paid }}}}\""
            )),
        }
    };
    let measure = formula("measure", "the number each run is measured by")?.ok_or(
        "goal.measure: the number each run is measured by, as a formula: \"{{ steps.tally.paid }}\"",
    )?;
    let of = formula("of", "the total the measure is a share of")?;
    let target = match s.get("target") {
        Some(Json::String(t)) => Target::read(t)?,
        Some(Json::Number(n)) => Target::read(&format!("at least {n}"))?,
        _ => {
            return Err(
                "goal.target: the number the measure is held to, as \"at least 95%\" or \"at most 3\""
                    .to_owned(),
            );
        }
    };
    if target.percent && of.is_none() {
        return Err(
            "goal.target: a % is a share of a total - add of: the total the measure is counted out of, or \
             give the target as a plain number"
                .to_owned(),
        );
    }
    let on_missed = match s.get("on_missed") {
        None | Some(Json::Null) => None,
        Some(Json::String(to)) if to.trim().is_empty() => None,
        Some(Json::String(to)) => {
            let to = to.trim();
            if to.len() > 64 || !to.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err(format!(
                    "goal.on_missed: {to:?} is not a workflow's id (letters, digits and '-')"
                ));
            }
            if to == id {
                return Err("goal.on_missed: another workflow, not this one".to_owned());
            }
            Some(to.to_owned())
        }
        Some(_) => {
            return Err(
                "goal.on_missed: the id of the workflow a run that missed its goal goes to".to_owned(),
            );
        }
    };
    Ok(Some(Goal {
        what,
        measure,
        of,
        target,
        unit,
        on_missed,
        source: Json::Object(s.clone()),
    }))
}

/// A number a formula gave: a number, or text that is one.
fn number(value: &Value) -> Result<Decimal, &'static str> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Text(t) => openduct_expr::Value::parse_json(t.trim())
            .ok()
            .and_then(|v| match v {
                Value::Number(n) => Some(n),
                _ => None,
            })
            .ok_or("text, not a number"),
        Value::Null => Err("empty"),
        Value::Bool(_) => Err("true or false, not a number"),
        Value::List(_) => Err("a list, not a number (count it)"),
        Value::Record(_) => Err("a record, not a number"),
        Value::Time(_) => Err("a time, not a number"),
        Value::BigNumber(_) => Err("a number too large to compare"),
    }
}

/// A number as a sentence says it: no trailing zeros.
fn said(n: Decimal) -> String {
    n.normalize().to_string()
}

impl Goal {
    /// What `workflow check` says of it: "Every invoice of the month is paid in full - target at least 95% (invoices
    /// paid in full)".
    pub fn describe(&self) -> String {
        let unit = self.unit.as_ref().map_or_else(String::new, |u| format!(" {u}"));
        format!("{} - target {}{unit}", self.what, self.target.words())
    }

    /// Measures a run that ended well, from what its formulas read (`env`).
    pub fn measure(&self, env: &Env<'_>) -> Measured {
        let not_measured = |why: String, error: Option<String>| Measured {
            status: Status::NotMeasured,
            what: self.what.clone(),
            value: None,
            of: None,
            share: None,
            target: self.target.words(),
            unit: self.unit.clone(),
            says: format!("not measured: {why}"),
            why: Some(why),
            error,
        };
        // Why a formula gave no number: in words that hold no value, and the formula's own words when it failed.
        let read = |t: &Template, name: &str| -> Result<Decimal, (String, Option<String>)> {
            let value = t.value(env).map_err(|e| {
                (
                    format!("{name} could not be worked out"),
                    Some(format!("{name}: {e}")),
                )
            })?;
            number(&value).map_err(|kind| (format!("{name} is {kind}"), None))
        };
        let value = match read(&self.measure, "the measure") {
            Ok(v) => v,
            Err((why, error)) => return not_measured(why, error),
        };
        let of = match self.of.as_ref().map(|t| read(t, "of")) {
            Some(Ok(of)) => Some(of),
            Some(Err((why, error))) => return not_measured(why, error),
            None => None,
        };
        let share = match of {
            Some(of) if of.is_zero() => {
                if self.target.percent {
                    return not_measured("there was nothing to count (of is 0)".to_owned(), None);
                }
                None
            }
            Some(of) => value
                .checked_div(of)
                .and_then(|s| s.checked_mul(Decimal::ONE_HUNDRED)),
            None => None,
        };
        let held = if self.target.percent {
            let Some(share) = share else {
                return not_measured("the share could not be worked out".to_owned(), None);
            };
            share
        } else {
            value
        };
        let met = self.target.compare.holds(held, self.target.number);
        let status = if met { Status::Met } else { Status::Missed };
        let mut says = said(value);
        if let Some(of) = of {
            says.push_str(&format!(" of {}", said(of)));
        }
        if let Some(unit) = &self.unit {
            says.push_str(&format!(" {unit}"));
        }
        if let Some(share) = share {
            says.push_str(&format!(" ({}%)", self.shown_share(share, met)));
        }
        says.push_str(&format!(" - target {}: {}", self.target.words(), status.word()));
        Measured {
            status,
            what: self.what.clone(),
            value: Some(value),
            of,
            share: share.map(|s| s.round_dp(2)),
            target: self.target.words(),
            unit: self.unit.clone(),
            says,
            why: None,
            error: None,
        }
    }

    /// A share as the sentence says it: to one decimal - or to as many as it takes for the rounded number to tell
    /// the same story as the exact one (94.96% against "at least 95%" is not said as 95.0%).
    fn shown_share(&self, share: Decimal, met: bool) -> String {
        for places in [1, 2, 3, 6] {
            let rounded = share.round_dp(places);
            if !self.target.percent || self.target.compare.holds(rounded, self.target.number) == met {
                return format!("{0:.1$}", rounded, usize::try_from(places).unwrap_or(1));
            }
        }
        said(share)
    }
}

/// The event a run of `workflow` that missed its goal is sent on as, to the workflow `on_missed` names: as a failed
/// run is ([`super::failures`]), its step `goal` and its error the sentence, with the measured goal beside them.
pub(crate) async fn send_missed(
    shared: &openduct_broker::client::Shared,
    workflow: &crate::model::Workflow,
    run: &str,
    event: &crate::run::Event,
    measured: &Measured,
) {
    let Some(to) = workflow.runs.goal.as_ref().and_then(|g| g.on_missed.as_ref()) else {
        return;
    };
    if measured.status != Status::Missed {
        return;
    }
    let error = format!("goal missed: {}", measured.says);
    let failed = super::failures::Failed {
        step: "goal",
        error: &error,
        failure: None,
        placed: None,
    };
    let Some((value, mut details)) = super::failures::event_of(workflow, run, event, failed) else {
        return;
    };
    if let Some(fields) = details.as_object_mut() {
        fields.insert("goal".to_owned(), in_outline(&measured.to_json()));
    }
    let sent = async {
        let mut client = shared.lend().await.map_err(|e| e.to_string())?;
        crate::runner::prepare(&mut client, to).await?;
        crate::runner::queue(&mut client, to, &value, &details).await
    };
    if let Err(e) = sent.await {
        tracing::warn!(
            workflow = workflow.id,
            to,
            run,
            error = e,
            "a run that missed its goal could not be sent on"
        );
    }
}

#[cfg(test)]
#[path = "goal_tests.rs"]
mod tests;
