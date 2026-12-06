// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Connecting an app whose sign-in is OAuth 2.0 (a person signs in at the vendor):
//!
//! - **Registrations** (an install admin, under Settings): the install's own client id and secret with each vendor -
//!   each install registers itself; OpenDuct takes no part. The address to give the vendor is shown:
//!   `<this studio>/oauth/callback`.
//! - **Start** (an editor of a workspace): the vendor's sign-in address, with a state sealed so only this studio can
//!   read it - who asked, for which workspace and credential, the PKCE verifier, and when (ten minutes).
//! - **Callback**: the same person back from the vendor; the code traded for tokens (through the same guarded web
//!   client as a workflow's), kept as the workspace's credential; then back to Credentials.
//!
//! A service each customer runs at an address of their own (an instance, a server of one's own) asks first for that
//! address and the client registered there: Start keeps them as the credential, sealed, and the callback adds the
//! tokens to it. Nothing of them travels in the state.
//!
//! An `oauth2` credential of the workspace's own (any OAuth 2.0 service, for the HTTP step) signs in the same way,
//! with its own client id and secret and its own addresses in place of an app's and the install's registration;
//! the tokens are kept beside them.

use std::collections::BTreeMap;
use std::sync::Arc;

use hyper::{Method, StatusCode, header};
use openduct_flow::Effects as _;
use openduct_flow::app_files::{self, Grant, oauth};
use serde_json::{Value, json};

use crate::State;
use crate::api::{access, changing, signed_in};
use crate::credentials::{INSTALL, fields_of, keep, registration};
use crate::http::{Answer, Call, json, problem};
use crate::model::{CredentialRecord, PRODUCTION, Role, SCHEMA, credential_key, now};

/// How long a sign-in at the vendor may take.
const STATE_LASTS: u64 = 600;
/// What a state is sealed for: it opens as nothing else.
const BOUND: &str = "oauth-state";

/// Apps a person signs in to at the vendor: their id, name, and that sign-in's id.
fn connectable() -> Vec<(&'static app_files::AppDef, &'static app_files::SignIn)> {
    app_files::all()
        .into_iter()
        .flat_map(|a| {
            a.sign_ins
                .iter()
                .filter(|s| {
                    s.oauth2
                        .as_ref()
                        .is_some_and(|o| o.grant == Grant::AuthorizationCode)
                })
                .map(move |s| (a, s))
        })
        .collect()
}

/// What an app's registration holds beside its client id and secret (a developer token), over all its sign-ins.
fn registration_fields(app: &str) -> Vec<&'static app_files::Field> {
    let mut fields: Vec<&'static app_files::Field> = Vec::new();
    for (_, s) in connectable().into_iter().filter(|(a, _)| a.id == app) {
        for f in s.oauth2.iter().flat_map(|o| &o.registration_fields) {
            if !fields.iter().any(|x| x.name == f.name) {
                fields.push(f);
            }
        }
    }
    fields
}

/// Where the vendor sends a person back: this studio, as the person reached it.
fn callback(state: &State, call: &Call) -> String {
    let scheme = if state.secure_cookies { "https" } else { "http" };
    format!("{scheme}://{}/oauth/callback", call.host)
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "oauth", "apps"]) => list(state, call).await,
        (&Method::PUT, ["api", "oauth", "apps", app]) => register(state, call, app).await,
        (&Method::DELETE, ["api", "oauth", "apps", app]) => unregister(state, call, app).await,
        (&Method::POST, ["api", "oauth", "start"]) => start(state, call).await,
        (&Method::GET, ["oauth", "callback"]) => finish(state, call).await,
        _ => return None,
    })
}

async fn admin(state: &State, call: &Call) -> Result<(), Answer> {
    let user = if call.method == Method::GET {
        signed_in(state, call).await?.0
    } else {
        changing(state, call).await?.0
    };
    if !user.admin {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "only the install's admin manages its registrations with vendors",
        ));
    }
    Ok(())
}

