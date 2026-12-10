// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Workflows in a workspace: made, changed (each change saved a version, its definition kept once by its hash),
//! turned on and off, tried out on sample input, started by hand. Their history and what was set aside are in
//! [`crate::history`]; their webhooks in [`crate::hooks`]; the runners that run those that are on in
//! [`crate::manager`].

use hyper::{Method, StatusCode};
use openduct_expr::Value as Data;
use openduct_flow::runner;
use openduct_flow::{Event, Trigger, Workflow};
use serde_json::{Value, json};

use crate::State;
use crate::api::{Access, access};
use crate::http::{Answer, Call, json, problem};
use crate::model::{PRODUCTION, Role, SCHEMA, Version, WorkflowRecord, new_id, now, version_key};

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["hooks", hook, ..]) => crate::app_hooks::confirm(state, call, hook).await, // app triggers
        (&Method::POST, ["api", "check"]) => check(state, call).await,
        (&Method::POST, ["api", "test"]) => test_unsaved(state, call).await,
        // cron-schedules
        (&Method::POST, ["api", "schedule"]) => crate::schedules::next(state, call).await,
        (&Method::GET, ["api", "workflows"]) => list(state, call).await,
        (&Method::POST, ["api", "workflows"]) => create(state, call).await,
        (&Method::GET, ["api", "workflows", id]) => get(state, call, id).await,
        (&Method::PUT, ["api", "workflows", id]) => update(state, call, id).await,
        (&Method::DELETE, ["api", "workflows", id]) => delete(state, call, id).await,
        (&Method::GET, ["api", "workflows", id, "versions"]) => versions(state, call, id).await,
        (&Method::POST, ["api", "workflows", id, "active"]) => activate(state, call, id).await,
        (&Method::POST, ["api", "workflows", id, "test"]) => test(state, call, id).await,
        (&Method::POST, ["api", "workflows", id, "cases", "run"]) => crate::cases::run(state, call, id).await,
        (&Method::POST, ["api", "workflows", id, "cases"]) => {
            crate::replays::keep_as_case(state, call, id).await
        }
        (&Method::POST, ["api", "workflows", id, "replay"]) => crate::replays::replay(state, call, id).await,
        // a run of an agent made into a workflow of fixed steps
        (&Method::POST, ["api", "workflows", id, "draft"]) => crate::replays::draft(state, call, id).await,
        // Preview and Run in the editor: on what the trigger really gives.
        (&Method::POST, ["api", "workflows", id, "preview"]) => {
            crate::try_real::preview(state, call, id).await
        }
        (&Method::POST, ["api", "workflows", id, "run"])
            if call.body.get("here").and_then(Value::as_bool) == Some(true) =>
        {
            crate::try_real::run(state, call, id).await
        }
        (&Method::POST, ["api", "workflows", id, "run"]) => run_now(state, call, id).await,
        (&Method::GET, ["api", "workflows", id, "runs"]) => crate::history::runs(state, call, id).await,
        (&Method::GET, ["api", "workflows", id, "metrics"]) => crate::history::metrics(state, call, id).await,
        (&Method::GET, ["api", "workflows", id, "failed"]) => crate::history::failed(state, call, id).await,
        (&Method::GET, ["api", "workflows", id, "hook"]) => hook_refusals(state, call, id).await, // webhook guards
        (&Method::POST, ["api", "workflows", id, "failed", "run"]) => {
            crate::history::run_failed(state, call, id).await
        }
        (&Method::GET, ["api", "triggers"]) => crate::manager::triggers(state, call).await,
        (&Method::POST, ["api", "workflows", id, "chat"]) => crate::chat::try_it(state, call, id).await, // chat trigger
        _ => return None,
    })
}

/// webhook guards: the calls this node refused a workflow's webhook - from an address it does not allow, signed in
/// wrong, in a cool-off - and the addresses in a cool-off now.
async fn hook_refusals(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = workflow_in(state, &access, id).await {
        return answer;
    }
    json(
        StatusCode::OK,
        &state.hook_guard.shown(id, std::time::Instant::now()),
    )
}

