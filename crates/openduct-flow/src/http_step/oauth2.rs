// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An `oauth2` credential: any OAuth 2.0 service, by its token address and the client id and secret registered
//! with it - for services no app file covers. Two ways to a token, as `grant` says:
//!
//! - `client_credentials` (the default): the client id and secret are traded for a token whenever one is needed.
//! - `authorization_code`: a person signs in at the service (Sign in, under Credentials, through `authorize_url`);
//!   the code is traded for tokens with the credential's own client id and secret, and the token refreshed as it
//!   runs out.
//!
//! The token is sent as `Authorization: Bearer`, kept in the credential's `access_token`, `refresh_token` and
//! `expires_at`, as an app's OAuth sign-in keeps it; the sign-in at the service is the apps' own
//! ([`crate::app_files::oauth`]).

use std::time::Duration;

use base64::Engine as _;

use crate::app_files::{Grant, OAuth2, oauth};
use crate::apps::{Credential, MASK};
use crate::run::HttpRequest;

/// How long before a token runs out it is fetched again.
const EARLY: u64 = 60;
const TIMEOUT: Duration = Duration::from_secs(30);

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn given(credential: &Credential, name: &str) -> String {
    credential
        .fields
        .get(name)
        .map(|v| v.trim().to_owned())
        .unwrap_or_default()
}

/// The credential's way to a token.
fn grant(credential: &Credential) -> Result<Grant, String> {
    match given(credential, "grant").as_str() {
        "" | "client_credentials" => Ok(Grant::ClientCredentials),
        "authorization_code" => Ok(Grant::AuthorizationCode),
        other => Err(format!(
            "grant: {other:?} - client_credentials (the client's own token) or authorization_code (a person signs in)"
        )),
    }
}

/// An address the credential names: https, or http to this machine (a stand-in in tests).
fn address(credential: &Credential, name: &str) -> Result<String, String> {
    let text = given(credential, name);
    let url = reqwest::Url::parse(&text).map_err(|_| format!("{name}: {text:?} is not an address"))?;
    let local = url.host_str().is_some_and(|h| {
        h == "localhost" || crate::effects::literal_ip(h).is_some_and(|ip| ip.is_loopback())
    });
    if url.scheme() != "https" && !(url.scheme() == "http" && local) {
        return Err(format!("{name}: a token goes only over https"));
    }
    Ok(text)
}

/// The credential as the apps' OAuth code reads a sign-in: where a person signs in, where tokens are asked for,
/// the scopes, and how the client id and secret go.
fn config(credential: &Credential) -> Result<OAuth2, String> {
    let grant = grant(credential)?;
    let authorize = match grant {
        Grant::AuthorizationCode => address(credential, "authorize_url")?,
        _ => String::new(),
    };
    let audience = given(credential, "audience");
    Ok(OAuth2 {
        grant,
        authorize,
        token: address(credential, "token_url")?,
        token_named: None,
        authorize_named: None,
        hosts: Vec::new(),
        own: None,
        // The credential's own client signs in, not an install's registration with a vendor.
        own_client: true,
        scopes: given(credential, "scope")
            .split([' ', ','])
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        extra: if audience.is_empty() {
            Vec::new()
        } else {
            vec![("audience".to_owned(), audience)]
        },
        client_basic: match given(credential, "client_auth").as_str() {
            "" | "body" => false,
            "basic" => true,
            other => {
                return Err(format!(
                    "client_auth: {other:?} - body (the client id and secret in the form, the default) or basic"
                ));
            }
        },
        client_id_name: "client_id".to_owned(),
        callback_fields: Vec::new(),
        after_connect: None,
        keep: Vec::new(),
        registration_fields: Vec::new(),
        json_body: false,
        redirect_uri: None,
        login: None,
    })
}

/// Whether the credential wants a token now: it has none, or it runs out within a minute (`force`: the service no
/// longer takes it). Never in a test run, which reads no secret.
pub(crate) fn wanted(credential: &Credential, force: bool) -> bool {
    if credential.kind != "oauth2" || credential.fields.values().any(|v| v == MASK) {
        return false;
    }
    if force {
        return true;
    }
    let ends = given(credential, "expires_at").parse::<u64>().ok();
    given(credential, "access_token").is_empty() || ends.is_some_and(|e| e <= now() + EARLY)
}

