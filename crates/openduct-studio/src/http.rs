// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The studio's HTTP server: HTTP/1.1, every connection and request bounded, and the checks every request passes
//! before it is answered - the `Host` it names must be one of the studio's (so a site that points its own name at
//! this machine cannot reach it), and a change must come as JSON from the studio's own page.

use std::convert::Infallible;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Incoming;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::State;

/// The most connections at once.
const MAX_CONNECTIONS: usize = 1024;
/// The largest request body, in bytes.
pub(crate) const MAX_BODY: usize = 1024 * 1024;
/// How long a request's headers may take to arrive.
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
/// How many webhook deliveries with files are read at once: each may be as large as a file.
static UPLOADS: Semaphore = Semaphore::const_new(8);

pub(crate) type Answer = Response<Full<Bytes>>;
/// An answer whose body may come in parts (a chat's answer as it is made); every other answer is whole.
pub(crate) type Streamed = Response<http_body_util::combinators::BoxBody<Bytes, Infallible>>;

/// A request, read and checked.
#[derive(Debug)]
pub(crate) struct Call {
    pub method: Method,
    pub path: String,
    /// What follows `?`, as sent.
    pub query: String,
    pub peer: IpAddr,
    pub cookie: Option<String>,
    pub csrf: Option<String>,
    /// The workspace the request is for (`x-openduct-workspace`).
    pub workspace: Option<String>,
    /// The body as JSON (a webhook's: `null` when it is not JSON).
    pub body: Value,
    /// A webhook's body as it came, its type, and its headers (names in small letters).
    pub raw: Bytes,
    pub content_type: String,
    pub headers: Vec<(String, String)>,
    /// The name (and port) the studio was reached by, as sent: what an address back to it is built from.
    pub host: String,
    /// Signing in through a proxy: the identity the proxy passed on with this request, checked, as a session made for
    /// it is bound to (sign_in/proxy). `None`: the request carries none.
    pub proxy: Option<String>,
}

/// Serves the studio on `listener` until `stop` completes - or, `links_only`, file links alone (their own listener,
/// `--file-links-address`).
pub(crate) async fn serve(
    listener: TcpListener,
    state: Arc<State>,
    links_only: bool,
    stop: impl Future<Output = ()>,
) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    tokio::pin!(stop);
    loop {
        let accepted = tokio::select! {
            () = &mut stop => return,
            accepted = listener.accept() => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(a) => a,
            Err(e) => {
                tracing::warn!(error = %e, "cannot accept a studio connection");
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            drop(stream);
            continue;
        };
        let state = Arc::clone(&state);
        tokio::spawn(async move {
            // the studio over HTTPS: with a certificate, every connection is TLS, its handshake within the time a
            // request's headers are given.
            match state.tls.clone() {
                Some(tls) => {
                    if let Some(secured) = tls.accept(stream, HEADER_TIMEOUT).await {
                        converse(secured, state, peer, links_only).await;
                    }
                }
                None => converse(stream, state, peer, links_only).await,
            }
            drop(slot);
        });
    }
}

/// One connection's requests, over HTTP/1.1, each answered in turn.
async fn converse<S>(stream: S, state: Arc<State>, peer: SocketAddr, links_only: bool)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let service = hyper::service::service_fn(move |request| {
        let state = Arc::clone(&state);
        async move {
            Ok::<_, Infallible>(if links_only {
                crate::file_links::serve::serve(
                    &state.file_links,
                    true,
                    &state.trusted_proxies,
                    peer,
                    request,
                )
                .await
            } else {
                answer(&state, peer, request).await
            })
        }
    });
    let connection = hyper::server::conn::http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_TIMEOUT)
        .max_buf_size(64 * 1024)
        .serve_connection(TokioIo::new(stream), service);
    if let Err(e) = connection.await {
        tracing::debug!(error = %e, "studio connection ended");
    }
}

async fn answer(state: &State, peer: SocketAddr, request: Request<Incoming>) -> Streamed {
    // a run's file shared by link: answered apart from everything else - no host check, no session, no cookie.
    if crate::file_links::serve::is_link(request.uri().path()) {
        let links = &state.file_links;
        return crate::file_links::serve::serve(
            links,
            links.on_studio_port(),
            &state.trusted_proxies,
            peer,
            request,
        )
        .await;
    }
    let mut response = match checked(state, peer, request).await {
        // Signing in through a proxy: who the proxy says asks, before anything reads it.
        Ok(call) => match crate::sign_in::proxy::through(state, call).await {
            crate::sign_in::proxy::Through::Go(call, cookies) => {
                let mut response = routed(state, *call).await;
                for c in cookies {
                    if let Ok(v) = HeaderValue::from_str(&c) {
                        response.headers_mut().append(header::SET_COOKIE, v);
                    }
                }
                response
            }
            crate::sign_in::proxy::Through::Stop(refused) => refused.map(BodyExt::boxed),
        },
        Err(refused) => refused.map(BodyExt::boxed),
    };
    secure(response.headers_mut());
    response
}

