// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! How the studio's session follows the identity a proxy passes on, request by request - checked on every request,
//! before anything else reads who is asking:
//!
//! - **The same identity**: the session made for it goes on. A session made through the proxy is bound to the
//!   identity it was made for (who the person is, their address, name and groups, as the proxy said them): on a
//!   request that carries no identity of the proxy's, or another, it is worth nothing ([`crate::api::signed_in`]).
//! - **Another identity, or new groups**: the person is signed in again - their account found, their roles worked
//!   out again by the rules - and a new session replaces the one the browser held, whoever's it was. Two people's
//!   sessions are never mixed: through the proxy, the proxy says who is asking.
//! - **No identity**: a session made through the proxy is ended (its cookie cleared); a password's session goes on,
//!   as without a proxy (the way in when the proxy is down, from where it does not stand in front of the studio).
//! - **A token or headers that cannot be taken**, or a person the rules refuse: the request is refused, saying why.
//!
//! A program's own token (an API token, the admin token, the installation's token) says who asks without the proxy:
//! the proxy's identity beside it is not used. Any other `Authorization` a person's request carries through the proxy
//! (the proxy's token, or a password it passes on) is the proxy's, not the studio's: it is set aside, so the request
//! is the person's. A studio waiting for its first visit's setup is set up by that visit, as without a proxy.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use hyper::header::{self, HeaderValue};
use hyper::{Method, StatusCode};

use super::{Proxy, Seen, binding};
use crate::State;
use crate::http::{Answer, Call, problem};
use crate::model::User;
use crate::sign_in::access::{self, Identity, Refused};
use crate::sign_in::settings::{Kind, Provider};

/// How long an admission is taken again, without the rules, for a request that holds no session of it (a second
/// request sent before the first's answer set its cookie); and a refusal, before it is asked again.
const ADMITTED_FOR: Duration = Duration::from_secs(60);
const REFUSED_FOR: Duration = Duration::from_secs(30);
/// How long the same refusal from the same address is logged and audited once.
const NOTED_FOR: Duration = Duration::from_secs(60);
/// The most of each remembered.
const MOST: usize = 10_000;

/// What a node remembers of a proxy's sign-ins.
#[derive(Debug, Default)]
pub(crate) struct Memory {
    /// By person (who they are at the proxy): what the rules said at their latest sign-in - for that binding alone.
    people: Mutex<HashMap<String, Asked>>,
    /// By address and reason: when a refusal was last logged.
    noted: Mutex<HashMap<(IpAddr, String), Instant>>,
    /// One admission at a time: two requests of a person's first visit make one account.
    admitting: tokio::sync::Mutex<()>,
}

/// What the rules said of a person, for one binding: their account and its generation, or why not.
#[derive(Debug)]
struct Asked {
    bind: String,
    said: Result<(String, u64), Refused>,
    at: Instant,
}

impl Memory {
    /// What the rules said lately of `person` with binding `bind`, if they said it of that binding, lately.
    fn asked(&self, person: &str, bind: &str) -> Option<Result<(String, u64), Refused>> {
        let held = self.people.lock().ok()?;
        let asked = held.get(person).filter(|a| a.bind == bind)?;
        let lasts = if asked.said.is_ok() {
            ADMITTED_FOR
        } else {
            REFUSED_FOR
        };
        (asked.at.elapsed() < lasts).then(|| asked.said.clone())
    }

    fn remember(&self, person: &str, bind: &str, said: Result<(String, u64), Refused>) {
        if let Ok(mut people) = self.people.lock() {
            if people.len() >= MOST {
                people.clear();
            }
            people.insert(
                person.to_owned(),
                Asked {
                    bind: bind.to_owned(),
                    said,
                    at: Instant::now(),
                },
            );
        }
    }

