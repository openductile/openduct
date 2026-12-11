// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The requests of folders and tags. Every member sees them; editors make, rename, move and delete folders, move
//! workflows between them, and tag workflows and credentials.
//!
//! - `GET /api/folders`: the folders, each with its whole name and what it holds; the tags in use.
//! - `POST /api/folders` `{name, parent}`; `PUT /api/folders/<id>` `{name, parent}`; `DELETE /api/folders/<id>`.
//! - `PUT /api/workflows/<id>/folder` `{folder}` (`null`: in no folder); `PUT /api/workflows/<id>/tags` `{tags}`.
//! - `PUT /api/credentials/<name>/tags` `{tags}`.
//! - `GET /api/tags`; `PUT /api/tags/<tag>` `{name}` renames it everywhere; `DELETE /api/tags/<tag>`.

use std::collections::HashSet;

use hyper::{Method, StatusCode};
use serde_json::{Value, json};

use super::{
    Filter, Folder, MAX_DEPTH, MAX_FOLDERS, MAX_TAGS, MAX_WORKSPACE_TAGS, Place, Tree, folder_key,
    folder_name, place_key, tag, tag_counts, tags, workspace_tags_after,
};
use crate::State;
use crate::api::{Access, access};
use crate::http::{Answer, Call, json, problem};
use crate::model::{PRODUCTION, Role, SCHEMA, new_id, now};

/// One change of folders or tags at a time on this node, so two cannot both pass a limit or a name check.
static CHANGES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "folders"]) => list(state, call).await,
        (&Method::POST, ["api", "folders"]) => create(state, call).await,
        (&Method::PUT, ["api", "folders", id]) => change(state, call, id).await,
        (&Method::DELETE, ["api", "folders", id]) => remove(state, call, id).await,
        (&Method::PUT, ["api", "workflows", id, "folder"]) => move_workflow(state, call, id).await,
        (&Method::PUT, ["api", "workflows", id, "tags"]) => tag_workflow(state, call, id).await,
        (&Method::PUT, ["api", "credentials", name, "tags"]) => {
            tag_credential(state, call, &crate::hooks::decode(name)).await
        }
        (&Method::GET, ["api", "tags"]) => list(state, call).await,
        (&Method::PUT, ["api", "tags", old]) => rename_tag(state, call, &crate::hooks::decode(old)).await,
        (&Method::DELETE, ["api", "tags", old]) => remove_tag(state, call, &crate::hooks::decode(old)).await,
        _ => return None,
    })
}

/// A workspace's folders and places, read fresh.
pub(crate) async fn read(state: &State, workspace: &str) -> (Tree, Vec<Place>) {
    let _ = state.model.folders.refresh().await;
    let _ = state.model.places.refresh().await;
    let tree = Tree::new(
        state
            .model
            .folders
            .all()
            .await
            .into_iter()
            .map(|(_, f)| f)
            .filter(|f| f.workspace == workspace),
    );
    let places = state
        .model
        .places
        .all()
        .await
        .into_iter()
        .map(|(_, p)| p)
        .filter(|p| p.workspace == workspace)
        .collect();
    (tree, places)
}

/// The workspace's workflows that are not deleted, by id, and its credentials' names.
async fn live(state: &State, workspace: &str) -> (HashSet<String>, HashSet<String>) {
    let _ = state.model.workflows.refresh().await;
    let _ = state.model.credentials.refresh().await;
    let workflows = state
        .model
        .workflows
        .all()
        .await
        .into_iter()
        .filter(|(_, w)| w.workspace == workspace && w.deleted.is_none())
        .map(|(_, w)| w.id)
        .collect();
    let credentials = state
        .model
        .credentials
        .all()
        .await
        .into_iter()
        .filter(|(_, c)| c.workspace == workspace && c.environment == PRODUCTION && c.deleted.is_none())
        .map(|(_, c)| c.name)
        .collect();
    (workflows, credentials)
}

/// The places of items still there.
fn current(places: Vec<Place>, workflows: &HashSet<String>, credentials: &HashSet<String>) -> Vec<Place> {
    places
        .into_iter()
        .filter(|p| match p.kind.as_str() {
            "workflow" => workflows.contains(&p.item),
            "credential" => credentials.contains(&p.item),
            _ => false,
        })
        .collect()
}