/// A request that passed every check, answered.
async fn routed(state: &State, call: Call) -> Streamed {
    match call {
        call if call.path.starts_with("/chat/") => crate::chat::route(state, call).await, // chat trigger
        // A webhook's delivery: its answer whole, or as a step writes it. A workspace's Git webhook is not a
        // workflow's: it goes on to the API's routes (developer CI/CD), which check its signature.
        call if call.method == hyper::Method::POST
            && call.path.starts_with("/hooks/")
            && !crate::cicd::is_git_hook(&call.path) =>
        {
            let hook = call
                .path
                .trim_start_matches("/hooks/")
                .split('/')
                .next()
                .unwrap_or_default()
                .to_owned();
            crate::hooks::deliver(state, &call, &hook).await
        }
        call => crate::api::route(state, call).await.map(BodyExt::boxed),
    }
}

/// The request, if it passes the checks every request must; the answer refusing it if not.
async fn checked(state: &State, peer: SocketAddr, request: Request<Incoming>) -> Result<Call, Answer> {
    // A webhook is called by another system, not the studio's page: it is reached by whatever name the caller
    // knows, sends what it sends, and is guarded by its workflow's own token instead.
    // MCP: a workspace's MCP server is called by AI assistants as a webhook is, guarded by the workspace's tokens.
    // chat trigger: a chat's page and its messages are reached as a webhook is.
    // forms-and-resume: a form's page and a run's one-time address are reached as a webhook is.
    let path = request.uri().path();
    let outside = crate::forms::is_outside(path);
    let hook =
        path.starts_with("/hooks/") || path.starts_with("/mcp/") || path.starts_with("/chat/") || outside;
    let reached = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let host = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .map(host_name);
    if !hook && !host.as_deref().is_some_and(|h| state.hosts.allows(h)) {
        return Err(problem(
            StatusCode::MISDIRECTED_REQUEST,
            "this studio is not reached by that name: start it with --studio-host <name> to allow one",
        ));
    }
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or_default().to_owned();
    // Signing in through an identity provider: SAML's answer is a form the provider's page posts here, and every
    // step of a sign-in reads the cookies that hold it (sign_in/pending.rs).
    let form = crate::sign_in::takes_form(&method, &path);
    let sign_in = crate::sign_in::is_sign_in(&path);
    let content_type = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|c| c.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let headers: Vec<(String, String)> = if hook {
        request
            .headers()
            .iter()
            .filter_map(|(k, v)| v.to_str().ok().map(|v| (k.as_str().to_owned(), v.to_owned())))
            .collect()
    } else {
        // developer CI/CD: an API request may be signed with a token (`Authorization: Bearer odapi_...`).
        // embedding: or come from a frame of another site, with its framed session's cookie.
        // served over A2A: an agent's request says the version of the protocol it speaks.
        // Signing in through a proxy: the headers it passes the person's identity in (a name may be UTF-8).
        let proxy = crate::sign_in::proxy_headers(state);
        request
            .headers()
            .iter()
            .filter(|(k, v)| {
                *k == header::AUTHORIZATION
                    || *k == "a2a-version"
                    || (*k == header::COOKIE && v.as_bytes().windows(15).any(|w| w == b"openduct_embed="))
                    || (*k == header::COOKIE && sign_in)
                    || proxy.contains(&k.as_str())
            })
            .filter_map(|(k, v)| {
                let v = if proxy.contains(&k.as_str()) {
                    std::str::from_utf8(v.as_bytes()).ok()
                } else {
                    v.to_str().ok()
                };
                v.map(|v| (k.as_str().to_owned(), v.to_owned()))
            })
            .collect()
    };
    let cookie = session_cookie(request.headers());
    let csrf = request
        .headers()
        .get("x-openduct-csrf")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let workspace = request
        .headers()
        .get("x-openduct-workspace")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut raw = Bytes::new();
    let body = if method == Method::GET || method == Method::HEAD {
        Value::Null
    } else if form {
        raw = match Limited::new(request.into_body(), MAX_BODY).collect().await {
            Ok(collected) => collected.to_bytes(),
            Err(_) => {
                return Err(problem(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    &format!("an answer of at most {MAX_BODY} bytes"),
                ));
            }
        };
        Value::Null
    } else if hook {
        // forms-and-resume: a form's answers may be larger. files: a webhook's upload may be larger, and a few such
        // deliveries are read at once.
        let upload = !outside && content_type.starts_with("multipart/form-data");
        let limit = if outside {
            crate::forms::MAX_BODY
        } else if upload {
            crate::run_files::MAX_UPLOAD
        } else {
            MAX_BODY
        };
        let _turn = if upload {
            UPLOADS.acquire().await.ok()
        } else {
            None
        };
        raw = match Limited::new(request.into_body(), limit).collect().await {
            Ok(collected) => collected.to_bytes(),
            Err(_) => {
                return Err(problem(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    &format!("a delivery of at most {limit} bytes"),
                ));
            }
        };
        serde_json::from_slice(&raw).unwrap_or(Value::Null)
    } else {
        // A change: from the studio's own page (a browser names the page's origin), as JSON (which another site
        // cannot send without the browser asking this server first, and this server never agrees).
        if let Some(origin) = request
            .headers()
            .get(header::ORIGIN)
            .and_then(|o| o.to_str().ok())
        {
            let origin_host = origin.split_once("://").map_or(origin, |(_, rest)| rest);
            if !state.hosts.allows(&host_name(origin_host)) {
                return Err(problem(
                    StatusCode::FORBIDDEN,
                    "a change from another site: a studio reached through a proxy is started with --studio-host \
                     <the name in the browser's address bar>",
                ));
            }
        }
        let json = request
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|c| c.to_str().ok())
            .is_some_and(|c| {
                c.split(';')
                    .next()
                    .is_some_and(|t| t.trim() == "application/json")
            });
        if !json {
            return Err(problem(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "a change is sent as application/json",
            ));
        }
        // app generator: an API description for a custom app may be a few megabytes - for a signed-in session, and
        // a few such requests read at once, as uploads are.
        let signed = cookie.as_deref().and_then(|c| state.keys.check(c)).is_some();
        let large = signed && path == "/api/apps/custom";
        let most = if large {
            crate::custom_apps::MAX_BODY
        } else {
            MAX_BODY
        };
        let _turn = if large { UPLOADS.acquire().await.ok() } else { None };
        let bytes = match Limited::new(request.into_body(), most).collect().await {
            Ok(collected) => collected.to_bytes(),
            Err(_) => {
                return Err(problem(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    &format!("a request of at most {most} bytes"),
                ));
            }
        };
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes)
                .map_err(|_| problem(StatusCode::BAD_REQUEST, "the body is not JSON"))?
        }
    };
    Ok(Call {
        method,
        path,
        query,
        peer: peer.ip(),
        cookie,
        csrf,
        workspace,
        body,
        raw,
        content_type,
        headers,
        host: reached,
        proxy: None,
    })
}

