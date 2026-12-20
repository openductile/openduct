// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The public API: the studio's own requests that programs may rely on, described in [`PUBLIC`] and served as an
//! OpenAPI 3.1 description at `GET /api/openapi.json` (no sign-in: it holds no workspace's data). Workflows,
//! their versions and what they use; runs; credentials, by name and kind only (never a secret); variables; folders
//! and tags. Every other request of the studio is its own, free to change.
//!
//! A program calls it with an API token (`Authorization: Bearer odapi_...`), as any request of the studio. A token
//! may be given scopes when made: then it reaches only the public requests of those areas, `workflows:read` for
//! reading them, `workflows` for changing them too - always within its role. A test reads the studio's routes
//! from its source and checks this table against them, both ways, so the description cannot drift from them.

mod openapi;
mod schemas;
#[cfg(test)]
mod tests;

use std::sync::OnceLock;

use hyper::{Method, StatusCode};
use serde_json::Value;

use crate::State;
use crate::http::{Answer, Call, json};
use crate::model::Role;

/// The version of the public API: only added to while it stands.
pub(crate) const VERSION: &str = "1.0.0";
/// The most scopes a token is given.
const MAX_SCOPES: usize = 10;

/// What a public request is about: a token's scopes name these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Area {
    Workflows,
    Runs,
    Credentials,
    Variables,
    Folders,
    Embedding,
}

impl Area {
    pub(crate) const ALL: [Area; 6] = [
        Area::Workflows,
        Area::Runs,
        Area::Credentials,
        Area::Variables,
        Area::Folders,
        Area::Embedding,
    ];

    /// Its name in a scope.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Area::Workflows => "workflows",
            Area::Runs => "runs",
            Area::Credentials => "credentials",
            Area::Variables => "variables",
            Area::Folders => "folders",
            Area::Embedding => "embedding",
        }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Area::Workflows => "Workflows",
            Area::Runs => "Runs",
            Area::Credentials => "Credentials",
            Area::Variables => "Variables",
            Area::Folders => "Folders and tags",
            Area::Embedding => "Embedding",
        }
    }

    pub(crate) fn about(self) -> &'static str {
        match self {
            Area::Workflows => {
                "Workflows: their definitions, versions (named, compared, restored), whether they are on, and what \
                 each uses of the workspace and is used by."
            }
            Area::Runs => {
                "Runs: started, tried on sample input, listed with what each step gave back, failures run again."
            }
            Area::Credentials => {
                "Credentials by name and kind, and the names of their fields: never a value. Credentials are made \
                 and changed in the studio."
            }
            Area::Variables => "The workspace's variables, read by formulas as vars.name.",
            Area::Folders => "Folders of workflows, and tags on workflows and credentials.",
            Area::Embedding => {
                "The studio in a frame of a site the workspace names, signed in as one of its members: asked for by \
                 the site's server, with an admin's token or one with only this scope."
            }
        }
    }

    /// Whether the public API changes anything of it.
    fn changes(self) -> bool {
        self != Area::Credentials
    }

    /// Whether the public API reads anything of it.
    fn reads(self) -> bool {
        self != Area::Embedding
    }
}

/// A public request.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Route {
    pub method: &'static str,
    /// Its path, with `{name}` for a part given (`/api/workflows/{id}`).
    pub path: &'static str,
    pub area: Area,
    /// Its name in the description (`operationId`).
    pub id: &'static str,
    pub summary: &'static str,
    /// The least role in the workspace it takes.
    pub role: Role,
    /// What it may be asked in its query: name and meaning.
    pub query: &'static [(&'static str, &'static str)],
    /// The schema of what it is sent, if anything.
    pub body: Option<&'static str>,
    /// Its status when it works, and the schema of its answer.
    pub status: u16,
    pub answer: &'static str,
}

const fn read(
    method: &'static str,
    path: &'static str,
    area: Area,
    id: &'static str,
    summary: &'static str,
) -> Route {
    Route {
        method,
        path,
        area,
        id,
        summary,
        role: Role::Viewer,
        query: &[],
        body: None,
        status: 200,
        answer: "Answer",
    }
}

const fn change(
    method: &'static str,
    path: &'static str,
    area: Area,
    id: &'static str,
    summary: &'static str,
) -> Route {
    Route {
        role: Role::Editor,
        ..read(method, path, area, id, summary)
    }
}

