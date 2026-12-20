// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's versions by name, side by side, and one brought back. Every save is a version already; here a
//! version is given a name and a note (`Before the Black Friday change`), two versions are compared (see
//! [`compare`]), and an earlier one is restored - saved again as the newest, so nothing in between is lost.
//!
//! - `PUT /api/workflows/<id>/versions/<n>/name` `{name, note}` (an empty name takes it off).
//! - `GET /api/workflows/<id>/compare?from=<n>&to=<n>` (`to`: the newest; `from`: the one before `to`).
//! - `POST /api/workflows/<id>/versions/<n>/restore`.

mod compare;

use std::collections::HashMap;

use hyper::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::api::{Access, access};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, SCHEMA, Version, WorkflowRecord, now, version_key};

/// Where versions' names are kept.
pub(crate) const VERSION_NAMES: &str = "__openduct.model.version-names";
/// The longest name and note, in characters.
const MAX_NAME: usize = 80;
const MAX_NOTE: usize = 500;

/// A version's name and note.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct VersionName {
    pub schema: u32,
    pub workflow: String,
    pub number: u64,
    pub name: String,
    #[serde(default)]
    pub note: String,
    pub by: String,
    pub at: u64,
    #[serde(default)]
    pub deleted: Option<u64>,
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::PUT, ["api", "workflows", id, "versions", n, "name"]) => name(state, call, id, n).await,
        (&Method::GET, ["api", "workflows", id, "compare"]) => compared(state, call, id).await,
        (&Method::POST, ["api", "workflows", id, "versions", n, "restore"]) => {
            restore(state, call, id, n).await
        }
        _ => return None,
    })
}

/// The names of a workflow's versions, by number.
pub(crate) async fn names_of(state: &State, workflow: &str) -> HashMap<u64, VersionName> {
    let _ = state.model.version_names.refresh().await;
    state
        .model
        .version_names
        .all()
        .await
        .into_iter()
        .map(|(_, v)| v)
        .filter(|v| v.workflow == workflow && v.deleted.is_none())
        .map(|v| (v.number, v))
        .collect()
}

/// A name and a note, checked: a name of at most [`MAX_NAME`] characters, a note of at most [`MAX_NOTE`].
fn named(body: &Value) -> Result<(String, String), String> {
    let name = crate::api::text(body, "name")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let note = crate::api::text(body, "note").trim().to_owned();
    if name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(format!("name: at most {MAX_NAME} characters"));
    }
    if note.chars().count() > MAX_NOTE {
        return Err(format!("note: at most {MAX_NOTE} characters"));
    }
    if name.is_empty() && !note.is_empty() {
        return Err("name: a version with a note has a name too".to_owned());
    }
    Ok((name, note))
}

/// A version's number from the path; refused when the workflow has no such version.
fn number(n: &str, newest: u64) -> Result<u64, Answer> {
    n.parse::<u64>()
        .ok()
        .filter(|n| (1..=newest).contains(n))
        .ok_or_else(|| {
            problem(
                StatusCode::NOT_FOUND,
                &format!("no such version: v1 to v{newest}"),
            )
        })
}

async fn workflow(
    state: &State,
    call: &Call,
    id: &str,
    need: Role,
) -> Result<(Access, WorkflowRecord), Answer> {
    let access = access(state, call, need).await?;
    let record = crate::workflows::workflow_in(state, &access, id).await?;
    Ok((access, record))
}

async fn name(state: &State, call: &Call, id: &str, n: &str) -> Answer {
    let (access, record) = match workflow(state, call, id, Role::Editor).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let number = match number(n, record.version) {
        Ok(n) => n,
        Err(answer) => return answer,
    };
    let (name, note) = match named(&call.body) {
        Ok(named) => named,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let names = names_of(state, id).await;
    if !name.is_empty()
        && let Some(other) = names
            .values()
            .find(|v| v.number != number && v.name.to_lowercase() == name.to_lowercase())
    {
        return problem(
            StatusCode::CONFLICT,
            &format!("v{} is called {:?} already", other.number, other.name),
        );
    }
    let kept = VersionName {
        schema: SCHEMA,
        workflow: id.to_owned(),
        number,
        name: name.clone(),
        note: note.clone(),
        by: access.user.email.clone(),
        at: now(),
        deleted: name.is_empty().then(now),
    };
    if let Err(e) = state
        .model
        .version_names
        .put(&version_key(id, number), &kept)
        .await
    {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(
        StatusCode::OK,
        &json!({ "number": number, "name": (!name.is_empty()).then_some(name), "note": note }),
    )
}

/// A version's definition, by number.
async fn definition_at(state: &State, access: &Access, id: &str, number: u64) -> Result<Value, Answer> {
    let _ = state.model.versions.refresh().await;
    let version = state
        .model
        .versions
        .get(&version_key(id, number))
        .await
        .ok_or_else(|| problem(StatusCode::NOT_FOUND, &format!("no version {number}")))?;
    state
        .model
        .definition(&access.workspace.id, &version.hash)
        .await
        .ok_or_else(|| {
            problem(
                StatusCode::NOT_FOUND,
                &format!("version {number} has no definition"),
            )
        })
}

fn query_number(query: &str, key: &str) -> Option<String> {
    query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.to_owned())
}

async fn compared(state: &State, call: &Call, id: &str) -> Answer {
    let (access, record) = match workflow(state, call, id, Role::Viewer).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    let to = match query_number(&call.query, "to") {
        Some(n) => match number(&n, record.version) {
            Ok(n) => n,
            Err(answer) => return answer,
        },
        None => record.version,
    };
    let from = match query_number(&call.query, "from") {
        Some(n) => match number(&n, record.version) {
            Ok(n) => n,
            Err(answer) => return answer,
        },
        None => to.saturating_sub(1).max(1),
    };
    let (old, new) = match (
        definition_at(state, &access, id, from).await,
        definition_at(state, &access, id, to).await,
    ) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(answer), _) | (_, Err(answer)) => return answer,
    };
    let names = names_of(state, id).await;
    let side = |n: u64| {
        let named = names.get(&n);
        json!({ "number": n, "name": named.map(|v| &v.name), "note": named.map(|v| &v.note) })
    };
    let compared = compare::compare(&old, &new);
    json(
        StatusCode::OK,
        &json!({ "from": side(from), "to": side(to), "compared": compared }),
    )
}

