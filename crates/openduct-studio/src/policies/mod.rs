// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Policies: which kinds of steps, which apps and which kinds of credentials a workspace may use. The installation
//! has one, for every workspace, and each workspace may have its own: both apply. Only the installation's admin
//! sets them; everyone in a workspace reads what applies to it.
//!
//! A workflow is checked wherever it is read to be run - saved, checked, tested, previewed, turned on, started by
//! its trigger on any node, called by a webhook, a chat, a form or MCP, pushed or promoted: a step a policy refuses
//! stops it there, and a workflow that is on stops running when a policy comes to refuse it. A credential of a
//! refused kind cannot be made, named in a workflow that is saved, or read by a run or a pipeline.

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{LazyLock, RwLock};

use hyper::{Method, StatusCode};
use openduct_flow::app_files::{self, custom};
use openduct_flow::{STEP_KINDS, Workflow};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::api::{access, changing, signed_in};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, SCHEMA, now};

pub(crate) const POLICIES: &str = "__openduct.model.policies";
/// The scope of the policy for every workspace.
pub(crate) const INSTALLATION: &str = "installation";
/// The most names a rule lists.
const MOST_NAMES: usize = 500;

/// How a rule takes its names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    /// Everything.
    #[default]
    All,
    /// Only what it names.
    Only,
    /// All but what it names.
    Except,
}

/// One rule of a policy: of steps, apps or credential kinds.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rule {
    #[serde(default)]
    pub mode: Mode,
    #[serde(default)]
    pub names: BTreeSet<String>,
}

impl Rule {
    pub(crate) fn allows(&self, name: &str) -> bool {
        match self.mode {
            Mode::All => true,
            Mode::Only => self.names.contains(name),
            Mode::Except => !self.names.contains(name),
        }
    }
}

/// The policy of the installation, or of one workspace.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Policy {
    pub schema: u32,
    /// [`INSTALLATION`], or a workspace's id.
    pub scope: String,
    #[serde(default)]
    pub steps: Rule,
    #[serde(default)]
    pub apps: Rule,
    #[serde(default)]
    pub credentials: Rule,
    pub updated: u64,
    pub by: String,
    #[serde(default)]
    pub deleted: Option<u64>,
}

/// The policies this node holds, by scope: brought up to date with the log every few seconds, and at once on a change
/// made here.
static HELD: LazyLock<RwLock<BTreeMap<String, Policy>>> = LazyLock::new(RwLock::default);

/// This node's policies made `all` (those not removed).
pub(crate) fn hold(all: impl IntoIterator<Item = Policy>) {
    let all: BTreeMap<String, Policy> = all
        .into_iter()
        .filter(|p| p.deleted.is_none())
        .map(|p| (p.scope.clone(), p))
        .collect();
    if let Ok(mut held) = HELD.write() {
        *held = all;
    }
}

/// One more policy held, beside the others: for tests, which share this node's policies.
#[cfg(test)]
pub(crate) fn hold_also(policy: Policy) {
    if let Ok(mut held) = HELD.write() {
        held.insert(policy.scope.clone(), policy);
    }
}

/// Brings this node's policies up to date with the log.
pub(crate) async fn sync(state: &State) {
    if let Err(e) = state.model.policies.refresh().await {
        tracing::warn!(error = e, "cannot read the policies");
        return;
    }
    hold(state.model.policies.all().await.into_iter().map(|(_, p)| p));
}

/// The policies that apply to `workspace`: the installation's, then its own. None when they cannot be read - which
/// refuses everything.
fn applying(workspace: &str) -> Option<Vec<Policy>> {
    let held = HELD.read().ok()?;
    Some(
        [INSTALLATION, workspace]
            .iter()
            .filter_map(|scope| held.get(*scope).cloned())
            .collect(),
    )
}

fn whose(scope: &str) -> &'static str {
    if scope == INSTALLATION {
        "the installation's policy"
    } else {
        "this workspace's policy"
    }
}