async fn list(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let (tree, places) = read(state, &access.workspace.id).await;
    let (workflows, credentials) = live(state, &access.workspace.id).await;
    let places = current(places, &workflows, &credentials);
    let mut folders: Vec<Value> = tree
        .all()
        .iter()
        .map(|f| {
            let held = places
                .iter()
                .filter(|p| p.kind == "workflow" && p.folder.as_deref() == Some(f.id.as_str()))
                .count();
            let inner = tree
                .all()
                .iter()
                .filter(|o| o.parent.as_deref() == Some(f.id.as_str()))
                .count();
            json!({
                "id": f.id, "name": f.name, "parent": f.parent, "path": tree.path(&f.id),
                "depth": tree.depth(&f.id), "workflows": held, "folders": inner, "updated": f.updated,
            })
        })
        .collect();
    folders.sort_by(|a, b| {
        let key = |v: &Value| v["path"].as_str().unwrap_or_default().to_lowercase();
        key(a).cmp(&key(b))
    });
    let tags: Vec<Value> = tag_counts(places.iter())
        .into_values()
        .map(|(t, w, c)| json!({ "tag": t, "workflows": w, "credentials": c }))
        .collect();
    json(
        StatusCode::OK,
        &json!({
            "folders": folders, "tags": tags, "change": access.role >= Role::Editor,
            "limits": { "depth": MAX_DEPTH, "folders": MAX_FOLDERS, "tags": MAX_TAGS, "workspace_tags": MAX_WORKSPACE_TAGS },
        }),
    )
}

fn shown(tree: &Tree, f: &Folder) -> Value {
    json!({ "id": f.id, "name": f.name, "parent": f.parent, "path": tree.path(&f.id), "depth": tree.depth(&f.id) })
}

/// The folder a change names (`parent`, `folder`): `None` for none given; `Some(None)` for the top.
fn named_folder(body: &Value, key: &str) -> Result<Option<Option<String>>, String> {
    match body.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) if s.is_empty() => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(Some(s.clone()))),
        Some(_) => Err(format!("{key}: a folder's id, or null for none")),
    }
}