/// An earlier version saved again as the newest: the versions in between are kept.
async fn restore(state: &State, call: &Call, id: &str, n: &str) -> Answer {
    let (access, mut record) = match workflow(state, call, id, Role::Editor).await {
        Ok(found) => found,
        Err(answer) => return answer,
    };
    if let Err(answer) = crate::cicd::studio_edit(state, &access).await {
        return answer; // a workspace that takes changes only by push or promotion
    }
    // custom roles: a workflow that is on runs what is saved - restoring a version is publishing.
    if let Err(answer) = crate::roles::publishing(&access, record.active) {
        return answer;
    }
    let number = match number(n, record.version) {
        Ok(n) => n,
        Err(answer) => return answer,
    };
    let definition = match definition_at(state, &access, id, number).await {
        Ok(d) => d,
        Err(answer) => return answer,
    };
    // Still a workflow as the studio reads it today (an app it named may be gone).
    if let Err(e) = crate::custom_apps::workflow(&access.workspace.id, &definition, Some(id)) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("v{number} cannot be restored as it is: {e}"),
        );
    }
    let hash = match state
        .model
        .keep_definition(&access.workspace.id, &definition)
        .await
    {
        Ok(h) => h,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    if hash == record.hash {
        return json(
            StatusCode::OK,
            &json!({ "version": record.version, "unchanged": true, "restored": number }),
        );
    }
    record.version += 1;
    record.hash.clone_from(&hash);
    record.name = definition
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(&record.name)
        .to_owned();
    record.updated = now();
    let key = version_key(id, record.version);
    let named = names_of(state, id).await.remove(&number).map(|v| v.name);
    let (by, token) = crate::cicd::made_by(state, &access).await;
    let kept = async {
        state
            .model
            .versions
            .put(
                &key,
                &Version {
                    schema: SCHEMA,
                    workflow: id.to_owned(),
                    number: record.version,
                    hash,
                    created: now(),
                    by: access.user.id.clone(),
                },
            )
            .await?;
        state
            .cicd
            .sources
            .put(
                &key,
                &crate::cicd::VersionSource {
                    schema: SCHEMA,
                    workflow: id.to_owned(),
                    number: record.version,
                    source: "rollback".to_owned(),
                    token: token.as_ref().map(|(name, _)| name.clone()),
                    token_id: token.as_ref().map(|(_, id)| id.clone()),
                    by,
                    detail: Some(match &named {
                        Some(name) => format!("to v{number} ({name})"),
                        None => format!("to v{number}"),
                    }),
                    at: now(),
                },
            )
            .await?;
        state.model.workflows.put(id, &record).await
    };
    if let Err(e) = kept.await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.manager.sync(state).await;
    json(
        StatusCode::OK,
        &json!({ "version": record.version, "restored": number, "active": record.active }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_and_a_note_are_checked() {
        assert_eq!(
            named(&json!({ "name": "  Before   Black Friday ", "note": " checked " })).unwrap(),
            ("Before Black Friday".to_owned(), "checked".to_owned())
        );
        assert_eq!(
            named(&json!({})).unwrap(),
            (String::new(), String::new()),
            "taken off"
        );
        assert!(
            named(&json!({ "name": "x".repeat(81) }))
                .unwrap_err()
                .contains("80")
        );
        assert!(
            named(&json!({ "name": "a", "note": "x".repeat(501) }))
                .unwrap_err()
                .contains("500")
        );
        assert!(named(&json!({ "note": "why" })).unwrap_err().contains("name too"));
    }

    #[test]
    fn a_version_number_is_one_the_workflow_has() {
        assert_eq!(number("2", 3).ok(), Some(2));
        for wrong in ["0", "4", "x", "-1"] {
            assert_eq!(number(wrong, 3).unwrap_err().status(), StatusCode::NOT_FOUND);
        }
        assert_eq!(query_number("from=2&to=3", "to").as_deref(), Some("3"));
        assert_eq!(query_number("from=2", "to"), None);
    }
}
