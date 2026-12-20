// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's kept cases in the studio ([`openduct_flow::cases`]): the cases it carries in itself (`cases:`) run
//! as test runs - nothing sent, no model asked - on request, and before it is turned on. A workflow whose cases
//! fail is not turned on until a person, signed in, says to turn it on all the same; a token cannot say so.

use hyper::StatusCode;
use openduct_flow::cases::{self, CaseRun};
use openduct_flow::{DryRun, Workflow};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;
use crate::workflows::{definition_of, workflow_in};

/// A test run's effects in `workspace`: its credentials masked, its files, tables and variables read, nothing sent.
pub(crate) fn test_effects(state: &State, workspace: &str) -> DryRun {
    DryRun {
        credentials: state.vault.masked(workspace, crate::model::PRODUCTION),
        files: Some(state.files_for(workspace)),
        scripts: Some(state.scripts_for()),
        workflows: Some(state.workflows_for(workspace)),
        tables: Some(state.tables_for(workspace)), // data tables
        variables: Some(state.variables_for(workspace)),
        answers: None,
    }
}

/// The cases `workflow` carries, run in `workspace`.
async fn run_all(
    state: &State,
    workspace: &str,
    workflow: &Workflow,
    definition: &Value,
) -> Result<Vec<CaseRun>, String> {
    let (workflow, effects, sample) = (
        workflow.clone(),
        test_effects(state, workspace),
        definition.get("sample").cloned(),
    );
    crate::apart::apart(async move {
        cases::run_all(&workflow, &workflow.runs.cases, &effects, sample.as_ref()).await
    })
    .await
}

fn shown(runs: &[CaseRun]) -> Value {
    let failed = runs.iter().filter(|r| !r.passed).count();
    json!({
        "cases": runs.iter().map(CaseRun::to_json).collect::<Vec<_>>(),
        "passed": runs.len() - failed,
        "failed": failed,
        "proves": cases::PROVES,
    })
}

/// `POST /api/workflows/<id>/cases/run` `{definition?}`: the cases of the definition sent (the editor's, unsaved) or
/// of the newest kept, each run as a test run: which passed, and what differed.
pub(crate) async fn run(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let definition = match call.body.get("definition") {
        Some(d) => d.clone(),
        None => definition_of(state, &record).await,
    };
    let workflow = match crate::custom_apps::workflow(&record.workspace, &definition, Some(id)) {
        Ok(w) => w,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    match run_all(state, &access.workspace.id, &workflow, &definition).await {
        Ok(runs) => json(StatusCode::OK, &shown(&runs)),
        Err(e) => problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// Whether `call` is a person's, signed in to the studio - not a token's.
fn by_a_person(call: &Call) -> bool {
    call.cookie.is_some()
        && !call
            .headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("authorization"))
}

/// Before a workflow is turned on: its kept cases run, and a refusal when any fails - unless a person signed in
/// said to turn it on all the same (`"confirm_failing_cases": true`). A workflow with no cases is not held up.
pub(crate) async fn before_turning_on(
    state: &State,
    call: &Call,
    workspace: &str,
    workflow: &Workflow,
    definition: &Value,
) -> Result<(), Answer> {
    if workflow.runs.cases.is_empty() {
        return Ok(());
    }
    let runs = run_all(state, workspace, workflow, definition)
        .await
        .map_err(|e| problem(StatusCode::INTERNAL_SERVER_ERROR, &e))?;
    let failing: Vec<&CaseRun> = runs.iter().filter(|r| !r.passed).collect();
    if failing.is_empty() {
        return Ok(());
    }
    let confirmed = call.body.get("confirm_failing_cases").and_then(Value::as_bool) == Some(true);
    if confirmed && by_a_person(call) {
        tracing::warn!(
            workflow = workflow.id,
            failing = failing.len(),
            "turned on with failing cases, confirmed by a person"
        );
        return Ok(());
    }
    let why = if confirmed {
        "only a person signed in to the studio can turn it on all the same"
    } else {
        "fix the workflow or the cases - or a person signed in to the studio can turn it on all the same"
    };
    let mut body = shown(&runs);
    if let Some(fields) = body.as_object_mut() {
        fields.insert(
            "error".to_owned(),
            json!(format!(
                "{} of its {} kept cases {}{}: {why}",
                failing.len(),
                runs.len(),
                if failing.len() == 1 { "fails" } else { "fail" },
                failing
                    .first()
                    .map(|f| format!(" ({}: {})", f.name, f.differed.first().map_or("", String::as_str)))
                    .unwrap_or_default()
            )),
        );
        fields.insert(
            "failing_cases".to_owned(),
            json!(failing.iter().map(|f| f.to_json()).collect::<Vec<_>>()),
        );
    }
    Err(json(StatusCode::CONFLICT, &body))
}

/// Before a push, a promotion or a deploy is applied: the kept cases of each workflow it would leave on, new or
/// changed or turned on. One whose cases fail refuses the lot, as any other problem does - a token cannot confirm.
pub(crate) async fn before_push(
    state: &State,
    workspace: &str,
    here: &[crate::cicd::plan::Current],
    planned: &[crate::cicd::plan::Planned],
) -> Result<(), crate::cicd::plan::Refusal> {
    let mut problems = Vec::new();
    for p in planned
        .iter()
        .filter(|p| p.on && (p.definition.is_some() || !p.was_on))
    {
        let Some(definition) = p
            .definition
            .as_ref()
            .or_else(|| here.iter().find(|c| c.id == p.id).map(|c| &c.definition))
        else {
            continue;
        };
        let Ok(workflow) = crate::custom_apps::workflow(workspace, definition, Some(&p.id)) else {
            continue;
        };
        if workflow.runs.cases.is_empty() {
            continue;
        }
        let runs = match run_all(state, workspace, &workflow, definition).await {
            Ok(runs) => runs,
            Err(e) => {
                problems.push(json!({ "file": p.file, "name": p.name, "problem": e }));
                continue;
            }
        };
        let failing: Vec<&CaseRun> = runs.iter().filter(|r| !r.passed).collect();
        if let Some(first) = failing.first() {
            problems.push(json!({
                "file": p.file, "name": p.name,
                "problem": format!(
                    "{} of its {} kept cases {} ({}: {}): push it off (on: false) and turn it on in the studio, where a person signed in can turn it on all the same",
                    failing.len(), runs.len(), if failing.len() == 1 { "fails" } else { "fail" }, first.name, first.differed.first().map_or("", String::as_str)
                ),
                "failing_cases": failing.iter().map(|f| f.to_json()).collect::<Vec<_>>(),
            }));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(crate::cicd::plan::Refusal::Problems(problems))
    }
}