/// The request for a fresh token: the client's own (client credentials), or a refresh (a person's sign-in).
pub(crate) fn refresh(credential: &Credential) -> Result<HttpRequest, String> {
    let config = config(credential)?;
    let mut form: Vec<(&str, String)> = match config.grant {
        Grant::ClientCredentials => {
            let mut form = vec![("grant_type", "client_credentials".to_owned())];
            if !config.scopes.is_empty() {
                form.push(("scope", config.scopes.join(" ")));
            }
            form.extend(config.extra.iter().map(|(k, v)| (k.as_str(), v.clone())));
            form
        }
        Grant::AuthorizationCode => {
            let token = given(credential, "refresh_token");
            if token.is_empty() {
                return Err(if given(credential, "access_token").is_empty() {
                    "no one has signed in with it yet: Sign in, under Credentials".to_owned()
                } else {
                    "its sign-in has run out and gave no refresh token: Sign in again, under Credentials"
                        .to_owned()
                });
            }
            vec![
                ("grant_type", "refresh_token".to_owned()),
                ("refresh_token", token),
            ]
        }
        // Not a grant an `oauth2` credential names (see `grant`).
        Grant::JwtBearer | Grant::Login => {
            return Err("grant: authorization_code or client_credentials".to_owned());
        }
    };
    let (id, secret) = (given(credential, "client_id"), given(credential, "client_secret"));
    let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
    if config.client_basic {
        let pair = format!("{id}:{secret}");
        headers.push((
            "authorization".to_owned(),
            format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(pair)),
        ));
    } else {
        form.push(("client_id", id));
        if !secret.is_empty() {
            form.push(("client_secret", secret));
        }
    }
    let body: Vec<String> = form
        .iter()
        .map(|(k, v)| format!("{}={}", crate::run::form_encode(k), crate::run::form_encode(v)))
        .collect();
    Ok(HttpRequest {
        // Asking for a token changes nothing at the service: a preview may ask for one.
        read: true,
        method: "POST".to_owned(),
        url: config.token,
        headers,
        query: Vec::new(),
        body: Some((
            "application/x-www-form-urlencoded".to_owned(),
            body.join("&").into_bytes(),
        )),
        timeout: TIMEOUT,
    })
}

