// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a workflow says of its runs, beside its steps: where its failed runs go (`on_failure`), when CatchErr tries
//! its failed records again and alerts on them (`catcherr`), what its history keeps (`keep_runs`), whether the studio
//! shows its runs' values (`hide_values`), and the time each run saves a person (`time_saved`), and what each run
//! should achieve, with a number (`goal`). Each is read with the workflow, so a mistake is said before the first run.

use std::time::Duration;

use serde_json::{Map, Value as Json};

pub mod data; // a run's own data, saved by a step and searched for
pub mod failures; // failed runs sent to one workflow
pub mod goal; // what a workflow is for, measured at the end of each run
pub mod keep; // what a workflow's history keeps
pub mod outline; // a run without its values

pub use keep::{KeepRuns, Kept};

/// The most time one run says it saves: a working day.
pub const MAX_TIME_SAVED: Duration = Duration::from_secs(8 * 3600);

/// What a workflow says of its runs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunSettings {
    /// The workflow its failed runs are sent to, by id: one whose trigger is `failed` (every workflow's failed runs
    /// that are sent to it).
    pub on_failure: Option<String>,
    /// Its failed records tried again later, and an alert by the oldest's age ([`crate::catcherr`]).
    pub catcherr: Option<crate::catcherr::CatchErr>,
    /// What its history keeps, where it says (the rest as the installation says).
    pub keep: KeepRuns,
    /// The studio shows its runs' steps, how they ended and how long they took - never their values.
    pub hide_values: bool,
    /// The time a person would have spent on what one run does: counted for each run that ends well.
    pub time_saved: Option<Duration>,
    /// What each run should achieve, measured at its end and held to a target.
    pub goal: Option<goal::Goal>,
    /// The cases it carries: inputs it is tried on, each with what is expected of its run ([`crate::cases`]).
    pub cases: Vec<crate::cases::Case>,
    /// The most its model calls may cost, in a run and in a day ([`crate::budget`]).
    pub budget: Option<crate::budget::Budget>,
}

/// The workflow settings read here.
pub const SETTINGS: &[&str] = &[
    "on_failure",
    "catcherr",
    "keep_runs",
    "hide_values",
    "time_saved",
    "goal",
    "cases",
    "budget",
    "on_shape_change", // what a run does when an answer has changed shape (crate::shape_change)
];

/// Reads what the workflow `id` says of its runs from its settings; `template` reads a formula as the workflow's
/// other fields are read.
pub(crate) fn read(
    top: &Map<String, Json>,
    id: &str,
    template: &dyn Fn(&Json, &str) -> Result<crate::template::Template, String>,
) -> Result<RunSettings, String> {
    let on_failure = match top.get("on_failure") {
        None | Some(Json::Null) => None,
        Some(Json::String(to)) if to.trim().is_empty() => None,
        Some(Json::String(to)) => {
            let to = to.trim();
            if to.len() > 64 || !to.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
                return Err(format!(
                    "on_failure: {to:?} is not a workflow's id (letters, digits and '-')"
                ));
            }
            if to == id {
                return Err("on_failure: another workflow, not this one".to_owned());
            }
            Some(to.to_owned())
        }
        Some(_) => return Err("on_failure: the id of the workflow its failed runs go to".to_owned()),
    };
    let hide_values = match top.get("hide_values") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(_) => return Err("hide_values: true, to show its runs' steps but not their values".to_owned()),
    };
    Ok(RunSettings {
        on_failure,
        catcherr: crate::catcherr::read(top.get("catcherr"))?,
        keep: KeepRuns::read(top.get("keep_runs"))?,
        hide_values,
        time_saved: time_saved(top.get("time_saved"))?,
        goal: goal::read(top.get("goal"), id, template)?,
        cases: crate::cases::read_all(top.get("cases"))?,
        budget: crate::budget::read(top.get("budget"))?,
    })
}

/// `time_saved: 5m` (or `5`, minutes): what one run saves a person.
fn time_saved(setting: Option<&Json>) -> Result<Option<Duration>, String> {
    let wrong = || "time_saved: the time one run saves a person, as 5m, 90s or 1h (at most 8h)".to_owned();
    let saved = match setting {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Number(n)) => n
            .as_f64()
            .filter(|m| m.is_finite() && *m > 0.0)
            .map(|m| Duration::from_secs_f64((m * 60.0).min(MAX_TIME_SAVED.as_secs_f64()))),
        Some(Json::String(text)) => crate::model::duration(text),
        Some(_) => None,
    };
    match saved {
        Some(d) if !d.is_zero() && d <= MAX_TIME_SAVED => Ok(Some(d)),
        _ => Err(wrong()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    fn of(settings: Json) -> Result<RunSettings, String> {
        read(settings.as_object().unwrap(), "orders", &|source, _| {
            crate::template::Template::compile(source.as_str().unwrap_or_default(), openduct_expr::DEFAULT)
        })
    }

    #[test]
    fn a_workflow_says_where_its_failures_go_and_what_its_runs_keep_and_show() {
        let s =
            of(json!({ "on_failure": "tell-the-team", "hide_values": true, "time_saved": "5m" })).unwrap();
        assert_eq!(s.on_failure.as_deref(), Some("tell-the-team"));
        assert!(s.hide_values);
        assert_eq!(s.time_saved, Some(Duration::from_secs(300)));
        assert_eq!(
            of(json!({ "time_saved": 2.5 })).unwrap().time_saved,
            Some(Duration::from_secs(150))
        );
        assert_eq!(of(json!({})).unwrap(), RunSettings::default());
        assert_eq!(of(json!({ "on_failure": " " })).unwrap().on_failure, None);
    }

    #[test]
    fn what_is_wrong_is_said() {
        for (wrong, said) in [
            (json!({ "on_failure": "orders" }), "not this one"),
            (json!({ "on_failure": "a b" }), "not a workflow's id"),
            (json!({ "on_failure": 3 }), "the id of the workflow"),
            (json!({ "hide_values": "yes" }), "hide_values: true"),
            (json!({ "time_saved": "9h" }), "at most 8h"),
            (json!({ "time_saved": 0 }), "at most 8h"),
            (json!({ "time_saved": "soon" }), "as 5m"),
            (json!({ "keep_runs": { "for": "2y" } }), "keep_runs.for"),
        ] {
            let e = of(wrong.clone()).unwrap_err();
            assert!(e.contains(said), "{wrong}: {e}");
        }
    }
}
