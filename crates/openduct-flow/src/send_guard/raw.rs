// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Requests to a messaging service that no app's action checked: an HTTP step to `api.twilio.com`, an agent's HTTP
//! tool, anything else that reaches one by its address. The app catalogue says which hosts are messaging services'
//! (an app of messaging, e-mail, chat, communication or notifications, by its hosts and base address); in a
//! development or test workspace a request that changes something there is held, unless the workspace's admin
//! allowed that host (`allow_raw`). An app's own action is checked by its recipients instead ([`super::action`]),
//! and its requests are sent as checked ([`checked`]).

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::{Guard, held};
use crate::app_files::AppDef;
use crate::run::HttpRequest;

/// The categories of the apps whose services reach people.
pub const REACHES: &[&str] = &["messaging", "email", "communication", "chat", "notifications"];

tokio::task_local! {
    /// Set while an app's action, checked by the guard, sends its requests.
    static CHECKED: ();
}

/// Runs `sending` as an app's action the guard checked: its requests go as the check said.
pub(crate) async fn checked<F: Future>(sending: F) -> F::Output {
    CHECKED.scope((), Box::pin(sending)).await // on the heap, as a step's future is large
}

fn within_checked() -> bool {
    CHECKED.try_with(|()| ()).is_ok()
}

/// Whether an app's service reaches people: one of the [`REACHES`] categories.
pub fn reaches_people(app: &AppDef) -> bool {
    REACHES.contains(&app.category.as_str())
}

/// The host of an address.
fn host_of(url: &str) -> Option<String> {
    reqwest::Url::parse(url.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
}

/// The messaging service whose host `host` is, from the app catalogue.
pub fn messaging_app(host: &str) -> Option<&'static AppDef> {
    let host = host.to_ascii_lowercase();
    crate::app_files::all()
        .into_iter()
        .filter(|a| reaches_people(a))
        .find(|a| {
            a.hosts.iter().any(|h| crate::app_files::host_matches(h, &host))
                || host_of(&a.base_url).as_deref() == Some(host.as_str())
        })
}

/// The words a raw request to a messaging service is held with.
pub fn not_covered(host: &str, app: &AppDef) -> String {
    format!(
        "an HTTP step to {host} is not covered by the send guard: use the {} app's action, or allow the host \
         (allow_raw)",
        app.name
    )
}

/// What a request sent past every app's check comes to: none - send it - or the held step's result.
pub(crate) fn held_request(guard: &Guard, r: &HttpRequest) -> Option<Value> {
    if !guard.holds() || r.read || within_checked() {
        return None;
    }
    let host = host_of(&r.url)?;
    if guard
        .raw_hosts
        .iter()
        .any(|h| crate::app_files::host_matches(h, &host))
    {
        return None;
    }
    let app = messaging_app(&host)?;
    Some(held(shown(r), &[], &not_covered(&host, app)))
}

/// The names of headers and query values whose values are masked when a request is shown.
fn secret_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    [
        "authorization",
        "cookie",
        "key",
        "token",
        "secret",
        "password",
        "signature",
    ]
    .iter()
    .any(|s| n.contains(s))
}

/// A request as a held send shows it: its method, address, headers and query (any that carries a key masked) and
/// its body.
pub(crate) fn shown(r: &HttpRequest) -> Json {
    let mask = |(k, v): &(String, String)| {
        let shown = if secret_name(k) {
            crate::apps::MASK
        } else {
            v.as_str()
        };
        (k.clone(), Json::String(shown.to_owned()))
    };
    let headers: Map<String, Json> = r.headers.iter().map(mask).collect();
    let query: Map<String, Json> = r.query.iter().map(mask).collect();
    let body = r.body.as_ref().map(|(kind, bytes)| {
        let readable = kind.starts_with("text/") || kind.contains("json") || kind.contains("urlencoded");
        if !readable {
            return json!({ "type": kind, "size": bytes.len() });
        }
        let text = String::from_utf8_lossy(bytes).into_owned();
        let content = if kind.contains("json") {
            serde_json::from_str::<Json>(&text).unwrap_or(Json::String(text))
        } else {
            Json::String(text)
        };
        json!({ "type": kind, "content": content })
    });
    json!({ "method": r.method, "url": r.url, "headers": headers, "query": query, "body": body })
}

/// The HTTP steps of a workflow that reach a messaging service by its address, which the send guard holds in a
/// development or test workspace: said by `openduct workflow check` and before a workflow goes live.
pub fn warnings(workflow: &crate::Workflow) -> Vec<crate::preflight::Warning> {
    let mut out = Vec::new();
    crate::preflight::each(&workflow.steps, &mut |step| {
        let crate::Kind::Http(http) = &step.kind else {
            return;
        };
        if let Some((host, app)) = warnings_of(http)
            && out.len() < 5
        {
            out.push(crate::preflight::Warning {
                code: "send-guard",
                step: Some(step.name.clone()),
                text: format!(
                    "{}: an HTTP step to {host} is not covered by the send guard; use the {} app's action. In a \
                     development or test workspace it is held unless the host is allowed.",
                    step.name, app.name
                ),
            });
        }
    });
    out
}

/// The messaging service an HTTP step reaches by its address, when its address starts with one's host.
pub(crate) fn warnings_of(http: &crate::model::Http) -> Option<(String, &'static AppDef)> {
    let host = http.url.leading_text().and_then(host_of)?;
    let app = messaging_app(&host)?;
    Some((host, app))
}
