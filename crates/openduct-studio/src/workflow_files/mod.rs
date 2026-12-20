// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Workflows as files in a folder, for CI/CD: what `openduct workflow pull` writes, `diff` compares and `push` sends,
//! and what the studio's Git sync commits and deploys.
//!
//! - **One file a workflow**, named after it (`order-alerts.yaml`), the same name every time it is written.
//! - **`on: true`** in a file turns the workflow on when it is pushed (`on: false` turns it off); it is a setting of
//!   the file, not of the workflow, so it is taken out before the workflow is kept.
//! - **Other workflows by name**: a `run_workflow` step, an `openduct` step or a `failed` trigger names the workflow
//!   it means by the id it has in its workspace, which another workspace does not share. A folder names it by its
//!   name instead, and a push or a promotion finds the id it has where it lands.
//! - **What a workflow needs** of its workspace - credentials, lookup files, data tables, other workflows - by name,
//!   so a push can say what the workspace it lands in lacks.

mod diff;
mod yaml;

use std::collections::{BTreeSet, HashSet};

use serde_json::{Map, Value};

pub use diff::{Changes, StepChange, changes};
pub use yaml::to_yaml;

/// The most workflow files a folder holds.
pub const MAX_FILES: usize = 500;
/// The largest workflow file, in bytes.
pub const MAX_FILE: usize = 512 * 1024;
/// The setting of a file that says whether the workflow runs.
pub const ON: &str = "on";

/// A workflow file, read: its definition (without `on`) and what `on` says, if anything.
#[derive(Debug, Clone)]
pub struct WorkflowFile {
    /// The file's name, as `order-alerts.yaml`.
    pub file: String,
    pub definition: Value,
    pub on: Option<bool>,
}

/// The name of a workflow's file in a folder: its name in small letters and dashes, `.yaml`; `taken` holds the names
/// given already, and a second workflow of the same name gets `-2`, a third `-3`.
pub fn file_name(name: &str, taken: &mut HashSet<String>) -> String {
    let mut stem = openduct_flow::slug(name);
    if stem.is_empty() {
        stem = "workflow".to_owned();
    }
    let mut candidate = format!("{stem}.yaml");
    let mut n = 2;
    while taken.contains(&candidate) {
        candidate = format!("{stem}-{n}.yaml");
        n += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

/// Whether a file of a folder is a workflow file: `.yaml`, `.yml` or `.json`, not hidden.
#[must_use]
pub fn is_workflow_file(name: &str) -> bool {
    !name.starts_with('.')
        && [".yaml", ".yml", ".json"]
            .iter()
            .any(|ext| name.len() > ext.len() && name.to_ascii_lowercase().ends_with(ext))
}

/// A workflow file's text read: YAML (JSON is YAML too), its `on` taken out.
pub fn read(file: &str, text: &str) -> Result<WorkflowFile, String> {
    if text.len() > MAX_FILE {
        return Err(format!("{file}: larger than {MAX_FILE} bytes"));
    }
    let mut definition = if file.to_ascii_lowercase().ends_with(".json") {
        serde_json::from_str(text).map_err(|e| format!("{file}: not JSON: {e}"))?
    } else {
        openduct_flow::yaml_to_json(text).map_err(|e| format!("{file}: {e}"))?
    };
    let on = match definition.as_object_mut().and_then(|d| d.shift_remove(ON)) {
        None => None,
        Some(Value::Bool(b)) => Some(b),
        Some(_) => return Err(format!("{file}: on: true or false")),
    };
    Ok(WorkflowFile {
        file: file.to_owned(),
        definition,
        on,
    })
}

/// A workflow's file: its definition as YAML, `on: true` beside its name when it is on.
#[must_use]
pub fn write(definition: &Value, on: bool) -> String {
    let mut shown = Map::new();
    if let Some(fields) = definition.as_object() {
        if let Some(name) = fields.get("name") {
            shown.insert("name".to_owned(), name.clone());
        }
        if on {
            shown.insert(ON.to_owned(), Value::Bool(true));
        }
        for (k, v) in fields {
            if k != "name" && k != ON {
                shown.insert(k.clone(), v.clone());
            }
        }
    }
    to_yaml(&Value::Object(shown))
}

/// What a workflow needs of the workspace it runs in, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Needs {
    pub credentials: BTreeSet<String>,
    /// Lookup files, by path (`/rates.csv`).
    pub files: BTreeSet<String>,
    /// Data tables.
    pub tables: BTreeSet<String>,
    /// Other workflows it runs, asks the studio about, or whose failures start it: by id or by name, as written.
    pub workflows: BTreeSet<String>,
}

impl Needs {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.credentials.is_empty()
            && self.files.is_empty()
            && self.tables.is_empty()
            && self.workflows.is_empty()
    }
}

