// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signing in to the studio through an organisation's identity provider: OpenID Connect (Okta, Google, Auth0,
//! Keycloak and others), Entra ID, SAML 2.0, LDAP directories (Active Directory, OpenLDAP), and a proxy in front of
//! the studio that signs people in itself ([`proxy`]) - each as the sign-in file (`--sign-in-file`, [`settings`])
//! names it. Passwords, the setup token and the admin token go on working as before: the way in when a provider is
//! down.
//!
//! Its addresses, each under `/sso/<provider>/`:
//!
//! | | |
//! |---|---|
//! | `GET start` | OpenID Connect, SAML: the person is sent to the provider, their browser holding the sign-in ([`pending`]) |
//! | `GET callback` | OpenID Connect: the provider sends them back with a code |
//! | `POST acs`, then `GET acs` | SAML: the provider's answer, checked; then matched to the request this browser sent |
//! | `GET metadata` | SAML: the studio's own metadata |
//! | `GET signed-out` | SAML: where the provider sends a person who signed out there |
//! | `POST ldap` | LDAP: a name and a password, as JSON from the studio's page |
//!
//! Every sign-in ends in [`access::admit`] (who the account is, and the roles the provider's groups give), then a
//! session as a password's: the same cookie, lasting the provider's `session_hours` (12 unless said). What a person
//! is told says what to do and never whether some account exists; what went wrong in detail is in OpenDuct's log
//! and the audit log - never a token, a code, a password or an assertion.

pub(crate) mod access;
mod entra;
mod ldap;
mod oidc;
mod pending;
pub(crate) mod proxy;
mod saml;
pub(crate) mod settings;
#[cfg(test)]
pub(crate) mod stand_in;
mod token;
mod web;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use http_body_util::Full;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Response, StatusCode};
use serde_json::{Value, json};

use crate::State;
use crate::http::{Answer, Call, problem};
use crate::model::User;
use access::{Groups, Identity, Refused};
use pending::{DONE, PENDING, Pending, Taken, cookie, same, set_cookie};
use settings::{Base, Kind, Provider};

/// How long a refused name and password take to be answered, whatever the reason.
const REFUSAL_TIME: Duration = Duration::from_secs(1);
/// The most bytes a SAML answer's cookie holds.
const DONE_MOST: usize = 3_000;

/// The identity providers people sign in with, and what this node has taken of their answers.
#[derive(Debug)]
pub(crate) struct SignIn {
    providers: Vec<Provider>,
    taken: Taken,
}

impl SignIn {
    /// security report: the providers that make an account at a first sign-in for people of any e-mail domain.
    pub(crate) fn making_anyone(&self) -> Vec<String> {
        let open = |p: &&Provider| p.access.create && p.access.email_domains.is_empty();
        self.providers
            .iter()
            .filter(open)
            .map(|p| p.name.clone())
            .collect()
    }

    /// The providers the sign-in file names; `None` without one. `base`: where the studio is reached.
    pub(crate) fn load(file: Option<&Path>, base: Option<&str>) -> Result<Option<Self>, String> {
        let Some(file) = file else {
            return Ok(None);
        };
        let base = base.map(|url| Base {
            url: url.trim_end_matches('/').to_owned(),
        });
        let providers = settings::read(file, base.as_ref())?;
        for p in &providers {
            if let Kind::Ldap(l) = &p.kind
                && l.plain()
            {
                tracing::warn!(
                    provider = p.id,
                    "insecure_plain_ldap: passwords typed to sign in cross the network to the directory unencrypted"
                );
            }
            if let Kind::Saml(s) = &p.kind
                && s.idp_initiated
            {
                tracing::warn!(
                    provider = p.id,
                    "idp_initiated: sign-ins the provider starts are taken, with no request to match them to"
                );
            }
            if let Kind::Proxy(x) = &p.kind
                && !x.names_its_addresses()
            {
                tracing::info!(
                    provider = p.id,
                    "the proxy's signed tokens are taken from any address that reaches the studio: name the proxy's \
                     own in trusted_proxies to take them from it alone"
                );
            }
        }
        tracing::info!(
            providers = providers
                .iter()
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>()
                .join(", "),
            "people may sign in through these identity providers"
        );
        Ok(Some(Self {
            providers,
            taken: Taken::default(),
        }))
    }