async fn list(state: &State, call: &Call) -> Answer {
    if let Err(answer) = admin(state, call).await {
        return answer;
    }
    // One row for each app: its registration is the app's, whichever of its sign-ins (QuickBooks' live and sandbox
    // companies) a workspace connects with.
    let mut apps: Vec<Value> = Vec::new();
    for (a, s) in connectable() {
        if let Some(row) = apps.iter_mut().find(|r| r["app"] == a.id.as_str()) {
            if let Some(ids) = row["sign_ins"].as_array_mut() {
                ids.push(json!(s.id));
            }
            continue;
        }
        let reg = registration(&state.vault, &a.id);
        // What else the registration holds: named, and whether it is there - never its value.
        let more: Vec<Value> = registration_fields(&a.id)
            .iter()
            .map(|f| {
                let set = reg.as_ref().is_some_and(|r| r.fields.contains_key(&f.name));
                json!({ "name": f.name, "label": f.label, "secret": f.secret, "set": set })
            })
            .collect();
        apps.push(json!({
            "app": a.id, "name": a.name, "sign_in": s.id, "sign_ins": [s.id], "docs": a.docs,
            "registered": reg.is_some(),
            "client_id": reg.map(|r| r.field("client_id")),
            "fields": more,
        }));
    }
    json(
        StatusCode::OK,
        &json!({ "apps": apps, "callback": callback(state, call) }),
    )
}

async fn register(state: &State, call: &Call, app: &str) -> Answer {
    if let Err(answer) = admin(state, call).await {
        return answer;
    }
    if !connectable().iter().any(|(a, _)| a.id == app) {
        return problem(StatusCode::NOT_FOUND, "no app of that id signs in at its vendor");
    }
    let given = |k: &str| {
        call.body
            .get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let before = registration(&state.vault, app);
    let Some(client_id) = given("client_id") else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "client_id: the id the vendor gave this install",
        );
    };
    let Some(client_secret) =
        given("client_secret").or_else(|| before.as_ref().map(|b| b.field("client_secret")))
    else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "client_secret: the secret the vendor gave this install",
        );
    };
    let mut fields = BTreeMap::from([
        ("client_id".to_owned(), client_id),
        ("client_secret".to_owned(), client_secret),
    ]);
    // What else the app's registration holds (a developer token): what is given, or what was kept; an empty one
    // given takes it away.
    for f in registration_fields(app) {
        let sent = call.body.get("fields").and_then(|m| m.get(&f.name));
        let value = match sent.and_then(Value::as_str) {
            Some(text) if text.len() > 8192 => {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("{}: at most 8192 bytes", f.name),
                );
            }
            Some(text) => Some(text.trim().to_owned()),
            None if sent.is_some() => {
                return problem(StatusCode::UNPROCESSABLE_ENTITY, &format!("{}: text", f.name));
            }
            None => before.as_ref().and_then(|b| b.fields.get(&f.name).cloned()),
        };
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            fields.insert(f.name.clone(), value);
        }
    }
    let mut record = CredentialRecord {
        schema: SCHEMA,
        workspace: INSTALL.to_owned(),
        environment: PRODUCTION.to_owned(),
        name: app.to_owned(),
        kind: "oauth_registration".to_owned(),
        fields: Vec::new(),
        sealed: String::new(),
        updated: now(),
        by: String::new(),
        deleted: None,
    };
    match keep(state, &mut record, &fields, StatusCode::OK).await.status() {
        StatusCode::OK => json(StatusCode::OK, &json!({ "app": app, "registered": true })),
        status => problem(status, "the registration could not be kept"),
    }
}

