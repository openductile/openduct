// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The audit log: who changed what, when, and from where.
//!
//! Every request that changes something - a workflow saved, turned on or deleted, a credential added, a member's role
//! changed, a token made, a run started by hand - is written down once it has been answered: who made it (a person,
//! or an API token and its maker), what it did, to what, in which workspace, from which address, and how it was
//! answered. Signing in is written down too, and so is a sign-in that was refused.
//!
//! **One place.** The studio's every request passes [`crate::api::route`]; [`before`] reads who is asking before the
//! request is handled (a request that signs out, or deletes its own account, can no longer say afterwards) and
//! [`after`] writes the entry. A new request that changes something is therefore audited without its author doing
//! anything: only what is listed in [`NOT_CHANGES`] - tries and checks that keep nothing - is left out.
//!
//! **What is never written:** a secret. An entry holds names - a credential's, a workflow's, a member's address - and
//! the few words that say what was done (`active`, a `role`). A request's body is not kept.
//!
//! **Where.** On the broker, as everything of the studio's is: one topic for each workspace
//! (`__openduct.audit.<workspace>`), so a workspace's admins read their own and no other's, and one for the
//! installation (`__openduct.audit`: the first setup, sign-ins). A topic is only ever added to: the studio has no
//! request that changes or removes an entry. Entries are kept [`KEPT_DAYS`] days.
//!
//! **If it cannot be written** (the broker is out of reach), the request has already been done: the failure is
//! logged as an error with the entry, so it is in the node's own log.

use hyper::{Method, StatusCode};
use openduct_broker::client::{ClientError, Outgoing};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, new_id};
use crate::workflows::now_ms;

/// The installation's own entries: its first setup, and sign-ins.
pub(crate) const INSTALLATION: &str = "__openduct.audit";
/// How long an entry is kept.
pub(crate) const KEPT_DAYS: i64 = 400;
/// The most entries one request reads.
const MOST: i64 = 500;
/// The longest a name or an address taken from a request is kept.
const NAME: usize = 200;

/// A workspace's audit topic.
pub(crate) fn topic_of(workspace: &str) -> String {
    format!("{INSTALLATION}.{workspace}")
}

/// Requests that are not `GET` and yet change nothing: a try, a check, a preview. Each is the path's segments after
/// `/api/`, `*` standing for one of them.
const NOT_CHANGES: &[&[&str]] = &[
    &["workflows", "*", "test"],
    &["workflows", "*", "preview"],
    &["workflows", "*", "chat"],
    &["pipelines", "check"],
    &["pipelines", "test"],
    &["pipelines", "preview"],
    &["schedule"],
    &["assistant", "build"],
    &["credentials", "*", "test"],
    &["yaml", "written"],
    &["yaml", "read"],
    &["apps", "custom", "check"],
    &["workspaces", "*", "alerts", "test"],
];

/// What a request is, read before it is handled.
pub(crate) struct Asked {
    method: Method,
    path: String,
    address: String,
    workspace: Option<String>,
    by: Value,
    said: Value,
    /// The name of the workflow the request is about, read before it is handled: afterwards a deleted one has none.
    workflow: Option<String>,
}

fn segments(path: &str) -> Vec<&str> {
    path.strip_prefix("/api/")
        .unwrap_or_default()
        .split('/')
        .filter(|s| !s.is_empty())
        .collect()
}

fn matches(pattern: &[&str], path: &[&str]) -> bool {
    pattern.len() == path.len() && pattern.iter().zip(path).all(|(p, s)| *p == "*" || p == s)
}

fn cut(text: &str) -> String {
    text.chars().take(NAME).collect()
}

/// Whether a request is one the log keeps: it changes something, through the studio's API.
fn audited(method: &Method, path: &str) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) || !path.starts_with("/api/") {
        return false;
    }
    let parts = segments(path);
    !NOT_CHANGES.iter().any(|p| matches(p, &parts))
}

/// A push that only says what it would change (`openduct workflow diff`: `dry_run`) changes nothing, as a preview
/// does: it is not kept, nor named a push.
fn only_shows(path: &str, body: &Value) -> bool {
    segments(path).as_slice() == ["cicd", "push"]
        && body.get("dry_run").and_then(Value::as_bool) == Some(true)
}