impl Route {
    const fn query(self, query: &'static [(&'static str, &'static str)]) -> Self {
        Self { query, ..self }
    }
    const fn body(self, body: &'static str) -> Self {
        Self {
            body: Some(body),
            ..self
        }
    }
    const fn answer(self, status: u16, answer: &'static str) -> Self {
        Self {
            status,
            answer,
            ..self
        }
    }

    /// Whether it only reads.
    pub(crate) fn reads(&self) -> bool {
        self.method == "GET"
    }

    /// The scope it takes.
    pub(crate) fn scope(&self) -> String {
        if self.reads() {
            format!("{}:read", self.area.name())
        } else {
            self.area.name().to_owned()
        }
    }

    /// Whether a request is this one: its method, and its path part by part, a `{name}` any one part.
    pub(crate) fn matches(&self, method: &Method, path: &str) -> bool {
        if method.as_str() != self.method {
            return false;
        }
        let given: Vec<&str> = path.trim_matches('/').split('/').collect();
        let mine: Vec<&str> = self.path.trim_matches('/').split('/').collect();
        given.len() == mine.len()
            && mine
                .iter()
                .zip(&given)
                .all(|(m, g)| if m.starts_with('{') { !g.is_empty() } else { m == g })
    }
}

use Area::{Credentials, Embedding, Folders, Runs, Variables, Workflows};

const LIST_QUERY: &[(&str, &str)] = &[
    (
        "folder",
        "Only the workflows in this folder (its id); `top` for those in none.",
    ),
    ("deep", "`true`: those in the folders inside it too."),
    (
        "tag",
        "Only the workflows with this tag; given more than once, with every tag given.",
    ),
    ("q", "Only those whose name has these words."),
];
const USED_BY: &[(&str, &str)] = &[
    ("credential", "The workflows that use this credential."),
    ("app", "... this app (`slack`)."),
    ("workflow", "... run this workflow (its id or name)."),
    ("variable", "... read this variable."),
    ("topic", "... read or write this topic."),
    ("table", "... use this data table."),
    ("file", "... read this lookup file."),
];

