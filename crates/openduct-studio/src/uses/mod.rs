// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What uses what in a workspace: for a workflow, the credentials, apps, other workflows, variables, topics, data
//! tables and lookup files it uses (each said to be there or missing), and the workflows that use it; for a
//! credential, an app, a workflow, a variable, a topic, a table or a file, the workflows that use it. Read from each
//! workflow's newest version; every member may look.
//!
//! - `GET /api/workflows/<id>/uses`
//! - `GET /api/dependencies?credential=<name>` (or `app`, `workflow`, `variable`, `topic`, `table`, `file`)
//! - `GET /api/dependencies`: every name of every kind, each with the workflows that use it.

mod find;

use std::collections::{BTreeMap, BTreeSet};

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

pub(crate) use find::Uses;

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{PRODUCTION, Role, WorkflowRecord};

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "workflows", id, "uses"]) => of_workflow(state, call, id).await,
        (&Method::GET, ["api", "dependencies"]) => dependencies(state, call).await,
        _ => return None,
    })
}

/// Each of a workspace's workflows (not deleted) with what its newest version uses.
async fn every(state: &State, workspace: &str) -> Vec<(WorkflowRecord, Uses)> {
    let _ = state.model.workflows.refresh().await;
    let _ = state.model.definitions.refresh().await;
    let mut out = Vec::new();
    for (_, w) in state.model.workflows.all().await {
        if w.workspace != workspace || w.deleted.is_some() {
            continue;
        }
        let definition = crate::workflows::definition_of(state, &w).await;
        let uses = openduct_flow::app_files::custom::within(workspace, || {
            find::uses(&definition, &|kind| {
                openduct_flow::app_files::find(kind).is_some() || openduct_flow::apps::app(kind).is_some()
            })
        });
        out.push((w, uses));
    }
    out.sort_by_key(|a| a.0.name.to_lowercase());
    out
}

/// The workflow a name or an id written in a definition is, among `all`.
fn workflow_named<'a>(all: &'a [(WorkflowRecord, Uses)], written: &str) -> Option<&'a WorkflowRecord> {
    all.iter()
        .map(|(w, _)| w)
        .find(|w| w.id == written)
        .or_else(|| all.iter().map(|(w, _)| w).find(|w| w.name == written))
}

/// What the workspace has, to say whether a name is there.
struct Has {
    credentials: BTreeSet<String>,
    variables: BTreeSet<String>,
    files: BTreeSet<String>,
    tables: Option<BTreeSet<String>>,
}

async fn has(state: &State, workspace: &str) -> Has {
    let _ = state.model.credentials.refresh().await;
    let _ = state.model.files.refresh().await;
    let credentials = state
        .model
        .credentials
        .all()
        .await
        .into_iter()
        .filter(|(_, c)| c.workspace == workspace && c.environment == PRODUCTION && c.deleted.is_none())
        .map(|(_, c)| c.name)
        .collect();
    let files = state
        .model
        .files
        .all()
        .await
        .into_iter()
        .filter(|(_, f)| f.workspace == workspace && f.deleted.is_none())
        .map(|(_, f)| f.path)
        .collect();
    let variables = state
        .variables_for(workspace)
        .values()
        .await
        .map(|v| v.into_keys().collect())
        .unwrap_or_default();
    let tables = state
        .tables
        .list(workspace)
        .await
        .ok()
        .map(|list| list.into_iter().map(|(t, _, _)| t.name).collect());
    Has {
        credentials,
        variables,
        files,
        tables,
    }
}

fn named(names: &BTreeSet<String>, there: Option<&BTreeSet<String>>) -> Vec<Value> {
    names
        .iter()
        .map(|n| json!({ "name": n, "there": there.map(|t| t.contains(n)) }))
        .collect()
}

fn brief(w: &WorkflowRecord, how: &str) -> Value {
    json!({ "id": w.id, "name": w.name, "active": w.active, "how": how })
}