    fn provider(&self, id: &str) -> Option<&Provider> {
        self.providers.iter().find(|p| p.id == id)
    }
}

/// The providers the sign-in page offers: each its id, name and kind. A proxy is not one: a person who comes through
/// it is signed in already.
pub(crate) fn listed(state: &State) -> Value {
    let providers: Vec<Value> = state
        .sign_in
        .as_ref()
        .map(|s| {
            s.providers
                .iter()
                .filter(|p| !matches!(p.kind, Kind::Proxy(_)))
                .map(|p| json!({ "id": p.id, "name": p.name, "kind": p.kind_name() }))
                .collect()
        })
        .unwrap_or_default();
    json!(providers)
}

/// The headers a proxy in front of the studio passes its identity in (in small letters): the studio keeps them with
/// a request, as it keeps no other.
pub(crate) fn proxy_headers(state: &State) -> Vec<&str> {
    state
        .sign_in
        .as_ref()
        .and_then(|s| {
            s.providers.iter().find_map(|p| match &p.kind {
                Kind::Proxy(x) => Some(x.headers()),
                _ => None,
            })
        })
        .unwrap_or_default()
}

/// Whether a request is a SAML answer: a form another site posts, read as it comes rather than as JSON.
pub(crate) fn takes_form(method: &Method, path: &str) -> bool {
    *method == Method::POST
        && path.starts_with("/sso/")
        && path.ends_with("/acs")
        && path.split('/').count() == 4
}

/// Whether a request is one of signing in through a provider (its cookies are read).
pub(crate) fn is_sign_in(path: &str) -> bool {
    path.starts_with("/sso/")
}

fn now() -> u64 {
    crate::model::now()
}

/// An answer that sends the browser to `to`, setting `cookies`.
fn redirect(to: &str, cookies: &[String]) -> Answer {
    let mut answer = Response::new(Full::new(Bytes::new()));
    *answer.status_mut() = StatusCode::SEE_OTHER;
    if let Ok(v) = HeaderValue::from_str(to) {
        answer.headers_mut().insert(header::LOCATION, v);
    }
    with_cookies(answer, cookies)
}

fn with_cookies(mut answer: Answer, cookies: &[String]) -> Answer {
    for c in cookies {
        if let Ok(v) = HeaderValue::from_str(c) {
            answer.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    answer
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

/// A page saying why a sign-in did not work, and the way back.
fn page(status: StatusCode, words: &str, cookies: &[String]) -> Answer {
    let words = saml::escape(words);
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" \
         content=\"width=device-width\"><title>Signing in did not work</title></head><body style=\"font-family: \
         system-ui, sans-serif; max-width: 34rem; margin: 4rem auto; padding: 0 1rem; line-height: 1.5\"><h1 \
         style=\"font-size: 1.4rem\">Signing in did not work</h1><p>{}.</p><p><a href=\"/\">Back to signing \
         in</a></p></body></html>\n",
        capitalised(&words)
    );
    let mut answer = Response::new(Full::new(Bytes::from(html)));
    *answer.status_mut() = status;
    answer.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    with_cookies(answer, cookies)
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// The query's value of `name`.
fn query(call: &Call, name: &str) -> Option<String> {
    url::form_urlencoded::parse(call.query.as_bytes())
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.into_owned())
}

/// Every request under `/sso/`.
pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    if !is_sign_in(&call.path) {
        return None;
    }
    let segments: Vec<&str> = call.path.trim_start_matches('/').split('/').collect();
    let not_here = || page(StatusCode::NOT_FOUND, "there is no such sign-in here", &[]);
    let (Some(sign_in), ["sso", id, what]) = (&state.sign_in, segments.as_slice()) else {
        return Some(not_here());
    };
    let Some(provider) = sign_in.provider(id) else {
        return Some(not_here());
    };
    Some(match (&call.method, *what, &provider.kind) {
        (&Method::GET, "start", Kind::Oidc(o)) => oidc_start(state, provider, o).await,
        (&Method::GET, "callback", Kind::Oidc(o)) => oidc_back(state, sign_in, call, provider, o).await,
        (&Method::GET, "start", Kind::Saml(s)) => saml_start(state, provider, s).await,
        (&Method::POST, "acs", Kind::Saml(s)) => saml_answer(state, sign_in, call, provider, s).await,
        (&Method::GET, "acs", Kind::Saml(_)) => saml_finish(state, sign_in, call, provider).await,
        (&Method::GET, "metadata", Kind::Saml(s)) => {
            let mut answer = Response::new(Full::new(Bytes::from(s.metadata())));
            answer.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/samlmetadata+xml"),
            );
            answer
        }
        (&Method::GET, "signed-out", Kind::Saml(_)) => redirect("/", &[]),
        (&Method::POST, "ldap", Kind::Ldap(l)) => ldap_sign_in(state, call, provider, l).await,
        _ => not_here(),
    })
}