/// The public requests.
pub(crate) const PUBLIC: &[Route] = &[
    read(
        "GET",
        "/api/workflows",
        Workflows,
        "listWorkflows",
        "The workspace's workflows",
    )
    .query(LIST_QUERY)
    .answer(200, "WorkflowList"),
    change(
        "POST",
        "/api/workflows",
        Workflows,
        "createWorkflow",
        "Make a workflow",
    )
    .body("DefinitionBody")
    .answer(201, "Workflow"),
    read(
        "GET",
        "/api/workflows/{id}",
        Workflows,
        "getWorkflow",
        "A workflow and its newest definition",
    )
    .answer(200, "Workflow"),
    change(
        "PUT",
        "/api/workflows/{id}",
        Workflows,
        "updateWorkflow",
        "Save a new version of a workflow",
    )
    .body("DefinitionBody")
    .answer(200, "Workflow"),
    change(
        "DELETE",
        "/api/workflows/{id}",
        Workflows,
        "deleteWorkflow",
        "Delete a workflow",
    )
    .answer(200, "Deleted"),
    change(
        "POST",
        "/api/workflows/{id}/active",
        Workflows,
        "setWorkflowActive",
        "Turn a workflow on or off",
    )
    .body("Active")
    .answer(200, "Workflow"),
    change(
        "POST",
        "/api/check",
        Workflows,
        "checkDefinition",
        "Check a definition without saving it",
    )
    .body("DefinitionBody")
    .answer(200, "Checked"),
    read(
        "GET",
        "/api/workflows/{id}/versions",
        Workflows,
        "listVersions",
        "A workflow's versions, newest first",
    )
    .answer(200, "VersionList"),
    read(
        "GET",
        "/api/workflows/{id}/sheet",
        Workflows,
        "workflowSheet",
        "A workflow's handover sheet: one page in plain words, made from its newest version",
    )
    .answer(200, "Sheet"),
    change(
        "PUT",
        "/api/workflows/{id}/versions/{n}/name",
        Workflows,
        "nameVersion",
        "Name a version, with a note",
    )
    .body("VersionName")
    .answer(200, "VersionName"),
    read(
        "GET",
        "/api/workflows/{id}/compare",
        Workflows,
        "compareVersions",
        "Two versions side by side",
    )
    .query(&[
        (
            "from",
            "The older version's number; the one before `to` if not given.",
        ),
        ("to", "The newer version's number; the newest if not given."),
    ])
    .answer(200, "Compared"),
    change(
        "POST",
        "/api/workflows/{id}/versions/{n}/restore",
        Workflows,
        "restoreVersion",
        "Make an older version the newest",
    )
    .answer(200, "Restored"),
    read(
        "GET",
        "/api/workflows/{id}/uses",
        Workflows,
        "workflowUses",
        "What a workflow uses, and what uses it",
    )
    .answer(200, "Uses"),
    read(
        "GET",
        "/api/dependencies",
        Workflows,
        "dependencies",
        "What uses a credential, app, workflow, variable, topic, table or file",
    )
    .query(USED_BY)
    .answer(200, "Dependencies"),
    read(
        "GET",
        "/api/runs",
        Runs,
        "listRuns",
        "The newest runs of every workflow",
    )
    .answer(200, "RunList"),
    read(
        "GET",
        "/api/workflows/{id}/runs",
        Runs,
        "listWorkflowRuns",
        "A workflow's newest runs",
    )
    .answer(200, "RunList"),
    change(
        "POST",
        "/api/workflows/{id}/run",
        Runs,
        "startRun",
        "Start a run of a workflow that is on",
    )
    .body("Input")
    .answer(202, "Accepted"),
    change(
        "POST",
        "/api/workflows/{id}/a2a",
        Runs,
        "a2aRequest",
        "A JSON-RPC request of A2A 1.0 to a workflow its chat trigger serves to other agents",
    )
    .body("A2aRequest")
    .answer(200, "A2aAnswer"),
    read(
        "GET",
        "/api/workflows/{id}/a2a/.well-known/agent-card.json",
        Runs,
        "a2aAgentCard",
        "The A2A agent card of a workflow its chat trigger serves to other agents",
    )
    .answer(200, "AgentCard"),
    change(
        "POST",
        "/api/workflows/{id}/test",
        Runs,
        "testWorkflow",
        "Try a workflow on sample input or the newest item its trigger finds, sending nothing",
    )
    .body("TestBody")
    .answer(200, "TestRun"),
    change(
        "POST",
        "/api/workflows/{id}/preview",
        Runs,
        "previewWorkflow",
        "Preview a workflow on the last input, the newest item its trigger finds, or a sample",
    )
    .body("PreviewBody")
    .answer(200, "TestRun"),
    read(
        "GET",
        "/api/workflows/{id}/metrics",
        Runs,
        "workflowMetrics",
        "How a workflow's runs went, step by step",
    )
    .answer(200, "Metrics"),
    read(
        "GET",
        "/api/workflows/{id}/shape",
        Runs,
        "workflowShape",
        "What is kept of the shape of each step's answer: the fields the workflow reads, and their kinds",
    )
    .answer(200, "Shape"),
    change(
        "POST",
        "/api/workflows/{id}/shape/accept",
        Runs,
        "acceptShape",
        "Accept an answer's new shape: what was kept of a step's answer is learned again",
    )
    .body("AcceptShape")
    .answer(200, "Shape"),
    read(
        "GET",
        "/api/workflows/{id}/failed",
        Runs,
        "listFailed",
        "The runs of a workflow that failed",
    )
    .answer(200, "Failed"),
    change(
        "POST",
        "/api/workflows/{id}/draft",
        Workflows,
        "draftFromRun",
        "Make a new workflow, switched off, from the calls an agent made in one run",
    )
    .body("DraftFromRun")
    .answer(201, "Drafted"),
    change(
        "POST",
        "/api/workflows/{id}/failed/run",
        Runs,
        "runFailedAgain",
        "Run a workflow's failed runs again, from the step each failed at or from the start",
    )
    .body("RunAgain")
    .answer(202, "Queued"),
    read(
        "GET",
        "/api/workflows/{id}/waiting",
        Runs,
        "listWaiting",
        "A workflow's runs waiting for a form or an answer",
    )
    .answer(200, "Waiting"),
    read(
        "GET",
        "/api/runs/file",
        Runs,
        "runFile",
        "A file a run made, as a download",
    )
    .query(&[
        ("file", "The file's reference, from the run."),
        ("name", "The name to save it as."),
    ])
    .answer(200, "File"),
    read(
        "GET",
        "/api/links",
        Runs,
        "listLinks",
        "The workspace's file links that still work: never their addresses",
    )
    .answer(200, "LinkList"),
    change(
        "DELETE",
        "/api/links/{id}",
        Runs,
        "revokeLink",
        "Revoke a file link: its address answers nothing from then on, and its file is taken away",
    )
    .answer(200, "Revoked"),
    read(
        "GET",
        "/api/credentials",
        Credentials,
        "listCredentials",
        "Credentials by name and kind: never a value",
    )
    .answer(200, "CredentialList"),
    read(
        "GET",
        "/api/variables",
        Variables,
        "getVariables",
        "The workspace's variables",
    )
    .answer(200, "Variables"),
    change(
        "PUT",
        "/api/variables",
        Variables,
        "setVariables",
        "Set every variable of the workspace",
    )
    .body("Variables")
    .answer(200, "Variables"),
    read(
        "GET",
        "/api/folders",
        Folders,
        "listFolders",
        "The workspace's folders and tags",
    )
    .answer(200, "Organised"),
    change("POST", "/api/folders", Folders, "createFolder", "Make a folder")
        .body("NewFolder")
        .answer(201, "Folder"),
    change(
        "PUT",
        "/api/folders/{id}",
        Folders,
        "changeFolder",
        "Rename a folder or move it",
    )
    .body("NewFolder")
    .answer(200, "Folder"),
    change(
        "DELETE",
        "/api/folders/{id}",
        Folders,
        "deleteFolder",
        "Delete a folder, moving what is in it up",
    )
    .answer(200, "FolderDeleted"),
    change(
        "PUT",
        "/api/workflows/{id}/folder",
        Folders,
        "moveWorkflow",
        "Move a workflow to a folder",
    )
    .body("FolderOf")
    .answer(200, "Place"),
    change(
        "PUT",
        "/api/workflows/{id}/tags",
        Folders,
        "tagWorkflow",
        "Set a workflow's tags",
    )
    .body("Tags")
    .answer(200, "Place"),
    change(
        "PUT",
        "/api/credentials/{name}/tags",
        Folders,
        "tagCredential",
        "Set a credential's tags",
    )
    .body("Tags")
    .answer(200, "Place"),
    read(
        "GET",
        "/api/tags",
        Folders,
        "listTags",
        "The workspace's tags, with how many have each",
    )
    .answer(200, "Organised"),
    change(
        "PUT",
        "/api/tags/{tag}",
        Folders,
        "renameTag",
        "Rename a tag everywhere it is",
    )
    .body("TagName")
    .answer(200, "Retagged"),
    change(
        "DELETE",
        "/api/tags/{tag}",
        Folders,
        "deleteTag",
        "Take a tag off everything that has it",
    )
    .answer(200, "Retagged"),
    change(
        "POST",
        "/api/embed/sessions",
        Embedding,
        "embedSession",
        "A frame of the studio, signed in as a member",
    )
    .body("EmbedAsk")
    .answer(201, "EmbedCode"),
];