/// A name a definition gives literally: a formula is worked out in the run, and not known here.
fn literal(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !openduct_flow::is_worked_out(s))
}

/// What a definition names of its workspace: every `credential` set anywhere in it (steps, a trigger, an agent's
/// tools), each `lookup` step's file, each `table` step's table, and the workflows of `run_workflow` and `openduct`
/// steps and of a `failed` trigger.
#[must_use]
pub fn needs(definition: &Value) -> Needs {
    let mut needs = Needs::default();
    walk(definition, None, &mut needs, 0);
    needs
}

/// Something a workflow names that only steps its own settings switch off use: a credential, a lookup file, a data
/// table or another workflow, and those steps.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SwitchedOff {
    /// `credential`, `lookup file`, `table` or `workflow`.
    pub kind: &'static str,
    pub name: String,
    /// The steps that name it, by name, in the order they come.
    pub steps: Vec<String>,
}

/// What a workflow needs of its workspace to run as it is set, and apart from that, what only the steps its own
/// settings switch off name ([`openduct_flow::switched_off`]): `google_account` left empty, the Google steps behind
/// it cannot run, and the Google credential they name is needed the day it is filled in, not before.
#[must_use]
pub fn needs_now(definition: &Value) -> (Needs, Vec<SwitchedOff>) {
    let off = openduct_flow::switched_off::off(definition);
    if off.is_empty() {
        return (needs(definition), Vec::new());
    }
    let mut as_set = definition.clone();
    for o in &off {
        if let Some(list) = as_set.pointer_mut(&o.at) {
            *list = Value::Array(Vec::new());
        }
    }
    let now = needs(&as_set);
    let mut found: Vec<SwitchedOff> = Vec::new();
    for o in &off {
        let Some(Value::Array(steps)) = definition.pointer(&o.at) else {
            continue;
        };
        each_step(steps, &mut |step, own| {
            let named = needs(own);
            for (kind, wanted, held) in [
                ("credential", &named.credentials, &now.credentials),
                ("lookup file", &named.files, &now.files),
                ("table", &named.tables, &now.tables),
                ("workflow", &named.workflows, &now.workflows),
            ] {
                for name in wanted.difference(held) {
                    match found.iter_mut().find(|f| f.kind == kind && f.name == *name) {
                        Some(f) if !f.steps.iter().any(|s| s == step) => f.steps.push(step.to_owned()),
                        Some(_) => {}
                        None => found.push(SwitchedOff {
                            kind,
                            name: name.clone(),
                            steps: vec![step.to_owned()],
                        }),
                    }
                }
            }
        });
    }
    (now, found)
}

/// The lists of steps a step holds: an `if`'s branches, a loop's steps, a `switch`'s cases and default.
const NESTED: &[(&str, &str)] = &[
    ("if", "then"),
    ("if", "else"),
    ("for_each", "steps"),
    ("switch", "cases"),
    ("switch", "default"),
];

/// Each step of a list and of the lists inside it, by its name (or its kind, when it has none), with the step as it
/// is without the steps inside it.
fn each_step(steps: &[Value], f: &mut dyn FnMut(&str, &Value)) {
    for step in steps {
        let Some(fields) = step.as_object() else {
            continue;
        };
        let name = match fields.get("name").and_then(Value::as_str) {
            Some(n) => n.to_owned(),
            None => fields
                .keys()
                .find(|k| !matches!(k.as_str(), "name" | "retry" | "on_error"))
                .cloned()
                .unwrap_or_default(),
        };
        let mut own = step.clone();
        let mut inner: Vec<Value> = Vec::new();
        for (kind, list) in NESTED {
            if let Some(taken) = own
                .get_mut(*kind)
                .and_then(Value::as_object_mut)
                .and_then(|k| k.shift_remove(*list))
            {
                match (*list, taken) {
                    ("cases", Value::Array(cases)) => inner.extend(
                        cases
                            .into_iter()
                            .filter_map(|mut c| c.as_object_mut().and_then(|c| c.shift_remove("steps"))),
                    ),
                    (_, taken) => inner.push(taken),
                }
            }
        }
        f(&name, &own);
        for list in &inner {
            if let Value::Array(list) = list {
                each_step(list, f);
            }
        }
    }
}

