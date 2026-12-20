// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The openduct step's way into the studio: a workflow's request to the studio's own API, answered here as the same
//! request over HTTP would be - its API token checked and limited, the audit log written - without going out to the
//! network and back (a studio on this machine's own address is reached so too).
//!
//! A run reaches its own workspace only: a token of another workspace is refused. Its requests come from `::`, so a
//! workflow sending wrong tokens is held back by itself and never holds back a person at this machine.

use std::net::{IpAddr, Ipv6Addr};
use std::sync::Weak;

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::Method;
use openduct_flow::HttpRequest;
use openduct_flow::agent::Pending;
use serde_json::{Value, json};

use crate::State;
use crate::http::Call;

/// Where a workspace's runs ask the studio.
#[derive(Debug)]
pub(crate) struct Own {
    /// The studio, while it runs (held weakly: the studio holds what its runs use).
    pub state: Weak<State>,
    pub workspace: String,
}

impl openduct_flow::Studio for Own {
    fn call<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let state = self
                .state
                .upgrade()
                .ok_or("the studio is stopping: ask again in a moment")?;
            let call = call_of(request, &self.workspace)?;
            let answer = crate::api::route(&state, call).await;
            let status = answer.status().as_u16();
            let bytes = answer
                .into_body()
                .collect()
                .await
                .map(http_body_util::Collected::to_bytes)
                .unwrap_or_default();
            let body = serde_json::from_slice::<Value>(&bytes)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()));
            Ok(openduct_expr::Value::from_json(
                &json!({ "status": status, "headers": {}, "body": body }),
            ))
        })
    }
}

/// The request as the studio's API reads one: its token, and nothing a browser's session would bring.
fn call_of(request: HttpRequest, workspace: &str) -> Result<Call, String> {
    let (path, query) = match request.url.split_once('?') {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => (request.url.clone(), String::new()),
    };
    if !path.starts_with("/api/") || path.contains("..") {
        return Err(format!("{path:?}: only the studio's API (/api/...)"));
    }
    let method = Method::from_bytes(request.method.as_bytes()).map_err(|e| e.to_string())?;
    let (content_type, raw) = request.body.unwrap_or_default();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).map_err(|e| format!("the request's body is not JSON: {e}"))?
    };
    let headers = request
        .headers
        .into_iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("authorization"))
        .map(|(name, value)| (name.to_ascii_lowercase(), value))
        .collect();
    Ok(Call {
        method,
        path,
        query,
        peer: IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        cookie: None,
        csrf: None,
        workspace: Some(workspace.to_owned()),
        body,
        raw: Bytes::from(raw),
        content_type,
        headers,
        host: String::new(),
        proxy: None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn request(method: &str, url: &str, body: Option<&str>) -> HttpRequest {
        HttpRequest {
            read: method == "GET",
            method: method.to_owned(),
            url: url.to_owned(),
            headers: vec![
                ("Authorization".to_owned(), "Bearer odapi_x".to_owned()),
                ("cookie".to_owned(), "od_session=stolen".to_owned()),
            ],
            query: Vec::new(),
            body: body.map(|b| ("application/json".to_owned(), b.as_bytes().to_vec())),
            timeout: std::time::Duration::from_secs(1),
        }
    }

    #[test]
    fn a_request_reaches_the_api_of_its_own_workspace_with_its_token_alone() {
        let call = call_of(
            request("POST", "/api/workflows/w1/active", Some(r#"{"active":false}"#)),
            "ws1",
        )
        .unwrap();
        assert_eq!(call.method, Method::POST);
        assert_eq!(call.path, "/api/workflows/w1/active");
        assert_eq!(call.workspace.as_deref(), Some("ws1"));
        assert_eq!(call.body, json!({ "active": false }));
        assert_eq!(
            call.headers,
            vec![("authorization".to_owned(), "Bearer odapi_x".to_owned())]
        );
        assert!(call.cookie.is_none() && call.csrf.is_none());
        assert_eq!(call.peer, IpAddr::V6(Ipv6Addr::UNSPECIFIED));
        let call = call_of(request("GET", "/api/runs?x=1", None), "ws1").unwrap();
        assert_eq!(
            (call.path.as_str(), call.query.as_str(), &call.body),
            ("/api/runs", "x=1", &Value::Null)
        );
        for wrong in [
            "/hooks/abc",
            "/waits/t",
            "/api/../hooks/abc",
            "https://example.com/api/runs",
        ] {
            assert!(call_of(request("GET", wrong, None), "ws1").is_err(), "{wrong}");
        }
    }
}