/// The studio's requests in the public areas that are not public, and why: the test of drift knows them.
#[cfg(test)]
pub(crate) const NOT_PUBLIC: &[(&str, &str, &str)] = &[
    ("POST", "/api/credentials", "takes a secret: made in the studio"),
    (
        "PUT",
        "/api/credentials/{name}",
        "takes a secret: changed in the studio",
    ),
    ("DELETE", "/api/credentials/{name}", "done in the studio"),
    (
        "POST",
        "/api/credentials/{name}/rename",
        "done in the studio: it renames the credential in each workflow too",
    ),
    (
        "PUT",
        "/api/credentials/{name}/sharing",
        "done in the studio by who may change the credential: whom and which workspaces it is shared with",
    ),
    (
        "GET",
        "/api/credentials/{name}/models",
        "the studio's model picker",
    ),
    (
        "POST",
        "/api/credentials/{name}/test",
        "the studio's credential check",
    ),
    (
        "POST",
        "/api/credentials/{name}/production",
        "done in the studio by an admin: marks a credential a production account, which pushes into test workspaces warn of",
    ),
    ("GET", "/api/credential-kinds", "the studio's credential form"),
    ("POST", "/api/workflows/{id}/chat", "the studio's chat window"),
    ("GET", "/api/embed", "set by an admin in Settings, Embedding"),
    ("PUT", "/api/embed", "set by an admin in Settings, Embedding"),
    (
        "GET",
        "/api/workflows/{id}/hook",
        "the studio's webhook guards and repeats: the calls this node refused, and the repeats it took",
    ),
    (
        "POST",
        "/api/workflows/{id}/cases",
        "a replayed run kept as a case by a person, in the studio",
    ),
    (
        "POST",
        "/api/workflows/{id}/cases/run",
        "the studio's kept cases; a push runs them itself",
    ),
    (
        "POST",
        "/api/workflows/{id}/replay",
        "the studio's replay of a kept run",
    ),
    (
        "POST",
        "/api/workflows/{id}/failed/{record}/run",
        "a person's call on one record CatchErr holds, in the studio; failed/run is the public way to run them again",
    ),
    (
        "POST",
        "/api/workflows/{id}/failed/{record}/resolve",
        "a person's call on a record CatchErr handed them, made in the studio",
    ),
];

