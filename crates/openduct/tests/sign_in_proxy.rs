// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signing in through a proxy in front of the studio, end to end: `openduct start --sign-in-file` with a `proxy`
//! provider, the test acting as the proxy. Signed tokens made with the keys of the provider of
//! crates/openduct-studio/src/sign_in/stand_in.rs (which serves them): valid, expired, for another audience, forged,
//! of a key it does not list - each refused but the first. Plain headers believed from the proxy's address alone. A
//! session that follows the proxy's identity - kept while it is the same, ended without it, replaced when it changes,
//! the roles worked out again when the groups change - and a start refused without the proxy's addresses.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

#[path = "../../openduct-studio/src/sign_in/stand_in.rs"]
mod oidc;

use serde_json::{Value, json};
use studio::{Answer, JSON, call, http, owner, start_with};

const SESSION: &str = "openduct_session";

fn write(dir: &std::path::Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_owned()
}

fn studio_with(data: &std::path::Path, sign_in: &Value) -> studio::Running {
    let file = write(data, "sign-in.json", &sign_in.to_string());
    start_with(
        data,
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--sign-in-file",
            &file,
        ],
        &[],
    )
}

/// The session cookie an answer sets, as `openduct_session=<value>`: `Some("")` when it clears it.
fn session_set(answer: &Answer) -> Option<String> {
    answer
        .headers
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("set-cookie"))
        .map(|(_, v)| v.trim().split(';').next().unwrap().to_owned())
        .find(|c| c.starts_with(&format!("{SESSION}=")))
        .map(|c| c[SESSION.len() + 1..].to_owned())
}

/// A request through the proxy: its header (`name: value`, if any), and the browser's session cookie (if any).
fn through(
    studio: &str,
    method: &str,
    path: &str,
    proxy: &[String],
    session: Option<&str>,
    extra: &[&str],
) -> Answer {
    let mut headers: Vec<String> = proxy.to_vec();
    if let Some(s) = session {
        headers.push(format!("cookie: {SESSION}={s}"));
    }
    headers.extend(extra.iter().map(|h| (*h).to_owned()));
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let body = (method != "GET").then_some("{}");
    http(studio, method, path, &headers, body)
}

fn claims(provider: &oidc::Provider, sub: &str, email: &str, groups: &[&str]) -> Value {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    json!({
        "iss": provider.issuer, "aud": "openduct-proxy", "sub": sub, "iat": t, "exp": t + 600,
        "email": email, "name": "Ann Lee", "groups": groups,
    })
}

