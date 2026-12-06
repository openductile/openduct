// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The HTTP step's own kinds of credential beyond a bearer token, a header and HTTP basic: a key in the query
//! (`query`), headers and query values of one's own (`custom`), HTTP digest (`digest`), any OAuth 2.0 service
//! (`oauth2`) and OAuth 1.0a (`oauth1`).

use serde_json::Value as Json;

use crate::apps::{Credential, MASK};
use crate::run::HttpRequest;

/// The most headers and query values a `custom` credential gives.
const MAX_CUSTOM: usize = 50;

/// Puts `value` in `pairs` under `name`, in place of any the step gave of that name (a header's in any case).
fn replace(pairs: &mut Vec<(String, String)>, name: &str, value: String, any_case: bool) {
    pairs.retain(|(k, _)| {
        if any_case {
            !k.eq_ignore_ascii_case(name)
        } else {
            k != name
        }
    });
    pairs.push((name.to_owned(), value));
}

/// A `custom` credential's field: `{"name": "value"}` as JSON (a number or true as its text).
fn custom_pairs(credential: &Credential, field: &str) -> Result<Vec<(String, String)>, String> {
    let Some(text) = credential.fields.get(field).filter(|t| !t.trim().is_empty()) else {
        return Ok(Vec::new());
    };
    let json: Json =
        serde_json::from_str(text).map_err(|_| format!("{field}: JSON, as {{\"X-Api-Key\": \"...\"}}"))?;
    let fields = json
        .as_object()
        .ok_or_else(|| format!("{field}: JSON names and their values, as {{\"X-Api-Key\": \"...\"}}"))?;
    if fields.len() > MAX_CUSTOM {
        return Err(format!("{field}: at most {MAX_CUSTOM}"));
    }
    fields
        .iter()
        .map(|(k, v)| {
            let value = match v {
                Json::String(s) => s.clone(),
                Json::Number(_) | Json::Bool(_) => v.to_string(),
                _ => return Err(format!("{field}.{k}: a text, a number or true or false")),
            };
            if k.trim().is_empty() {
                return Err(format!("{field}: a name is blank"));
            }
            Ok((k.trim().to_owned(), value))
        })
        .collect()
}

/// Adds a credential of one of these kinds to `request`; None when it is of another kind.
pub(crate) fn apply(request: &mut HttpRequest, credential: &Credential) -> Option<Result<(), String>> {
    Some(match credential.kind.as_str() {
        "query" => {
            let name = credential
                .fields
                .get("name")
                .map(|n| n.trim())
                .unwrap_or_default();
            if name.is_empty() {
                Err("name: the query value's name, as api_key".to_owned())
            } else {
                replace(&mut request.query, name, credential.field("value"), false);
                Ok(())
            }
        }
        "custom" => {
            // A test run reads no secret: not even the names, which are in it.
            if credential.fields.values().any(|v| v == MASK) {
                request
                    .headers
                    .push(("authorization".to_owned(), MASK.to_owned()));
                return Some(Ok(()));
            }
            (|| {
                let headers = custom_pairs(credential, "headers")?;
                let query = custom_pairs(credential, "query")?;
                if headers.is_empty() && query.is_empty() {
                    return Err(
                        "headers or query: the values it adds, as {\"X-Api-Key\": \"...\"}".to_owned(),
                    );
                }
                for (k, v) in headers {
                    replace(&mut request.headers, &k, v, true);
                }
                for (k, v) in query {
                    replace(&mut request.query, &k, v, false);
                }
                Ok(())
            })()
        }
        // Sent first without a sign-in: the service's challenge is answered (see `super::digest`).
        "digest" => Ok(()),
        "oauth2" => {
            let token = credential.field("access_token");
            replace(
                &mut request.headers,
                "authorization",
                format!("Bearer {token}"),
                true,
            );
            Ok(())
        }
        "oauth1" => super::oauth1::sign(request, credential),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use std::time::Duration;

    use super::*;

    fn get() -> HttpRequest {
        HttpRequest {
            read: true,
            method: "GET".to_owned(),
            url: "https://api.example.com/items".to_owned(),
            headers: vec![("X-Api-Key".to_owned(), "the step's".to_owned())],
            query: vec![
                ("api_key".to_owned(), "the step's".to_owned()),
                ("page".to_owned(), "2".to_owned()),
            ],
            body: None,
            timeout: Duration::from_secs(30),
        }
    }

    fn credential(kind: &str, fields: &[(&str, &str)]) -> Credential {
        Credential {
            kind: kind.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    #[test]
    fn a_key_in_the_query_replaces_the_step_s_own() {
        let mut r = get();
        apply(
            &mut r,
            &credential("query", &[("name", "api_key"), ("value", "made-up-key")]),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            r.query,
            [
                ("page".to_owned(), "2".to_owned()),
                ("api_key".to_owned(), "made-up-key".to_owned())
            ]
        );
        let e = apply(&mut get(), &credential("query", &[("value", "k")]))
            .unwrap()
            .unwrap_err();
        assert!(e.contains("name:"), "{e}");
    }

    #[test]
    fn custom_headers_and_query_values() {
        let mut r = get();
        let c = credential(
            "custom",
            &[
                (
                    "headers",
                    r#"{"x-api-key": "k1", "X-Api-Secret": "s1", "X-Version": 3}"#,
                ),
                ("query", r#"{"tenant": "t"}"#),
            ],
        );
        apply(&mut r, &c).unwrap().unwrap();
        assert_eq!(
            r.headers,
            [
                ("x-api-key".to_owned(), "k1".to_owned()),
                ("X-Api-Secret".to_owned(), "s1".to_owned()),
                ("X-Version".to_owned(), "3".to_owned()),
            ]
        );
        assert!(r.query.contains(&("tenant".to_owned(), "t".to_owned())));
        for (fields, said) in [
            (vec![], "headers or query"),
            (vec![("headers", "X-Key: 1")], "JSON"),
            (vec![("headers", "[1]")], "names and their values"),
            (vec![("headers", r#"{"a": {"b": 1}}"#)], "a text, a number"),
            (vec![("headers", r#"{" ": "x"}"#)], "blank"),
        ] {
            let e = apply(&mut get(), &credential("custom", &fields))
                .unwrap()
                .unwrap_err();
            assert!(e.contains(said), "{fields:?}: {e}");
        }
        let many: serde_json::Map<String, Json> = (0..=MAX_CUSTOM)
            .map(|i| (format!("h{i}"), Json::from("v")))
            .collect();
        let e = apply(
            &mut get(),
            &credential("custom", &[("headers", &Json::Object(many).to_string())]),
        )
        .unwrap()
        .unwrap_err();
        assert!(e.contains("at most 50"), "{e}");
    }

    #[test]
    fn an_oauth2_token_digest_and_other_kinds() {
        let mut r = get();
        apply(&mut r, &credential("oauth2", &[("access_token", "t1")]))
            .unwrap()
            .unwrap();
        assert!(
            r.headers
                .contains(&("authorization".to_owned(), "Bearer t1".to_owned()))
        );
        let mut r = get();
        apply(
            &mut r,
            &credential("digest", &[("username", "u"), ("password", "p")]),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            r.headers,
            get().headers,
            "digest answers a challenge, after the first answer"
        );
        assert!(apply(&mut get(), &credential("bearer", &[])).is_none());
    }
}