async fn unregister(state: &State, call: &Call, app: &str) -> Answer {
    if let Err(answer) = admin(state, call).await {
        return answer;
    }
    let key = credential_key(INSTALL, PRODUCTION, app);
    if let Some(mut record) = state.model.credentials.get(&key).await {
        record.deleted = Some(now());
        record.updated = now();
        if let Err(e) = state.model.credentials.put(&key, &record).await {
            return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
        }
        state.vault.refresh(&state.model).await;
    }
    json(StatusCode::OK, &json!({ "app": app, "registered": false }))
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

async fn start(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let text = |k: &str| {
        call.body
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let (kind, name) = (text("sign_in"), text("name"));
    if !valid_name(&name) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "name: letters, digits, '_' and '-', at most 64",
        );
    }
    if kind == "oauth2" {
        return own_start(state, call, &access, name);
    }
    let Some((app, sign_in)) = connectable().into_iter().find(|(_, s)| s.id == kind) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "sign_in: not one where a person signs in at the vendor",
        );
    };
    // What the sign-in asks of the person first (an instance's address, the client registered there) is kept as
    // the credential now, with what it held before; the callback adds the tokens.
    let workspace = access.workspace.id.clone();
    let mut credential = openduct_flow::Credential {
        kind: sign_in.id.clone(),
        ..Default::default()
    };
    if !sign_in.asked.is_empty() {
        let before = state
            .vault
            .get(&workspace, PRODUCTION, &name)
            .filter(|c| c.kind == sign_in.id);
        credential.fields = match fields_of(&sign_in.id, &call.body, before.as_ref().map(|c| &c.fields)) {
            Ok(f) => f,
            Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
        };
        if let Some(missing) = sign_in.asked.iter().find(|a| {
            !credential.fields.contains_key(*a) && sign_in.fields.iter().any(|f| &f.name == *a && !f.optional)
        }) {
            return problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!("{missing}: this sign-in needs it"),
            );
        }
        let mut record = match existing(state, &workspace, &name, &sign_in.id, &access.user.id).await {
            Ok(r) => r,
            Err(e) => return problem(StatusCode::CONFLICT, e),
        };
        let kept = keep(state, &mut record, &credential.fields, StatusCode::OK).await;
        if kept.status() != StatusCode::OK {
            return kept;
        }
    }
    let reg = registration(&state.vault, &app.id);
    let client_id = match oauth::client(sign_in, &credential, reg.as_ref()) {
        Ok((id, _)) => id,
        Err(_) => {
            return problem(
                StatusCode::CONFLICT,
                &format!(
                    "this install is not registered with {} yet: the admin adds its client id and secret under Settings",
                    app.name
                ),
            );
        }
    };
    let (verifier, challenge) = match oauth::pkce() {
        Ok(p) => p,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let back = callback(state, call);
    let held = BTreeMap::from([
        ("user".to_owned(), access.user.id.clone()),
        ("workspace".to_owned(), workspace),
        ("name".to_owned(), name),
        ("sign_in".to_owned(), sign_in.id.clone()),
        ("verifier".to_owned(), verifier),
        ("callback".to_owned(), back.clone()),
        ("at".to_owned(), now().to_string()),
    ]);
    let sealed = match state.vault.seal(BOUND, &held) {
        Ok(s) => s,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let Some(o) = &sign_in.oauth2 else {
        return problem(StatusCode::INTERNAL_SERVER_ERROR, "not an OAuth sign-in");
    };
    // What the install's registration holds beside its client (eBay's RuName) may be what the vendor is sent.
    let credential = oauth::with_registration(sign_in, &credential, reg.as_ref());
    match oauth::authorize_url(o, &credential, &client_id, &back, &sealed, &challenge) {
        Ok(url) => json(StatusCode::OK, &json!({ "url": url })),
        // An address the credential's fields do not make: the person's to put right.
        Err(e) => problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

/// The workspace's credential called `name`, to keep a sign-in of kind `kind` in: the one there, or a new one.
async fn existing(
    state: &State,
    workspace: &str,
    name: &str,
    kind: &str,
    by: &str,
) -> Result<CredentialRecord, &'static str> {
    let key = credential_key(workspace, PRODUCTION, name);
    let _ = state.model.credentials.refresh().await;
    match state
        .model
        .credentials
        .get(&key)
        .await
        .filter(|r| r.deleted.is_none())
    {
        // Connected again: the same credential, its new tokens.
        Some(r) if r.kind == kind => Ok(r),
        Some(_) => Err("a credential of another kind has that name"),
        None => Ok(CredentialRecord {
            schema: SCHEMA,
            workspace: workspace.to_owned(),
            environment: PRODUCTION.to_owned(),
            name: name.to_owned(),
            kind: kind.to_owned(),
            fields: Vec::new(),
            sealed: String::new(),
            updated: now(),
            by: by.to_owned(),
            deleted: None,
        }),
    }
}

/// Back to the Credentials page, saying how it went.
fn back(outcome: &str, value: &str) -> Answer {
    let mut to = reqwest_free_url(outcome, value);
    if to.len() > 1024 {
        to.truncate(1024);
    }
    let mut response = json(StatusCode::FOUND, &json!({ "location": to }));
    if let Ok(v) = header::HeaderValue::from_str(&to) {
        response.headers_mut().insert(header::LOCATION, v);
    }
    response
}

/// `/credentials?<outcome>=<value>`, the value percent-encoded.
fn reqwest_free_url(outcome: &str, value: &str) -> String {
    let mut enc = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            enc.push(char::from(b));
        } else {
            enc.push_str(&format!("%{b:02X}"));
        }
    }
    format!("/credentials?{outcome}={enc}")
}

