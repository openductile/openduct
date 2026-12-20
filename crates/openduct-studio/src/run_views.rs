// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the studio does with a workflow's run settings: the workflow its failed runs go to checked as it is saved,
//! runs shown without their values when the workflow hides them, and runs found by their own data and how they
//! ended.

use hyper::StatusCode;
use openduct_flow::runs::outline::{Why, outline};
use openduct_flow::{Trigger, Workflow};
use serde_json::Value;

use crate::State;
use crate::http::{Answer, problem};

/// The workflows a workflow's failed runs (`on_failure`) and its runs that missed their goal (`goal.on_missed`) go
/// to, checked as it is saved: each one of the same workspace, started by the failed runs sent to it.
pub(crate) async fn check_on_failure(
    state: &State,
    workspace: &str,
    workflow: &Workflow,
) -> Result<(), Answer> {
    let missed = workflow.runs.goal.as_ref().and_then(|g| g.on_missed.as_ref());
    for (setting, to) in [
        ("on_failure", workflow.runs.on_failure.as_ref()),
        ("goal.on_missed", missed),
    ] {
        if let Some(to) = to {
            sent_to(state, workspace, setting, to).await?;
        }
    }
    Ok(())
}

/// Whether the workflow `to`, named by `setting`, is one of `workspace` that takes the runs sent to it.
async fn sent_to(state: &State, workspace: &str, setting: &str, to: &str) -> Result<(), Answer> {
    let wrong = |why: String| Err(problem(StatusCode::UNPROCESSABLE_ENTITY, &why));
    let Some(other) = state
        .model
        .workflows
        .get(to)
        .await
        .filter(|w| w.workspace == workspace && w.deleted.is_none())
    else {
        return wrong(format!("{setting}: there is no workflow {to} in this workspace"));
    };
    let definition = crate::workflows::definition_of(state, &other).await;
    let takes = crate::custom_apps::workflow(workspace, &definition, Some(to))
        .is_ok_and(|w| w.has_trigger(|t| matches!(t, Trigger::FailedRuns)));
    if !takes {
        return wrong(format!(
            "{setting}: {} is not started by failed runs - give it the trigger \"When one fails\", with no \
             workflow named, so it takes the runs of every workflow that sends them",
            other.name
        ));
    }
    Ok(())
}

/// Whether a workflow's definition hides its runs' values.
pub(crate) fn hides(definition: &Value) -> bool {
    definition.get("hide_values").and_then(Value::as_bool) == Some(true)
}

/// A run as the studio shows it: without its values when its workflow hides them - or when it handles the failure of
/// a workflow that does.
pub(crate) fn shown(run: Value, hidden: bool) -> Value {
    let hidden = hidden || run.pointer("/trigger/hidden") == Some(&Value::Bool(true));
    if hidden && run.get("hidden") != Some(&Value::Bool(true)) {
        outline(&run, Why::Hidden, false)
    } else {
        run
    }
}

/// Which runs are wanted: by how they ended and by their own data (`?status=failed&data.order=A-1`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    pub status: Option<String>,
    pub data: Vec<(String, String)>,
}

/// The most data values a search names.
const MAX_WANTED: usize = 10;

impl Wanted {
    pub(crate) fn from_query(query: &str) -> Result<Self, String> {
        let mut out = Self::default();
        for (name, value) in crate::hooks::form(query) {
            let Some(value) = value.as_str().map(str::trim).filter(|v| !v.is_empty()) else {
                continue;
            };
            if name == "status" {
                if !matches!(value, "done" | "failed" | "skipped" | "waiting") {
                    return Err(format!("status: done, failed, skipped or waiting, not {value:?}"));
                }
                out.status = Some(value.to_owned());
            } else if let Some(key) = name.strip_prefix("data.") {
                if !openduct_flow::runs::data::name_ok(key) {
                    return Err(format!("{name}: not a name a run's data has"));
                }
                if out.data.len() >= MAX_WANTED {
                    return Err(format!("at most {MAX_WANTED} values to find runs by"));
                }
                out.data.push((key.to_owned(), value.chars().take(255).collect()));
            }
        }
        Ok(out)
    }

    pub(crate) fn any(&self) -> bool {
        self.status.is_some() || !self.data.is_empty()
    }

    /// Whether a run (as its history keeps it) is one of those wanted.
    pub(crate) fn keeps(&self, run: &Value) -> bool {
        self.status.as_ref().is_none_or(|s| run["status"] == s.as_str())
            && openduct_flow::runs::data::matches(run, &self.data)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn runs_are_found_by_how_they_ended_and_their_data() {
        let w = Wanted::from_query("status=failed&data.order=a-1&page=2").unwrap_or_default();
        assert_eq!(w.status.as_deref(), Some("failed"));
        assert_eq!(w.data, vec![("order".to_owned(), "a-1".to_owned())]);
        assert!(w.any());
        assert!(w.keeps(&json!({ "status": "failed", "data": { "order": "A-1" } })));
        assert!(!w.keeps(&json!({ "status": "done", "data": { "order": "A-1" } })));
        assert!(!w.keeps(&json!({ "status": "failed" })));
        assert!(!Wanted::from_query("").unwrap_or_default().any());
        assert!(Wanted::from_query("status=lost").is_err());
        assert!(Wanted::from_query("data.a%20b=1").is_err());
    }

    #[test]
    fn a_hidden_workflows_runs_are_shown_without_their_values() {
        let run = json!({ "run": "0-1", "status": "done", "event": { "email": "a@x.example" }, "steps": [
            { "name": "a", "kind": "set", "result": { "email": "a@x.example" }, "error": null },
        ] });
        let hidden = shown(run.clone(), true);
        assert_eq!(hidden["hidden"], true);
        assert!(!hidden.to_string().contains("a@x.example"));
        assert_eq!(shown(run.clone(), false), run);
        let handling = json!({ "status": "done", "event": { "email": "a@x.example" }, "trigger": { "trigger": "failed", "hidden": true } });
        assert_eq!(shown(handling, false)["hidden"], true);
        assert!(hides(&json!({ "hide_values": true })) && !hides(&json!({})));
    }
}
