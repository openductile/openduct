// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app a person signs in to at the vendor (OAuth 2.0), end to end against a stand-in vendor on this machine: the
//! credential holds the client of the person's own app at the vendor; Connect keeps it, sealed, and sends the person
//! to the vendor with PKCE and a sealed state; the callback trades the code for tokens with that client and keeps
//! them beside it; a workflow calls the vendor with them; a token the vendor no longer takes is refreshed with the
//! same client and kept.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use base64::Engine as _;
use serde_json::{Value, json};
use studio::{call, owner, start_with, stop, until};

#[derive(Default)]
struct Vendor {
    /// The PKCE challenge the sign-in was started with.
    challenge: String,
    /// Tokens it takes now.
    valid: Vec<String>,
    refreshed: u32,
}

fn form(body: &str) -> std::collections::BTreeMap<String, String> {
    body.split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.replace("%3A", ":").replace("%2F", "/")))
        .collect()
}

/// A stand-in vendor: `/token` trades a code (checking the PKCE verifier and the client) or a refresh token, `/v1/me`
/// answers only to a token it takes.
fn vendor(state: Arc<Mutex<Vendor>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut seen = Vec::new();
            let mut buf = [0u8; 8192];
            let (head, body) = loop {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break (String::new(), String::new()),
                    Ok(n) => seen.extend_from_slice(&buf[..n]),
                }
                let text = String::from_utf8_lossy(&seen).into_owned();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let length = head
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        break (head.to_owned(), body.to_owned());
                    }
                }
            };
            let mut v = state.lock().unwrap();
            let (status, answer) = if head.starts_with("POST /token") {
                let f = form(&body);
                let client = f.get("client_id").map(String::as_str) == Some("cid")
                    && f.get("client_secret").map(String::as_str) == Some("csecret");
                match f.get("grant_type").map(String::as_str) {
                    Some("authorization_code")
                        if client && f.get("code").map(String::as_str) == Some("code-1") =>
                    {
                        let verifier = f.get("code_verifier").cloned().unwrap_or_default();
                        let digest = ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes());
                        let challenge =
                            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(digest.as_ref());
                        if challenge == v.challenge {
                            v.valid.push("at-1".to_owned());
                            (
                                200,
                                json!({ "access_token": "at-1", "refresh_token": "rt-1", "expires_in": 3600 }),
                            )
                        } else {
                            (
                                400,
                                json!({ "error": "invalid_grant", "error_description": "PKCE verifier does not match" }),
                            )
                        }
                    }
                    Some("refresh_token")
                        if client && f.get("refresh_token").map(String::as_str) == Some("rt-1") =>
                    {
                        v.refreshed += 1;
                        let token = format!("at-r{}", v.refreshed);
                        v.valid.push(token.clone());
                        (200, json!({ "access_token": token, "expires_in": 3600 }))
                    }
                    _ => (400, json!({ "error": "invalid_grant" })),
                }
            } else if head.starts_with("GET /v1/me") {
                let token = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("authorization: bearer ")
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                // What the credential holds beside its client (a partner token) comes on every call.
                let partner = head
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("x-partner: ")
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
                if v.valid.contains(&token) {
                    (200, json!({ "name": "Ann", "token": token, "partner": partner }))
                } else {
                    (401, json!({ "message": "token not valid" }))
                }
            } else {
                (404, json!({}))
            };
            drop(v);
            let text = answer.to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{text}",
                text.len()
            );
        }
    });
    addr
}

fn query_of(url: &str) -> std::collections::BTreeMap<String, String> {
    let q = url.split_once('?').map_or("", |(_, q)| q);
    q.split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| {
            let mut out = Vec::new();
            let b = v.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'%' && i + 2 < b.len() + 1 {
                    out.push(u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap(), 16).unwrap());
                    i += 3;
                } else {
                    out.push(if b[i] == b'+' { b' ' } else { b[i] });
                    i += 1;
                }
            }
            (k.to_owned(), String::from_utf8(out).unwrap())
        })
        .collect()
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let got = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    got.body["runs"].as_array().cloned().unwrap_or_default()
}