fn query(call: &Call) -> BTreeMap<String, String> {
    call.query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (decode(k), decode(v)))
        .collect()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
                match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 2;
                    }
                    None => out.push(b),
                }
            }
            other => out.push(other),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn finish(state: &State, call: &Call) -> Answer {
    let (user, _) = match signed_in(state, call).await {
        Ok(u) => u,
        Err(_) => return back("oauth_error", "sign in to the studio first, then connect again"),
    };
    let q = query(call);
    if let Some(e) = q.get("error") {
        let why = q.get("error_description").unwrap_or(e);
        return back("oauth_error", &format!("the vendor said: {why}"));
    }
    let (Some(code), Some(sealed)) = (q.get("code"), q.get("state")) else {
        return back("oauth_error", "the vendor sent no code back");
    };
    let Some(held) = state.vault.open(BOUND, sealed) else {
        return back("oauth_error", "that sign-in was not started here: connect again");
    };
    let field = |k: &str| held.get(k).cloned().unwrap_or_default();
    let started: u64 = field("at").parse().unwrap_or(0);
    if field("user") != user.id {
        return back("oauth_error", "that sign-in was started by someone else");
    }
    if now() > started + STATE_LASTS {
        return back("oauth_error", "that sign-in took too long: connect again");
    }
    if field("sign_in") == "oauth2" {
        return own_finish(state, &held, code).await;
    }
    let Some((app, sign_in)) = connectable().into_iter().find(|(_, s)| s.id == field("sign_in")) else {
        return back("oauth_error", "that app is no longer here");
    };
    let (workspace, name) = (field("workspace"), field("name"));
    // What Start kept of a sign-in that asks for an address and a client of its own; nothing, for any other.
    let credential = state
        .vault
        .get(&workspace, PRODUCTION, &name)
        .filter(|c| c.kind == sign_in.id && !sign_in.asked.is_empty())
        .unwrap_or_else(|| openduct_flow::Credential {
            kind: sign_in.id.clone(),
            ..Default::default()
        });
    let reg = registration(&state.vault, &app.id);
    let (Some(o), Ok((client_id, client_secret))) =
        (&sign_in.oauth2, oauth::client(sign_in, &credential, reg.as_ref()))
    else {
        return back(
            "oauth_error",
            "this install is no longer registered with the vendor",
        );
    };
    let request = match oauth::exchange(
        o,
        &oauth::with_registration(sign_in, &credential, reg.as_ref()),
        &client_id,
        &client_secret,
        code,
        &field("callback"),
        &field("verifier"),
    ) {
        Ok(r) => r,
        Err(e) => return back("oauth_error", &e),
    };
    let live = match openduct_flow::Live::new(&state.broker, state.allow_private_network) {
        Ok(l) => Arc::new(l),
        Err(e) => return back("oauth_error", &e),
    };
    let answer = match live.http(request).await {
        Ok(a) => a,
        Err(e) => return back("oauth_error", &format!("{} could not be reached: {e}", app.name)),
    };
    let empty = openduct_flow::Credential::default();
    let mut tokens = match oauth::tokens_of(sign_in, &answer, &empty) {
        Ok(t) => t,
        Err(e) => return back("oauth_error", &e),
    };
    // What the vendor's callback gave beside the code (QuickBooks' company), and what a request once connected says
    // (Xero's organisation): kept with the token.
    for (field, given) in &o.callback_fields {
        if let Some(v) = q.get(given) {
            tokens.insert(field.clone(), v.clone());
        }
    }
    let token = tokens.get("access_token").cloned().unwrap_or_default();
    if let Some(request) = oauth::after_connect_request(o, &token) {
        let answer = match live.http(request).await {
            Ok(a) => a,
            Err(e) => {
                return back(
                    "oauth_error",
                    &format!("{} could not be reached once connected: {e}", app.name),
                );
            }
        };
        match oauth::after_connect_fields(o, &answer) {
            Ok(more) => tokens.extend(more),
            Err(e) => return back("oauth_error", &e),
        }
    }
    let mut record = match existing(state, &workspace, &name, &sign_in.id, &user.id).await {
        Ok(r) => r,
        Err(e) => return back("oauth_error", e),
    };
    // The tokens beside what the person gave (an instance's address, its client).
    let mut all = credential.fields;
    all.extend(tokens);
    match keep(state, &mut record, &all, StatusCode::OK).await.status() {
        StatusCode::OK => back("connected", &name),
        _ => back("oauth_error", "the connection could not be kept"),
    }
}

