// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's contract in the studio ([`openduct_flow::contract`]): what it takes and answers, held for every way in.
//!
//! - **The input is checked before anything runs**: a webhook answers 422 with every problem, a form shows them on
//!   its page, a run started through the API is refused 422, an AI assistant's call (MCP) is told what to correct.
//!   A workflow without a contract takes what it is given, as before.
//! - **Its answers say where they came from**: a webhook's in the headers `openduct-workflow` (its id),
//!   `openduct-version` and `openduct-run`; a tool call's result in its `_meta` (`workflow` with its id and name,
//!   `version`, `run`). So a caller can keep with each decision the rules it was made by.
//! - **Used by**: the workspace's workflows whose `run_workflow` steps call it, and what of their calls the contract
//!   would break - the saved contract (`GET /api/workflows/<id>/callers`), or a draft's (`POST` with `{definition}`),
//!   so the editor warns before a change is saved.

use hyper::header::{HeaderName, HeaderValue};
use hyper::{Response, StatusCode};
use openduct_flow::Workflow;
use openduct_flow::contract::{Contract, callers};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json};
use crate::model::{Role, WorkflowRecord};
use crate::workflows::{definition_of, workflow_in};

/// The headers a webhook's answer says where it came from in.
pub(crate) const WORKFLOW_HEADER: &str = "openduct-workflow";
pub(crate) const VERSION_HEADER: &str = "openduct-version";
pub(crate) const RUN_HEADER: &str = "openduct-run";

/// The answer refusing an input the workflow's contract does not take: 422, with every problem. None when it takes it,
/// or has no contract.
pub(crate) fn refused(workflow: &Workflow, given: &Value) -> Option<Answer> {
    let problems = workflow.contract.as_ref()?.check_input(given).err()?;
    Some(json(
        StatusCode::UNPROCESSABLE_ENTITY,
        &json!({
            "error": format!("the input does not fit what {} takes: {}", workflow.name, problems.join("; ")),
            "problems": problems,
        }),
    ))
}

/// The workflow and version a workflow with a contract answers as: none for one without.
#[derive(Debug, Clone)]
pub(crate) struct Stamp {
    id: String,
    version: u64,
}

impl Stamp {
    pub(crate) fn of(workflow: &Workflow, record: &WorkflowRecord) -> Option<Self> {
        workflow.contract.as_ref().map(|_| Self {
            id: record.id.clone(),
            version: record.version,
        })
    }
}

/// What a tool call's result carries in its `_meta`, for a workflow with a contract: the workflow, its version and the
/// run that answered.
pub(crate) fn meta(record: &WorkflowRecord, run: &str) -> Value {
    json!({ "workflow": { "id": record.id, "name": record.name }, "version": record.version, "run": run })
}

/// Puts on a webhook's answer the workflow, its version and the run (when it is known) that gave it.
pub(crate) fn stamp<B>(answer: &mut Response<B>, stamp: Option<&Stamp>, run: Option<&str>) {
    let Some(stamp) = stamp else { return };
    let headers = answer.headers_mut();
    let mut set = |name: &'static str, value: &str| {
        if let Ok(value) = HeaderValue::from_str(value) {
            headers.insert(HeaderName::from_static(name), value);
        }
    };
    set(WORKFLOW_HEADER, &stamp.id);
    set(VERSION_HEADER, &stamp.version.to_string());
    if let Some(run) = run {
        set(RUN_HEADER, run);
    }
}

/// A form's problems with its answers for the contract's: each by its field when the form has one of that name.
pub(crate) fn form_problems(contract: &Contract, given: &Value, fields: &[&str]) -> Vec<(String, String)> {
    let Err(problems) = contract.check_input(given) else {
        return Vec::new();
    };
    problems
        .into_iter()
        .map(|p| match p.split_once(": ") {
            Some((field, why)) if fields.contains(&field) => (field.to_owned(), why.to_owned()),
            _ => (String::new(), p),
        })
        .collect()
}