/// The cookie that clears a pending sign-in.
fn cleared(state: &State, name: &str) -> String {
    set_cookie(name, "", 0, state.secure_cookies)
}

fn unreachable_page(provider: &Provider, detail: &str) -> Answer {
    tracing::warn!(
        provider = provider.id,
        why = detail,
        "an identity provider could not be asked"
    );
    page(
        StatusCode::BAD_GATEWAY,
        &format!(
            "{} cannot be reached now: try again in a minute, or ask your administrator",
            provider.name
        ),
        &[],
    )
}

async fn oidc_start(state: &State, provider: &Provider, oidc: &oidc::Oidc) -> Answer {
    let (to, pending) = match oidc.start(&provider.id).await {
        Ok(started) => started,
        Err(e) => return unreachable_page(provider, &e),
    };
    match pending.seal(&state.vault) {
        Ok(sealed) => redirect(
            &to,
            &[set_cookie(PENDING, &sealed, pending::LASTS, state.secure_cookies)],
        ),
        Err(e) => unreachable_page(provider, &e),
    }
}

async fn oidc_back(
    state: &State,
    sign_in: &SignIn,
    call: &Call,
    provider: &Provider,
    oidc: &oidc::Oidc,
) -> Answer {
    let clear = [cleared(state, PENDING)];
    let again = |detail: &str| {
        tracing::warn!(
            provider = provider.id,
            why = detail,
            "a sign-in came back that is not taken"
        );
        page(
            StatusCode::BAD_REQUEST,
            "that sign-in was not started in this browser, took too long, or was used already: sign in again",
            &clear,
        )
    };
    let Some(pending) = cookie(&call.headers, PENDING).and_then(|v| Pending::open(&state.vault, v, now()))
    else {
        return again("no sign-in of this browser's under way");
    };
    if pending.provider != provider.id || pending.state.is_empty() {
        return again("the sign-in under way is another provider's");
    }
    if !same(&query(call, "state").unwrap_or_default(), &pending.state) {
        return again("its state is not the one this browser sent");
    }
    if !sign_in.taken.take(
        &format!("state {}", pending.state),
        pending.made + pending::LASTS,
        now(),
    ) {
        return again("its state was taken before");
    }
    if let Some(error) = query(call, "error") {
        let error: String = error.chars().filter(char::is_ascii_graphic).take(80).collect();
        return refused(
            state,
            call,
            provider,
            "",
            &Refused::new(
                "the provider did not sign you in: try again, or ask your administrator",
                format!("the provider said {error}"),
            ),
            &clear,
        )
        .await;
    }
    let code = query(call, "code").unwrap_or_default();
    if code.is_empty() || code.len() > 4096 {
        return again("it brought no code");
    }
    let identity = match oidc.finish(&pending, &code).await {
        Ok(identity) => identity,
        Err(why) => return refused(state, call, provider, "", &why, &clear).await,
    };
    admitted(state, call, provider, &identity, &clear).await
}