/// Why `workspace` may not use a step of kind `kind` (a kind of step, or an app), if it may not.
pub(crate) fn step_refused(workspace: &str, kind: &str) -> Option<String> {
    match applying(workspace) {
        Some(policies) => step_refused_by(&policies, kind),
        None => Some("the policies cannot be read: nothing runs until they are".to_owned()),
    }
}

/// Why `policies` refuse a step of kind `kind`, if they do.
pub(crate) fn step_refused_by(policies: &[Policy], kind: &str) -> Option<String> {
    let step = STEP_KINDS.contains(&kind);
    policies.iter().find_map(|p| {
        let allowed = if step {
            p.steps.allows(kind)
        } else {
            p.apps.allows(kind)
        };
        (!allowed).then(|| {
            let what = if step { "step" } else { "app" };
            format!(
                "{what} {kind:?} is not allowed here: {} limits it",
                whose(&p.scope)
            )
        })
    })
}

/// A workflow `workspace` may run: none of its steps, nested or tools, refused.
pub(crate) fn allows(workspace: &str, workflow: &Workflow) -> Result<(), String> {
    match workflow.kinds.iter().find_map(|k| step_refused(workspace, k)) {
        Some(why) => Err(why),
        None => Ok(()),
    }
}

/// Why `workspace` may not use a credential of kind `kind`, if it may not.
pub(crate) fn credential_refused(workspace: &str, kind: &str) -> Option<String> {
    match applying(workspace) {
        Some(policies) => credential_refused_by(&policies, kind),
        None => Some("the policies cannot be read: no credential is used until they are".to_owned()),
    }
}

/// Why `policies` refuse a credential of kind `kind`, if they do.
pub(crate) fn credential_refused_by(policies: &[Policy], kind: &str) -> Option<String> {
    policies.iter().find_map(|p| {
        (!p.credentials.allows(kind)).then(|| {
            format!(
                "a credential of kind {kind:?} is not allowed here: {} limits it",
                whose(&p.scope)
            )
        })
    })
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "policy"]) => applying_here(state, call).await,
        (&Method::GET, ["api", "policies"]) => list(state, call).await,
        (&Method::PUT, ["api", "policies", scope]) => save(state, call, scope).await,
        (&Method::DELETE, ["api", "policies", scope]) => remove(state, call, scope).await,
        _ => return None,
    })
}

fn shown(p: &Policy) -> Value {
    json!({ "scope": p.scope, "steps": p.steps, "apps": p.apps, "credentials": p.credentials, "updated": p.updated })
}

/// `GET /api/policy`: what applies to the asker's workspace.
async fn applying_here(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(policies) = applying(&access.workspace.id) else {
        return problem(StatusCode::SERVICE_UNAVAILABLE, "the policies cannot be read");
    };
    let of = |scope: &str| policies.iter().find(|p| p.scope == scope).map(shown);
    json(
        StatusCode::OK,
        &json!({ "installation": of(INSTALLATION), "workspace": of(&access.workspace.id) }),
    )
}

async fn installation_admin(state: &State, call: &Call, change: bool) -> Result<String, Answer> {
    let (user, _) = if change {
        changing(state, call).await?
    } else {
        signed_in(state, call).await?
    };
    if user.admin {
        Ok(user.id)
    } else {
        Err(problem(
            StatusCode::FORBIDDEN,
            "policies are the installation's admin's to set",
        ))
    }
}

/// `GET /api/policies`: every policy, and what a rule may name.
async fn list(state: &State, call: &Call) -> Answer {
    if let Err(answer) = installation_admin(state, call, false).await {
        return answer;
    }
    sync(state).await;
    let all: Vec<Value> = HELD
        .read()
        .map(|held| held.values().map(shown).collect())
        .unwrap_or_default();
    let mut credentials: Vec<&str> = openduct_flow::apps::credential_kinds()
        .iter()
        .map(|k| k.kind)
        .collect();
    credentials.sort_unstable();
    json(
        StatusCode::OK,
        &json!({ "policies": all, "steps": STEP_KINDS, "credentials": credentials }),
    )
}

