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
        // contract: the workflows that call it, and what of their calls its contract would break.
        (&Method::GET | &Method::POST, ["api", "workflows", id, "callers"]) => {
            crate::contract::callers(state, call, id).await
        }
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
        (&Method::GET, ["api", "workflows", id, "failed"]) => crate::catcherr::failed(state, call, id).await,
        (&Method::GET, ["api", "workflows", id, "hook"]) => hook_refusals(state, call, id).await, // webhook guards
        (&Method::GET, ["api", "workflows", id, "sheet"]) => crate::sheet::sheet(state, call, id).await, // handover sheet
        // What is kept of the shape of its steps' answers, and a change accepted.
        (&Method::GET, ["api", "workflows", id, "shape"]) => crate::shape::kept(state, call, id).await,
        (&Method::POST, ["api", "workflows", id, "shape", "accept"]) => {
            crate::shape::accepted(state, call, id).await
        }
        (&Method::POST, ["api", "workflows", id, "failed", "run"]) => {
            crate::catcherr::run_failed(state, call, id).await
        }
        // catcherr: one record run again, or resolved with a note.
        (&Method::POST, ["api", "workflows", id, "failed", record, "run"]) => {
            crate::catcherr::run_one(state, call, id, record).await
        }
        (&Method::POST, ["api", "workflows", id, "failed", record, "resolve"]) => {
            crate::catcherr::resolve(state, call, id, record).await
        }
        (&Method::GET, ["api", "triggers"]) => crate::manager::triggers(state, call).await,
        (&Method::POST, ["api", "workflows", id, "chat"]) => crate::chat::try_it(state, call, id).await, // chat trigger
        _ => return None,
    })
}

/// webhook guards: the calls this node refused a workflow's webhook - from an address it does not allow, signed in
/// wrong, in a cool-off - and the addresses in a cool-off now; and the repeats it took, when the webhook treats
/// repeats as one.
async fn hook_refusals(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = workflow_in(state, &access, id).await {
        return answer;
    }
    let mut shown = state.hook_guard.shown(id, std::time::Instant::now());
    if let Some(fields) = shown.as_object_mut() {
        let repeats = state.hook_repeats.shown(&state.shared, id).await;
        fields.insert("repeats".to_owned(), repeats);
    }
    json(StatusCode::OK, &shown)
}

/// The kind of a workflow's trigger, in one word - of its first, when it has several.
pub(crate) fn trigger_name(workflow: &Workflow) -> &'static str {
    workflow.triggers.first().map_or("manual", |t| t.trigger.kind())
}

/// A workflow's several triggers as the API lists them, each by its name and kind, and the addresses of those that
/// have one (a webhook's, an app's that sends deliveries, a form's, a chat's). None for one trigger alone.
fn several_shown(workflow: &Workflow, record: Option<&WorkflowRecord>) -> Option<Value> {
    if !workflow.several() {
        return None;
    }
    let shown = workflow.triggers.iter().map(|t| {
        let mut entry = json!({ "name": t.name, "kind": t.trigger.kind() });
        let name = t.name.as_deref().unwrap_or_default();
        let address = record.and_then(|r| match &t.trigger {
            t if crate::hooks::hooked(t) => Some(("hook", format!("/hooks/{}/{name}", r.hook))),
            Trigger::Form(_) => Some(("form", format!("/forms/{}/{name}", r.hook))),
            Trigger::Chat(_) => Some(("chat", format!("/chat/{}", r.hook))),
            _ => None,
        });
        if let (Some((key, address)), Some(fields)) = (address, entry.as_object_mut()) {
            fields.insert(key.to_owned(), json!(address));
        }
        entry
    });
    Some(Value::Array(shown.collect()))
}