/// The public request a request is, if it is one.
pub(crate) fn find(method: &Method, path: &str) -> Option<&'static Route> {
    PUBLIC.iter().find(|r| r.matches(method, path))
}

/// The scopes a request to make a token asks for, checked: `None` for none (everything its role allows).
pub(crate) fn asked_scopes(given: Option<&Value>) -> Result<Option<Vec<String>>, String> {
    let names: Vec<&str> = Area::ALL.iter().map(|a| a.name()).collect();
    let wrong = || {
        format!(
            "scopes: parts of the public API, each as `workflows:read` (reading) or `workflows` (changing too), of {}",
            names.join(", ")
        )
    };
    let list = match given {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(wrong()),
    };
    let mut chosen: Vec<String> = Vec::new();
    for s in list {
        let s = s.as_str().map(str::trim).ok_or_else(wrong)?;
        let (area, reading) = s.strip_suffix(":read").map_or((s, false), |a| (a, true));
        let area = Area::ALL
            .into_iter()
            .find(|a| a.name() == area)
            .ok_or_else(wrong)?;
        if !reading && !area.changes() {
            return Err(format!(
                "scopes: {0} are only read through the API: {0}:read",
                area.name()
            ));
        }
        if reading && !area.reads() {
            return Err(format!("scopes: {0} has nothing to read: {0}", area.name()));
        }
        if !chosen.iter().any(|c| c == s) {
            chosen.push(s.to_owned());
        }
    }
    if chosen.is_empty() || chosen.len() > MAX_SCOPES {
        return Err(format!(
            "scopes: 1 to {MAX_SCOPES}, or none given for everything the token's role allows"
        ));
    }
    Ok(Some(chosen))
}

/// Whether a token of `scopes` reaches a request; if not, why. A scope that changes an area reads it too.
pub(crate) fn reaches(scopes: &[String], method: &Method, path: &str) -> Result<(), String> {
    if method == Method::GET && path == "/api/openapi.json" {
        return Ok(());
    }
    let Some(route) = find(method, path) else {
        return Err(
            "this token has scopes: it reaches only the requests of the public API (GET /api/openapi.json)"
                .to_owned(),
        );
    };
    let area = route.area.name();
    let given = scopes
        .iter()
        .any(|s| s == area || (route.reads() && s.strip_suffix(":read") == Some(area)));
    if given {
        Ok(())
    } else {
        Err(format!(
            "this token's scopes do not reach this: it takes the scope {}",
            route.scope()
        ))
    }
}

/// The description, made once.
pub(crate) fn description() -> &'static Value {
    static MADE: OnceLock<Value> = OnceLock::new();
    MADE.get_or_init(openapi::describe)
}

pub(crate) async fn route(_state: &State, call: &Call) -> Option<Answer> {
    match (&call.method, call.path.as_str()) {
        (&Method::GET, "/api/openapi.json") => Some(json(StatusCode::OK, description())),
        _ => None,
    }
}