pub(crate) fn trigger_name(trigger: &Trigger) -> &'static str {
    match trigger {
        Trigger::Webhook { .. } => "webhook",
        Trigger::Every(_) => "schedule",
        Trigger::Calendar(_) => "schedule", // cron-schedules
        Trigger::Topic { .. } => "topic",
        Trigger::Manual => "manual",
        Trigger::Failed { .. } | Trigger::FailedRuns => "failed",
        Trigger::Chat(_) => "chat", // chat trigger
        // forms-and-resume
        Trigger::Form(_) => "form",
        Trigger::App(_) => "app", // app triggers
        // sql databases
        Trigger::Rows(_) => "database",
        // storage
        Trigger::Storage(w) => w.kind(),
        Trigger::Feed(_) => "feed",       // web
        Trigger::Mailbox(_) => "mailbox", // messaging
    }
}

/// The definition a request sends, checked (with the workspace's custom apps in reach); the answer saying what is
/// wrong if it is not a workflow.
pub(crate) fn checked(workspace: &str, definition: Option<&Value>, id: &str) -> Result<Workflow, Answer> {
    let definition =
        definition.ok_or_else(|| problem(StatusCode::UNPROCESSABLE_ENTITY, "definition: the workflow"))?;
    let workflow = crate::custom_apps::workflow(workspace, definition, Some(id)) // app generator
        .map_err(|e| problem(StatusCode::UNPROCESSABLE_ENTITY, &e))?;
    // Keep nothing: what keeps values between runs is refused, saying it needs Keep run data and tables.
    openduct_flow::keep_values::needs::check(&workflow)
        .map_err(|e| problem(StatusCode::UNPROCESSABLE_ENTITY, &e))?;
    Ok(workflow)
}

/// The workflow, if its trigger starts runs no more often than the installation allows (`--fastest-schedule-secs`):
/// checked when it is saved or turned on, not when it is tried.
fn within_floor(state: &State, workflow: Workflow) -> Result<Workflow, Answer> {
    match crate::schedules::too_fast(state.fastest_schedule, &workflow) {
        Some(why) => Err(problem(StatusCode::UNPROCESSABLE_ENTITY, &why)),
        None => Ok(workflow),
    }
}

/// The workflow `id` of the asker's workspace; a 404 for any other.
pub(crate) async fn workflow_in(state: &State, access: &Access, id: &str) -> Result<WorkflowRecord, Answer> {
    state
        .model
        .workflows
        .get(id)
        .await
        .filter(|w| w.workspace == access.workspace.id && w.deleted.is_none())
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, "no such workflow"))
}

/// The definition of a workflow's newest version.
/// The workflows of one workspace, for its runs' run_workflow steps: found by id among that workspace's own.
#[derive(Debug)]
pub(crate) struct Definitions {
    pub(crate) model: std::sync::Arc<crate::model::Model>,
    pub(crate) workspace: String,
}

impl openduct_flow::Workflows for Definitions {
    fn definition<'a>(
        &'a self,
        id: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<openduct_expr::Value, String>> + Send + 'a>>
    {
        Box::pin(async move {
            let _ = self.model.workflows.refresh().await;
            let found = self
                .model
                .workflows
                .get(id)
                .await
                .filter(|w| w.workspace == self.workspace && w.deleted.is_none())
                .ok_or_else(|| format!("there is no workflow {id} in this workspace"))?;
            let definition = self
                .model
                .definition(&found.workspace, &found.hash)
                .await
                .ok_or_else(|| format!("workflow {id} has no definition"))?;
            Ok(openduct_expr::Value::from_json(&definition))
        })
    }
}

pub(crate) async fn definition_of(state: &State, workflow: &WorkflowRecord) -> Value {
    state
        .model
        .definition(&workflow.workspace, &workflow.hash)
        .await
        .unwrap_or(Value::Null)
}

async fn check(state: &State, call: &Call) -> Answer {
    let workspace = match access(state, call, Role::Editor).await {
        Ok(a) => a.workspace.id,
        Err(answer) => return answer,
    };
    match checked(&workspace, call.body.get("definition"), "check").and_then(|w| within_floor(state, w)) {
        Ok(w) => {
            let look = call
                .body
                .get("definition")
                .map(|d| openduct_flow::preflight::warnings(&w, d))
                .unwrap_or_default();
            json(
                StatusCode::OK,
                &json!({ "ok": true, "trigger": trigger_name(&w.trigger), "steps": w.steps.len(), "look": look }),
            )
        }
        Err(answer) => answer,
    }
}