#[test]
fn an_app_signed_in_at_its_vendor_is_connected_used_and_refreshed() {
    let shared = Arc::new(Mutex::new(Vendor::default()));
    let at = vendor(Arc::clone(&shared));
    let apps = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(apps.path().join("fakevendor")).unwrap();
    std::fs::write(
        apps.path().join("fakevendor/app.yaml"),
        format!(
            "app: fakevendor\nname: Fake Vendor\nhosts: [127.0.0.1]\nbase_url: http://{at}/v1\nsign_in:\n  - id: fakevendor\n    label: Sign in at Fake Vendor\n    oauth2:\n      authorize: http://{at}/authorize\n      token: http://{at}/token\n      scopes: [profile, orders]\n      registration:\n        - {{ name: partner_token, label: The partner token, secret: true }}\n    headers: {{ Authorization: \"Bearer {{{{ credential.access_token }}}}\", X-Partner: \"{{{{ credential.partner_token }}}}\" }}\nactions:\n  me:\n    label: Who I am\n    method: GET\n    path: /me\n    result: value\n"
        ),
    )
    .unwrap();
    // A service each customer runs at an address of their own: the credential names the address and holds the
    // client registered there, in fields the app names itself.
    std::fs::create_dir_all(apps.path().join("owndesk")).unwrap();
    std::fs::write(
        apps.path().join("owndesk/app.yaml"),
        "app: owndesk\nname: Own Desk\nbase_url_field: url\nsign_in:\n  - id: owndesk\n    label: Sign in at your Desk\n    fields:\n      - { name: url, label: Its address }\n      - { name: client_id, label: The client's id }\n      - { name: client_secret, label: The client's secret, secret: true }\n    oauth2:\n      authorize: \"{{ credential.url }}/authorize\"\n      token: \"{{ credential.url }}/token\"\n    headers: { Authorization: \"Bearer {{ credential.access_token }}\" }\nactions:\n  me:\n    label: Who I am\n    method: GET\n    path: /v1/me\n    result: value\n",
    )
    .unwrap();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
            "--apps-dir",
            apps.path().to_str().unwrap(),
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);

    // The credential's form shows the address the person's app at the vendor lists: with no --studio-url, this
    // machine's own, on the studio's port. It asks for that app's client, and for what the vendor wants beside it.
    let kinds = call(&studio, &signed, "GET", "/api/credential-kinds", None);
    assert_eq!(kinds.status, 200, "{}", kinds.body);
    let port = studio.rsplit(':').next().unwrap();
    let callback = format!("http://localhost:{port}/oauth/callback");
    assert_eq!(kinds.body["callback"], callback.as_str());
    assert_eq!(kinds.body["callback_needs"], Value::Null);
    let all = kinds.body["kinds"].as_array().unwrap();
    let kind = |id: &str| all.iter().find(|k| k["kind"] == id).cloned().unwrap();
    let vendor_kind = kind("fakevendor");
    assert_eq!(
        (vendor_kind["connect"].clone(), vendor_kind["service"].clone()),
        (json!(true), json!("Fake Vendor"))
    );
    assert!(vendor_kind.get("registered").is_none(), "{vendor_kind}");
    assert_eq!(
        vendor_kind["fields"],
        json!([
            { "name": "client_id", "optional": false, "secret": false },
            { "name": "client_secret", "optional": false, "secret": true },
            { "name": "partner_token", "optional": true, "secret": true },
        ])
    );
    // QuickBooks' live and sandbox companies: each sign-in through the client its own credential names.
    for id in ["quickbooks", "quickbooks_sandbox"] {
        let names: Vec<String> = kind(id)["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names[..2], ["client_id", "client_secret"], "{id}");
    }

    // Connect without the client, or half of it: refused, saying what is missing, and nothing kept.
    let start = |fields: Value| {
        call(
            &studio,
            &signed,
            "POST",
            "/api/oauth/start",
            Some(&json!({ "sign_in": "fakevendor", "name": "vendor", "fields": fields }).to_string()),
        )
    };
    for (fields, missing) in [
        (json!({}), "client_id:"),
        (json!({ "partner_token": "ptok-9" }), "client_id:"),
        (json!({ "client_id": "cid" }), "client_secret:"),
    ] {
        let refused = start(fields);
        assert_eq!(refused.status, 422, "{}", refused.body);
        let said = refused.body["error"].as_str().unwrap();
        assert!(said.starts_with(missing), "{said}");
    }
    let creds = call(&studio, &signed, "GET", "/api/credentials", None);
    assert!(
        !creds.body["credentials"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "vendor"),
        "{}",
        creds.body
    );

    // Connect with a secret the vendor does not know: sent there with the credential's client id; back, the code
    // traded with its secret, which the vendor refuses.
    let wrong = start(json!({ "client_id": "cid", "client_secret": "not-it", "partner_token": "ptok-9" }));
    assert_eq!(wrong.status, 200, "{}", wrong.body);
    let q = query_of(wrong.body["url"].as_str().unwrap());
    assert_eq!(q["client_id"], "cid");
    shared.lock().unwrap().challenge = q["code_challenge"].clone();
    let state = q["state"]
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
        .replace(':', "%3A");
    let refused = call(
        &studio,
        &signed,
        "GET",
        &format!("/oauth/callback?code=code-1&state={state}"),
        None,
    );
    assert!(
        refused.body["location"].as_str().unwrap().contains("oauth_error"),
        "{}",
        refused.body
    );

    // Connect again with the right secret alone: what was given before is kept, the client id and the partner
    // token; to the vendor, with the credential's client id, PKCE, and a state only this studio reads.
    let started = start(json!({ "client_secret": "csecret" }));
    assert_eq!(started.status, 200, "{}", started.body);
    let url = started.body["url"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!("http://{at}/authorize?")), "{url}");
    let q = query_of(&url);
    assert_eq!(q["client_id"], "cid");
    assert_eq!(q["redirect_uri"], callback);
    assert_eq!(q["code_challenge_method"], "S256");
    assert_eq!(q["scope"], "profile orders");
    assert!(
        !url.contains("csecret") && !url.contains("ptok-9"),
        "a secret went to the vendor's page: {url}"
    );
    shared.lock().unwrap().challenge = q["code_challenge"].clone();

    // A state this studio did not seal is refused.
    let forged = call(
        &studio,
        &signed,
        "GET",
        "/oauth/callback?code=code-1&state=v1%3Anot-ours",
        None,
    );
    assert!(
        forged.body["location"].as_str().unwrap().contains("oauth_error"),
        "{}",
        forged.body
    );

    // Back from the vendor's page a browser sends no session cookie (it is SameSite=Strict): the studio's own page
    // sends the person on at once; still without one the second time, they are told to sign in.
    let cookieless = call(
        &studio,
        &[],
        "GET",
        "/oauth/callback?code=code-1&state=v1%3Anot-ours",
        None,
    );
    assert_eq!(cookieless.status, 200, "{}", cookieless.headers);
    assert!(
        cookieless.headers.to_lowercase().contains("text/html"),
        "{}",
        cookieless.headers
    );
    let still = call(
        &studio,
        &[],
        "GET",
        "/oauth/callback?code=code-1&state=v1%3Anot-ours&again=1",
        None,
    );
    assert_eq!(still.status, 302, "{}", still.headers);
    assert!(
        still.body["location"].as_str().unwrap().contains("oauth_error"),
        "{}",
        still.body
    );

    // Back from the vendor: the code traded with the credential's client, the tokens kept beside it.
    let state = q["state"]
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
        .replace(':', "%3A");
    let back = call(
        &studio,
        &signed,
        "GET",
        &format!("/oauth/callback?code=code-1&state={state}"),
        None,
    );
    assert_eq!(back.status, 302, "{}", back.body);
    assert_eq!(back.body["location"], "/credentials?connected=vendor");
    let creds = call(&studio, &signed, "GET", "/api/credentials", None);
    let kept = creds.body["credentials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "vendor")
        .cloned()
        .unwrap();
    assert_eq!(kept["kind"], "fakevendor");
    for field in [
        "client_id",
        "client_secret",
        "partner_token",
        "access_token",
        "refresh_token",
    ] {
        assert!(
            kept["fields"].as_array().unwrap().contains(&json!(field)),
            "{field}: {kept}"
        );
    }
    // No value of any is shown.
    let listed = creds.body.to_string();
    for secret in ["at-1", "rt-1", "csecret", "not-it", "ptok-9"] {
        assert!(!listed.contains(secret), "{secret} was shown: {listed}");
    }

    // A workflow calls the vendor with it.
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": { "name": "Who", "steps": [{ "name": "me", "fakevendor": { "credential": "vendor", "action": "me" } }] } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/active"),
            Some(r#"{"active": true}"#)
        )
        .status,
        200
    );
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/run"),
            Some("{}")
        )
        .status,
        202
    );
    until(30, "the first run", || runs(&studio, &signed, &id).len() == 1);
    let first = &runs(&studio, &signed, &id)[0];
    assert_eq!(first["status"], "done", "{first}");
    assert_eq!(first["steps"][0]["result"]["token"], "at-1");
    // The partner token the credential holds went with it.
    assert_eq!(first["steps"][0]["result"]["partner"], "ptok-9");

    // The vendor stops taking the token: it is refreshed with the credential's client, kept, and the call made again.
    shared.lock().unwrap().valid.clear();
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/run"),
            Some("{}")
        )
        .status,
        202
    );
    until(30, "the second run", || runs(&studio, &signed, &id).len() == 2);
    let second = runs(&studio, &signed, &id)
        .into_iter()
        .find(|r| r["steps"][0]["result"]["token"] != "at-1")
        .unwrap();
    assert_eq!(second["status"], "done", "{second}");
    assert_eq!(second["steps"][0]["result"]["token"], "at-r1");
    // The refreshed token was kept: the next run uses it, with no refresh of its own.
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/run"),
            Some("{}")
        )
        .status,
        202
    );
    until(30, "the third run", || runs(&studio, &signed, &id).len() == 3);
    assert_eq!(shared.lock().unwrap().refreshed, 1);
    a_service_of_one_s_own(&studio, &signed, &at, &shared);
    stop(running);
}

