// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Testing safely, through the API: a workspace's test list and test customers, read by its people and set by its
//! admins; a credential marked a production account (or not) by an admin; and the checks ([`super::checks`]).

use hyper::{Method, StatusCode};
use openduct_flow::Credential;
use openduct_flow::send_guard::accounts;
use serde_json::{Map, Value, json};

use super::{Testing, checks};
use crate::State;
use crate::api::access;
use crate::api_tokens::by_token;
use crate::http::{Answer, Call, json, problem};
use crate::model::{CredentialRecord, PRODUCTION, Role, credential_key, now};

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "testing", "settings"]) => settings(state, call).await,
        (&Method::PUT, ["api", "testing", "settings"]) => set_settings(state, call).await,
        (&Method::GET, ["api", "testing", "held"]) => checks::held(state, call).await,
        (&Method::GET, ["api", "testing", "seen"]) => checks::seen(state, call).await,
        (&Method::POST, ["api", "testing", "try"]) => checks::try_guard(state, call).await,
        _ => return None,
    })
}

/// A workspace's settings as the studio shows them: with its environment, and whether its sends are held.
fn shown(testing: &Testing, environment: Option<&str>) -> Value {
    let holds = matches!(environment, Some("development" | "test"));
    json!({
        "environment": environment, "holds": holds, "allow": testing.allow, "mark": testing.mark,
        "allow_raw": testing.allow_raw, "identities": testing.identities, "checks": testing.checks,
        "updated": testing.updated, "by": testing.by,
    })
}

async fn settings(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let testing = state.testing.of(&access.workspace.id).await;
    let delivery = state.cicd.delivery(&access.workspace.id).await;
    json(StatusCode::OK, &shown(&testing, delivery.environment.as_deref()))
}

/// The test list, the `[TEST]` mark, the hosts let through and the test customers, as an admin sets them: each
/// checked before it is kept, and the workspace's guard changed at once.
async fn set_settings(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if by_token(&access) {
        return problem(
            StatusCode::FORBIDDEN,
            "who a test workspace may reach is set in the studio, by an admin",
        );
    }
    let mut testing = state.testing.of(&access.workspace.id).await;
    let body = &call.body;
    if let Some(allow) = read(body, "allow") {
        match allow {
            Ok(a) => testing.allow = a,
            Err(_) => return unreadable("allow: { phones, emails, domains, chats }, each a list of texts"),
        }
    }
    if let Some(m) = body.get("mark") {
        match m.as_bool() {
            Some(m) => testing.mark = m,
            None => return unreadable("mark: true or false"),
        }
    }
    if let Some(hosts) = read(body, "allow_raw") {
        match hosts {
            Ok(h) => testing.allow_raw = tidy_hosts(h),
            Err(_) => return unreadable("allow_raw: a list of hosts, such as api.twilio.com"),
        }
    }
    if let Some(people) = read(body, "identities") {
        match people {
            Ok(p) => testing.identities = p,
            Err(_) => return unreadable("identities: a list of { name, phones, emails, ids }"),
        }
    }
    // The kept checks are only taken away here (Try the guard keeps them).
    if let Some(Value::Array(kept)) = body.get("checks") {
        let kept: Vec<&str> = kept.iter().filter_map(|c| c.get("workflow")?.as_str()).collect();
        testing.checks.retain(|c| kept.contains(&c.workflow.as_str()));
    }
    let delivery = state.cicd.delivery(&access.workspace.id).await;
    if let Err(e) = testing.guard(delivery.environment.as_deref()) {
        return unreadable(&e);
    }
    testing.updated = now();
    testing.by = access.user.email.clone();
    if let Err(e) = state.testing.settings.put(&access.workspace.id, &testing).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.testing.sync(&state.cicd).await;
    tracing::info!(workspace = %access.workspace.id, by = %access.user.email, "a workspace's test list changed");
    json(StatusCode::OK, &shown(&testing, delivery.environment.as_deref()))
}

/// A field of the body, read as `T`; none when it is not there.
fn read<T: serde::de::DeserializeOwned>(body: &Value, name: &str) -> Option<Result<T, serde_json::Error>> {
    body.get(name).cloned().map(serde_json::from_value)
}

fn unreadable(why: &str) -> Answer {
    problem(StatusCode::UNPROCESSABLE_ENTITY, why)
}

/// Hosts as they are compared: lower case, without a scheme or a path; at most 50.
fn tidy_hosts(hosts: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = hosts
        .iter()
        .map(|h| {
            let h = h.trim().to_ascii_lowercase();
            let h = h.split("://").last().unwrap_or_default();
            h.split('/').next().unwrap_or_default().to_owned()
        })
        .filter(|h| !h.is_empty())
        .collect();
    out.sort();
    out.dedup();
    out.truncate(50);
    out
}

/// What the credentials list says of a credential, for the send guard: whether it is marked a production account,
/// and what its keys tell of it (`live`, `test`, and in words).
pub(crate) fn marks(record: &CredentialRecord, held: Option<&Credential>, fields: &mut Map<String, Value>) {
    fields.insert("production".to_owned(), json!(record.production));
    if let Some(known) = held.and_then(accounts::known) {
        fields.insert(
            "recognised".to_owned(),
            json!({ "live": known.live(), "words": known.words() }),
        );
    }
}

/// `POST /api/credentials/<name>/production` `{production: true|false}`: an admin marks a credential a production
/// account, or takes the mark off.
pub(crate) async fn mark(state: &State, call: &Call, name: &str) -> Answer {
    let access = match access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(production) = call.body.get("production").and_then(Value::as_bool) else {
        return unreadable("production: true or false");
    };
    let key = credential_key(&access.workspace.id, PRODUCTION, name);
    let _ = state.model.credentials.refresh().await;
    let Some(mut record) = state
        .model
        .credentials
        .get(&key)
        .await
        .filter(|r| r.deleted.is_none())
    else {
        return problem(
            StatusCode::NOT_FOUND,
            &format!("there is no credential called {name:?}"),
        );
    };
    record.production = production;
    record.updated = now();
    if let Err(e) = state.model.credentials.put(&key, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    state.vault.refresh(&state.model).await;
    json(StatusCode::OK, &json!({ "name": name, "production": production }))
}

/// The credentials of a workspace that are production accounts, marked or known by their keys: what a push or a
/// promotion into a development or test workspace warns of, and the credentials page shows.
pub(crate) async fn production_credentials(state: &State, workspace: &str) -> Vec<String> {
    let _ = state.model.credentials.refresh().await;
    state
        .model
        .credentials
        .all()
        .await
        .into_iter()
        .map(|(_, c)| c)
        .filter(|c| c.workspace == workspace && c.environment == PRODUCTION && c.deleted.is_none())
        .filter(|c| {
            let held = state.vault.get(&c.workspace, &c.environment, &c.name);
            held.is_some_and(|h| accounts::production(&h, c.production)) || c.production
        })
        .map(|c| c.name)
        .collect()
}

/// What a push or promotion into `workspace` warns of: production accounts held by a development or test workspace.
pub(crate) async fn warnings(state: &State, workspace: &str, environment: Option<&str>) -> Vec<String> {
    let Some(env @ ("development" | "test")) = environment else {
        return Vec::new();
    };
    production_credentials(state, workspace)
        .await
        .into_iter()
        .map(|name| {
            format!(
                "this is a {env} workspace and {name} is a production account: its steps are refused until it is a \
                 test account's"
            )
        })
        .collect()
}