async fn list(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let _ = state.model.workflows.refresh().await;
    // folders and tags: each workflow's, and what the query narrows the list to.
    let listing = crate::organise::api::Listing::of(state, &access.workspace.id, &call.query).await;
    let mut out = Vec::new();
    for (_, w) in state.model.workflows.all().await {
        if w.workspace != access.workspace.id || w.deleted.is_some() {
            continue;
        }
        let definition = definition_of(state, &w).await;
        let read = crate::custom_apps::workflow(&w.workspace, &definition, Some(&w.id)).ok();
        let trigger = read.as_ref().map_or("unknown", |f| trigger_name(&f.trigger));
        // How many things to look at before it goes live: the side's badge counts the workflows with any.
        let look = read
            .as_ref()
            .map_or(0, |f| openduct_flow::preflight::warnings(f, &definition).len());
        let mut entry = json!({
            "id": w.id, "name": w.name, "active": w.active, "trigger": trigger, "version": w.version, "updated": w.updated,
            "look": look,
        });
        if listing.place(&w.id, &w.name, &mut entry) {
            out.push(entry);
        }
    }
    json(StatusCode::OK, &json!({ "workflows": out, "role": access.role }))
}

/// A workflow as the API shows it: its record, the newest definition, and its webhook's address when it has one.
pub(crate) async fn shown(state: &State, w: &WorkflowRecord) -> Value {
    let definition = definition_of(state, w).await;
    let read = crate::custom_apps::workflow(&w.workspace, &definition, Some(&w.id)).ok();
    let webhook = read.as_ref().is_some_and(|f| {
        matches!(f.trigger, Trigger::Webhook { .. }) || crate::app_hooks::takes_deliveries(&f.trigger)
    }); // app triggers
    // forms-and-resume: a form trigger's page.
    let form = read
        .as_ref()
        .is_some_and(|f| matches!(f.trigger, Trigger::Form(_)));
    // What to look at before it goes live: reminders, shown beside the switch that turns it on.
    let look = read
        .as_ref()
        .map(|f| openduct_flow::preflight::warnings(f, &definition))
        .unwrap_or_default();
    json!({
        "look": look,
        "id": w.id, "name": w.name, "active": w.active, "version": w.version, "definition": definition,
        "hook": webhook.then(|| format!("/hooks/{}", w.hook)),
        "chat": crate::chat::address(&definition, w), // chat trigger
        "form": form.then(|| format!("/forms/{}", w.hook)),
        "created": w.created, "updated": w.updated,
    })
}

async fn create(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::cicd::studio_edit(state, &access).await {
        return answer; // developer CI/CD: a workspace that takes changes only by push or promotion
    }
    let definition = call.body.get("definition").cloned().unwrap_or(Value::Null);
    match add(state, &access, &definition).await {
        Ok(record) => json(StatusCode::CREATED, &shown(state, &record).await),
        Err(answer) => answer,
    }
}

/// A new workflow of `definition` in the workspace, switched off: kept as its first version.
pub(crate) async fn add(
    state: &State,
    access: &Access,
    definition: &Value,
) -> Result<WorkflowRecord, Answer> {
    let id = new_id();
    let workflow =
        checked(&access.workspace.id, Some(definition), &id).and_then(|w| within_floor(state, w))?;
    crate::run_views::check_on_failure(state, &access.workspace.id, &workflow).await?;
    let hash = match state
        .model
        .keep_definition(&access.workspace.id, definition)
        .await
    {
        Ok(h) => h,
        Err(e) => return Err(problem(StatusCode::SERVICE_UNAVAILABLE, &e)),
    };
    let record = WorkflowRecord {
        schema: SCHEMA,
        id: id.clone(),
        workspace: access.workspace.id.clone(),
        environment: PRODUCTION.to_owned(),
        name: workflow.name.clone(),
        version: 1,
        hash: hash.clone(),
        active: false,
        hook: new_id().replace('-', ""),
        failed_from: 0,
        created: now(),
        updated: now(),
        by: access.user.id.clone(),
        deleted: None,
    };
    let version = Version {
        schema: SCHEMA,
        workflow: id.clone(),
        number: 1,
        hash,
        created: now(),
        by: access.user.id.clone(),
    };
    let kept = async {
        state.model.versions.put(&version_key(&id, 1), &version).await?;
        state.model.workflows.put(&id, &record).await
    };
    if let Err(e) = kept.await {
        return Err(problem(StatusCode::SERVICE_UNAVAILABLE, &e));
    }
    // Its steps' packages, installed now on this node: never during a run.
    crate::packages::ensure(state, definition);
    Ok(record)
}

async fn get(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    match workflow_in(state, &access, id).await {
        Ok(w) => json(StatusCode::OK, &shown(state, &w).await),
        Err(answer) => answer,
    }
}