async fn saml_start(state: &State, provider: &Provider, saml: &saml::Saml) -> Answer {
    let (to, request) = match saml.start().await {
        Ok(started) => started,
        Err(e) => return unreachable_page(provider, &e),
    };
    let pending = Pending {
        provider: provider.id.clone(),
        request,
        made: now(),
        ..Pending::default()
    };
    match pending.seal(&state.vault) {
        Ok(sealed) => redirect(
            &to,
            &[set_cookie(PENDING, &sealed, pending::LASTS, state.secure_cookies)],
        ),
        Err(e) => unreachable_page(provider, &e),
    }
}

/// The SAML answer the provider had the browser post: checked in full, then matched to this browser's request (or,
/// when allowed, taken as a sign-in the provider started).
async fn saml_answer(
    state: &State,
    sign_in: &SignIn,
    call: &Call,
    provider: &Provider,
    saml: &saml::Saml,
) -> Answer {
    let not_taken = |detail: String| {
        Refused::new(
            "the provider's answer could not be checked, so you are not signed in: try again, or ask your \
             administrator",
            detail,
        )
    };
    let form: BTreeMap<String, String> = url::form_urlencoded::parse(&call.raw).into_owned().collect();
    let xml = form
        .get("SAMLResponse")
        .map(|r| r.split_whitespace().collect::<String>())
        .and_then(|r| base64::engine::general_purpose::STANDARD.decode(r).ok())
        .filter(|x| x.len() <= saml::response::MAX_XML)
        .and_then(|x| String::from_utf8(x).ok());
    let Some(xml) = xml else {
        return refused(
            state,
            call,
            provider,
            "",
            &not_taken("no SAMLResponse this studio reads".to_owned()),
            &[],
        )
        .await;
    };
    let idp = match saml.idp().await {
        Ok(idp) => idp,
        Err(e) => return unreachable_page(provider, &e),
    };
    let expect = saml::response::Expect {
        idp: &idp.entity_id,
        sp: &saml.entity_id,
        acs: &saml.acs,
        answering: if saml.idp_initiated {
            saml::response::Answering::Either
        } else {
            saml::response::Answering::Request(None)
        },
        now: i64::try_from(now()).unwrap_or(i64::MAX),
    };
    let asserted = match saml::response::check(&xml, &idp.certificates, &expect) {
        Ok(a) => a,
        Err(why) => return refused(state, call, provider, "", &not_taken(why), &[]).await,
    };
    let until = u64::try_from(asserted.until).unwrap_or(0).saturating_add(300);
    if !sign_in
        .taken
        .take(&format!("assertion {}", asserted.id), until, now())
    {
        let why = not_taken("its assertion was taken before".to_owned());
        return refused(state, call, provider, "", &why, &[]).await;
    }
    let identity = saml.identity(&asserted);
    let Some(request) = asserted.in_response_to else {
        // A sign-in the provider started, allowed by the settings: nothing to match it to.
        return admitted(state, call, provider, &identity, &[]).await;
    };
    match done_cookie(state, provider, &request, &identity) {
        Ok(cookie) => redirect(&format!("/sso/{}/acs", provider.id), &[cookie]),
        Err(why) => refused(state, call, provider, &identity.email, &why, &[]).await,
    }
}

/// A checked SAML answer, sealed for the browser to bring back.
fn done_cookie(
    state: &State,
    provider: &Provider,
    request: &str,
    identity: &Identity,
) -> Result<String, Refused> {
    let mut groups = match &identity.groups {
        Groups::Known(g) => g.clone(),
        Groups::Unknown(_) => Vec::new(),
    };
    if groups.join("\n").len() > DONE_MOST / 2 {
        // Only the groups the rules name matter: the others are left behind.
        groups.retain(|g| provider.access.roles.iter().any(|r| r.group == *g));
    }
    let mut held = BTreeMap::new();
    for (k, v) in [
        ("provider", provider.id.as_str()),
        ("request", request),
        ("subject", &identity.subject),
        ("email", &identity.email),
        ("name", &identity.name),
        ("name_id", identity.name_id.as_deref().unwrap_or_default()),
        ("session", identity.session.as_deref().unwrap_or_default()),
    ] {
        held.insert(k.to_owned(), v.to_owned());
    }
    held.insert("groups".to_owned(), groups.join("\n"));
    let sealed = pending::seal_done(&state.vault, &held, now())
        .map_err(|e| Refused::new("the studio cannot keep the sign-in now: try again in a minute", e))?;
    if sealed.len() > DONE_MOST * 2 {
        return Err(Refused::new(
            "the provider sent more about you than a sign-in can carry: ask your administrator to send fewer \
             attributes or groups",
            "the checked answer is too large for its cookie",
        ));
    }
    Ok(set_cookie(
        DONE,
        &sealed,
        pending::DONE_LASTS,
        state.secure_cookies,
    ))
}

