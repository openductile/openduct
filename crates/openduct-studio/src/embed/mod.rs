// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The studio in another site's page: framed, and signed in as a member of the workspace, by the sites the
//! workspace's admins name and no other.
//!
//! 1. An admin names the sites (`https://portal.example.com`) in Settings, Embedding (`PUT /api/embed`).
//! 2. The site's server - never a browser - asks with an API token of the workspace (an admin's, or one with the
//!    `embedding` scope): `POST /api/embed/sessions {"email", "site", "open", "role"}`. The answer is the address of a
//!    one-time code, good for a minute.
//! 3. The site's page frames that address. The code is taken once (on any node of a cluster), and becomes a framed
//!    session: a cookie of its own (`openduct_embed`: `Secure`, `SameSite=None`, `Partitioned` - kept apart for that
//!    site), for that person, that workspace and at most that role, for as long as the admin set (8 hours unless
//!    said). The frame opens the page asked for.
//! 4. A page answered for a framed session may be framed by its site only (`frame-ancestors`); every other answer
//!    of the studio stays unframeable. A framed session reaches its workspace alone, changes nothing of the person's
//!    account, and ends with the person's sessions (a new password, signing out everywhere) or when the site is no
//!    longer named.
//!
//! A frame may open a workflow's form page (`/forms/...`) as any page of the studio. A workflow's chat page is framed
//! by the sites its trigger names instead (`origins`, [`crate::chat`]), with no sign-in.

mod sign;

use hyper::header::{self, HeaderValue};
use hyper::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::api::Access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, SCHEMA, User, now};
pub(crate) use sign::Pass;

/// Where each workspace's embedding settings are kept, and the codes used.
pub(crate) const EMBED_SITES: &str = "__openduct.model.embed-sites";
pub(crate) const EMBED_CODES: &str = "__openduct.model.embed-codes";
/// The framed session's cookie.
const COOKIE: &str = "openduct_embed";
/// How long a code is good for, in seconds.
const CODE_SECS: u64 = 60;
/// How long a framed session lasts unless the admin says, and at most, in minutes.
const DEFAULT_MINUTES: u64 = 480;
const MAX_MINUTES: u64 = 24 * 60;
/// The most sites a workspace names.
const MAX_SITES: usize = 20;
/// The longest e-mail address asked for.
const MAX_EMAIL: usize = 254;

/// A workspace's embedding: the sites that may frame its studio, and how long a framed session lasts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Sites {
    pub schema: u32,
    pub workspace: String,
    pub sites: Vec<String>,
    pub minutes: u64,
    pub updated: u64,
    pub by: String,
}

/// A code taken: kept so that it is taken once.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Used {
    pub at: u64,
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "embed"]) => settings(state, call).await,
        (&Method::PUT, ["api", "embed"]) => set(state, call).await,
        (&Method::POST, ["api", "embed", "sessions"]) => exchange(state, call).await,
        (&Method::GET, ["embed", code]) => land(state, code).await,
        _ => return None,
    })
}

async fn sites_of(state: &State, workspace: &str) -> Sites {
    state.model.embed_sites.get(workspace).await.unwrap_or(Sites {
        schema: SCHEMA,
        workspace: workspace.to_owned(),
        sites: Vec::new(),
        minutes: DEFAULT_MINUTES,
        updated: 0,
        by: String::new(),
    })
}

fn shown(s: &Sites) -> Value {
    json!({ "sites": s.sites, "minutes": s.minutes, "max_sites": MAX_SITES, "max_minutes": MAX_MINUTES })
}

async fn settings(state: &State, call: &Call) -> Answer {
    let access = match crate::api::access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let _ = state.model.embed_sites.refresh().await;
    json(
        StatusCode::OK,
        &shown(&sites_of(state, &access.workspace.id).await),
    )
}

/// The sites and minutes a change sends, checked.
fn asked(body: &Value, old: &Sites) -> Result<(Vec<String>, u64), String> {
    let sites = match body.get("sites") {
        None => old.sites.clone(),
        Some(Value::Array(list)) => {
            let mut out: Vec<String> = Vec::new();
            for s in list {
                let named = sign::site(s.as_str().unwrap_or_default())?;
                if !out.contains(&named) {
                    out.push(named);
                }
            }
            out
        }
        Some(_) => return Err("sites: a list, as [\"https://portal.example.com\"]".to_owned()),
    };
    if sites.len() > MAX_SITES {
        return Err(format!("sites: at most {MAX_SITES}"));
    }
    let minutes = match body.get("minutes") {
        None | Some(Value::Null) => old.minutes,
        Some(m) => m
            .as_u64()
            .filter(|m| (5..=MAX_MINUTES).contains(m))
            .ok_or_else(|| format!("minutes: how long a framed session lasts, 5 to {MAX_MINUTES}"))?,
    };
    Ok((sites, minutes))
}