/// The few words of a request's body that say what was done - never its secrets: names, an address, a role, on or
/// off.
fn said(body: &Value) -> Value {
    let mut kept = serde_json::Map::new();
    for name in [
        "name",
        "email",
        "role",
        "kind",
        "workflow",
        "version",
        "environment",
        "to",
        "mode",
        "reason", // installation: why runs were held
    ] {
        if let Some(text) = body.get(name).and_then(Value::as_str) {
            kept.insert(name.to_owned(), json!(cut(text)));
        }
    }
    if let Some(on) = body.get("active").and_then(Value::as_bool) {
        kept.insert("active".to_owned(), json!(on));
    }
    // Keep nothing: what was kept deleted, as the admin confirmed.
    if let Some(yes) = body.get("delete_kept").and_then(Value::as_bool) {
        kept.insert("delete_kept".to_owned(), json!(yes));
    }
    // installation: runs held, or released.
    if let Some(on) = body.get("held").and_then(Value::as_bool) {
        kept.insert("held".to_owned(), json!(on));
    }
    if let Some(name) = body.pointer("/definition/name").and_then(Value::as_str) {
        kept.insert("name".to_owned(), json!(cut(name)));
    }
    Value::Object(kept)
}

/// Who is asking, and for which workspace: an API token (and its maker), else the person signed in. None of it is
/// checked here beyond what tells who it is - whether the request is allowed is the request's own to decide, and its
/// answer is in the entry.
async fn who(state: &State, call: &Call) -> (Value, Option<String>) {
    // installation: a program with the installation's token, for no workspace.
    if let Some(token) = crate::installation::named(state, call) {
        return (token, None);
    }
    if let Some((token, workspace)) = crate::api_tokens::named(state, call).await {
        return (token, Some(workspace));
    }
    // embedding: a person in a frame of another site.
    if let Some((framed, workspace)) = crate::embed::named(state, call).await {
        return (framed, Some(workspace));
    }
    let Ok((user, _)) = crate::api::signed_in(state, call).await else {
        return (json!({ "kind": "nobody" }), call.workspace.clone());
    };
    // unattended setup: the admin token, named as the token it is.
    let by = crate::install::named(state, call).unwrap_or_else(
        || json!({ "kind": "person", "id": user.id, "email": user.email, "name": user.name }),
    );
    let workspace = match &call.workspace {
        Some(id) => Some(id.clone()),
        None => state
            .model
            .workspaces_of(&user)
            .await
            .into_iter()
            .next()
            .map(|(w, _)| w.id),
    };
    (by, workspace)
}

/// Reads who is asking and what, when the request is one the log keeps.
pub(crate) async fn before(state: &State, call: &Call) -> Option<Asked> {
    if !audited(&call.method, &call.path) || only_shows(&call.path, &call.body) {
        return None;
    }
    let (by, workspace) = who(state, call).await;
    // A workflow is named in an entry, not only numbered - and only when it is this workspace's own.
    let workflow = match segments(&call.path).as_slice() {
        ["workflows", id, ..] => state
            .model
            .workflows
            .get(id)
            .await
            .filter(|w| Some(&w.workspace) == workspace.as_ref())
            .map(|w| cut(&w.name)),
        _ => None,
    };
    let mut said = said(&call.body);
    // two-factor sign-in: the code step names its person by its ticket, not by an address it sends.
    if call.path == "/api/sign-in/code"
        && let (Some(email), Some(kept)) = (
            crate::two_factor::ticket_email(state, &call.body),
            said.as_object_mut(),
        )
    {
        kept.insert("email".to_owned(), json!(cut(&email)));
    }
    Some(Asked {
        method: call.method.clone(),
        path: call.path.clone(),
        address: call.peer.to_string(),
        workspace,
        by,
        said,
        workflow,
    })
}