fn workspace(studio: &str, signed: &[String], name: &str) -> String {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workspaces",
        Some(&json!({ "name": name }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    made.body["id"].as_str().unwrap().to_owned()
}

#[test]
fn people_sign_in_through_a_proxy_s_signed_token() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let provider = runtime.block_on(oidc::Provider::start());
    let data = tempfile::tempdir().unwrap();
    let running = studio_with(
        data.path(),
        &json!({ "providers": [{
            "id": "edge", "name": "The proxy",
            "proxy": {
                "header": "X-Proxy-Assertion", "issuer": provider.issuer, "audience": "openduct-proxy",
                "keys_url": provider.keys_url(), "sign_out_url": "/proxy/sign_out",
            },
            "roles": [
                { "group": "admins", "admin": true },
                { "group": "engineering", "workspace": "Engineering", "role": "editor" },
            ],
        }] }),
    );
    let studio = running.studio.clone();
    // The owner sets the studio up on its first visit, with a password: the way in without the proxy.
    let ada = owner(&studio);
    let engineering = workspace(&studio, &ada, "Engineering");
    // The sign-in page offers no button for a proxy: a person who comes through it is signed in.
    let status = http(&studio, "GET", "/api/status", &[], None);
    assert_eq!(status.body["providers"], json!([]));

    let token = |c: &Value| vec![format!("x-proxy-assertion: {}", provider.sign(c, false))];
    let ann = |groups: &[&str]| token(&claims(&provider, "user-7", "Ann@Example.com", groups));

    // A first request through the proxy: an account, the role its group gives, and a session.
    let first = through(&studio, "GET", "/api/session", &ann(&["engineering"]), None, &[]);
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(first.body["account"]["email"], "ann@example.com");
    assert_eq!(first.body["account"]["admin"], false);
    assert_eq!(
        first.body["workspaces"],
        json!([{
            "id": engineering, "name": "Engineering", "role": "editor", "two_factor_required": false,
            "permissions": ["edit_workflows", "publish_workflows", "run_workflows", "edit_credentials", "edit_data"],
            "custom_role": false,
        }])
    );
    assert!(first.headers.contains("Max-Age=43200") && first.headers.contains("HttpOnly"));
    let session = session_set(&first).unwrap();
    assert!(!session.is_empty());
    // The page itself signs the person in, as it loads.
    let page = through(&studio, "GET", "/", &ann(&["engineering"]), None, &[]);
    assert!(
        session_set(&page).is_some_and(|s| !s.is_empty()),
        "{}",
        page.headers
    );

    // The same identity: the session goes on, and no new one is made.
    let again = through(
        &studio,
        "GET",
        "/api/session",
        &ann(&["engineering"]),
        Some(&session),
        &[],
    );
    assert_eq!(again.status, 200, "{}", again.body);
    assert_eq!(session_set(&again), None);

    // No identity: the session made through the proxy is worth nothing, and cleared.
    let without = through(&studio, "GET", "/api/session", &[], Some(&session), &[]);
    assert_eq!(without.status, 401, "{}", without.body);
    assert_eq!(session_set(&without).as_deref(), Some(""));

    // Another identity with ann's session: never ann's - bob's own session replaces it.
    let bob = token(&claims(&provider, "user-8", "bob@example.com", &["engineering"]));
    let switched = through(&studio, "GET", "/api/session", &bob, Some(&session), &[]);
    assert_eq!(switched.status, 200, "{}", switched.body);
    assert_eq!(switched.body["account"]["email"], "bob@example.com");
    let bobs = session_set(&switched).unwrap();
    assert!(!bobs.is_empty() && bobs != session);

    // Ann's groups change at the identity provider: she is signed in again, and the rules give what they now say.
    let promoted = through(
        &studio,
        "GET",
        "/api/session",
        &ann(&["engineering", "admins"]),
        Some(&session),
        &[],
    );
    assert_eq!(promoted.status, 200, "{}", promoted.body);
    assert_eq!(promoted.body["account"]["admin"], true);
    let admin_session = session_set(&promoted).unwrap();
    assert!(!admin_session.is_empty() && admin_session != session);
    let csrf = promoted.body["csrf"].as_str().unwrap().to_owned();
    // ... and taken back when they no longer give it - a change sent with the old session's token changes nothing.
    let change = through(
        &studio,
        "POST",
        "/api/workspaces",
        &ann(&["engineering"]),
        Some(&admin_session),
        &[JSON, &format!("x-openduct-csrf: {csrf}")],
    );
    assert_eq!(change.status, 401, "{}", change.body);
    assert!(
        change.body["error"].as_str().unwrap().contains("signed in again"),
        "{}",
        change.body
    );
    let demoted = session_set(&change).unwrap();
    let me = through(
        &studio,
        "GET",
        "/api/session",
        &ann(&["engineering"]),
        Some(&demoted),
        &[],
    );
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.body["account"]["admin"], false);
    // With the new session's token, the change goes through.
    let csrf = me.body["csrf"].as_str().unwrap().to_owned();
    let made = through(
        &studio,
        "POST",
        "/api/workspaces",
        &ann(&["engineering"]),
        Some(&demoted),
        &[JSON, &format!("x-openduct-csrf: {csrf}")],
    );
    assert!(
        made.status != 401 && !made.body.to_string().contains("session's token"),
        "{} {}",
        made.status,
        made.body
    );

    // In no group a rule names: refused, saying why; and what the provider gave is taken back.
    let outside = through(
        &studio,
        "GET",
        "/api/session",
        &ann(&["sales"]),
        Some(&demoted),
        &[],
    );
    assert_eq!(outside.status, 403, "{}", outside.body);
    assert!(
        outside.body["error"]
            .as_str()
            .unwrap()
            .contains("not in a group this studio lets in")
    );
    assert_eq!(session_set(&outside).as_deref(), Some(""));
    let page = through(&studio, "GET", "/", &ann(&["sales"]), None, &[]);
    assert_eq!(page.status, 403);
    assert!(page.headers.contains("text/html"), "{}", page.headers);
    let members = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workspaces/{engineering}/members"),
        None,
    );
    assert!(
        !members.body.to_string().contains("ann@example.com"),
        "{}",
        members.body
    );

    // Tokens that are not the proxy's, or not now: refused, signing no one in.
    let t = claims(&provider, "user-7", "ann@example.com", &["engineering"]);
    let with = |extra: Value| {
        let mut c = t.clone();
        for (k, v) in extra.as_object().unwrap() {
            c[k] = v.clone();
        }
        c
    };
    let forged = {
        let real = provider.sign(&t, false);
        let parts: Vec<&str> = real.split('.').collect();
        use base64::Engine as _;
        let changed = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(with(json!({ "groups": ["admins"] })).to_string());
        format!("{}.{changed}.{}", parts[0], parts[2])
    };
    for (name, value) in [
        (
            "expired",
            provider.sign(&with(json!({ "exp": 1_000_000_000 })), false),
        ),
        (
            "another audience",
            provider.sign(&with(json!({ "aud": "another-app" })), false),
        ),
        (
            "another issuer",
            provider.sign(&with(json!({ "iss": "https://evil.example.com" })), false),
        ),
        ("a forged signature", forged),
        ("an unknown key", provider.sign(&t, true)),
        ("no token at all", "x".to_owned()),
    ] {
        let header = vec![format!("x-proxy-assertion: {value}")];
        for path in ["/api/session", "/"] {
            let refused = through(&studio, "GET", path, &header, None, &[]);
            assert_eq!(refused.status, 403, "{name} {path}: {}", refused.body);
            assert_eq!(session_set(&refused), None, "{name}");
        }
        let refused = through(&studio, "GET", "/api/session", &header, None, &[]);
        assert!(
            refused.body["error"]
                .as_str()
                .unwrap()
                .contains("could not be checked"),
            "{name}: {}",
            refused.body
        );
    }

    // The owner's password session: as before without the proxy's identity; with it, the proxy says who asks.
    let ada_cookie = ada[0].trim_start_matches("cookie: ").to_owned();
    let alone = http(&studio, "GET", "/api/session", &[&ada[0]], None);
    assert_eq!(alone.body["account"]["email"], "ada@example.com");
    let headers = [ann(&["engineering"])[0].clone(), format!("cookie: {ada_cookie}")];
    let as_ann = http(
        &studio,
        "GET",
        "/api/session",
        &headers.iter().map(String::as_str).collect::<Vec<_>>(),
        None,
    );
    assert_eq!(as_ann.body["account"]["email"], "ann@example.com");
    assert!(session_set(&as_ann).is_some_and(|s| !s.is_empty()));

    // Signing out ends the session here and sends the browser on to the proxy's own sign-out.
    let mine = through(&studio, "GET", "/api/session", &ann(&["engineering"]), None, &[]);
    let current = session_set(&mine).unwrap();
    let csrf = mine.body["csrf"].as_str().unwrap().to_owned();
    let out = through(
        &studio,
        "POST",
        "/api/sign-out",
        &ann(&["engineering"]),
        Some(&current),
        &[JSON, &format!("x-openduct-csrf: {csrf}")],
    );
    assert_eq!(out.status, 200, "{}", out.body);
    assert_eq!(out.body["sign_out_at"], "/proxy/sign_out");

    // The installation's audit log holds each sign-in through the proxy, and each refused.
    let audit = call(&studio, &ada, "GET", "/api/audit?scope=installation", None);
    let text = audit.body.to_string();
    assert!(
        text.contains("account.signed-in") && text.contains("account.sign-in-refused"),
        "{text}"
    );
    assert!(text.contains(r#""provider":"edge""#), "{text}");
    assert!(!text.contains("eyJ"), "no token is kept");
}

#[test]
fn a_preset_names_the_proxy_s_header_and_claims() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let provider = runtime.block_on(oidc::Provider::start());
    let data = tempfile::tempdir().unwrap();
    // Cloudflare Access, its issuer and keys on this machine.
    let running = studio_with(
        data.path(),
        &json!({ "providers": [{
            "id": "cloudflare", "name": "Cloudflare Access",
            "proxy": {
                "preset": "cloudflare-access", "team_domain": "example", "audience": "openduct-proxy",
                "issuer": provider.issuer, "keys_url": provider.keys_url(),
            },
            "roles": [{ "group": "admins", "admin": true }, { "group": "*", "workspace": "Everyone", "role": "viewer" }],
        }] }),
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    workspace(&studio, &ada, "Everyone");
    let mut c = claims(&provider, "7335d417-61da", "ann@example.com", &[]);
    c["custom"] = json!({ "groups": ["Admins"] });
    let header = vec![format!("cf-access-jwt-assertion: {}", provider.sign(&c, false))];
    let me = through(&studio, "GET", "/api/session", &header, None, &[]);
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.body["account"]["admin"], true, "the groups of custom.groups");
    assert!(
        me.body["workspaces"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w["name"] == "Everyone"),
        "{}",
        me.body
    );
    let session = session_set(&me).unwrap();
    let csrf = me.body["csrf"].as_str().unwrap().to_owned();
    let out = through(
        &studio,
        "POST",
        "/api/sign-out",
        &header,
        Some(&session),
        &[JSON, &format!("x-openduct-csrf: {csrf}")],
    );
    assert_eq!(out.body["sign_out_at"], "/cdn-cgi/access/logout");
    // Another proxy's header is not this one's.
    let other = vec![format!("x-pomerium-jwt-assertion: {}", provider.sign(&c, false))];
    assert_eq!(
        through(&studio, "GET", "/api/session", &other, None, &[]).status,
        401
    );
}