/// `GET` / `POST /api/workflows/<id>/callers`: the workflows of the workspace that call this one, each with the steps
/// that do and what of their calls its contract - saved, or the draft sent - would break.
pub(crate) async fn callers(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let definition = match (call.method == hyper::Method::POST, call.body.get("definition")) {
        (true, Some(draft)) => draft.clone(),
        (true, None) => {
            return crate::http::problem(StatusCode::UNPROCESSABLE_ENTITY, "definition: the workflow");
        }
        (false, _) => definition_of(state, &record).await,
    };
    let contract = match crate::custom_apps::workflow(&record.workspace, &definition, Some(&record.id)) {
        Ok(w) => w.contract,
        Err(e) => return crate::http::problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let _ = state.model.workflows.refresh().await;
    // A run_workflow step names it by its id in a studio; by its name in a file pushed before it was found.
    let names = [record.id.as_str(), record.name.as_str()];
    let mut found: Vec<(String, Value)> = Vec::new();
    for (_, w) in state.model.workflows.all().await {
        if w.workspace != record.workspace || w.deleted.is_some() || w.id == record.id {
            continue;
        }
        let theirs = definition_of(state, &w).await;
        let steps: Vec<String> = callers::calls(&theirs)
            .into_iter()
            .filter(|(_, named)| names.contains(&named.as_str()))
            .map(|(step, _)| step)
            .collect();
        if steps.is_empty() {
            continue;
        }
        let problems = contract
            .as_ref()
            .map(|c| callers::problems(&theirs, &names, c))
            .unwrap_or_default();
        found.push((
            w.name.to_lowercase(),
            json!({ "id": w.id, "name": w.name, "active": w.active, "steps": steps, "problems": problems }),
        ));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let breaks = found
        .iter()
        .filter(|(_, c)| c["problems"].as_array().is_some_and(|p| !p.is_empty()))
        .count();
    json(
        StatusCode::OK,
        &json!({
            "contract": contract.as_ref().map(Contract::shown),
            "callers": found.into_iter().map(|(_, c)| c).collect::<Vec<_>>(),
            "breaks": breaks,
        }),
    )
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::*;

    fn booking() -> Workflow {
        Workflow::parse(
            "name: Booking rules\ntrigger: webhook\ncontract:\n  input:\n    lead_id: { type: string, required: true }\n    \
             timezone: { type: string, required: true, format: timezone }\n",
        )
        .unwrap()
    }

    #[test]
    fn an_input_the_contract_does_not_take_is_refused_with_every_problem() {
        let w = booking();
        assert!(refused(&w, &json!({ "lead_id": "L-7", "timezone": "Europe/Berlin" })).is_none());
        let answer = refused(&w, &json!({ "lead_id": 7, "tz": "UTC" })).unwrap();
        assert_eq!(answer.status(), StatusCode::UNPROCESSABLE_ENTITY);
        // Without a contract, whatever it is given.
        let open = Workflow::parse("name: Open\ntrigger: webhook\n").unwrap();
        assert!(refused(&open, &json!("anything")).is_none());
        // A form's problems by its fields, the others said above them.
        let contract = w.contract.as_ref().unwrap();
        assert_eq!(
            form_problems(
                contract,
                &json!({ "lead_id": "L-7", "timezone": "Mars" }),
                &["lead_id", "timezone"]
            ),
            [(
                "timezone".to_owned(),
                "a time zone by its name, as Europe/Berlin".to_owned()
            )]
        );
        assert_eq!(
            form_problems(contract, &json!({ "lead_id": "L-7" }), &["lead_id"]),
            [(String::new(), "timezone: it is needed".to_owned())]
        );
    }

    #[test]
    fn an_answer_of_a_workflow_with_a_contract_says_which_version_and_run_gave_it() {
        let record = WorkflowRecord {
            schema: 1,
            id: "w1".to_owned(),
            workspace: "s".to_owned(),
            environment: "production".to_owned(),
            name: "Booking rules".to_owned(),
            version: 4,
            hash: String::new(),
            active: true,
            hook: "h".to_owned(),
            failed_from: 0,
            created: 0,
            updated: 0,
            by: String::new(),
            deleted: None,
        };
        let given = Stamp::of(&booking(), &record);
        let mut answer = json(StatusCode::OK, &json!({ "ok": true }));
        stamp(&mut answer, given.as_ref(), Some("r-9"));
        let header = |name: &str| answer.headers().get(name).map(|v| v.to_str().unwrap().to_owned());
        assert_eq!(header(WORKFLOW_HEADER).as_deref(), Some("w1"));
        assert_eq!(header(VERSION_HEADER).as_deref(), Some("4"));
        assert_eq!(header(RUN_HEADER).as_deref(), Some("r-9"));
        assert_eq!(
            meta(&record, "r-9"),
            json!({ "workflow": { "id": "w1", "name": "Booking rules" }, "version": 4, "run": "r-9" })
        );
        // Without a contract, nothing changes.
        let open = Workflow::parse("name: Open\ntrigger: webhook\n").unwrap();
        let mut plain = json(StatusCode::OK, &json!({}));
        stamp(&mut plain, Stamp::of(&open, &record).as_ref(), Some("r-9"));
        assert!(plain.headers().get(RUN_HEADER).is_none());
    }
}