async fn set(state: &State, call: &Call) -> Answer {
    let access = match crate::api::access(state, call, Role::Admin).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let _ = state.model.embed_sites.refresh().await;
    let mut record = sites_of(state, &access.workspace.id).await;
    let (sites, minutes) = match asked(&call.body, &record) {
        Ok(a) => a,
        Err(why) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &why),
    };
    record.sites = sites;
    record.minutes = minutes;
    record.updated = now();
    record.by = access.user.id.clone();
    if let Err(e) = state.model.embed_sites.put(&record.workspace, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(StatusCode::OK, &shown(&record))
}

fn nonce() -> Result<String, String> {
    use base64::Engine as _;
    let mut bytes = [0u8; 18];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| "no randomness to make a code with".to_owned())?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes))
}

/// A site's server asks for a frame signed in as a member: the address of a one-time code.
async fn exchange(state: &State, call: &Call) -> Answer {
    let access = match crate::api::access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    // Only a program's: a token of an admin's role, or one given the embedding scope for it.
    let token = crate::api_tokens::token_of(state, &access).await;
    let allowed = token.as_ref().is_some_and(|t| {
        access.role == Role::Admin
            || t.scopes
                .as_ref()
                .is_some_and(|s| s.iter().any(|s| s == "embedding"))
    });
    if !allowed {
        return problem(
            StatusCode::FORBIDDEN,
            "a frame is asked for by a site's server, with an API token of an admin or with the embedding scope",
        );
    }
    let _ = state.model.embed_sites.refresh().await;
    let sites = sites_of(state, &access.workspace.id).await;
    let site = match sign::site(crate::api::text(&call.body, "site")) {
        Ok(s) if sites.sites.contains(&s) => s,
        Ok(s) => {
            return problem(
                StatusCode::FORBIDDEN,
                &format!(
                    "{s} is not a site the workspace lets frame it: an admin names it in Settings, Embedding"
                ),
            );
        }
        Err(why) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &format!("site: {why}")),
    };
    let open = match sign::page(call.body.get("open").and_then(Value::as_str)) {
        Ok(p) => p,
        Err(why) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &why),
    };
    let email = crate::api::text(&call.body, "email").trim().to_lowercase();
    if email.is_empty() || email.len() > MAX_EMAIL {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "email: the member to sign in");
    }
    let Some((user, role)) = member(state, &email, &access.workspace.id).await else {
        return problem(
            StatusCode::NOT_FOUND,
            "no member of the workspace has that address",
        );
    };
    // At most the member's role, and the token's: a token never signs anyone in above its own role.
    let cap = match call.body.get("role") {
        None | Some(Value::Null) => role,
        Some(r) => match serde_json::from_value::<Role>(r.clone()) {
            Ok(r) => r.min(role),
            Err(_) => return problem(StatusCode::UNPROCESSABLE_ENTITY, "role: viewer, editor or admin"),
        },
    }
    .min(access.role);
    let nonce = match nonce() {
        Ok(n) => n,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let pass = Pass {
        kind: "code".to_owned(),
        email: user.email.clone(),
        generation: user.generation,
        workspace: access.workspace.id.clone(),
        site,
        role: cap,
        open,
        nonce,
        expires: now().saturating_add(CODE_SECS),
    };
    let code = sign::seal(&pass, |t| state.keys.sign(t));
    tracing::info!(workspace = %pass.workspace, member = %pass.email, site = %pass.site, "a frame asked for");
    json(
        StatusCode::CREATED,
        &json!({ "url": format!("/embed/{code}"), "expires_in": CODE_SECS, "role": cap }),
    )
}

/// The account of `email` and its role in `workspace`, if it is a member there.
async fn member(state: &State, email: &str, workspace: &str) -> Option<(User, Role)> {
    let user = state
        .model
        .users
        .get(email)
        .await
        .filter(|u| u.deleted.is_none())?;
    let role = state
        .model
        .workspaces_of(&user)
        .await
        .into_iter()
        .find(|(w, _)| w.id == workspace)
        .map(|(_, r)| r)?;
    Some((user, role))
}