/// What a request did, in two words, and what it did it to: `workflow.saved`, `credential.added`,
/// `member.removed`. A request this does not know by name is still kept, named by its method and path.
pub(crate) fn action_of(method: &Method, path: &str, said: &Value) -> (String, Value) {
    let parts = segments(path);
    let target = |kind: &str, id: Option<&&str>| json!({ "kind": kind, "id": id.map(|s| cut(s)) });
    let verb = match *method {
        Method::POST => "added",
        Method::PUT | Method::PATCH => "changed",
        Method::DELETE => "removed",
        _ => "called",
    };
    let named = match parts.as_slice() {
        ["setup"] => Some(("installation.set-up".to_owned(), target("installation", None))),
        // Keep nothing: what the installation keeps, switched.
        ["installation", "keeping"] => Some((
            "installation.keeping-changed".to_owned(),
            target("installation", None),
        )),
        // installation: runs held, or released.
        ["installation", "hold"] => {
            let on = said.get("held").and_then(Value::as_bool).unwrap_or(false);
            Some((
                format!("installation.{}", if on { "held" } else { "released" }),
                target("installation", None),
            ))
        }
        ["sign-in"] => Some(("account.signed-in".to_owned(), target("account", None))),
        ["sign-in", "code"] => Some(("account.signed-in".to_owned(), target("account", None))),
        ["two-factor", "confirm"] => Some(("account.two-factor-on".to_owned(), target("account", None))),
        ["two-factor", "off"] => Some(("account.two-factor-off".to_owned(), target("account", None))),
        ["two-factor", "recovery-codes"] => {
            Some(("account.recovery-codes-made".to_owned(), target("account", None)))
        }
        ["two-factor", "reset"] => Some(("account.two-factor-reset".to_owned(), target("account", None))),
        ["workspaces", id, "two-factor"] => Some((
            "workspace.two-factor-required".to_owned(),
            target("workspace", Some(id)),
        )),
        ["sign-out"] => Some(("account.signed-out".to_owned(), target("account", None))),
        ["roles"] => Some(("role.added".to_owned(), target("role", None))), // custom roles
        ["log-streams"] => Some(("log-stream.added".to_owned(), target("log-stream", None))), // log streaming
        ["log-streams", id] => Some((format!("log-stream.{verb}"), target("log-stream", Some(id)))),
        ["log-streams", id, "try"] => Some(("log-stream.tried".to_owned(), target("log-stream", Some(id)))),
        ["policies", scope] if verb == "removed" => {
            Some(("policy.removed".to_owned(), target("policy", Some(scope))))
        }
        ["policies", scope] => Some(("policy.set".to_owned(), target("policy", Some(scope)))), // policies
        ["roles", id] => Some((format!("role.{verb}"), target("role", Some(id)))),
        ["password"] => Some(("account.password-changed".to_owned(), target("account", None))),
        ["workflows"] => Some(("workflow.added".to_owned(), target("workflow", None))),
        ["workflows", id] => Some((
            format!("workflow.{}", if verb == "changed" { "saved" } else { verb }),
            target("workflow", Some(id)),
        )),
        ["workflows", id, "active"] => {
            let on = said.get("active").and_then(Value::as_bool).unwrap_or(false);
            Some((
                format!("workflow.turned-{}", if on { "on" } else { "off" }),
                target("workflow", Some(id)),
            ))
        }
        ["workflows", id, "run"] => Some(("workflow.run-by-hand".to_owned(), target("workflow", Some(id)))),
        ["workflows", id, "draft"] => Some((
            "workflow.made-from-a-run".to_owned(),
            target("workflow", Some(id)),
        )),
        ["workflows", id, "failed", "run"] => Some((
            "workflow.failed-records-run-again".to_owned(),
            target("workflow", Some(id)),
        )),
        ["workflows", id, "failed", _, "run"] => Some((
            "workflow.failed-record-run-again".to_owned(),
            target("workflow", Some(id)),
        )),
        ["workflows", id, "failed", _, "resolve"] => Some((
            "workflow.failed-record-resolved".to_owned(),
            target("workflow", Some(id)),
        )),
        ["credentials"] => Some(("credential.added".to_owned(), target("credential", None))),
        ["credentials", name] => Some((format!("credential.{verb}"), target("credential", Some(name)))),
        ["credentials", name, "rename"] => {
            Some(("credential.renamed".to_owned(), target("credential", Some(name))))
        }
        ["credentials", name, "sharing"] => {
            Some(("credential.shared".to_owned(), target("credential", Some(name))))
        }
        ["variables"] => Some(("variables.changed".to_owned(), target("variables", None))),
        ["pipelines"] => Some(("pipeline.added".to_owned(), target("pipeline", None))),
        ["pipelines", id] => Some((format!("pipeline.{verb}"), target("pipeline", Some(id)))),
        ["pipelines", id, "active"] => {
            let on = said.get("active").and_then(Value::as_bool).unwrap_or(false);
            Some((
                format!("pipeline.turned-{}", if on { "on" } else { "off" }),
                target("pipeline", Some(id)),
            ))
        }
        ["workspaces"] => Some(("workspace.added".to_owned(), target("workspace", None))),
        ["workspaces", id] => Some((format!("workspace.{verb}"), target("workspace", Some(id)))),
        ["workspaces", _, "members"] => Some(("member.added".to_owned(), target("member", None))),
        ["workspaces", _, "members", member] => {
            Some((format!("member.{verb}"), target("member", Some(member))))
        }
        ["workspaces", id, "alerts"] => Some(("alerts.changed".to_owned(), target("workspace", Some(id)))),
        ["tokens"] => Some(("api-token.made".to_owned(), target("api-token", None))),
        ["tokens", id] => Some((
            format!("api-token.{}", if verb == "removed" { "revoked" } else { verb }),
            target("api-token", Some(id)),
        )),
        ["mcp", "tokens"] => Some(("mcp-token.made".to_owned(), target("mcp-token", None))),
        ["mcp", "tokens", id] => Some((
            format!("mcp-token.{}", if verb == "removed" { "revoked" } else { verb }),
            target("mcp-token", Some(id)),
        )),
        ["cicd", "push"] => Some(("workflow.pushed".to_owned(), target("workflow", None))),
        ["cicd", "promote"] => Some(("workflow.promoted".to_owned(), target("workflow", None))),
        ["cicd", "rollback"] => Some(("workflow.rolled-back".to_owned(), target("workflow", None))),
        ["files"] | ["files", ..] => Some((format!("file.{verb}"), target("file", parts.get(1)))),
        ["links", id] => Some(("file-link.revoked".to_owned(), target("file-link", Some(id)))),
        ["tables"] => Some(("table.added".to_owned(), target("table", None))),
        ["tables", id] => Some((format!("table.{verb}"), target("table", Some(id)))),
        ["tables", id, ..] => Some(("table.rows-changed".to_owned(), target("table", Some(id)))),
        ["forms"] | ["forms", ..] => Some((format!("form.{verb}"), target("form", parts.get(1)))),
        ["apps", "custom"] => Some(("app.added".to_owned(), target("app", None))),
        ["apps", "custom", id] => Some((format!("app.{verb}"), target("app", Some(id)))),
        ["oauth", ..] => Some((
            "app-sign-in.changed".to_owned(),
            target("app-sign-in", parts.get(1)),
        )),
        _ => None,
    };
    named.unwrap_or_else(|| {
        (
            format!("{} {}", method.as_str(), parts.join("/")),
            target(parts.first().copied().unwrap_or("request"), parts.get(1)),
        )
    })
}

