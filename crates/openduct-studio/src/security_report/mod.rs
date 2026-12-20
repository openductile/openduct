// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The security report: what in an installation, or a workspace, is weaker than it could be - each finding how bad
//! it is, where, what it is and what to do. Worked out when asked, from what is kept; it changes nothing. A finding
//! names things (a workflow, a credential, a person, a setting), never a value: a key written into a step is named
//! by its step.

mod checks;
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;

use hyper::{Method, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::credential_sharing::names_in;
use crate::http::{Answer, Call, json, problem};
use crate::model::{PRODUCTION, Role, now};

pub(crate) use checks::{Setup, credential_findings, installation_findings, workflow_findings};

/// How bad a finding is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Severity {
    High,
    Medium,
    Low,
}

/// One thing to look at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Finding {
    pub severity: Severity,
    /// What kind it is, as `open-webhook` or `credential-unused`.
    pub code: &'static str,
    /// The workspace it is in; none for the installation's settings.
    pub workspace: Option<String>,
    /// What it is about: its kind, id and name.
    pub target: Value,
    /// What it is.
    pub text: String,
    /// What to do.
    pub fix: String,
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    if call.method != Method::GET || call.path != "/api/security-report" {
        return None;
    }
    Some(report(state, call).await)
}

/// `GET /api/security-report`: a workspace's, for its admins; with `scope=installation`, every workspace's and the
/// installation's settings, for the installation's admin.
async fn report(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let whole = call.query.split('&').any(|pair| pair == "scope=installation");
    if whole && !access.user.admin {
        return problem(StatusCode::FORBIDDEN, "the installation's report is its admin's");
    }
    let _ = state.model.refresh().await;
    let _ = state.model.pipelines.refresh().await;
    let _ = state.model.log_streams.refresh().await;
    let _ = state.cicd.tokens.table.refresh().await;
    let mut findings = Vec::new();
    let workspaces: Vec<String> = if whole {
        findings.extend(installation_findings(&setup(state)));
        findings.extend(installation_people(state).await);
        state
            .model
            .workspaces
            .all()
            .await
            .into_iter()
            .filter(|(_, w)| w.deleted.is_none())
            .map(|(id, _)| id)
            .collect()
    } else {
        vec![access.workspace.id.clone()]
    };
    for workspace in &workspaces {
        findings.extend(workspace_findings(state, workspace).await);
    }
    findings.sort_by(|a, b| (a.severity, &a.workspace, a.code).cmp(&(b.severity, &b.workspace, b.code)));
    let count = |s: Severity| findings.iter().filter(|f| f.severity == s).count();
    json(
        StatusCode::OK,
        &json!({
            "made": now(),
            "scope": if whole { "installation" } else { "workspace" },
            "high": count(Severity::High), "medium": count(Severity::Medium), "low": count(Severity::Low),
            "findings": findings,
        }),
    )
}

fn setup(state: &State) -> Setup {
    Setup {
        public_url: state.own_url.clone(),
        secure_cookies: state.secure_cookies,
        allow_private_network: state.allow_private_network,
        commands: state.commands.enabled(),
        shells: !state.commands.shells().is_empty(),
        ssh_trust_first_use: state.commands.ssh_trust_first_use,
        tools_unapproved: state.commands.tools_unapproved,
    }
}

