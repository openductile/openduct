// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A file of the workspace folder taken in: checked as the studio checks an edit, then kept.

use std::net::IpAddr;

use bytes::Bytes;
use hyper::{Method, StatusCode};
use serde_json::Value;

use crate::State;
use crate::api::Access;
use crate::cicd::apply::{Source, current, plan_and_apply};
use crate::cicd::plan::{Incoming, Options};
use crate::http::Call;
use crate::model::{PipelineRecord, Role, SCHEMA, User, Workspace, new_id, now};

/// Who a change taken from the folder is by, in its history.
pub(crate) const BY: &str = "A file in the workspace folder";

/// Takes in the file at `relative` (`workflows/<folder>/<file>`, ...) of studio workspace `workspace`, as `kind`:
/// the change to `item` (a workflow's or pipeline's id, a lookup file's path), or something new when `None`.
pub(super) async fn take(
    state: &State,
    kind: &str,
    workspace: &str,
    item: Option<&str>,
    relative: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let _ = state.model.workspaces.refresh().await;
    let ws = state
        .model
        .workspaces
        .get(workspace)
        .await
        .filter(|w| w.deleted.is_none())
        .ok_or("its workspace is no longer there")?;
    match kind {
        "workflow" => workflow(state, ws, item, relative, text(bytes)?).await,
        "pipeline" => pipeline(state, &ws, item, text(bytes)?).await,
        _ => {
            let path = match item {
                Some(path) => path.to_owned(),
                // files/<folder>/a/b.csv: /a/b.csv
                None => format!("/{}", relative.splitn(3, '/').nth(2).unwrap_or_default()),
            };
            crate::files::keep_file(state, &ws.id, &path, bytes, &format!("file:{}", ws.id)).await
        }
    }
}

fn text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|_| "not text (UTF-8)".to_owned())
}

/// The folder, acting in a workspace as an editor does.
fn as_folder(workspace: Workspace) -> Access {
    Access {
        user: User {
            schema: SCHEMA,
            id: format!("file:{}", workspace.id),
            email: BY.to_owned(),
            name: BY.to_owned(),
            password: String::new(),
            generation: 0,
            admin: false,
            created: 0,
            updated: 0,
            deleted: None,
            links: Vec::new(),
            two_factor: None,
            two_factor_pending: None,
        },
        workspace,
        role: Role::Editor,
        custom: None,
    }
}

/// A request as if made to the studio itself: what an app's trigger is registered with, should the file turn one on.
fn own_call(state: &State) -> Call {
    let host = state
        .own_url
        .split_once("://")
        .map_or(state.own_url.as_str(), |(_, rest)| rest)
        .trim_end_matches('/')
        .to_owned();
    Call {
        method: Method::POST,
        path: "/workspace-folder".to_owned(),
        query: String::new(),
        peer: IpAddr::from([127, 0, 0, 1]),
        cookie: None,
        csrf: None,
        workspace: None,
        body: Value::Null,
        raw: Bytes::new(),
        content_type: String::new(),
        headers: Vec::new(),
        host,
        proxy: None,
    }
}

async fn workflow(
    state: &State,
    ws: Workspace,
    item: Option<&str>,
    relative: &str,
    text: &str,
) -> Result<(), String> {
    let file_name = relative.rsplit('/').next().unwrap_or(relative);
    let read = crate::workflow_files::read(file_name, text)?;
    if state.cicd.delivery(&ws.id).await.locked {
        return Err(
            "this workspace takes changes only by push or promotion: change the workflow where it is developed"
                .to_owned(),
        );
    }
    let name = crate::workflow_files::name_of(&read.definition)
        .ok_or("name: the workflow's name")?
        .to_owned();
    let all = current(state, &ws.id).await;
    match item {
        Some(id) => {
            let (record, _) = all
                .iter()
                .find(|(r, _)| r.id == id)
                .ok_or("the workflow is no longer there")?;
            if record.name != name {
                return Err(format!(
                    "the name was changed from {} to {name}: a workflow is renamed in the studio, not in its file",
                    record.name
                ));
            }
        }
        None => {
            if all.iter().any(|(r, _)| r.name == name) {
                return Err(format!(
                    "a workflow named {name} is there already: change it in its own file"
                ));
            }
        }
    }
    let incoming = [Incoming {
        file: relative.to_owned(),
        definition: read.definition,
        on: read.on,
    }];
    let source = Source {
        kind: "file",
        detail: Some(format!("from the workspace folder: {relative}")),
        from_file: false,
    };
    let access = as_folder(ws);
    let call = own_call(state);
    let (status, body) = plan_and_apply(
        state,
        &call,
        &access,
        &incoming,
        &Options::default(),
        &source,
        false,
    )
    .await;
    if status == StatusCode::OK {
        return Ok(());
    }
    // The file's own problem, when that is what it is; else what the whole refusal says.
    let said = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_owned);
    let own = said(
        body.get("problems")
            .and_then(|p| p.get(0))
            .and_then(|p| p.get("problem")),
    );
    Err(own
        .or_else(|| said(body.get("error")))
        .unwrap_or_else(|| format!("refused ({status})")))
}

async fn pipeline(state: &State, ws: &Workspace, item: Option<&str>, source: &str) -> Result<(), String> {
    let p = crate::pipelines::checked(source)?;
    let _ = state.model.pipelines.refresh().await;
    let mine: Vec<PipelineRecord> = state
        .model
        .pipelines
        .all()
        .await
        .into_iter()
        .map(|(_, p)| p)
        .filter(|r| r.workspace == ws.id && r.deleted.is_none())
        .collect();
    if mine
        .iter()
        .any(|r| r.name == p.name && Some(r.id.as_str()) != item)
    {
        return Err(format!("a pipeline named {} is there already", p.name));
    }
    let mut record = match item {
        Some(id) => mine
            .into_iter()
            .find(|r| r.id == id)
            .ok_or("the pipeline is no longer there")?,
        None => PipelineRecord {
            schema: SCHEMA,
            id: new_id(),
            workspace: ws.id.clone(),
            name: p.name.clone(),
            source: String::new(),
            active: false,
            created: now(),
            updated: now(),
            by: format!("file:{}", ws.id),
            deleted: None,
        },
    };
    if record.active {
        crate::pipelines::make_topics(state, &record.workspace, &p).await?;
    }
    record.name = p.name;
    source.clone_into(&mut record.source);
    record.updated = now();
    state.model.pipelines.put(&record.id, &record).await?;
    state.pipes.sync(state).await;
    Ok(())
}