/// Writes the entry of a request that has been answered.
pub(crate) async fn after(state: &State, asked: Asked, status: StatusCode) {
    let (mut action, mut target) = action_of(&asked.method, &asked.path, &asked.said);
    let mut by = asked.by;
    let signing_in = matches!(action.as_str(), "account.signed-in" | "installation.set-up");
    if signing_in {
        // Who it is, is what the request says: the address it signed in with.
        let email = asked
            .said
            .get("email")
            .and_then(Value::as_str)
            .unwrap_or_default();
        by = json!({ "kind": "person", "email": email });
        if !status.is_success() && action == "account.signed-in" {
            "account.sign-in-refused".clone_into(&mut action);
        }
        // two-factor sign-in: the password was right, the code is still to come.
        if status == StatusCode::ACCEPTED && action == "account.signed-in" {
            "account.password-checked".clone_into(&mut action);
        }
    }
    // A name the request gave for what it made or changed (a new credential's, a workflow's), else the name the
    // workflow had.
    let name = asked
        .said
        .get("name")
        .and_then(Value::as_str)
        .or(asked.workflow.as_deref());
    if let (Some(name), Some(kept)) = (name, target.as_object_mut()) {
        kept.insert("name".to_owned(), json!(name));
    }
    let entry = json!({
        "schema": 1,
        "id": new_id(),
        "at": now_ms(),
        "action": action,
        "target": target,
        "by": by,
        "workspace": asked.workspace,
        "address": asked.address,
        "answered": status.as_u16(),
        "done": status.is_success(),
        "request": { "method": asked.method.as_str(), "path": cut(&asked.path) },
        "said": asked.said,
    });
    // Signing in, and a request no workspace can be named for, is the installation's.
    let installation = action.starts_with("account.") || action.starts_with("installation.");
    let topic = match (&asked.workspace, signing_in || installation) {
        (Some(workspace), false) => topic_of(workspace),
        _ => INSTALLATION.to_owned(),
    };
    if let Err(e) = write(state, &topic, &entry).await {
        tracing::error!(error = e, entry = %entry, "an audit entry could not be written");
    }
}