/// Whether `name` is an app `scope`'s workflows could use.
fn an_app(scope: &str, name: &str) -> bool {
    let known = || openduct_flow::apps::app(name).is_some() || app_files::find(name).is_some();
    if scope == INSTALLATION {
        known()
    } else {
        custom::within(scope, known)
    }
}

/// Whether `name` is a kind of credential `scope` could keep.
fn a_credential_kind(scope: &str, name: &str) -> bool {
    openduct_flow::apps::credential_kind(name).is_some()
        || (scope != INSTALLATION && custom::owner_of_kind(name).as_deref() == Some(scope))
}

/// One rule of a request, checked: every name one the rule can mean - a name misspelt would limit nothing.
fn rule(body: &Value, field: &str, known: &dyn Fn(&str) -> bool) -> Result<Rule, String> {
    let Some(given) = body.get(field) else {
        return Ok(Rule::default());
    };
    let rule: Rule = serde_json::from_value(given.clone())
        .map_err(|_| format!("{field}: {{\"mode\": \"all\" | \"only\" | \"except\", \"names\": [...]}}"))?;
    if rule.names.len() > MOST_NAMES {
        return Err(format!("{field}: at most {MOST_NAMES} names"));
    }
    if rule.mode == Mode::All && !rule.names.is_empty() {
        return Err(format!("{field}: names are for \"only\" and \"except\""));
    }
    if let Some(unknown) = rule.names.iter().find(|n| n.len() > 80 || !known(n)) {
        let unknown: String = unknown.chars().take(80).collect();
        return Err(format!("{field}: {unknown:?} is not one"));
    }
    Ok(rule)
}

/// The policy a request describes for `scope`, checked.
pub(crate) fn checked(scope: &str, body: &Value) -> Result<(Rule, Rule, Rule), String> {
    Ok((
        rule(body, "steps", &|n| STEP_KINDS.contains(&n))?,
        rule(body, "apps", &|n| an_app(scope, n))?,
        rule(body, "credentials", &|n| a_credential_kind(scope, n))?,
    ))
}

async fn scope_known(state: &State, scope: &str) -> bool {
    scope == INSTALLATION
        || state
            .model
            .workspaces
            .get(scope)
            .await
            .is_some_and(|w| w.deleted.is_none())
}

/// `PUT /api/policies/<scope>`: the installation's policy, or a workspace's, set.
async fn save(state: &State, call: &Call, scope: &str) -> Answer {
    let by = match installation_admin(state, call, true).await {
        Ok(by) => by,
        Err(answer) => return answer,
    };
    if !scope_known(state, scope).await {
        return problem(StatusCode::NOT_FOUND, "no such workspace");
    }
    let (steps, apps, credentials) = match checked(scope, &call.body) {
        Ok(rules) => rules,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let policy = Policy {
        schema: SCHEMA,
        scope: scope.to_owned(),
        steps,
        apps,
        credentials,
        updated: now(),
        by,
        deleted: None,
    };
    if let Err(e) = state.model.policies.put(scope, &policy).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    sync(state).await;
    state.manager.sync(state).await; // workflows it refuses stop running here at once
    json(StatusCode::OK, &shown(&policy))
}

/// `DELETE /api/policies/<scope>`: that policy gone; what it limited, allowed.
async fn remove(state: &State, call: &Call, scope: &str) -> Answer {
    if let Err(answer) = installation_admin(state, call, true).await {
        return answer;
    }
    let _ = state.model.policies.refresh().await;
    let Some(mut policy) = state
        .model
        .policies
        .get(scope)
        .await
        .filter(|p| p.deleted.is_none())
    else {
        return problem(StatusCode::NOT_FOUND, "no policy here");
    };
    policy.deleted = Some(now());
    policy.updated = now();
    if let Err(e) = state.model.policies.put(scope, &policy).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    sync(state).await;
    state.manager.sync(state).await;
    json(StatusCode::OK, &json!({ "removed": scope }))
}