    /// Whether a refusal of `detail` from `peer` is to be logged now: once a minute at most.
    fn to_note(&self, peer: IpAddr, detail: &str) -> bool {
        let Ok(mut noted) = self.noted.lock() else {
            return false;
        };
        let key = (peer, detail.to_owned());
        if noted.get(&key).is_some_and(|at| at.elapsed() < NOTED_FOR) {
            return false;
        }
        if noted.len() >= MOST {
            noted.retain(|_, at| at.elapsed() < NOTED_FOR);
            if noted.len() >= MOST {
                return false;
            }
        }
        noted.insert(key, Instant::now());
        true
    }
}

/// What becomes of a request.
#[derive(Debug)]
pub(crate) enum Through {
    /// It goes on, as `call` now says (its session, and the proxy's identity it carries), these cookies set on its
    /// answer.
    Go(Box<Call>, Vec<String>),
    /// It is answered here.
    Stop(Answer),
}

/// Requests that do not use the studio's session: what other systems call (webhooks, MCP, chats, forms, runs that
/// wait), the other providers' sign-ins, and the health check. The proxy's identity is only noted on them.
fn sessionless(path: &str) -> bool {
    ["/hooks/", "/mcp/", "/chat/"].iter().any(|p| path.starts_with(p))
        || crate::forms::is_outside(path)
        || crate::sign_in::is_sign_in(path)
        || path == "/health"
}