/// The browser back from posting a SAML answer: it is taken only when it answers the request this browser sent.
async fn saml_finish(state: &State, sign_in: &SignIn, call: &Call, provider: &Provider) -> Answer {
    let clear = [cleared(state, PENDING), cleared(state, DONE)];
    let again = |detail: &str| {
        tracing::warn!(
            provider = provider.id,
            why = detail,
            "a SAML answer came back that is not taken"
        );
        page(
            StatusCode::BAD_REQUEST,
            "that sign-in was not started in this browser, took too long, or was used already: sign in again",
            &clear,
        )
    };
    let pending = cookie(&call.headers, PENDING).and_then(|v| Pending::open(&state.vault, v, now()));
    let done = cookie(&call.headers, DONE).and_then(|v| pending::open_done(&state.vault, v, now()));
    let (Some(pending), Some(done)) = (pending, done) else {
        return again("the answer or this browser's request is missing or too old");
    };
    let get = |k: &str| done.get(k).cloned().unwrap_or_default();
    if pending.provider != provider.id || get("provider") != provider.id {
        return again("another provider's");
    }
    if !same(&pending.request, &get("request")) {
        return again("it answers another request than this browser's");
    }
    if !sign_in.taken.take(
        &format!("request {}", pending.request),
        pending.made + pending::LASTS,
        now(),
    ) {
        return again("its request was answered before");
    }
    let optional = |k: &str| Some(get(k)).filter(|v| !v.is_empty());
    let identity = Identity {
        subject: get("subject"),
        email: get("email"),
        email_trusted: true,
        name: get("name"),
        groups: Groups::Known(
            get("groups")
                .split('\n')
                .filter(|g| !g.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        name_id: optional("name_id"),
        session: optional("session"),
    };
    admitted(state, call, provider, &identity, &clear).await
}

async fn ldap_sign_in(state: &State, call: &Call, provider: &Provider, ldap: &ldap::Ldap) -> Answer {
    if !state.failures.may_try(call.peer) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed sign-ins: wait a minute",
        );
    }
    let started = Instant::now();
    let text = |k: &str| {
        call.body
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let (username, password) = (text("username"), text("password"));
    let refuse = |why: &Refused, status: StatusCode| problem(status, &why.words);
    let identity = match ldap.sign_in(&username, &password).await {
        Ok(identity) => identity,
        Err(why) => {
            state.failures.failed(call.peer);
            log_refusal(provider, &why);
            crate::audit::through_provider(state, &provider.id, username.trim(), call.peer, false).await;
            tokio::time::sleep(REFUSAL_TIME.saturating_sub(started.elapsed())).await;
            let status = if why.words == ldap::WRONG {
                StatusCode::UNAUTHORIZED
            } else {
                StatusCode::SERVICE_UNAVAILABLE
            };
            return refuse(&why, status);
        }
    };
    match access::admit(state, &provider.id, &provider.access, &identity).await {
        // two-factor sign-in: a directory's password is one factor, so the studio's code is still to come.
        Ok(user) if user.two_factor.is_some() => {
            state.failures.succeeded(call.peer);
            let ticket =
                crate::two_factor::ticket(state, &user.email, user.generation, Some(provider.access.session));
            crate::http::json(
                StatusCode::ACCEPTED,
                &json!({ "two_factor": true, "ticket": ticket }),
            )
        }
        Ok(user) => {
            state.failures.succeeded(call.peer);
            signed_in_log(state, call, provider, &user).await;
            crate::api::with_session_for(
                state,
                StatusCode::OK,
                &user,
                provider.access.session,
                crate::two_factor::BY_LDAP,
            )
            .await
        }
        Err(why) => {
            log_refusal(provider, &why);
            crate::audit::through_provider(state, &provider.id, &identity.email, call.peer, false).await;
            refuse(&why, StatusCode::FORBIDDEN)
        }
    }
}

/// Whether `username` and `password` are right at a directory (LDAP) `user` signs in through, for that same person
/// (the entry's GUID): the password again, before a change to the sign-in of an account with no password of the
/// studio's (two_factor.rs). `None` when the account signs in through no directory here.
pub(crate) async fn directory_password_ok(
    state: &State,
    user: &User,
    username: &str,
    password: &str,
) -> Option<bool> {
    let sign_in = state.sign_in.as_ref()?;
    let mut directories = 0;
    for link in &user.links {
        let Some(Kind::Ldap(ldap)) = sign_in.provider(&link.provider).map(|p| &p.kind) else {
            continue;
        };
        directories += 1;
        if ldap
            .sign_in(username, password)
            .await
            .is_ok_and(|identity| identity.subject == link.subject)
        {
            return Some(true);
        }
    }
    (directories > 0).then_some(false)
}

/// How long a session lasts for `user` through a directory (LDAP) here: its provider's length, the shortest with
/// several; `None` for an account that signs in through none.
pub(crate) fn directory_session(state: &State, user: &User) -> Option<Duration> {
    let sign_in = state.sign_in.as_ref()?;
    user.links
        .iter()
        .filter_map(|link| sign_in.provider(&link.provider))
        .filter(|p| matches!(p.kind, Kind::Ldap(_)))
        .map(|p| p.access.session)
        .min()
}

fn log_refusal(provider: &Provider, why: &Refused) {
    tracing::warn!(
        provider = provider.id,
        why = why.detail,
        "a sign-in through an identity provider was refused"
    );
}

async fn signed_in_log(state: &State, call: &Call, provider: &Provider, user: &User) {
    tracing::info!(
        email = user.email,
        provider = provider.id,
        "signed in through an identity provider"
    );
    crate::audit::through_provider(state, &provider.id, &user.email, call.peer, true).await;
}

async fn refused(
    state: &State,
    call: &Call,
    provider: &Provider,
    email: &str,
    why: &Refused,
    cookies: &[String],
) -> Answer {
    log_refusal(provider, why);
    crate::audit::through_provider(state, &provider.id, email, call.peer, false).await;
    page(StatusCode::FORBIDDEN, &why.words, cookies)
}

/// A person the provider signed in: let in as the rules say, with a session; or told why not.
async fn admitted(
    state: &State,
    call: &Call,
    provider: &Provider,
    identity: &Identity,
    clear: &[String],
) -> Answer {
    match access::admit(state, &provider.id, &provider.access, identity).await {
        Ok(user) => {
            signed_in_log(state, call, provider, &user).await;
            let mut cookies = clear.to_vec();
            cookies.push(crate::api::session_cookie(state, &user, provider.access.session));
            redirect("/", &cookies)
        }
        Err(why) => refused(state, call, provider, &identity.email, &why, clear).await,
    }
}

/// Where a person who signs out is sent to sign out at the provider they last signed in through, if it offers it.
pub(crate) async fn sign_out_at(state: &State, user: &User) -> Option<String> {
    let link = user.links.last()?;
    let provider = state.sign_in.as_ref()?.provider(&link.provider)?;
    match &provider.kind {
        Kind::Oidc(o) => o.sign_out().await,
        Kind::Saml(s) => {
            s.sign_out(link.name_id.as_deref()?, link.session.as_deref())
                .await
        }
        Kind::Ldap(_) => None,
        Kind::Proxy(x) => x.sign_out.clone(),
    }
}

/// Whether people sign in through providers here (a member may then be added without a password).
pub(crate) fn any(state: &State) -> bool {
    state.sign_in.as_ref().is_some_and(|s| !s.providers.is_empty())
}

#[cfg(test)]
mod tests;