/// Where a person is sent to sign in at the service, for a credential whose grant is `authorization_code`.
pub fn authorize_url(
    credential: &Credential,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> Result<String, String> {
    let config = config(credential)?;
    if config.grant != Grant::AuthorizationCode {
        return Err(
            "its grant is client_credentials: no one signs in, its token is fetched as it is needed"
                .to_owned(),
        );
    }
    oauth::authorize_url(
        &config,
        credential,
        &given(credential, "client_id"),
        redirect_uri,
        state,
        challenge,
    )
}

/// The request that trades the code the service gave back for tokens, with the credential's client id and secret.
pub fn exchange(
    credential: &Credential,
    code: &str,
    redirect_uri: &str,
    verifier: &str,
) -> Result<HttpRequest, String> {
    let config = config(credential)?;
    oauth::exchange(
        &config,
        credential,
        &given(credential, "client_id"),
        &given(credential, "client_secret"),
        code,
        redirect_uri,
        verifier,
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn credential(fields: &[(&str, &str)]) -> Credential {
        Credential {
            kind: "oauth2".to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    fn form(request: &HttpRequest) -> String {
        String::from_utf8(request.body.clone().unwrap().1).unwrap()
    }

    #[test]
    fn client_credentials_are_traded_for_a_token() {
        let c = credential(&[
            ("token_url", "https://auth.example.com/oauth/token"),
            ("client_id", "cid"),
            ("client_secret", "made-up secret"),
            ("scope", "read:orders write:orders"),
            ("audience", "https://api.example.com"),
        ]);
        assert!(wanted(&c, false), "no token yet");
        let r = refresh(&c).unwrap();
        assert_eq!(r.url, "https://auth.example.com/oauth/token");
        assert_eq!(
            form(&r),
            "grant_type=client_credentials&scope=read%3Aorders+write%3Aorders&audience=https%3A%2F%2Fapi.example.com\
             &client_id=cid&client_secret=made-up+secret"
        );
        // As HTTP basic, when the service wants it so.
        let mut basic = c.clone();
        basic.fields.insert("client_auth".to_owned(), "basic".to_owned());
        let r = refresh(&basic).unwrap();
        assert!(!form(&r).contains("client_secret"));
        assert!(
            r.headers
                .iter()
                .any(|(k, v)| k == "authorization" && v.starts_with("Basic "))
        );
    }

    #[test]
    fn a_token_is_wanted_when_it_is_missing_or_runs_out() {
        let later = (now() + 3_600).to_string();
        let soon = (now() + 10).to_string();
        let mut c = credential(&[("token_url", "https://auth.example.com/t"), ("client_id", "cid")]);
        c.fields.insert("access_token".to_owned(), "t1".to_owned());
        assert!(!wanted(&c, false), "a token with no end is used");
        c.fields.insert("expires_at".to_owned(), later);
        assert!(!wanted(&c, false));
        assert!(wanted(&c, true), "the service no longer takes it");
        c.fields.insert("expires_at".to_owned(), soon);
        assert!(wanted(&c, false), "it runs out within a minute");
        assert!(!wanted(&c.masked(), true), "a test run reads no secret");
    }

    #[test]
    fn a_person_s_sign_in_is_refreshed_with_the_credential_s_own_client() {
        let mut c = credential(&[
            ("grant", "authorization_code"),
            ("authorize_url", "https://auth.example.com/authorize"),
            ("token_url", "https://auth.example.com/token"),
            ("client_id", "cid"),
            ("client_secret", "cs"),
            ("scope", "offline_access,read"),
        ]);
        let e = refresh(&c).unwrap_err();
        assert!(e.contains("no one has signed in"), "{e}");
        let url = authorize_url(&c, "https://studio.example.com/oauth/callback", "st", "ch").unwrap();
        assert!(
            url.starts_with("https://auth.example.com/authorize?response_type=code&client_id=cid"),
            "{url}"
        );
        assert!(
            url.contains("code_challenge=ch") && url.contains("scope=offline_access+read"),
            "{url}"
        );
        let r = exchange(&c, "the-code", "https://studio.example.com/oauth/callback", "v").unwrap();
        assert!(
            form(&r).contains("grant_type=authorization_code&code=the-code"),
            "{}",
            form(&r)
        );
        assert!(form(&r).contains("client_secret=cs"), "{}", form(&r));
        c.fields.insert("access_token".to_owned(), "t".to_owned());
        c.fields.insert("refresh_token".to_owned(), "r1".to_owned());
        let r = refresh(&c).unwrap();
        assert_eq!(
            form(&r),
            "grant_type=refresh_token&refresh_token=r1&client_id=cid&client_secret=cs"
        );
    }

    #[test]
    fn what_is_refused() {
        for (fields, said) in [
            (
                vec![("token_url", "http://auth.example.com/t"), ("client_id", "c")],
                "only over https",
            ),
            (
                vec![("token_url", "not an address"), ("client_id", "c")],
                "is not an address",
            ),
            (
                vec![("token_url", "https://a.example/t"), ("grant", "password")],
                "grant:",
            ),
            (
                vec![("token_url", "https://a.example/t"), ("client_auth", "jwt")],
                "client_auth:",
            ),
            (
                vec![
                    ("token_url", "https://a.example/t"),
                    ("grant", "authorization_code"),
                ],
                "authorize_url:",
            ),
        ] {
            let e = refresh(&credential(&fields)).unwrap_err();
            assert!(e.contains(said), "{fields:?}: {e}");
        }
        let e = authorize_url(
            &credential(&[("token_url", "https://a.example/t")]),
            "https://s.example/cb",
            "s",
            "c",
        )
        .unwrap_err();
        assert!(e.contains("no one signs in"), "{e}");
        assert!(
            refresh(&credential(&[("token_url", "http://127.0.0.1:9/t")])).is_ok(),
            "this machine, in tests"
        );
    }
}