/// A few words for the frame to show.
fn page_answer(status: StatusCode, text: &str) -> Answer {
    let mut answer = hyper::Response::new(http_body_util::Full::new(hyper::body::Bytes::from(
        text.to_owned(),
    )));
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

/// The frame's first load: the code taken once, a framed session in its place, and on to the page asked for.
async fn land(state: &State, code: &str) -> Answer {
    let gone = || {
        page_answer(
            StatusCode::GONE,
            "This frame's link has expired or was used: reload the page around it.",
        )
    };
    let Some(pass) = sign::open(code, "code", now(), |t, s| state.keys.signed(t, s)) else {
        return gone();
    };
    let codes = &state.model.embed_codes;
    let _ = codes.refresh().await;
    if codes.get(&pass.nonce).await.is_some() {
        return gone();
    }
    if let Err(e) = codes.put(&pass.nonce, &Used { at: now() }).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    // Codes past their minute are let go.
    let old: Vec<String> = codes
        .all()
        .await
        .into_iter()
        .filter(|(_, u)| u.at.saturating_add(2 * CODE_SECS) < now())
        .map(|(k, _)| k)
        .take(100)
        .collect();
    for k in old {
        let _ = codes.remove(&k).await;
    }
    let Some(session) = standing(
        state,
        Pass {
            kind: "session".to_owned(),
            ..pass
        },
    )
    .await
    else {
        return gone();
    };
    let minutes = sites_of(state, &session.workspace).await.minutes;
    let session = Pass {
        expires: now().saturating_add(minutes.saturating_mul(60)),
        nonce: String::new(),
        ..session
    };
    let value = sign::seal(&session, |t| state.keys.sign(t));
    let mut answer = page_answer(StatusCode::SEE_OTHER, "On to the page.");
    let headers = answer.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&session.open) {
        headers.insert(header::LOCATION, v);
    }
    let cookie = format!(
        "{COOKIE}={value}; HttpOnly; Secure; SameSite=None; Partitioned; Path=/; Max-Age={}",
        minutes * 60
    );
    if let Ok(v) = HeaderValue::from_str(&cookie) {
        headers.insert(header::SET_COOKIE, v);
    }
    allow_frame(&mut answer, &session.site);
    tracing::info!(workspace = %session.workspace, member = %session.email, site = %session.site, "a frame signed in");
    answer
}

/// A pass whose person is still a member of its workspace, at the same session generation, and whose site the
/// workspace still names: with its role no more than the person's now.
async fn standing(state: &State, mut pass: Pass) -> Option<Pass> {
    let (user, role) = member(state, &pass.email, &pass.workspace).await?;
    if user.generation != pass.generation {
        return None;
    }
    let _ = state.model.embed_sites.refresh().await;
    if !sites_of(state, &pass.workspace).await.sites.contains(&pass.site) {
        return None;
    }
    pass.role = pass.role.min(role);
    Some(pass)
}

/// The framed session's cookie a request carries, if any.
fn cookie(call: &Call) -> Option<&str> {
    call.headers
        .iter()
        .filter(|(k, _)| k == "cookie")
        .flat_map(|(_, v)| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value)
}

/// The framed session a request carries - when it carries no session of the studio's own - and its pass.
async fn framed(state: &State, call: &Call) -> Option<(String, Option<Pass>)> {
    if call.cookie.is_some() {
        return None;
    }
    let value = cookie(call)?.to_owned();
    let pass = match sign::open(&value, "session", now(), |t, s| state.keys.signed(t, s)) {
        Some(pass) => standing(state, pass).await,
        None => None,
    };
    Some((value, pass))
}

/// A request of a framed session, checked as [`crate::api::access`] checks a person's: `None` when it carries
/// none. It reaches its own workspace alone, at most its role, and a change carries the session's token.
pub(crate) async fn access(state: &State, call: &Call, need: Role) -> Option<Result<Access, Answer>> {
    let (value, pass) = framed(state, call).await?;
    let Some(pass) = pass else {
        return Some(Err(problem(
            StatusCode::UNAUTHORIZED,
            "this frame's session has ended: reload the page around it",
        )));
    };
    Some(checked(state, call, &value, &pass, need).await)
}

async fn checked(state: &State, call: &Call, value: &str, pass: &Pass, need: Role) -> Result<Access, Answer> {
    if call.workspace.as_deref().is_some_and(|w| w != pass.workspace) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "this frame is for another workspace",
        ));
    }
    let change = call.method != Method::GET && call.method != Method::HEAD;
    if change && !call.csrf.as_deref().is_some_and(|t| state.keys.csrf_ok(value, t)) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "a change without the session's token",
        ));
    }
    if pass.role < need {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "this frame's role does not allow it",
        ));
    }
    let user = state.model.users.get(&pass.email).await;
    let workspace = state.model.workspaces.get(&pass.workspace).await;
    match (user, workspace) {
        (Some(user), Some(workspace)) => Ok(Access {
            user,
            workspace,
            role: pass.role,
            custom: None, // a frame's role is its own
        }),
        _ => Err(problem(
            StatusCode::UNAUTHORIZED,
            "this frame's session has ended",
        )),
    }
}