/// A sign-in through an identity provider, let in or refused: the installation's own entry, as a password's is. It
/// names the provider and the address the person gave or the provider said - never what proved it.
pub(crate) async fn through_provider(
    state: &State,
    provider: &str,
    email: &str,
    address: std::net::IpAddr,
    done: bool,
) {
    let email = cut(email);
    let entry = json!({
        "schema": 1,
        "id": new_id(),
        "at": now_ms(),
        "action": if done { "account.signed-in" } else { "account.sign-in-refused" },
        "target": { "kind": "account", "id": null },
        "by": { "kind": "person", "email": email },
        "workspace": null,
        "address": address.to_string(),
        "answered": if done { 200 } else { 403 },
        "done": done,
        "request": { "method": "GET", "path": cut(&format!("/sso/{provider}")) },
        "said": crate::sign_in::access::said(provider, &email),
    });
    if let Err(e) = write(state, INSTALLATION, &entry).await {
        tracing::error!(error = e, entry = %entry, "an audit entry could not be written");
    }
}

/// Something done at an address outside the API (a late press on a closed request's page): the workspace's own entry,
/// with what `said` gives (its action, target, who and what was said) and where it came from.
pub(crate) async fn outside(state: &State, workspace: &str, call: &Call, said: Value) {
    let field = |name: &str| said.get(name).cloned().unwrap_or(Value::Null);
    let entry = json!({
        "schema": 1,
        "id": new_id(),
        "at": now_ms(),
        "action": field("action"),
        "target": field("target"),
        "by": field("by"),
        "workspace": workspace,
        "address": call.peer.to_string(),
        "answered": 200,
        "done": true,
        "request": { "method": call.method.as_str(), "path": cut(&call.path) },
        "said": field("said"),
    });
    if let Err(e) = write(state, &topic_of(workspace), &entry).await {
        tracing::error!(error = e, entry = %entry, "an audit entry could not be written");
    }
}

async fn write(state: &State, topic: &str, entry: &Value) -> Result<(), String> {
    state.streams.audit(entry); // log streaming
    let value = bytes::Bytes::from(entry.to_string());
    let topic = topic.to_owned();
    state
        .with_client(|client| {
            Box::pin(async move {
                let message = Outgoing {
                    key: None,
                    value: Some(value),
                    headers: Vec::new(),
                };
                let first = client
                    .produce(&topic, 0, std::slice::from_ref(&message), now_ms())
                    .await;
                if first.is_ok() {
                    return Ok(());
                }
                // Its first entry: the topic is made, kept for as long as entries are.
                let kept = KEPT_DAYS * 24 * 60 * 60 * 1000;
                match client.create_topic(&topic, 1, Some(kept)).await {
                    Ok(()) | Err(ClientError::Refused { code: 36, .. }) => {}
                    Err(e) => return Err(format!("cannot make the topic {topic}: {e}")),
                }
                client
                    .produce(&topic, 0, &[message], now_ms())
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            })
        })
        .await
}