/// How deep [`needs`] and [`rename_workflows`] look: a workflow file nests at most 64 deep.
const MAX_DEPTH: usize = 80;

fn walk(value: &Value, key: Option<&str>, needs: &mut Needs, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match value {
        Value::Object(fields) => {
            if let Some(name) = fields.get("credential").and_then(literal) {
                needs.credentials.insert(name.to_owned());
            }
            match key {
                Some("lookup") => {
                    if let Some(file) = fields.get("file").and_then(literal) {
                        needs.files.insert(file.to_owned());
                    }
                }
                Some("table") => {
                    if let Some(table) = fields.get("name").and_then(literal) {
                        needs.tables.insert(table.to_owned());
                    }
                }
                // a run's file shared by link through a store
                Some("share_file") => {
                    if let Some(store) = fields.get("via").and_then(literal) {
                        needs.credentials.insert(store.to_owned());
                    }
                }
                Some("run_workflow" | "openduct" | "failed") => {
                    if let Some(workflow) = fields.get("workflow").and_then(literal) {
                        needs.workflows.insert(workflow.to_owned());
                    }
                }
                _ => {}
            }
            for (k, v) in fields {
                walk(v, Some(k), needs, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk(item, key, needs, depth + 1);
            }
        }
        _ => {}
    }
}

/// The fields of a step (or a trigger) that name a credential: its own, a retrieval step's two AI ones, and the store a
/// file is shared by link through (`via`, as a name: a messenger's `via` is a record, whose `credential` is renamed).
const CREDENTIAL_FIELDS: &[&str] = &["credential", "embed_with", "answer_with", "via"];

/// `definition` with each credential it names `from` - wherever a step or a trigger is, and only a name written as it
/// is (one a formula works out in the run is not known here) - named `to`: how many it named so.
pub fn rename_credential(definition: &mut Value, from: &str, to: &str) -> usize {
    renamed_credential(definition, from, to, 0)
}

fn renamed_credential(value: &mut Value, from: &str, to: &str, depth: usize) -> usize {
    if depth > MAX_DEPTH {
        return 0;
    }
    match value {
        Value::Object(fields) => {
            let mut n = 0;
            for (k, v) in fields.iter_mut() {
                if CREDENTIAL_FIELDS.contains(&k.as_str()) && literal(v) == Some(from) {
                    *v = Value::String(to.to_owned());
                    n += 1;
                } else {
                    n += renamed_credential(v, from, to, depth + 1);
                }
            }
            n
        }
        Value::Array(items) => items
            .iter_mut()
            .map(|v| renamed_credential(v, from, to, depth + 1))
            .sum(),
        _ => 0,
    }
}

/// The definition with each other workflow it names (a `run_workflow` or `openduct` step's, a `failed` trigger's)
/// given as
/// `rename` says: an id for a name when it lands in a workspace, a name for an id when it is written to a file.
/// Those `rename` says nothing of stay as they are.
pub fn rename_workflows(definition: &mut Value, rename: &dyn Fn(&str) -> Option<String>) {
    renamed(definition, None, rename, 0);
}

fn renamed(value: &mut Value, key: Option<&str>, rename: &dyn Fn(&str) -> Option<String>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match value {
        Value::Object(fields) => {
            if matches!(key, Some("run_workflow" | "openduct" | "failed"))
                && let Some(slot) = fields.get_mut("workflow")
                && let Some(to) = literal(slot).and_then(rename)
            {
                *slot = Value::String(to);
            }
            for (k, v) in fields.iter_mut() {
                renamed(v, Some(k.as_str()), rename, depth + 1);
            }
        }
        Value::Array(items) => {
            for item in items {
                renamed(item, key, rename, depth + 1);
            }
        }
        _ => {}
    }
}

/// The name a definition gives itself.
#[must_use]
pub fn name_of(definition: &Value) -> Option<&str> {
    definition
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
}

/// Whether a token's workflow scopes (`None`: every workflow) reach the workflow called `name`: a scope is a name,
/// or a beginning ending in `*` (`billing-*`).
#[must_use]
pub fn in_scope(scopes: Option<&[String]>, name: &str) -> bool {
    scopes.is_none_or(|scopes| {
        scopes.iter().any(|s| match s.strip_suffix('*') {
            Some(start) => name.starts_with(start),
            None => s == name,
        })
    })
}

#[cfg(test)]
mod tests;