/// The person of a framed session, for what only reads (the session itself, the lists of apps and templates): its
/// cookie as the session's. Never for a change of the person's account.
pub(crate) async fn signed_in(state: &State, call: &Call) -> Option<(User, String)> {
    if call.method != Method::GET && call.method != Method::HEAD {
        return None;
    }
    let (value, pass) = framed(state, call).await?;
    let pass = pass?;
    let user = state.model.users.get(&pass.email).await?;
    Some((user, value))
}

/// Who a framed session's request is, for the audit log: the person, framed by which site, and its workspace.
pub(crate) async fn named(state: &State, call: &Call) -> Option<(Value, String)> {
    let (_, pass) = framed(state, call).await?;
    let pass = pass?;
    let user = state.model.users.get(&pass.email).await?;
    Some((
        json!({ "kind": "person", "id": user.id, "email": user.email, "name": user.name, "framed_by": pass.site }),
        pass.workspace,
    ))
}

/// The session's answer for a framed session: its one workspace, and that it is framed (by which site).
pub(crate) async fn narrow(state: &State, call: &Call, body: &mut Value) {
    let Some((_, Some(pass))) = framed(state, call).await else {
        return;
    };
    if let Some(list) = body.get_mut("workspaces").and_then(Value::as_array_mut) {
        list.retain(|w| w["id"] == pass.workspace.as_str());
        for w in list.iter_mut() {
            w["role"] = json!(pass.role);
        }
    }
    body["embedded"] = json!({ "site": pass.site, "workspace": pass.workspace });
}

/// The site that may frame what a request is answered with: a page asked for by a framed session.
pub(crate) async fn frame_for(state: &State, call: &Call) -> Option<String> {
    if call.method != Method::GET || call.path.starts_with("/api/") {
        return None;
    }
    framed(state, call).await?.1.map(|p| p.site)
}

/// An answer that `site` may frame: its policy's `frame-ancestors` (the studio's default policy if it has none).
pub(crate) fn allow_frame(answer: &mut Answer, site: &str) {
    let headers = answer.headers_mut();
    let policy = headers
        .get("content-security-policy")
        .and_then(|v| v.to_str().ok())
        .unwrap_or(crate::http::POLICY)
        .to_owned();
    let mut parts: Vec<String> = policy
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty() && !p.starts_with("frame-ancestors"))
        .map(str::to_owned)
        .collect();
    parts.push(format!("frame-ancestors {site}"));
    if let Ok(v) = HeaderValue::from_str(&parts.join("; ")) {
        headers.insert("content-security-policy", v);
    }
    headers.remove("x-frame-options");
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn old() -> Sites {
        Sites {
            schema: 1,
            workspace: "w".into(),
            sites: vec!["https://a.example.com".into()],
            minutes: DEFAULT_MINUTES,
            updated: 0,
            by: String::new(),
        }
    }

    #[test]
    fn sites_and_minutes_are_checked() {
        let (sites, minutes) = asked(
            &json!({ "sites": ["https://Portal.example.com/", "https://portal.example.com"], "minutes": 60 }),
            &old(),
        )
        .unwrap();
        assert_eq!(sites, ["https://portal.example.com"]);
        assert_eq!(minutes, 60);
        assert_eq!(asked(&json!({}), &old()).unwrap(), (old().sites, DEFAULT_MINUTES));
        assert!(asked(&json!({ "sites": ["http://portal.example.com"] }), &old()).is_err());
        assert!(
            asked(&json!({ "minutes": 1 }), &old())
                .unwrap_err()
                .starts_with("minutes")
        );
        assert!(asked(&json!({ "minutes": MAX_MINUTES + 1 }), &old()).is_err());
        let many: Vec<String> = (0..=MAX_SITES)
            .map(|n| format!("https://s{n}.example.com"))
            .collect();
        assert!(
            asked(&json!({ "sites": many }), &old())
                .unwrap_err()
                .contains("at most")
        );
    }

    #[test]
    fn a_framed_answer_names_its_site_alone() {
        let mut answer = json(StatusCode::OK, &json!({}));
        allow_frame(&mut answer, "https://portal.example.com");
        let policy = answer.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .to_owned();
        assert!(
            policy.ends_with("; frame-ancestors https://portal.example.com"),
            "{policy}"
        );
        assert!(
            policy.contains("default-src 'self'") && !policy.contains("frame-ancestors 'none'"),
            "{policy}"
        );
        assert_eq!(policy.matches("frame-ancestors").count(), 1);
        assert!(answer.headers().get("x-frame-options").is_none());
    }
}