/// `GET /api/audit`: a workspace's entries, newest first, for its admins - `?limit=` (at most 500), `?before=` (an
/// entry's place, to read further back), `?q=` (words every entry shown must hold), `?scope=installation` (the
/// installation's own entries, for its admin).
pub(crate) async fn list(state: &State, call: &Call) -> Answer {
    let acc = match access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let query: std::collections::HashMap<String, String> = call
        .query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (k.to_owned(), percent(v)))
        .collect();
    let topic = if query.get("scope").map(String::as_str) == Some("installation") {
        if !acc.user.admin {
            return problem(
                StatusCode::FORBIDDEN,
                "this is the installation's admin's to read",
            );
        }
        INSTALLATION.to_owned()
    } else {
        topic_of(&acc.workspace.id)
    };
    let limit = query
        .get("limit")
        .and_then(|l| l.parse::<i64>().ok())
        .map_or(100, |l| l.clamp(1, MOST));
    let before = query.get("before").and_then(|b| b.parse::<i64>().ok());
    let words: Vec<String> = query
        .get("q")
        .map(|q| q.to_lowercase().split_whitespace().map(str::to_owned).collect())
        .unwrap_or_default();
    let read = state
        .with_client(|client| {
            Box::pin(async move {
                let end = match crate::history::end_of(client, &topic).await {
                    Ok(end) => end,
                    // No entry yet: the topic is made with the first.
                    Err(_) => return Ok((Vec::new(), 0)),
                };
                let upto = before.map_or(end, |b| b.clamp(0, end));
                // Read back from there, further when words leave some out, until enough are found or none is left.
                let mut found: Vec<Value> = Vec::new();
                let mut from = upto;
                while found.len() < usize::try_from(limit).unwrap_or(100) && from > 0 {
                    let start = (from - MOST).max(0);
                    let records = crate::history::between(client, &topic, start, from).await?;
                    if records.is_empty() {
                        break;
                    }
                    for (offset, record) in records.into_iter().rev() {
                        let Some(mut entry) = record
                            .value
                            .as_ref()
                            .and_then(|v| serde_json::from_slice::<Value>(v).ok())
                        else {
                            continue;
                        };
                        let text = entry.to_string().to_lowercase();
                        if !words.iter().all(|w| text.contains(w)) {
                            continue;
                        }
                        if let Some(fields) = entry.as_object_mut() {
                            fields.insert("place".to_owned(), json!(offset));
                        }
                        found.push(entry);
                        if found.len() >= usize::try_from(limit).unwrap_or(100) {
                            break;
                        }
                    }
                    from = start;
                }
                Ok((found, from))
            })
        })
        .await;
    match read {
        Ok((entries, _)) => {
            let next = entries.last().and_then(|e| e.get("place").cloned());
            json(
                StatusCode::OK,
                &json!({ "entries": entries, "before": next, "kept_days": KEPT_DAYS }),
            )
        }
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// A query value as it was meant: `+` and `%20` are spaces.
fn percent(value: &str) -> String {
    let mut out = Vec::new();
    let bytes = value.as_bytes();
    let mut i = 0;
    while let Some(b) = bytes.get(i) {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(byte) => {
                        out.push(byte);
                        i += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            other => out.push(*other),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_requests_that_change_something_are_kept() {
        assert!(audited(&Method::PUT, "/api/workflows/w1"));
        assert!(audited(&Method::POST, "/api/workflows/w1/active"));
        assert!(audited(&Method::DELETE, "/api/credentials/shop"));
        assert!(audited(&Method::POST, "/api/sign-in"));
        // A request nobody listed is kept: a new one cannot forget to be.
        assert!(audited(&Method::POST, "/api/something/new"));
        // Reading changes nothing; nor does a try, a check or a preview.
        assert!(!audited(&Method::GET, "/api/workflows"));
        assert!(!audited(&Method::POST, "/api/workflows/w1/test"));
        assert!(!audited(&Method::POST, "/api/workflows/w1/preview"));
        assert!(!audited(&Method::POST, "/api/pipelines/check"));
        assert!(!audited(&Method::POST, "/api/pipelines/preview"));
        // What is not the studio's API is not its log's: a webhook's delivery is a run, in the history.
        assert!(!audited(&Method::POST, "/hooks/abc"));
        assert!(!audited(&Method::POST, "/chat/abc/messages"));
        // A push is; the same push that only says what it would change (`workflow diff`) changes nothing.
        assert!(audited(&Method::POST, "/api/cicd/push"));
        assert!(!only_shows(
            "/api/cicd/push",
            &json!({ "workflows": [], "dry_run": false })
        ));
        assert!(!only_shows("/api/cicd/push", &json!({ "workflows": [] })));
        assert!(only_shows(
            "/api/cicd/push",
            &json!({ "workflows": [], "dry_run": true })
        ));
        assert!(!only_shows("/api/workflows", &json!({ "dry_run": true })));
    }

    #[test]
    fn an_entry_names_what_was_done_and_to_what() {
        let action = |method: Method, path: &str, said: Value| {
            let (action, target) = action_of(&method, path, &said);
            format!("{action} {} {}", target["kind"].as_str().unwrap(), target["id"])
        };
        assert_eq!(
            action(Method::POST, "/api/workflows", json!({})),
            "workflow.added workflow null"
        );
        assert_eq!(
            action(Method::PUT, "/api/workflows/w1", json!({})),
            "workflow.saved workflow \"w1\""
        );
        assert_eq!(
            action(Method::DELETE, "/api/workflows/w1", json!({})),
            "workflow.removed workflow \"w1\""
        );
        assert_eq!(
            action(
                Method::POST,
                "/api/workflows/w1/active",
                json!({ "active": true })
            ),
            "workflow.turned-on workflow \"w1\""
        );
        assert_eq!(
            action(
                Method::POST,
                "/api/workflows/w1/active",
                json!({ "active": false })
            ),
            "workflow.turned-off workflow \"w1\""
        );
        assert_eq!(
            action(Method::POST, "/api/workflows/w1/failed/run", json!({})),
            "workflow.failed-records-run-again workflow \"w1\""
        );
        assert_eq!(
            action(Method::PUT, "/api/credentials/shop", json!({})),
            "credential.changed credential \"shop\""
        );
        assert_eq!(
            action(Method::DELETE, "/api/workspaces/ws/members/u2", json!({})),
            "member.removed member \"u2\""
        );
        assert_eq!(
            action(Method::DELETE, "/api/tokens/t1", json!({})),
            "api-token.revoked api-token \"t1\""
        );
        // Not known by name: kept all the same, by its method and path.
        assert_eq!(
            action(Method::POST, "/api/something/new", json!({})),
            "POST something/new something \"new\""
        );
    }

    #[test]
    fn a_secret_is_never_among_what_an_entry_keeps() {
        let body = json!({
            "name": "shop",
            "kind": "ai",
            "fields": { "api_key": "sk-secret-value", "base_url": "https://api.example.com" },
            "password": "correct horse",
            "definition": { "name": "Orders", "steps": [{ "http": { "headers": { "authorization": "Bearer abc" } } }] },
            "active": true
        });
        let kept = said(&body);
        assert_eq!(kept, json!({ "name": "Orders", "kind": "ai", "active": true }));
        let text = kept.to_string();
        assert!(
            !text.contains("sk-secret-value") && !text.contains("correct horse") && !text.contains("Bearer")
        );
        // A long name is cut: an entry is not a place to keep a document.
        let long = said(&json!({ "name": "x".repeat(5_000) }));
        assert_eq!(long["name"].as_str().unwrap().len(), NAME);
    }

    #[test]
    fn each_workspace_has_a_topic_of_its_own() {
        assert_eq!(topic_of("ws-1"), "__openduct.audit.ws-1");
        assert_ne!(topic_of("ws-1"), topic_of("ws-2"));
        assert_ne!(topic_of("ws-1"), INSTALLATION);
    }

    #[test]
    fn a_query_s_words_are_read_as_they_were_meant() {
        assert_eq!(percent("turned+on"), "turned on");
        assert_eq!(percent("ada%40example.com"), "ada@example.com");
        assert_eq!(percent("100%"), "100%");
    }
}