/// A sign-in at a service of one's own: its address and its client typed in first and kept as the credential, the
/// person sent to that address, the code traded there with the credential's own client, and the token renewed so.
fn a_service_of_one_s_own(studio: &str, signed: &[String], at: &str, shared: &Arc<Mutex<Vendor>>) {
    let kinds = call(studio, signed, "GET", "/api/credential-kinds", None);
    let kind = kinds.body["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["kind"] == "owndesk")
        .cloned()
        .unwrap();
    // Its client is the one registered at its address, named by its own fields: it asks for those three - not for
    // the token's, and no other client.
    assert_eq!(
        (kind["connect"].clone(), kind["service"].clone()),
        (json!(true), json!("Own Desk"))
    );
    assert!(kind.get("registered").is_none(), "{kind}");
    let asked: Vec<&str> = kind["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(asked, ["url", "client_id", "client_secret"]);
    let start = |fields: Value| {
        call(
            studio,
            signed,
            "POST",
            "/api/oauth/start",
            Some(&json!({ "sign_in": "owndesk", "name": "desk", "fields": fields }).to_string()),
        )
    };
    let without = start(json!({ "client_id": "cid", "client_secret": "csecret" }));
    assert_eq!(without.status, 422, "{}", without.body);
    assert!(
        without.body["error"].as_str().unwrap().contains("url"),
        "{}",
        without.body
    );
    // An address that is no address, or not https, sends nobody anywhere.
    let wrong =
        start(json!({ "url": "http://desk.example.com", "client_id": "cid", "client_secret": "csecret" }));
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    assert!(
        wrong.body["error"].as_str().unwrap().contains("https"),
        "{}",
        wrong.body
    );
    let started =
        start(json!({ "url": format!("http://{at}"), "client_id": "cid", "client_secret": "csecret" }));
    assert_eq!(started.status, 200, "{}", started.body);
    let url = started.body["url"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!("http://{at}/authorize?")), "{url}");
    let q = query_of(&url);
    assert_eq!(q["client_id"], "cid");
    assert!(
        !url.contains("csecret"),
        "the secret went to the vendor's page: {url}"
    );
    shared.lock().unwrap().challenge = q["code_challenge"].clone();
    let state = q["state"]
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
        .replace(':', "%3A");
    let back = call(
        studio,
        signed,
        "GET",
        &format!("/oauth/callback?code=code-1&state={state}"),
        None,
    );
    assert_eq!(
        back.body["location"], "/credentials?connected=desk",
        "{}",
        back.body
    );
    let creds = call(studio, signed, "GET", "/api/credentials", None);
    let kept = creds.body["credentials"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "desk")
        .cloned()
        .unwrap();
    // The address and the client beside the token, and no value of any shown.
    for field in [
        "url",
        "client_id",
        "client_secret",
        "access_token",
        "refresh_token",
    ] {
        assert!(
            kept["fields"].as_array().unwrap().contains(&json!(field)),
            "{field}: {kept}"
        );
    }
    assert!(!creds.body.to_string().contains("csecret"), "{}", creds.body);

    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": { "name": "Desk", "steps": [{ "name": "me", "owndesk": { "credential": "desk", "action": "me" } }] } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let active = format!("/api/workflows/{id}/active");
    assert_eq!(
        call(studio, signed, "POST", &active, Some(r#"{"active": true}"#)).status,
        200
    );
    // The vendor takes no token it gave before: the first call renews it with the credential's own client.
    shared.lock().unwrap().valid.clear();
    let run = format!("/api/workflows/{id}/run");
    assert_eq!(call(studio, signed, "POST", &run, Some("{}")).status, 202);
    until(30, "the desk's run", || runs(studio, signed, &id).len() == 1);
    let first = &runs(studio, signed, &id)[0];
    assert_eq!(first["status"], "done", "{first}");
    assert_eq!(first["steps"][0]["result"]["token"], "at-r2");
}

/// An `oauth2` credential of the workspace's own, for the HTTP step: kept with the service's addresses and its own
/// client id and secret; Sign in sends the person to the service; the code traded, the tokens kept beside them; an
/// HTTP step calls the service with them, and a token the service no longer takes is refreshed.
#[test]
fn an_oauth2_credential_of_one_s_own_is_signed_in_used_and_refreshed() {
    let shared = Arc::new(Mutex::new(Vendor::default()));
    let at = vendor(Arc::clone(&shared));
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);

    // Not kept yet: nothing to sign in with.
    let early = call(
        &studio,
        &signed,
        "POST",
        "/api/oauth/start",
        Some(r#"{"sign_in": "oauth2", "name": "crm"}"#),
    );
    assert_eq!(early.status, 404, "{}", early.body);
    let fields = json!({
        "grant": "authorization_code",
        "authorize_url": format!("http://{at}/authorize"),
        "token_url": format!("http://{at}/token"),
        "client_id": "cid",
        "client_secret": "csecret",
        "scope": "profile",
    });
    let kept = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(&json!({ "name": "crm", "kind": "oauth2", "fields": fields }).to_string()),
    );
    assert_eq!(kept.status, 201, "{}", kept.body);

    let started = call(
        &studio,
        &signed,
        "POST",
        "/api/oauth/start",
        Some(r#"{"sign_in": "oauth2", "name": "crm"}"#),
    );
    assert_eq!(started.status, 200, "{}", started.body);
    let url = started.body["url"].as_str().unwrap().to_owned();
    assert!(url.starts_with(&format!("http://{at}/authorize?")), "{url}");
    let q = query_of(&url);
    assert_eq!((q["client_id"].as_str(), q["scope"].as_str()), ("cid", "profile"));
    shared.lock().unwrap().challenge = q["code_challenge"].clone();
    let state = q["state"]
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
        .replace(':', "%3A");
    let back = call(
        &studio,
        &signed,
        "GET",
        &format!("/oauth/callback?code=code-1&state={state}"),
        None,
    );
    assert_eq!(
        back.body["location"], "/credentials?connected=crm",
        "{}",
        back.body
    );
    let creds = call(&studio, &signed, "GET", "/api/credentials", None);
    let listed = creds.body.to_string();
    assert!(
        !listed.contains("at-1") && !listed.contains("csecret"),
        "{listed}"
    );

    // An HTTP step calls the service with it.
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(
            &json!({ "definition": { "name": "Who", "steps": [{ "name": "me", "http": { "credential": "crm", "url": format!("http://{at}/v1/me") } }] } })
                .to_string(),
        ),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let active = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(active.status, 200);
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/run"),
            Some("{}")
        )
        .status,
        202
    );
    until(30, "the first run", || runs(&studio, &signed, &id).len() == 1);
    let first = &runs(&studio, &signed, &id)[0];
    assert_eq!(first["status"], "done", "{first}");
    assert_eq!(first["steps"][0]["result"]["body"]["token"], "at-1");

    // The service stops taking the token: refreshed with the credential's own client, kept, the call made again.
    shared.lock().unwrap().valid.clear();
    assert_eq!(
        call(
            &studio,
            &signed,
            "POST",
            &format!("/api/workflows/{id}/run"),
            Some("{}")
        )
        .status,
        202
    );
    until(30, "the second run", || runs(&studio, &signed, &id).len() == 2);
    let second = runs(&studio, &signed, &id)
        .into_iter()
        .find(|r| r["steps"][0]["result"]["body"]["token"] != "at-1")
        .unwrap();
    assert_eq!(second["status"], "done", "{second}");
    assert_eq!(second["steps"][0]["result"]["body"]["token"], "at-r1");
    assert_eq!(shared.lock().unwrap().refreshed, 1);
    stop(running);
}

/// The `state` of a vendor's page address, as a query value again.
fn state_of(url: &str) -> String {
    query_of(url)["state"]
        .replace('+', "%2B")
        .replace('/', "%2F")
        .replace('=', "%3D")
        .replace(':', "%3A")
}

#[test]
fn a_connections_access_is_updated_in_place_and_only_when_asked_for() {
    let shared = Arc::new(Mutex::new(Vendor::default()));
    let at = vendor(Arc::clone(&shared));
    let apps = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(apps.path().join("twoways")).unwrap();
    // One app, two ways in: one that reads, one that changes things too - Gmail's two, in small.
    let way = |id: &str, label: &str, scopes: &str| {
        format!(
            "  - id: {id}\n    label: {label}\n    oauth2:\n      authorize: http://{at}/authorize\n      token: http://{at}/token\n      scopes: [{scopes}]\n    headers: {{ Authorization: \"Bearer {{{{ credential.access_token }}}}\" }}\n"
        )
    };
    std::fs::write(
        apps.path().join("twoways/app.yaml"),
        format!(
            "app: twoways\nname: Two Ways\nhosts: [127.0.0.1]\nbase_url: http://{at}/v1\nsign_in:\n{}{}actions:\n  me:\n    label: Who I am\n    method: GET\n    path: /me\n    result: value\n",
            way("twoways", "Sign in, to read", "read"),
            way("twoways_sorting", "Sign in, to change things too", "read, write"),
        ),
    )
    .unwrap();
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
            "--apps-dir",
            apps.path().to_str().unwrap(),
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let start = |body: Value| {
        call(
            &studio,
            &signed,
            "POST",
            "/api/oauth/start",
            Some(&body.to_string()),
        )
    };
    let back_from = |url: &str| {
        shared.lock().unwrap().challenge = query_of(url)["code_challenge"].clone();
        call(
            &studio,
            &signed,
            "GET",
            &format!("/oauth/callback?code=code-1&state={}", state_of(url)),
            None,
        )
    };
    let kinds_named = |name: &str| -> Vec<String> {
        call(&studio, &signed, "GET", "/api/credentials", None).body["credentials"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["name"] == name)
            .map(|c| c["kind"].as_str().unwrap().to_owned())
            .collect()
    };
    let client = json!({ "client_id": "cid", "client_secret": "csecret" });

    // Connected to read.
    let started = start(json!({ "sign_in": "twoways", "name": "mail", "fields": client }));
    assert_eq!(started.status, 200, "{}", started.body);
    let url = started.body["url"].as_str().unwrap().to_owned();
    assert_eq!(query_of(&url)["scope"], "read");
    assert_eq!(back_from(&url).body["location"], "/credentials?connected=mail");
    assert_eq!(kinds_named("mail"), ["twoways"]);

    // A new connection by that name, of the other way in, does not take it over.
    let taken = start(json!({ "sign_in": "twoways_sorting", "name": "mail", "fields": client }));
    assert_eq!(taken.status, 409, "{}", taken.body);
    assert_eq!(kinds_named("mail"), ["twoways"]);

    // Its access updated: to the vendor for both scopes, with the client it holds; the same connection, by its name,
    // until the sign-in comes back - and then the wider one.
    let started = start(json!({ "sign_in": "twoways_sorting", "name": "mail", "update": true }));
    assert_eq!(started.status, 200, "{}", started.body);
    let url = started.body["url"].as_str().unwrap().to_owned();
    assert_eq!(
        (
            query_of(&url)["scope"].as_str(),
            query_of(&url)["client_id"].as_str()
        ),
        ("read write", "cid")
    );
    assert_eq!(
        kinds_named("mail"),
        ["twoways"],
        "nothing changes before the sign-in comes back"
    );
    assert_eq!(back_from(&url).body["location"], "/credentials?connected=mail");
    assert_eq!(kinds_named("mail"), ["twoways_sorting"]);

    // Only a connection there is, and only to another way into its own app.
    let none = start(json!({ "sign_in": "twoways", "name": "nobody", "update": true }));
    assert_eq!(none.status, 404, "{}", none.body);
    let other = start(json!({ "sign_in": "gmail", "name": "mail", "update": true }));
    assert_eq!(other.status, 422, "{}", other.body);
    assert!(
        other.body["error"]
            .as_str()
            .unwrap()
            .contains("not a connection to Gmail"),
        "{}",
        other.body
    );

    // The updated connection works: a run calls the vendor with the token its sign-in brought.
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": { "name": "Who", "steps": [{ "name": "me", "twoways": { "credential": "mail", "action": "me" } }] } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let run = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some("{}"),
    );
    assert_eq!(run.status, 202, "{}", run.body);
    until(30, "the run", || runs(&studio, &signed, &id).len() == 1);
    let first = &runs(&studio, &signed, &id)[0];
    assert_eq!(first["status"], "done", "{first}");
    assert_eq!(
        first["steps"][0]["result"]["token"], "at-1",
        "{}",
        first["steps"][0]
    );
    stop(running);
}