/// The address `prefix` (`/hooks/`, `/forms/`) of a workflow whose triggers `takes` is true for one of: its one
/// trigger; of several, the only such one (each of several has its own, by its name).
fn one_address(
    workflow: &Workflow,
    record: &WorkflowRecord,
    prefix: &str,
    takes: impl Fn(&Trigger) -> bool,
) -> Option<String> {
    let mut taking = workflow.triggers_where(takes);
    match (taking.next(), taking.next()) {
        (Some(_), None) => Some(format!("{prefix}{}", record.hook)),
        _ => None,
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
            // policies: a workflow run by another is held to the same policies as one run on its own.
            crate::custom_apps::workflow(&self.workspace, &definition, Some(id))?;
            Ok(openduct_expr::Value::from_json(&definition))
        })
    }

    // contract: the version that answers, for the answer of a workflow with a contract.
    fn version<'a>(
        &'a self,
        id: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<openduct_expr::Value, String>> + Send + 'a>>
    {
        Box::pin(async move {
            let found = self
                .model
                .workflows
                .get(id)
                .await
                .filter(|w| w.workspace == self.workspace && w.deleted.is_none());
            Ok(found.map_or(openduct_expr::Value::Null, |w| {
                openduct_expr::Value::from_json(&serde_json::json!(w.version))
            }))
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
                &json!({
                    "ok": true, "trigger": trigger_name(&w), "triggers": several_shown(&w, None), "steps": w.steps.len(),
                    "look": look,
                }),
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
        let read = crate::custom_apps::read(&w.workspace, &definition, Some(&w.id)).ok();
        let trigger = read.as_ref().map_or("unknown", trigger_name);
        // How many things to look at before it goes live: the side's badge counts the workflows with any.
        let look = read
            .as_ref()
            .map_or(0, |f| openduct_flow::preflight::warnings(f, &definition).len());
        let mut entry = json!({
            "id": w.id, "name": w.name, "active": w.active, "trigger": trigger, "version": w.version, "updated": w.updated,
            "look": look,
        });
        if let (Some(several), Some(fields)) = (
            read.as_ref().and_then(|f| several_shown(f, None)),
            entry.as_object_mut(),
        ) {
            fields.insert("triggers".to_owned(), several);
        }
        if listing.place(&w.id, &w.name, &mut entry) {
            out.push(entry);
        }
    }
    json(StatusCode::OK, &json!({ "workflows": out, "role": access.role }))
}

/// A workflow as the API shows it: its record, the newest definition, and its webhook's address when it has one -
/// with several triggers, each one's (`triggers`).
pub(crate) async fn shown(state: &State, w: &WorkflowRecord) -> Value {
    let definition = definition_of(state, w).await;
    let read = crate::custom_apps::read(&w.workspace, &definition, Some(&w.id)).ok();
    // policies: a workflow a policy refuses says why, beside the switch that turns it on.
    let refused = read
        .as_ref()
        .and_then(|f| crate::policies::allows(&w.workspace, f).err());
    // app triggers: an app's that sends deliveries has an address as a webhook does.
    let webhook = read
        .as_ref()
        .and_then(|f| one_address(f, w, "/hooks/", crate::hooks::hooked));
    // forms-and-resume: a form trigger's page.
    let form = read
        .as_ref()
        .and_then(|f| one_address(f, w, "/forms/", |t| matches!(t, Trigger::Form(_))));
    // What to look at before it goes live: reminders, shown beside the switch that turns it on.
    let look = read
        .as_ref()
        .map(|f| openduct_flow::preflight::warnings(f, &definition))
        .unwrap_or_default();
    json!({
        "look": look,
        "id": w.id, "name": w.name, "active": w.active, "version": w.version, "definition": definition,
        "hook": webhook,
        "chat": crate::chat::address(&definition, w), // chat trigger
        "form": form,
        "triggers": read.as_ref().and_then(|f| several_shown(f, Some(w))),
        "refused": refused, // policies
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
    if let Some(d) = call.body.get("definition")
        && let Err(answer) =
            crate::credential_sharing::may_use(state, &access.workspace.id, &access.user.id, d)
    {
        return answer; // credential sharing: what it names, the person may use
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
    // custom roles: a workflow that is on runs what is saved - changing it is publishing.
    if let Err(answer) = crate::roles::publishing(&access, record.active) {
        return answer;
    }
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
    if let Err(answer) =
        crate::credential_sharing::may_use(state, &access.workspace.id, &access.user.id, &definition)
    {
        return answer; // credential sharing: what it names, the person may use
    }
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
    if let Err(answer) = crate::roles::publishing(&access, record.active) {
        return answer; // custom roles: deleting one that is on turns it off
    }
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
        // credential sharing: on, it acts as who saved it - who must still be allowed what it names.
        if let Some(by) = crate::credential_sharing::acting(state, &record).await
            && let Err(answer) =
                crate::credential_sharing::may_use(state, &record.workspace, &by, &definition)
        {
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
    // Of several triggers, the one asked for (`trigger`), or the first: its own sample, and its name.
    let asked = call.body.get("trigger").and_then(Value::as_str);
    let details = match tested_by(&workflow, asked) {
        Ok(d) => d,
        Err(answer) => return answer,
    };
    let input = call
        .body
        .get("input")
        .or_else(|| openduct_flow::sample_of(definition, asked))
        .cloned()
        .unwrap_or(Value::Null);
    let event = Event {
        value: Data::from_json(&input),
        details: Data::from_json(&details),
    };
    let test = crate::cases::test_effects(state, &access.workspace.id);
    let with_cases =
        call.body.get("cases").and_then(Value::as_bool) == Some(true) && !workflow.runs.cases.is_empty();
    let sample = definition.get("sample").cloned();
    let done = crate::apart::apart(async move {
        let ran = openduct_flow::run(&workflow, &event, &test).await;
        let cases = if with_cases {
            Some(openduct_flow::cases::run_all(&workflow, &workflow.runs.cases, &test, sample.as_ref()).await)
        } else {
            None
        };
        (ran, cases)
    })
    .await;
    let (ran, cases) = match done {
        Ok(done) => done,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let mut answer = json!({ "run": ran.to_json() });
    if let Some(cases) = cases {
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
    // Of several triggers, the one asked for (`trigger`), or the first.
    let asked = call.body.get("trigger").and_then(Value::as_str);
    let (input, details) = if call.body.get("from").and_then(Value::as_str) == Some("newest") {
        match crate::try_real::newest_event(state, &record, &workflow, &definition, asked).await {
            Ok(found) => found,
            Err(answer) => return answer,
        }
    } else {
        let details = match tested_by(&workflow, asked) {
            Ok(d) => d,
            Err(answer) => return answer,
        };
        let input = call
            .body
            .get("input")
            .or_else(|| asked.and_then(|a| openduct_flow::sample_of(&definition, Some(a))));
        (input.cloned().unwrap_or(Value::Null), details)
    };
    let event = Event {
        value: Data::from_json(&input),
        details: Data::from_json(&details),
    };
    let test = crate::cases::test_effects(state, &access.workspace.id);
    let ran = crate::apart::apart(async move { openduct_flow::run(&workflow, &event, &test).await }).await;
    match ran {
        Ok(ran) => json(StatusCode::OK, &json!({ "run": ran.to_json() })),
        Err(e) => problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    }
}

/// What a test run is told started it: a test, of the trigger asked for (of several) - or the answer saying there is
/// no such trigger.
fn tested_by(workflow: &Workflow, asked: Option<&str>) -> Result<Value, Answer> {
    let mut details = openduct_flow::test_details(&workflow.triggers, asked)
        .map_err(|e| problem(StatusCode::UNPROCESSABLE_ENTITY, &e))?;
    if let Some(fields) = details.as_object_mut() {
        fields.insert("at".to_owned(), json!(runner::iso(now_ms())));
    }
    Ok(details)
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
    // Of several triggers, the Run button is the manual one's, when it has one.
    let definition = definition_of(state, &record).await;
    let workflow = crate::custom_apps::workflow(&record.workspace, &definition, Some(id)).ok();
    // contract: the input checked before anything runs.
    if let Some(refused) = workflow
        .as_ref()
        .and_then(|w| crate::contract::refused(w, &input))
    {
        return refused;
    }
    let manual = workflow.and_then(|w| {
        w.triggers_where(|t| matches!(t, Trigger::Manual))
            .find_map(|t| t.name.clone())
    });
    let details = runner::named_json(details, manual.as_deref());
    queue(state, id, &input, &details).await
}

/// An event written to the workflow's topic, for a run: kept before it is answered.
pub(crate) async fn queue(state: &State, id: &str, value: &Value, details: &Value) -> Answer {
    queued_answer(state, queued(state, id, value, details).await)
}

/// The answer to a run queued: 202 with its id, or why it could not be.
pub(crate) fn queued_answer(state: &State, queued: Result<String, String>) -> Answer {
    match queued {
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
    queued_with(state, id, value, details, Vec::new()).await
}

/// As [`queued`], the event carrying `headers`.
pub(crate) async fn queued_with(
    state: &State,
    id: &str,
    value: &Value,
    details: &Value,
    headers: Vec<(String, bytes::Bytes)>,
) -> Result<String, String> {
    // A restore's test copy keeps nothing to run: what a webhook, a form, MCP or the Run button sends is turned away,
    // so a copy that goes live never runs what was sent to it while it was a test.
    if let Some(why) = state.installation.refuses_runs() {
        return Err(why);
    }
    state
        .with_client(|client| {
            let (id, value, details) = (id.to_owned(), value.clone(), details.clone());
            Box::pin(async move {
                runner::prepare(client, &id).await?;
                runner::queue_with(client, &id, &value, &details, headers).await
            })
        })
        .await
}