/// Sign in for an `oauth2` credential of the workspace's own, kept already with its addresses, client id and secret:
/// to the service's sign-in page, as for an app.
fn own_start(state: &State, call: &Call, access: &crate::api::Access, name: String) -> Answer {
    let Some(credential) = state
        .vault
        .get(&access.workspace.id, PRODUCTION, &name)
        .filter(|c| c.kind == "oauth2")
    else {
        return problem(
            StatusCode::NOT_FOUND,
            &format!("there is no oauth2 credential called {name:?}: keep it first, then sign in"),
        );
    };
    let (verifier, challenge) = match oauth::pkce() {
        Ok(p) => p,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let back = callback(state, call);
    let held = BTreeMap::from([
        ("user".to_owned(), access.user.id.clone()),
        ("workspace".to_owned(), access.workspace.id.clone()),
        ("name".to_owned(), name),
        ("sign_in".to_owned(), "oauth2".to_owned()),
        ("verifier".to_owned(), verifier),
        ("callback".to_owned(), back.clone()),
        ("at".to_owned(), now().to_string()),
    ]);
    let sealed = match state.vault.seal(BOUND, &held) {
        Ok(s) => s,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    match openduct_flow::http_step::oauth2::authorize_url(&credential, &back, &sealed, &challenge) {
        Ok(url) => json(StatusCode::OK, &json!({ "url": url })),
        Err(e) => problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

/// Back from the service, for an `oauth2` credential of the workspace's own: the code traded for tokens with its
/// own client id and secret, the tokens kept beside its other fields.
async fn own_finish(state: &State, held: &BTreeMap<String, String>, code: &str) -> Answer {
    let field = |k: &str| held.get(k).cloned().unwrap_or_default();
    let (workspace, name) = (field("workspace"), field("name"));
    let Some(credential) = state
        .vault
        .get(&workspace, PRODUCTION, &name)
        .filter(|c| c.kind == "oauth2")
    else {
        return back("oauth_error", "that credential is no longer here");
    };
    let request = match openduct_flow::http_step::oauth2::exchange(
        &credential,
        code,
        &field("callback"),
        &field("verifier"),
    ) {
        Ok(r) => r,
        Err(e) => return back("oauth_error", &e),
    };
    let live = match openduct_flow::Live::new(&state.broker, state.allow_private_network) {
        Ok(l) => l,
        Err(e) => return back("oauth_error", &e),
    };
    let answer = match live.http(request).await {
        Ok(a) => a,
        Err(e) => return back("oauth_error", &format!("the service could not be reached: {e}")),
    };
    let tokens = match oauth::tokens(&answer, &openduct_flow::Credential::default()) {
        Ok(t) => t,
        Err(e) => return back("oauth_error", &e),
    };
    let key = credential_key(&workspace, PRODUCTION, &name);
    let _ = state.model.credentials.refresh().await;
    let Some(mut record) = state
        .model
        .credentials
        .get(&key)
        .await
        .filter(|r| r.deleted.is_none() && r.kind == "oauth2")
    else {
        return back("oauth_error", "that credential is no longer here");
    };
    let mut fields = credential.fields;
    // A refresh token not sent again is dropped: the one before is the old sign-in's.
    fields.remove("refresh_token");
    fields.remove("expires_at");
    fields.extend(tokens);
    match keep(state, &mut record, &fields, StatusCode::OK).await.status() {
        StatusCode::OK => back("connected", &name),
        _ => back("oauth_error", "the sign-in could not be kept"),
    }
}