async fn create(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let name = match folder_name(crate::api::text(&call.body, "name")) {
        Ok(n) => n,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let parent = match named_folder(&call.body, "parent") {
        Ok(p) => p.flatten(),
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let _one = CHANGES.lock().await;
    let (tree, _) = read(state, &access.workspace.id).await;
    if tree.len() >= MAX_FOLDERS {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("a workspace has at most {MAX_FOLDERS} folders"),
        );
    }
    if let Err(e) = tree.may_place(None, parent.as_deref(), &name) {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, &e);
    }
    let folder = Folder {
        schema: SCHEMA,
        id: new_id(),
        workspace: access.workspace.id.clone(),
        name,
        parent,
        created: now(),
        updated: now(),
        by: access.user.id.clone(),
        deleted: None,
    };
    if let Err(e) = state
        .model
        .folders
        .put(&folder_key(&folder.workspace, &folder.id), &folder)
        .await
    {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let tree = Tree::new(tree.all().iter().cloned().chain([folder.clone()]));
    json(StatusCode::CREATED, &shown(&tree, &folder))
}

/// A folder renamed, moved, or both.
async fn change(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let _one = CHANGES.lock().await;
    let (tree, _) = read(state, &access.workspace.id).await;
    let Some(mut folder) = tree.get(id).cloned() else {
        return problem(StatusCode::NOT_FOUND, "no such folder");
    };
    if call.body.get("name").is_some() {
        match folder_name(crate::api::text(&call.body, "name")) {
            Ok(n) => folder.name = n,
            Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
        }
    }
    match named_folder(&call.body, "parent") {
        Ok(Some(parent)) => folder.parent = parent,
        Ok(None) => {}
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
    if let Err(e) = tree.may_place(Some(id), folder.parent.as_deref(), &folder.name) {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, &e);
    }
    folder.updated = now();
    folder.by = access.user.id.clone();
    if let Err(e) = state
        .model
        .folders
        .put(&folder_key(&folder.workspace, id), &folder)
        .await
    {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let tree = Tree::new(
        tree.all()
            .iter()
            .filter(|f| f.id != id)
            .cloned()
            .chain([folder.clone()]),
    );
    json(StatusCode::OK, &shown(&tree, &folder))
}

/// A folder deleted: the folders and workflows in it go to the folder it was in.
async fn remove(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let _one = CHANGES.lock().await;
    let (tree, places) = read(state, &access.workspace.id).await;
    let Some(mut folder) = tree.get(id).cloned() else {
        return problem(StatusCode::NOT_FOUND, "no such folder");
    };
    let up = folder.parent.clone();
    let inner: Vec<Folder> = tree
        .all()
        .iter()
        .filter(|f| f.parent.as_deref() == Some(id))
        .cloned()
        .collect();
    for f in &inner {
        let clash = tree
            .all()
            .iter()
            .any(|o| o.parent == up && o.id != id && o.name.to_lowercase() == f.name.to_lowercase());
        if clash {
            return problem(
                StatusCode::CONFLICT,
                &format!(
                    "{:?} would go up beside a folder of the same name: rename one first",
                    f.name
                ),
            );
        }
    }
    let moved = async {
        for mut f in inner.clone() {
            f.parent.clone_from(&up);
            f.updated = now();
            state
                .model
                .folders
                .put(&folder_key(&f.workspace, &f.id), &f)
                .await?;
        }
        let mut workflows = 0;
        for mut p in places.into_iter().filter(|p| p.folder.as_deref() == Some(id)) {
            p.folder.clone_from(&up);
            p.updated = now();
            state
                .model
                .places
                .put(&place_key(&p.workspace, &p.kind, &p.item), &p)
                .await?;
            workflows += 1;
        }
        folder.deleted = Some(now());
        folder.by = access.user.id.clone();
        state
            .model
            .folders
            .put(&folder_key(&folder.workspace, id), &folder)
            .await?;
        Ok::<_, String>(workflows)
    };
    match moved.await {
        Ok(workflows) => json(
            StatusCode::OK,
            &json!({ "deleted": id, "moved_up": { "folders": inner.len(), "workflows": workflows }, "to": up }),
        ),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// The place of an item, as kept, or a new one.
fn place_of(places: &[Place], access: &Access, kind: &str, item: &str) -> Place {
    places
        .iter()
        .find(|p| p.kind == kind && p.item == item)
        .cloned()
        .unwrap_or_else(|| Place {
            schema: SCHEMA,
            workspace: access.workspace.id.clone(),
            kind: kind.to_owned(),
            item: item.to_owned(),
            ..Place::default()
        })
}

async fn keep(state: &State, access: &Access, mut place: Place) -> Answer {
    place.updated = now();
    place.by = access.user.id.clone();
    if let Err(e) = state
        .model
        .places
        .put(&place_key(&place.workspace, &place.kind, &place.item), &place)
        .await
    {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(
        StatusCode::OK,
        &json!({ "kind": place.kind, "item": place.item, "folder": place.folder, "tags": place.tags }),
    )
}

async fn move_workflow(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::workflows::workflow_in(state, &access, id).await {
        return answer;
    }
    let folder = match named_folder(&call.body, "folder") {
        Ok(Some(f)) => f,
        Ok(None) => {
            return problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                "folder: the folder's id, or null for none",
            );
        }
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let _one = CHANGES.lock().await;
    let (tree, places) = read(state, &access.workspace.id).await;
    if let Some(f) = folder.as_deref()
        && tree.get(f).is_none()
    {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "folder: no such folder");
    }
    let mut place = place_of(&places, &access, "workflow", id);
    place.folder = folder;
    keep(state, &access, place).await
}

async fn tag_workflow(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::workflows::workflow_in(state, &access, id).await {
        return answer;
    }
    set_tags(state, call, &access, "workflow", id).await
}

async fn tag_credential(state: &State, call: &Call, name: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let (_, credentials) = live(state, &access.workspace.id).await;
    if !credentials.contains(name) {
        return problem(StatusCode::NOT_FOUND, "no such credential");
    }
    set_tags(state, call, &access, "credential", name).await
}

async fn set_tags(state: &State, call: &Call, access: &Access, kind: &str, item: &str) -> Answer {
    let new = match tags(call.body.get("tags").unwrap_or(&Value::Null)) {
        Ok(t) => t,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let _one = CHANGES.lock().await;
    let (_, places) = read(state, &access.workspace.id).await;
    if let Err(e) = workspace_tags_after(&places, kind, item, &new) {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, &e);
    }
    // A tag the workspace has already keeps its spelling.
    let known = tag_counts(places.iter());
    let mut place = place_of(&places, access, kind, item);
    place.tags = new
        .into_iter()
        .map(|t| known.get(&t.to_lowercase()).map_or(t, |(k, _, _)| k.clone()))
        .collect();
    keep(state, access, place).await
}

/// A tag renamed on every workflow and credential that has it (merged into another of the new name).
async fn rename_tag(state: &State, call: &Call, old: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let new = match tag(crate::api::text(&call.body, "name")) {
        Ok(t) => t,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &format!("name: {e}")),
    };
    retag(state, &access, old, Some(&new)).await
}

async fn remove_tag(state: &State, call: &Call, old: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    retag(state, &access, old, None).await
}

async fn retag(state: &State, access: &Access, old: &str, new: Option<&str>) -> Answer {
    let _one = CHANGES.lock().await;
    let (_, places) = read(state, &access.workspace.id).await;
    let lower = old.trim().to_lowercase();
    let mut changed = 0;
    for mut p in places
        .into_iter()
        .filter(|p| p.tags.iter().any(|t| t.to_lowercase() == lower))
    {
        p.tags.retain(|t| t.to_lowercase() != lower);
        if let Some(new) = new
            && !p.tags.iter().any(|t| t.to_lowercase() == new.to_lowercase())
        {
            p.tags.push(new.to_owned());
        }
        p.updated = now();
        p.by = access.user.id.clone();
        if let Err(e) = state
            .model
            .places
            .put(&place_key(&p.workspace, &p.kind, &p.item), &p)
            .await
        {
            return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
        }
        changed += 1;
    }
    if changed == 0 {
        return problem(StatusCode::NOT_FOUND, "no workflow or credential has that tag");
    }
    json(
        StatusCode::OK,
        &json!({ "tag": old, "renamed_to": new, "changed": changed }),
    )
}

/// The folder and tags of each of a workspace's workflows, for their list, and what the list's query narrows it to.
pub(crate) struct Listing {
    tree: Tree,
    places: Vec<Place>,
    filter: Filter,
}

impl Listing {
    pub(crate) async fn of(state: &State, workspace: &str, query: &str) -> Self {
        let (tree, places) = read(state, workspace).await;
        Self {
            tree,
            places,
            filter: Filter::from_query(query),
        }
    }

    /// A workflow's folder and tags put on its entry; `false` when the query leaves it out.
    pub(crate) fn place(&self, id: &str, name: &str, entry: &mut Value) -> bool {
        let place = self.places.iter().find(|p| p.kind == "workflow" && p.item == id);
        // A folder deleted (on another node, in the meantime) leaves its workflows at the top.
        let folder = place
            .and_then(|p| p.folder.as_deref())
            .filter(|f| self.tree.get(f).is_some());
        let tags = place.map(|p| p.tags.clone()).unwrap_or_default();
        if !self.filter.shows(&self.tree, name, folder, &tags) {
            return false;
        }
        if let Value::Object(map) = entry {
            map.insert("folder".to_owned(), json!(folder));
            map.insert("folder_path".to_owned(), json!(folder.map(|f| self.tree.path(f))));
            map.insert("tags".to_owned(), json!(tags));
        }
        true
    }
}

/// A credential renamed: its folder and tags go with it, kept under its new name, and its old name keeps none.
pub(crate) async fn credential_renamed(
    state: &State,
    access: &Access,
    from: &str,
    to: &str,
) -> Result<(), String> {
    let (_, places) = read(state, &access.workspace.id).await;
    let Some(old) = places.iter().find(|p| p.kind == "credential" && p.item == from) else {
        return Ok(());
    };
    let moved = Place {
        item: to.to_owned(),
        updated: now(),
        by: access.user.id.clone(),
        ..old.clone()
    };
    let left = Place {
        folder: None,
        tags: Vec::new(),
        updated: now(),
        by: access.user.id.clone(),
        ..old.clone()
    };
    for place in [moved, left] {
        state
            .model
            .places
            .put(&place_key(&place.workspace, &place.kind, &place.item), &place)
            .await?;
    }
    Ok(())
}

/// Each credential's tags put on its entry in a list.
pub(crate) async fn tag_credentials(state: &State, workspace: &str, list: &mut [Value]) {
    let (_, places) = read(state, workspace).await;
    for entry in list {
        let name = entry["name"].as_str().unwrap_or_default().to_owned();
        let tags = places
            .iter()
            .find(|p| p.kind == "credential" && p.item == name)
            .map(|p| p.tags.clone())
            .unwrap_or_default();
        if let Value::Object(map) = entry {
            map.insert("tags".to_owned(), json!(tags));
        }
    }
}