/// `name` of `name:port` or `[v6]:port`, in small letters.
pub(crate) fn host_name(value: &str) -> String {
    let value = value.trim();
    let name = if let Some(rest) = value.strip_prefix('[') {
        rest.split(']').next().unwrap_or(rest)
    } else {
        value.rsplit_once(':').map_or(value, |(name, port)| {
            if port.chars().all(|c| c.is_ascii_digit()) {
                name
            } else {
                value
            }
        })
    };
    name.to_ascii_lowercase()
}

fn session_cookie(headers: &hyper::HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == crate::api::COOKIE)
        .map(|(_, value)| value.to_owned())
}

/// The policy of every answer that brings none of its own.
pub(crate) const POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' \
     data:; connect-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'self'";

/// Headers on every answer: no framing by another site, no guessing of types, no referrer, scripts from here only.
fn secure(headers: &mut hyper::HeaderMap) {
    let set = |headers: &mut hyper::HeaderMap, name: &'static str, value: &'static str| {
        headers.insert(name, HeaderValue::from_static(value));
    };
    // chat trigger: a chat's page brings its own policy - framed only by the sites its workflow names.
    if !headers.contains_key("content-security-policy") {
        set(headers, "content-security-policy", POLICY);
        set(headers, "x-frame-options", "DENY");
    }
    set(headers, "x-content-type-options", "nosniff");
    set(headers, "referrer-policy", "no-referrer");
    set(headers, "cross-origin-opener-policy", "same-origin");
}

/// A JSON answer.
pub(crate) fn json(status: StatusCode, body: &Value) -> Answer {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// An answer saying what is wrong, as `{"error": "..."}`.
pub(crate) fn problem(status: StatusCode, why: &str) -> Answer {
    json(status, &json!({ "error": why }))
}

/// The names the studio answers to: these machine names, its listen address, and those it was given.
#[derive(Debug, Clone)]
pub(crate) struct Hosts(Vec<String>);

impl Hosts {
    pub(crate) fn new(listen: SocketAddr, given: &[String]) -> Self {
        let mut names: Vec<String> = ["localhost", "127.0.0.1", "::1"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        if !listen.ip().is_unspecified() {
            names.push(listen.ip().to_string());
        }
        names.extend(given.iter().map(|g| host_name(g)));
        Self(names)
    }

    pub(crate) fn allows(&self, name: &str) -> bool {
        self.0.iter().any(|n| n == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_host_is_its_name_without_the_port() {
        assert_eq!(host_name("LocalHost:5480"), "localhost");
        assert_eq!(host_name("[::1]:5480"), "::1");
        assert_eq!(host_name("studio.example.com"), "studio.example.com");
        let hosts = Hosts::new("0.0.0.0:5480".parse().unwrap(), &["Flows.Example.com".to_owned()]);
        assert!(hosts.allows("localhost") && hosts.allows("flows.example.com"));
        assert!(!hosts.allows("0.0.0.0") && !hosts.allows("attacker.example"));
    }
}