#[test]
fn a_token_in_authorization_is_the_proxy_s_and_a_program_s_token_its_own() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let provider = runtime.block_on(oidc::Provider::start());
    let data = tempfile::tempdir().unwrap();
    // As oauth2-proxy passes the identity provider's ID token on: Authorization: Bearer <token>.
    let running = studio_with(
        data.path(),
        &json!({ "providers": [{
            "id": "edge", "name": "oauth2-proxy",
            "proxy": {
                "header": "Authorization", "issuer": provider.issuer, "audience": "openduct-proxy",
                "keys_url": provider.keys_url(),
            },
            "roles": [{ "group": "engineering", "workspace": "Engineering", "role": "editor" }],
        }] }),
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let engineering = workspace(&studio, &ada, "Engineering");
    let bearer = format!(
        "authorization: Bearer {}",
        provider.sign(
            &claims(&provider, "user-7", "ann@example.com", &["engineering"]),
            false
        )
    );
    let me = through(
        &studio,
        "GET",
        "/api/session",
        std::slice::from_ref(&bearer),
        None,
        &[],
    );
    assert_eq!(me.status, 200, "{}", me.body);
    let session = session_set(&me).unwrap();
    // The token is the proxy's, not one of the studio's API tokens: the workspace's pages answer the person.
    let in_workspace = format!("x-openduct-workspace: {engineering}");
    for _ in 0..12 {
        let listed = through(
            &studio,
            "GET",
            "/api/workflows",
            std::slice::from_ref(&bearer),
            Some(&session),
            &[&in_workspace],
        );
        assert_eq!(listed.status, 200, "{}", listed.body);
    }
    // A program's own API token says who asks without the proxy.
    let mut ada_there = ada.clone();
    ada_there.push(in_workspace.clone());
    let made = call(
        &studio,
        &ada_there,
        "POST",
        "/api/tokens",
        Some(&json!({ "name": "ci", "role": "viewer" }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let token = made.body["token"].as_str().unwrap();
    let by_program = http(
        &studio,
        "GET",
        "/api/workflows",
        &[&format!("authorization: Bearer {token}"), &in_workspace],
        None,
    );
    assert_eq!(by_program.status, 200, "{}", by_program.body);
    // A made-up token in its place signs no one in.
    let made_up = http(
        &studio,
        "GET",
        "/api/session",
        &["authorization: Bearer eyJhbGciOiJSUzI1NiJ9.e30.c2ln"],
        None,
    );
    assert_eq!(made_up.status, 403, "{}", made_up.body);
}

fn remote_user(groups: &str) -> Vec<String> {
    vec![
        "remote-user: ann".to_owned(),
        "remote-email: Ann@Example.com".to_owned(),
        "remote-name: Ann Lee".to_owned(),
        format!("remote-groups: {groups}"),
    ]
}

fn plain_studio(data: &std::path::Path, trusted: &str) -> studio::Running {
    studio_with(
        data,
        &json!({ "providers": [{
            "id": "authelia", "name": "Authelia",
            "proxy": { "preset": "remote-user", "trusted_proxies": [trusted] },
            "roles": [
                { "group": "admins", "admin": true },
                { "group": "dev", "workspace": "Engineering", "role": "editor" },
            ],
        }] }),
    )
}

#[test]
fn plain_headers_sign_people_in_from_the_proxy_s_address_alone() {
    // The proxy is this machine: the test's own connections come from it.
    let data = tempfile::tempdir().unwrap();
    let running = plain_studio(data.path(), "127.0.0.1");
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let engineering = workspace(&studio, &ada, "Engineering");
    let me = through(&studio, "GET", "/api/session", &remote_user("dev"), None, &[]);
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.body["account"]["email"], "ann@example.com");
    assert_eq!(me.body["account"]["name"], "Ann Lee");
    assert_eq!(me.body["account"]["admin"], false);
    assert_eq!(
        me.body["workspaces"],
        json!([{
            "id": engineering, "name": "Engineering", "role": "editor", "two_factor_required": false,
            "permissions": ["edit_workflows", "publish_workflows", "run_workflows", "edit_credentials", "edit_data"],
            "custom_role": false,
        }])
    );
    let session = session_set(&me).unwrap();
    // The groups change: the roles follow, both ways.
    let more = through(
        &studio,
        "GET",
        "/api/session",
        &remote_user("dev, admins"),
        Some(&session),
        &[],
    );
    assert_eq!(more.body["account"]["admin"], true, "{}", more.body);
    let session = session_set(&more).unwrap();
    let fewer = through(
        &studio,
        "GET",
        "/api/session",
        &remote_user("dev"),
        Some(&session),
        &[],
    );
    assert_eq!(fewer.body["account"]["admin"], false, "{}", fewer.body);
    // A header sent twice - one the client's, one the proxy's: refused, never one of them picked.
    let mut twice = remote_user("dev");
    twice.push("remote-groups: admins".to_owned());
    let refused = through(&studio, "GET", "/api/session", &twice, None, &[]);
    assert_eq!(refused.status, 403, "{}", refused.body);

    // The proxy at another address: the same headers from this machine are ignored, and sign no one in.
    let data = tempfile::tempdir().unwrap();
    let running = plain_studio(data.path(), "192.0.2.10");
    let elsewhere = running.studio.clone();
    owner(&elsewhere);
    for _ in 0..3 {
        let ignored = through(
            &elsewhere,
            "GET",
            "/api/session",
            &remote_user("admins"),
            None,
            &[],
        );
        assert_eq!(ignored.status, 401, "{}", ignored.body);
        assert_eq!(session_set(&ignored), None);
    }
    // ... and OpenDuct's log says so, once, with the address.
    let log = std::fs::read_to_string(data.path().join("openduct.log")).unwrap();
    let said: Vec<&str> = log
        .lines()
        .filter(|l| l.contains("proxy_headers_ignored"))
        .collect();
    assert_eq!(said.len(), 1, "{log}");
    assert!(said[0].contains("127.0.0.1"), "{}", said[0]);
}

#[test]
fn plain_headers_without_the_proxy_s_addresses_stop_the_start() {
    let data = tempfile::tempdir().unwrap();
    let file = write(
        data.path(),
        "sign-in.json",
        &json!({ "providers": [{ "id": "authelia", "name": "Authelia", "proxy": { "preset": "remote-user" },
            "roles": [{ "group": "*", "workspace": "W", "role": "viewer" }] }] })
        .to_string(),
    );
    let out = std::process::Command::new(studio::OPENDUCT)
        .args([
            "start",
            "--memory",
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--sign-in-file",
            &file,
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("provider authelia: proxy: trusted_proxies:") && said.contains("anyone could send"),
        "{said}"
    );
}