/// The installation's admins without a second factor, and single sign-on that makes anyone an account.
async fn installation_people(state: &State) -> Vec<Finding> {
    let mut out = Vec::new();
    for (_, user) in state.model.users.all().await {
        if user.admin && user.deleted.is_none() && user.two_factor.is_none() && user.links.is_empty() {
            out.push(Finding {
                severity: Severity::High,
                code: "admin-without-two-factor",
                workspace: None,
                target: json!({ "kind": "person", "id": user.id, "name": user.email }),
                text: format!(
                    "{}, an admin of the installation, signs in with a password alone.",
                    user.email
                ),
                fix: "Turn on two-factor sign-in for them (Settings, Two-factor sign-in).".to_owned(),
            });
        }
    }
    // An identity provider that makes an account at a first sign-in, for people of any e-mail domain.
    for name in state
        .sign_in
        .as_ref()
        .map(crate::sign_in::SignIn::making_anyone)
        .unwrap_or_default()
    {
        out.push(Finding {
            severity: Severity::Medium,
            code: "sso-anyone",
            workspace: None,
            target: json!({ "kind": "setting", "name": format!("sign-in through {name}") }),
            text: format!(
                "Signing in through {name} makes an account for anyone it signs in, whatever their address."
            ),
            fix: "Name the e-mail domains that may sign in (email_domains), or stop making accounts at a first \
                  sign-in (create: false), in the sign-in file."
                .to_owned(),
        });
    }
    let streamed = state
        .model
        .log_streams
        .all()
        .await
        .iter()
        .any(|(_, d)| d.deleted.is_none() && d.on);
    if !streamed {
        out.push(Finding {
            severity: Severity::Low,
            code: "audit-kept-here-only",
            workspace: None,
            target: json!({ "kind": "setting", "name": "log streaming" }),
            text: "Audit entries are kept on this installation alone: someone who takes it over can read them first."
                .to_owned(),
            fix: "Stream them to a place of your own (Settings, Log streaming).".to_owned(),
        });
    }
    out
}

/// A workspace's findings: its people, its credentials, its workflows.
async fn workspace_findings(state: &State, workspace: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    let Some(ws) = state.model.workspaces.get(workspace).await else {
        return out;
    };
    let users = state.model.users.all().await;
    if !ws.two_factor_required {
        for (_, m) in state.model.members.all().await {
            if m.workspace != workspace || m.deleted.is_some() || m.role != Role::Admin {
                continue;
            }
            let Some((_, user)) = users.iter().find(|(_, u)| u.id == m.user) else {
                continue;
            };
            if user.two_factor.is_none() && user.links.is_empty() && user.deleted.is_none() {
                out.push(Finding {
                    severity: Severity::Medium,
                    code: "member-without-two-factor",
                    workspace: Some(workspace.to_owned()),
                    target: json!({ "kind": "person", "id": user.id, "name": user.email }),
                    text: format!(
                        "{}, an admin of {}, signs in with a password alone.",
                        user.email, ws.name
                    ),
                    fix: "Require two-factor sign-in in this workspace (Members).".to_owned(),
                });
            }
        }
    }
    let mut named = BTreeSet::new();
    for (_, w) in state.model.workflows.all().await {
        if w.workspace != workspace || w.deleted.is_some() {
            continue;
        }
        let definition = crate::workflows::definition_of(state, &w).await;
        named.extend(names_in(&definition));
        if let Ok(read) = crate::custom_apps::read(workspace, &definition, Some(&w.id)) {
            out.extend(workflow_findings(workspace, &w, &read, &definition));
        }
    }
    for (_, p) in state.model.pipelines.all().await {
        if p.workspace == workspace && p.deleted.is_none() {
            named.extend(checks::pipeline_names(&p.source));
        }
    }
    for (_, c) in state.model.credentials.all().await {
        if c.workspace != workspace || c.environment != PRODUCTION || c.deleted.is_some() {
            continue;
        }
        let held = state.vault.get(workspace, PRODUCTION, &c.name);
        out.extend(credential_findings(&c, held.as_ref(), &named));
    }
    out.extend(token_findings(state, workspace).await);
    out
}

/// API tokens that last more than a year.
async fn token_findings(state: &State, workspace: &str) -> Vec<Finding> {
    let year_on = now() + 365 * 24 * 3600;
    state
        .cicd
        .tokens
        .table
        .all()
        .await
        .into_iter()
        .filter(|(_, t)| t.workspace == workspace && t.revoked.is_none() && t.expires > year_on)
        .map(|(_, t)| Finding {
            severity: Severity::Low,
            code: "token-long-lived",
            workspace: Some(workspace.to_owned()),
            target: json!({ "kind": "token", "id": t.id, "name": t.name }),
            text: format!(
                "The API token {:?} ({}) works for more than a year.",
                t.name, t.by_email
            ),
            fix: "Make tokens that expire within a year, and replace them as they do.".to_owned(),
        })
        .collect()
}