async fn of_workflow(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let record = match crate::workflows::workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let all = every(state, &access.workspace.id).await;
    let Some((_, uses)) = all.iter().find(|(w, _)| w.id == record.id) else {
        return problem(StatusCode::NOT_FOUND, "no such workflow");
    };
    let has = has(state, &access.workspace.id).await;
    let workflows: Vec<Value> = uses
        .workflows
        .iter()
        .map(|written| match workflow_named(&all, written) {
            Some(w) => json!({ "id": w.id, "name": w.name, "there": true }),
            None => json!({ "id": null, "name": written, "there": false }),
        })
        .collect();
    // The workflows that use this one: run it, are started by its failure, or read a topic it writes.
    let mut used_by: Vec<Value> = Vec::new();
    for (w, other) in &all {
        if w.id == record.id {
            continue;
        }
        let names_it = other
            .workflows
            .iter()
            .any(|written| workflow_named(&all, written).is_some_and(|f| f.id == record.id));
        if names_it {
            used_by.push(brief(w, "runs it, or starts when it fails"));
        } else if other.topics_read.iter().any(|t| uses.topics_written.contains(t)) {
            used_by.push(brief(w, "reads a topic it writes"));
        }
    }
    let feeds: Vec<Value> = all
        .iter()
        .filter(|(w, other)| {
            w.id != record.id && other.topics_written.iter().any(|t| uses.topics_read.contains(t))
        })
        .map(|(w, _)| brief(w, "writes the topic it reads"))
        .collect();
    json(
        StatusCode::OK,
        &json!({
            "uses": {
                "credentials": named(&uses.credentials, Some(&has.credentials)),
                "apps": uses.apps,
                "workflows": workflows,
                "variables": named(&uses.variables, Some(&has.variables)),
                "topics": { "read": uses.topics_read, "written": uses.topics_written },
                "tables": named(&uses.tables, has.tables.as_ref()),
                "files": named(&uses.files, Some(&has.files)),
            },
            "used_by": used_by,
            "fed_by": feeds,
        }),
    )
}

/// The kinds a dependency is asked of by, and how a workflow's uses hold each.
const KINDS: &[&str] = &[
    "credential",
    "app",
    "workflow",
    "variable",
    "topic",
    "table",
    "file",
];

fn holds<'a>(uses: &'a Uses, kind: &str) -> Vec<&'a String> {
    match kind {
        "credential" => uses.credentials.iter().collect(),
        "app" => uses.apps.iter().collect(),
        "workflow" => uses.workflows.iter().collect(),
        "variable" => uses.variables.iter().collect(),
        "topic" => uses.topics_read.iter().chain(&uses.topics_written).collect(),
        "table" => uses.tables.iter().collect(),
        "file" => uses.files.iter().collect(),
        _ => Vec::new(),
    }
}

fn how(uses: &Uses, kind: &str, name: &str) -> &'static str {
    match kind {
        "topic" if uses.topics_read.contains(name) && uses.topics_written.contains(name) => {
            "reads and writes it"
        }
        "topic" if uses.topics_read.contains(name) => "reads it",
        "topic" => "writes it",
        "workflow" => "runs it, or starts when it fails",
        _ => "uses it",
    }
}

async fn dependencies(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let asked: Option<(String, String)> = call
        .query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| KINDS.contains(k))
        .map(|(k, v)| (k.to_owned(), crate::hooks::decode(v)));
    let all = every(state, &access.workspace.id).await;
    if let Some((kind, name)) = asked {
        // A workflow is asked of by its id; a definition may name it by its name.
        let target = (kind == "workflow")
            .then(|| workflow_named(&all, &name))
            .flatten();
        if kind == "workflow" && target.is_none() {
            return problem(StatusCode::NOT_FOUND, "no such workflow");
        }
        let users: Vec<Value> = all
            .iter()
            .filter(|(_, uses)| {
                holds(uses, &kind).iter().any(|n| match target {
                    Some(t) => workflow_named(&all, n).is_some_and(|f| f.id == t.id),
                    None => **n == name,
                })
            })
            .map(|(w, uses)| brief(w, how(uses, &kind, &name)))
            .collect();
        return json(
            StatusCode::OK,
            &json!({ "kind": kind, "name": name, "workflows": users }),
        );
    }
    let mut out: BTreeMap<&str, BTreeMap<String, Vec<Value>>> = BTreeMap::new();
    for kind in KINDS {
        let by_name = out.entry(kind).or_default();
        for (w, uses) in &all {
            for n in holds(uses, kind) {
                let key = match *kind {
                    "workflow" => workflow_named(&all, n).map_or_else(|| n.clone(), |f| f.id.clone()),
                    _ => n.clone(),
                };
                let list = by_name.entry(key).or_default();
                if !list.iter().any(|v| v["id"] == w.id.as_str()) {
                    list.push(json!({ "id": w.id, "name": w.name }));
                }
            }
        }
    }
    json(StatusCode::OK, &json!(out))
}
