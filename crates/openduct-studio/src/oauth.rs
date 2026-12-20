// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Connecting an app whose sign-in is OAuth 2.0 (a person signs in at the vendor):
//!
//! - **The client is the credential's**: the Client ID and Client secret of the person's own app at the vendor,
//!   typed in with the credential, sealed with it, and used by the workflows that name it - never the
//!   installation's. The address that app lists is shown in the credential's form: `<--studio-url>/oauth/callback`,
//!   or `http://localhost:<port>/oauth/callback` on this machine alone. It is never built from what a request names,
//!   so a forged `Host` cannot send an authorization code elsewhere.
//! - **Start** (an editor of a workspace): what the sign-in asks first (the client; a service of one's own's address)
//!   is kept as the credential, sealed; then the vendor's sign-in address, with a state that names this
//!   installation, is signed with its key, and seals who asked, for which workspace and credential, and the PKCE
//!   verifier; it lasts ten minutes and is taken once (see `oauth_state`). Nothing of the client travels in it.
//! - **Callback**: the same person back from the vendor; the code traded for tokens with the credential's client
//!   (through the same guarded web client as a workflow's), kept beside it; then back to Credentials.
//!
//! A credential connected before its client was its own goes on through the installation's earlier registration
//! with the vendor, which nothing makes any more; changing it asks for a client of its own.
//!
//! An `oauth2` credential of the workspace's own (any OAuth 2.0 service, for the HTTP step) signs in the same way,
//! with its own addresses in place of an app's; the tokens are kept beside them.

use std::collections::BTreeMap;
use std::sync::Arc;

use hyper::{Method, StatusCode, header};
use openduct_flow::Effects as _;
use openduct_flow::app_files::{self, Grant, oauth};
use serde_json::{Value, json};

use crate::State;
use crate::api::{access, signed_in};
use crate::credentials::{fields_of, keep, registration};
use crate::http::{Answer, Call, json, problem};
use crate::model::{CredentialRecord, PRODUCTION, Role, credential_key, now};

/// What a person is told when the studio has no address for vendors to send them back to.
pub(crate) const NO_RETURN: &str = "app sign-ins need the studio's public address: start OpenDuct with --studio-url \
                         https://<the name people reach it by>, and give each vendor that address followed by \
                         /oauth/callback";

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

/// The address a person's app at the vendor lists, for the vendor to send the person back to: the studio's
/// configured one, never one a request names; none without it.
pub(crate) fn callback_address(state: &State) -> Option<String> {
    state.sign_in_return.clone()
}

/// Where the vendor sends a person back: the studio's configured address, never one a request names.
fn callback(state: &State) -> Result<String, Answer> {
    state
        .sign_in_return
        .clone()
        .ok_or_else(|| problem(StatusCode::CONFLICT, NO_RETURN))
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::POST, ["api", "oauth", "start"]) => start(state, call).await,
        (&Method::GET, ["oauth", "callback"]) => finish(state, call).await,
        _ => return None,
    })
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Whether `a` and `b` are two ways of signing in to one app: Gmail's, and Gmail's that sorts mail too.
fn same_app(a: &str, b: &str) -> bool {
    app_files::all()
        .into_iter()
        .any(|app| app.sign_in(a).is_some() && app.sign_in(b).is_some())
}