/// Whether `call` carries a program's own token: an API token, the admin token or the installation's.
fn program_token(state: &State, call: &Call) -> bool {
    let bearer = call
        .headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .and_then(|(_, v)| v.trim().split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        .map(|(_, token)| token.trim());
    bearer.is_some_and(|t| t.starts_with(crate::api_tokens::PREFIX))
        || crate::install::carries_admin_token(state, call)
        || crate::installation::named(state, call).is_some()
}

/// The request `call`, as the proxy's identity on it says (see the module's words).
pub(crate) async fn through(state: &State, mut call: Call) -> Through {
    let Some((provider, proxy)) = state.sign_in.as_ref().and_then(|s| {
        s.providers.iter().find_map(|p| match &p.kind {
            Kind::Proxy(proxy) => Some((p, proxy.as_ref())),
            _ => None,
        })
    }) else {
        return Through::Go(Box::new(call), Vec::new());
    };
    if program_token(state, &call) {
        return Through::Go(Box::new(call), Vec::new());
    }
    let seen = proxy.seen(&provider.id, &call).await;
    let bound = call
        .cookie
        .as_deref()
        .and_then(|c| state.keys.check_bound(c))
        .and_then(|(_, _, bound)| bound);
    let mut cookies = Vec::new();
    // A session made for a proxy's identity, on a request without that identity: worth nothing, and cleared.
    let end_bound = |call: &mut Call, cookies: &mut Vec<String>| {
        if bound.is_some() {
            call.cookie = None;
            cookies.push(crate::api::cleared_session(state));
        }
    };
    let sessionless = sessionless(&call.path);
    let identity = match seen {
        Seen::Nobody => {
            if !sessionless {
                end_bound(&mut call, &mut cookies);
            }
            return Through::Go(Box::new(call), cookies);
        }
        // Not a sign-in: what another system calls, with tokens of its own.
        Seen::Refused(_) if sessionless => return Through::Go(Box::new(call), cookies),
        Seen::Refused(why) => {
            noted(state, provider, proxy, &call, &why, "").await;
            end_bound(&mut call, &mut cookies);
            return Through::Stop(refusal(&call, &why.words, &cookies));
        }
        Seen::Person(identity) => identity,
    };
    let bind = binding(&provider.id, &identity);
    call.proxy = Some(bind.clone());
    if !sessionless {
        call.headers.retain(|(k, _)| k != "authorization");
    }
    if sessionless || bound.as_deref() == Some(bind.as_str()) && holds(state, &call).await {
        return Through::Go(Box::new(call), cookies);
    }
    // A studio waiting for its first visit's setup is set up by that visit: its owner's account, made on its page.
    if state.install.first_visit_sets_up() && state.model.users.is_empty().await {
        end_bound(&mut call, &mut cookies);
        return Through::Go(Box::new(call), cookies);
    }
    match admit(state, provider, proxy, &identity, &bind, &call).await {
        Ok(user) => {
            let (value, set) = crate::api::bound_session(state, &user, provider.access.session, &bind);
            call.cookie = Some(value);
            cookies.push(set);
            if call.method != Method::GET && call.method != Method::HEAD {
                // A change sent with the token of the session the browser held: the page asks for the new one.
                return Through::Stop(with_cookies(
                    problem(
                        StatusCode::UNAUTHORIZED,
                        "you were signed in again through your proxy, so nothing was changed: load the page again",
                    ),
                    &cookies,
                ));
            }
            Through::Go(Box::new(call), cookies)
        }
        Err(why) => {
            end_bound(&mut call, &mut cookies);
            Through::Stop(refusal(&call, &why.words, &cookies))
        }
    }
}

/// Whether the session `call` holds is still good: its account there, not removed, at the session's generation.
async fn holds(state: &State, call: &Call) -> bool {
    let Some((email, generation)) = call.cookie.as_deref().and_then(|c| state.keys.check(c)) else {
        return false;
    };
    state
        .model
        .users
        .get(&email)
        .await
        .is_some_and(|u| u.generation == generation && u.deleted.is_none())
}

/// The account of the person the proxy passed on, as the rules let them in; or why not. Refusals and admissions
/// are remembered a little while, so the requests of one page ask the rules once.
async fn admit(
    state: &State,
    provider: &Provider,
    proxy: &Proxy,
    identity: &Identity,
    bind: &str,
    call: &Call,
) -> Result<User, Refused> {
    let memory = &proxy.memory;
    let person = format!("{}\n{}", provider.id, identity.subject);
    // What the rules said of this person with these groups a moment ago, if their account is as it was then.
    let lately = || async {
        match memory.asked(&person, bind)? {
            Err(why) => Some(Err(why)),
            Ok((email, generation)) => {
                let user = state.model.users.get(&email).await?;
                (user.generation == generation && user.deleted.is_none()).then_some(Ok(user))
            }
        }
    };
    if let Some(said) = lately().await {
        return said;
    }
    let _one = memory.admitting.lock().await;
    // Another request of the same person's may have been admitted, or refused, meanwhile.
    if let Some(said) = lately().await {
        return said;
    }
    match access::admit(state, &provider.id, &provider.access, identity).await {
        Ok(user) => {
            tracing::info!(
                email = user.email,
                provider = provider.id,
                "signed in through the proxy"
            );
            crate::audit::through_provider(state, &provider.id, &user.email, call.peer, true).await;
            memory.remember(&person, bind, Ok((user.email.clone(), user.generation)));
            Ok(user)
        }
        Err(why) => {
            noted(state, provider, proxy, call, &why, &identity.email).await;
            memory.remember(&person, bind, Err(why.clone()));
            Err(why)
        }
    }
}

/// A refusal, in OpenDuct's log and the audit log - once a minute at most for the same reason from one address.
async fn noted(state: &State, provider: &Provider, proxy: &Proxy, call: &Call, why: &Refused, email: &str) {
    if !proxy.memory.to_note(call.peer, &why.detail) {
        return;
    }
    tracing::warn!(
        provider = provider.id,
        proxy = proxy.called,
        address = %call.peer,
        why = why.detail,
        "a sign-in through the proxy was refused"
    );
    crate::audit::through_provider(state, &provider.id, email, call.peer, false).await;
}

/// The answer refusing a request: a page saying why for a page of the studio's, its words as JSON for its API.
fn refusal(call: &Call, words: &str, cookies: &[String]) -> Answer {
    let page = (call.method == Method::GET || call.method == Method::HEAD) && !call.path.starts_with("/api/");
    if page {
        crate::sign_in::page(StatusCode::FORBIDDEN, words, cookies)
    } else {
        with_cookies(problem(StatusCode::FORBIDDEN, words), cookies)
    }
}

fn with_cookies(mut answer: Answer, cookies: &[String]) -> Answer {
    for c in cookies {
        if let Ok(v) = HeaderValue::from_str(c) {
            answer.headers_mut().append(header::SET_COOKIE, v);
        }
    }
    answer
}