/// A change: saved as a new version when the definition is not the newest one's.
async fn update(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::cicd::studio_edit(state, &access).await {
        return answer; // developer CI/CD
    }
    let mut record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let workflow = match checked(&access.workspace.id, call.body.get("definition"), id)
        .and_then(|w| within_floor(state, w))
    {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::run_views::check_on_failure(state, &access.workspace.id, &workflow).await {
        return answer;
    }
    let definition = call.body.get("definition").cloned().unwrap_or(Value::Null);
    // A change to a workflow that is on is live at once: its kept cases first, as when it is turned on.
    if record.active
        && let Err(answer) =
            crate::cases::before_turning_on(state, call, &access.workspace.id, &workflow, &definition).await
    {
        return answer;
    }
    if let Err(answer) = keep_version(state, &access, &mut record, &definition).await {
        return answer;
    }
    record.name = workflow.name;
    record.updated = now();
    save(state, &record).await
}

/// `definition` kept as the workflow's newest version, when it is not that already: `record` says so after.
pub(crate) async fn keep_version(
    state: &State,
    access: &Access,
    record: &mut WorkflowRecord,
    definition: &Value,
) -> Result<(), Answer> {
    let id = record.id.clone();
    let hash = state
        .model
        .keep_definition(&access.workspace.id, definition)
        .await
        .map_err(|e| problem(StatusCode::SERVICE_UNAVAILABLE, &e))?;
    if hash != record.hash {
        record.version += 1;
        record.hash = hash.clone();
        let version = Version {
            schema: SCHEMA,
            workflow: id.clone(),
            number: record.version,
            hash,
            created: now(),
            by: access.user.id.clone(),
        };
        state
            .model
            .versions
            .put(&version_key(&id, record.version), &version)
            .await
            .map_err(|e| problem(StatusCode::SERVICE_UNAVAILABLE, &e))?;
    }
    Ok(())
}

pub(crate) async fn save(state: &State, record: &WorkflowRecord) -> Answer {
    if let Err(e) = state.model.workflows.put(&record.id, record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    // Its steps' packages, installed now on this node: never during a run.
    crate::packages::ensure(state, &definition_of(state, record).await);
    state.manager.sync(state).await;
    json(StatusCode::OK, &shown(state, record).await)
}

async fn delete(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::cicd::studio_edit(state, &access).await {
        return answer; // developer CI/CD
    }
    let mut record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    // app triggers: a workflow deleted takes its address away from the app, as one turned off does.
    let _ = crate::app_hooks::turned(state, call, &record, false).await;
    record.active = false;
    record.deleted = Some(now());
    if let Err(e) = state.model.workflows.put(id, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.manager.sync(state).await;
    json(StatusCode::OK, &json!({ "deleted": id }))
}

async fn versions(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = workflow_in(state, &access, id).await {
        return answer;
    }
    let _ = state.model.versions.refresh().await;
    let names = crate::versions::names_of(state, id).await; // named versions
    let mut out = Vec::new();
    for (_, v) in state.model.versions.all().await {
        if v.workflow != id {
            continue;
        }
        let definition = state.model.definition(&access.workspace.id, &v.hash).await;
        let source = crate::cicd::source_of(state, id, v.number).await; // developer CI/CD: push, promotion, Git
        let named = names.get(&v.number);
        out.push(json!({
            "number": v.number, "hash": v.hash, "created": v.created, "by": v.by, "definition": definition, "source": source,
            "name": named.map(|n| &n.name), "note": named.map(|n| &n.note),
        }));
    }
    out.reverse();
    json(StatusCode::OK, &json!({ "versions": out }))
}

async fn activate(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let mut record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let active = call.body.get("active").and_then(Value::as_bool).unwrap_or(true);
    if active {
        let definition = definition_of(state, &record).await;
        let workflow =
            match checked(&record.workspace, Some(&definition), id).and_then(|w| within_floor(state, w)) {
                Ok(w) => w,
                Err(answer) => return answer,
            };
        // Its kept cases first: a workflow whose cases fail is turned on only on a person's word.
        let cases =
            crate::cases::before_turning_on(state, call, &access.workspace.id, &workflow, &definition);
        if let Err(answer) = cases.await {
            return answer;
        }
    }
    // app triggers: the address registered with the app as the workflow is turned on, taken away as it is off.
    if let Err(answer) = crate::app_hooks::turned(state, call, &record, active).await {
        return answer;
    }
    record.active = active;
    record.updated = now();
    save(state, &record).await
}

/// `POST /api/test` `{definition, input?, cases?}`: a run on sample input that sends nothing, of a workflow that is
/// not saved - a draft tried before there is anything to save. `input` is the event (the definition's own `sample`
/// when left out); with `cases: true` its own kept cases are run too. Nothing is kept of it.
async fn test_unsaved(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(definition) = call.body.get("definition") else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "definition: the workflow to try",
        );
    };
    let workflow = match checked(&access.workspace.id, Some(definition), "test") {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let input = call
        .body
        .get("input")
        .or_else(|| definition.get("sample"))
        .cloned()
        .unwrap_or(Value::Null);
    let event = Event {
        value: Data::from_json(&input),
        details: Data::from_json(&json!({ "trigger": "test", "at": runner::iso(now_ms()) })),
    };
    let test = crate::cases::test_effects(state, &access.workspace.id);
    let ran = openduct_flow::run(&workflow, &event, &test).await;
    let mut answer = json!({ "run": ran.to_json() });
    if call.body.get("cases").and_then(Value::as_bool) == Some(true) && !workflow.runs.cases.is_empty() {
        let cases =
            openduct_flow::cases::run_all(&workflow, &workflow.runs.cases, &test, definition.get("sample"))
                .await;
        let failed = cases.iter().filter(|c| !c.passed).count();
        if let Some(fields) = answer.as_object_mut() {
            fields.insert(
                "cases".to_owned(),
                json!({
                    "cases": cases.iter().map(openduct_flow::cases::CaseRun::to_json).collect::<Vec<_>>(),
                    "passed": cases.len() - failed, "failed": failed, "proves": openduct_flow::cases::PROVES,
                }),
            );
        }
    }
    json(StatusCode::OK, &answer)
}

/// A run on sample input that sends nothing: the definition sent (the editor's, unsaved) or the newest kept. With
/// `"from": "newest"`, on the newest item its app trigger finds now ([`newest_event`]).
async fn test(state: &State, call: &Call, id: &str) -> Answer {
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
    let workflow = match checked(&record.workspace, Some(&definition), id) {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let (input, details) = if call.body.get("from").and_then(Value::as_str) == Some("newest") {
        match crate::try_real::newest_event(state, &record, &workflow, &definition).await {
            Ok(found) => found,
            Err(answer) => return answer,
        }
    } else {
        (
            call.body.get("input").cloned().unwrap_or(Value::Null),
            json!({ "trigger": "test", "at": runner::iso(now_ms()) }),
        )
    };
    let event = Event {
        value: Data::from_json(&input),
        details: Data::from_json(&details),
    };
    let test = crate::cases::test_effects(state, &access.workspace.id);
    let ran = openduct_flow::run(&workflow, &event, &test).await;
    json(StatusCode::OK, &json!({ "run": ran.to_json() }))
}

pub(crate) fn now_ms() -> i64 {
    i64::try_from(now()).unwrap_or(0) * 1000
}

async fn run_now(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    if !record.active {
        return problem(
            StatusCode::CONFLICT,
            "the workflow is a draft: make it live to run it",
        );
    }
    let input = call.body.get("input").cloned().unwrap_or(json!({}));
    let details = json!({ "trigger": "manual", "by": access.user.email, "at": runner::iso(now_ms()) });
    queue(state, id, &input, &details).await
}

/// An event written to the workflow's topic, for a run: kept before it is answered.
pub(crate) async fn queue(state: &State, id: &str, value: &Value, details: &Value) -> Answer {
    match queued(state, id, value, details).await {
        // installation: kept while runs are held, and said so.
        Ok(run) if state.installation.is_held() => json(
            StatusCode::ACCEPTED,
            &json!({ "accepted": true, "run": run, "held": true, "note": crate::installation::KEPT_WORDS }),
        ),
        Ok(run) => json(StatusCode::ACCEPTED, &json!({ "accepted": true, "run": run })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// A run queued for workflow `id`: the id the run will have.
pub(crate) async fn queued(
    state: &State,
    id: &str,
    value: &Value,
    details: &Value,
) -> Result<String, String> {
    state
        .with_client(|client| {
            let (id, value, details) = (id.to_owned(), value.clone(), details.clone());
            Box::pin(async move {
                runner::prepare(client, &id).await?;
                runner::queue(client, &id, &value, &details).await
            })
        })
        .await
}