/// Of `fields`, what `sign_in` asks the person for (an address, a client): never a token, which the sign-in brings.
fn asked_of(sign_in: &app_files::SignIn, fields: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    fields
        .iter()
        .filter(|(k, _)| sign_in.asked.iter().any(|a| a == *k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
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
    // An existing connection whose access is updated: signed in again, by another of its app's ways if asked.
    let update = call.body.get("update").and_then(Value::as_bool) == Some(true);
    if !valid_name(&name) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "name: letters, digits, '_' and '-', at most 64",
        );
    }
    let back = match callback(state) {
        Ok(b) => b,
        Err(answer) => return answer,
    };
    if kind == "oauth2" {
        return own_start(state, &access, name, back);
    }
    let Some((app, sign_in)) = connectable().into_iter().find(|(_, s)| s.id == kind) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "sign_in: not one where a person signs in at the vendor",
        );
    };
    let workspace = access.workspace.id.clone();
    // policies: a credential of a kind a policy refuses is not made by signing in at the vendor either.
    if let Some(why) = crate::policies::credential_refused(&workspace, &sign_in.id) {
        return problem(StatusCode::FORBIDDEN, &why);
    }
    // Its access updated: a connection there is, of this app. It changes once the sign-in comes back, not now: one
    // left at the vendor's page leaves it as it was.
    let moving = if update {
        match state.vault.get(&workspace, PRODUCTION, &name) {
            None => return problem(StatusCode::NOT_FOUND, "no such credential"),
            Some(c) if !same_app(&c.kind, &sign_in.id) => {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    &format!("sign_in: {name} is not a connection to {}", app.name),
                );
            }
            Some(c) => (c.kind != sign_in.id).then_some(c),
        }
    } else {
        None
    };
    // What the sign-in asks of the person first (an instance's address, the client registered there) is kept as
    // the credential now, with what it held before; the callback adds the tokens. A connection moving to another of
    // its app's sign-ins signs in with the client it holds, kept as it is until then.
    let mut credential = openduct_flow::Credential {
        kind: sign_in.id.clone(),
        ..Default::default()
    };
    if let Some(held) = &moving {
        credential.fields = asked_of(sign_in, &held.fields);
    } else if !sign_in.asked.is_empty() {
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
            let label = sign_in
                .fields
                .iter()
                .find(|f| f.name == *missing)
                .map_or(missing.as_str(), |f| f.label.as_str());
            return problem(
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!("{missing}: this sign-in needs its {label}"),
            );
        }
        let mut record = match existing(state, &workspace, &name, &sign_in.id, &access.user.id, false).await {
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
                StatusCode::UNPROCESSABLE_ENTITY,
                &format!(
                    "client_id: the Client ID and Client secret of your app at {}, made there for this sign-in",
                    app.name
                ),
            );
        }
    };
    let (verifier, challenge) = match oauth::pkce() {
        Ok(p) => p,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let held = BTreeMap::from([
        ("user".to_owned(), access.user.id.clone()),
        ("workspace".to_owned(), workspace),
        ("name".to_owned(), name),
        ("sign_in".to_owned(), sign_in.id.clone()),
        ("verifier".to_owned(), verifier),
        ("callback".to_owned(), back.clone()),
        ("update".to_owned(), if update { "1" } else { "" }.to_owned()),
    ]);
    let sealed = match state.oauth_states.make(&state.vault, &held, now()) {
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
    update: bool,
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
        // credential sharing: a personal credential is connected again by its owner alone.
        Some(r) if r.owner.as_deref().is_some_and(|o| o != by) => {
            Err("someone's personal credential has that name")
        }
        // Connected again: the same credential, its new tokens.
        Some(r) if r.kind == kind => Ok(r),
        // Its access updated: the same credential - its name, tags, history - signing in another of its app's ways
        // (Gmail's that sorts mail too). Only when asked for: a new connection never takes over another's name.
        Some(mut r) if update && same_app(&r.kind, kind) => {
            r.kind = kind.to_owned();
            Ok(r)
        }
        Some(_) => Err("a credential of another kind has that name"),
        None if update => Err("the connection to update is no longer there"),
        // credential sharing: none made over a name another workspace's credential is found under here.
        None if state.vault.found(workspace, PRODUCTION, name) => {
            Err("a credential shared with this workspace has that name")
        }
        None => Ok(CredentialRecord::new(workspace, name, kind, by)),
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

/// The mark of the second visit to `/oauth/callback`: the person sent on by [`again`].
const AGAIN: &str = "again";

/// Back from the vendor's page - another site's - a browser leaves the studio's session cookie (SameSite=Strict) off
/// the visit. This page sends the person on to the same address at once, from a page of the studio's own, and the
/// cookie comes with them; the address is marked, so the studio asks once only.
fn again(call: &Call) -> Answer {
    crate::form_page::html(StatusCode::OK, again_page(&call.query))
}

fn again_page(query: &str) -> String {
    let to = crate::form_page::escape(&format!("/oauth/callback?{query}&{AGAIN}=1"));
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><meta name=\"referrer\" content=\"no-referrer\">\
         <meta http-equiv=\"refresh\" content=\"0;url={to}\"><title>Connecting</title></head>\
         <body><p>Connecting... <a href=\"{to}\">go on</a></p></body></html>"
    )
}

async fn finish(state: &State, call: &Call) -> Answer {
    let (user, _) = match signed_in(state, call).await {
        Ok(u) => u,
        // No cookie at all, the first time: the vendor's page sent the person here, and the browser kept it back.
        Err(_) if call.cookie.is_none() && !query(call).contains_key(AGAIN) => return again(call),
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
    // This installation's, unchanged, in time, never taken before, and the person's own: then taken.
    let held = match state.oauth_states.take(&state.vault, sealed, &user.id, now()) {
        Ok(held) => held,
        Err(refused) => return back("oauth_error", refused.words()),
    };
    let field = |k: &str| held.get(k).cloned().unwrap_or_default();
    if field("sign_in") == "oauth2" {
        return own_finish(state, &held, code).await;
    }
    let Some((app, sign_in)) = connectable().into_iter().find(|(_, s)| s.id == field("sign_in")) else {
        return back("oauth_error", "that app is no longer here");
    };
    let (workspace, name) = (field("workspace"), field("name"));
    let update = field("update") == "1";
    // What Start kept of a sign-in that asks for an address and a client of its own; nothing, for any other. A
    // connection moving to another of its app's sign-ins: the client it holds, not its tokens.
    let credential = match state.vault.get(&workspace, PRODUCTION, &name) {
        Some(c) if c.kind == sign_in.id && !sign_in.asked.is_empty() => c,
        Some(c) if update && same_app(&c.kind, &sign_in.id) => openduct_flow::Credential {
            kind: sign_in.id.clone(),
            fields: asked_of(sign_in, &c.fields),
        },
        _ => openduct_flow::Credential {
            kind: sign_in.id.clone(),
            ..Default::default()
        },
    };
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
    let live = match state.live() {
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
    let mut record = match existing(state, &workspace, &name, &sign_in.id, &user.id, update).await {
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
fn own_start(state: &State, access: &crate::api::Access, name: String, back: String) -> Answer {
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
    let held = BTreeMap::from([
        ("user".to_owned(), access.user.id.clone()),
        ("workspace".to_owned(), access.workspace.id.clone()),
        ("name".to_owned(), name),
        ("sign_in".to_owned(), "oauth2".to_owned()),
        ("verifier".to_owned(), verifier),
        ("callback".to_owned(), back.clone()),
    ]);
    let sealed = match state.oauth_states.make(&state.vault, &held, now()) {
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
    let live = match state.live() {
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

#[cfg(test)]
mod again_tests {
    use super::again_page;

    #[test]
    fn the_page_sends_the_person_on_at_once_to_the_same_address_marked_and_escaped() {
        let page = again_page("code=c-1&state=v1%3Aab\"<x>");
        let to = "/oauth/callback?code=c-1&amp;state=v1%3Aab&quot;&lt;x&gt;&amp;again=1";
        assert!(
            page.contains(&format!("<meta http-equiv=\"refresh\" content=\"0;url={to}\">")),
            "{page}"
        );
        assert!(page.contains(&format!("<a href=\"{to}\">")), "{page}");
        assert!(!page.contains("<x>"), "{page}");
    }
}
