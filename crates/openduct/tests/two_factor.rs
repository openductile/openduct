// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Two-factor sign-in, end to end: `openduct start`, the owner turns it on with an authenticator code, signs in with
//! a password and a code, then with a recovery code; a code or a recovery code is taken once; a workspace that
//! requires it refuses a member signed in without it; wrong codes lock the person; the secret and the recovery codes
//! are never in the audit log. A person signed in through an identity provider (here a proxy in front of the studio)
//! opens a workspace that requires it - the provider asks for its own second factor - and has no studio code to turn
//! on.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start, start_with, stop};

const PASSWORD: &str = "correct horse battery";

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

/// The code an authenticator app shows for `key`, `ahead` steps from now.
fn code(key: &str, ahead: u64) -> String {
    let secret = openduct_expr::formula::base32(key).unwrap();
    openduct_expr::formula::authenticator_code(&secret, now() / 30 + ahead, 6).unwrap()
}

fn signed(answer: &studio::Answer) -> Vec<String> {
    vec![
        format!("cookie: {}", answer.cookie()),
        format!("x-openduct-csrf: {}", answer.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
}

fn password_step(studio: &str, email: &str, password: &str) -> studio::Answer {
    http(
        studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(&json!({ "email": email, "password": password }).to_string()),
    )
}

fn code_step(studio: &str, body: &Value) -> studio::Answer {
    http(
        studio,
        "POST",
        "/api/sign-in/code",
        &[JSON],
        Some(&body.to_string()),
    )
}

#[test]
#[allow(clippy::too_many_lines)]
fn two_factor_sign_in_takes_a_code_once_and_a_workspace_can_require_it() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let session = call(&studio, &ada, "GET", "/api/session", None);
    assert_eq!(session.body["account"]["two_factor"], json!(false));
    let workspace = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();

    // The requirement is refused to an admin who has not signed in with a code: they would lock themselves out.
    let early = call(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workspaces/{workspace}/two-factor"),
        Some(r#"{"required": true}"#),
    );
    assert_eq!(early.status, 409, "{}", early.body);

    // Turning it on: the password again, then the first code.
    let wrong_password = call(
        &studio,
        &ada,
        "POST",
        "/api/two-factor/start",
        Some(r#"{"password": "not the password"}"#),
    );
    assert_eq!(wrong_password.status, 401, "{}", wrong_password.body);
    let started = call(
        &studio,
        &ada,
        "POST",
        "/api/two-factor/start",
        Some(&json!({ "password": PASSWORD }).to_string()),
    );
    assert_eq!(started.status, 200, "{}", started.body);
    let key = started.body["key"].as_str().unwrap().to_owned();
    assert!(
        started.body["uri"]
            .as_str()
            .unwrap()
            .starts_with("otpauth://totp/OpenDuct%3Aada%40example.com?secret=")
    );
    let wrong = call(
        &studio,
        &ada,
        "POST",
        "/api/two-factor/confirm",
        Some(r#"{"code": "000000"}"#),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    let on = call(
        &studio,
        &ada,
        "POST",
        "/api/two-factor/confirm",
        Some(&json!({ "code": code(&key, 0) }).to_string()),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let codes: Vec<String> = on.body["recovery_codes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(codes.len(), 10);
    assert_eq!(on.body["account"]["two_factor"], json!(true));
    assert_eq!(on.body["account"]["signed_in_with"], json!("code"));
    let old = call(&studio, &ada, "GET", "/api/session", None);
    assert_eq!(old.status, 401, "every other session ended");
    let ada = signed(&on);

    // Signing in: the password answers a ticket, not a session.
    let first = password_step(&studio, "ada@example.com", PASSWORD);
    assert_eq!(first.status, 202, "{}", first.body);
    assert!(
        !first.headers.to_lowercase().contains("set-cookie"),
        "no session yet"
    );
    let ticket = first.body["ticket"].as_str().unwrap().to_owned();
    // The code just used is refused again; the next one is taken.
    let replay = code_step(&studio, &json!({ "ticket": ticket, "code": code(&key, 0) }));
    assert_eq!(replay.status, 401, "{}", replay.body);
    let forged = code_step(
        &studio,
        &json!({ "ticket": ticket.replacen("2fa|", "2fa|x", 1), "code": code(&key, 1) }),
    );
    assert_eq!(forged.status, 401, "a changed ticket: {}", forged.body);
    let next = code_step(&studio, &json!({ "ticket": ticket, "code": code(&key, 1) }));
    assert_eq!(next.status, 200, "{}", next.body);
    assert_eq!(next.body["account"]["signed_in_with"], json!("code"));

    // A recovery code signs in once.
    let ticket = password_step(&studio, "ada@example.com", PASSWORD).body["ticket"]
        .as_str()
        .unwrap()
        .to_owned();
    let recovered = code_step(
        &studio,
        &json!({ "ticket": ticket, "recovery_code": codes[3].to_lowercase() }),
    );
    assert_eq!(recovered.status, 200, "{}", recovered.body);
    assert_eq!(recovered.body["account"]["recovery_codes_left"], json!(9));
    let again = code_step(&studio, &json!({ "ticket": ticket, "recovery_code": codes[3] }));
    assert_eq!(again.status, 401, "{}", again.body);

    // The workspace requires it: a member signed in with a password only is refused, the owner is not.
    let added = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workspaces/{workspace}/members"),
        Some(
            &json!({ "email": "grace@example.com", "name": "Grace", "password": "another long password", "role": "editor" })
                .to_string(),
        ),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let required = call(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workspaces/{workspace}/two-factor"),
        Some(r#"{"required": true}"#),
    );
    assert_eq!(required.status, 200, "{}", required.body);
    let grace = password_step(&studio, "grace@example.com", "another long password");
    assert_eq!(grace.status, 200, "{}", grace.body);
    assert_eq!(grace.body["workspaces"][0]["two_factor_required"], json!(true));
    let grace = signed(&grace);
    let refused = call(&studio, &grace, "GET", "/api/workflows", None);
    assert_eq!(refused.status, 403, "{}", refused.body);
    assert!(refused.body["error"].as_str().unwrap().contains("two-factor"));
    let turn_off = call(
        &studio,
        &grace,
        "PUT",
        &format!("/api/workspaces/{workspace}/two-factor"),
        Some(r#"{"required": false}"#),
    );
    assert_eq!(turn_off.status, 403, "an editor: {}", turn_off.body);
    assert_eq!(call(&studio, &ada, "GET", "/api/workflows", None).status, 200);

    // Wrong codes lock the person, whatever the address says.
    let ticket = password_step(&studio, "ada@example.com", PASSWORD).body["ticket"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..5 {
        let refused = code_step(&studio, &json!({ "ticket": ticket, "code": "123456" }));
        assert!(refused.status == 401 || refused.status == 429, "{}", refused.body);
    }
    let locked = code_step(&studio, &json!({ "ticket": ticket, "code": code(&key, 1) }));
    assert_eq!(locked.status, 429, "{}", locked.body);

    // The audit log says what happened, and holds no secret.
    let audit = call(
        &studio,
        &ada,
        "GET",
        "/api/audit?scope=installation&limit=100",
        None,
    );
    assert_eq!(audit.status, 200, "{}", audit.body);
    let text = audit.body.to_string();
    for action in [
        "account.two-factor-on",
        "account.password-checked",
        "account.signed-in",
        "account.sign-in-refused",
    ] {
        assert!(text.contains(action), "{action} in {text}");
    }
    assert!(!text.contains(&key), "the key");
    for c in &codes {
        assert!(!text.contains(c.as_str()), "a recovery code");
    }
    stop(running);
}

/// Two-factor sign-in turned on for the person `headers` sign in (the owner's password): the key, and the new session's
/// headers.
fn turn_on(studio: &str, headers: &[String]) -> (String, Vec<String>) {
    let started = call(
        studio,
        headers,
        "POST",
        "/api/two-factor/start",
        Some(&json!({ "password": PASSWORD }).to_string()),
    );
    assert_eq!(started.status, 200, "{}", started.body);
    let key = started.body["key"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        headers,
        "POST",
        "/api/two-factor/confirm",
        Some(&json!({ "code": code(&key, 0) }).to_string()),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    (key, signed(&on))
}

/// The session cookie an answer sets (`<value>` of `openduct_session=<value>`).
fn session_set(answer: &studio::Answer) -> String {
    answer
        .headers
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("set-cookie"))
        .map(|(_, v)| v.trim().split(';').next().unwrap().to_owned())
        .find_map(|c| c.strip_prefix("openduct_session=").map(str::to_owned))
        .unwrap()
}

#[test]
fn a_person_signed_in_through_an_identity_provider_opens_a_workspace_that_requires_it() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("sign-in.json");
    std::fs::write(
        &file,
        json!({ "providers": [{
            "id": "edge", "name": "The proxy",
            "proxy": { "preset": "remote-user", "trusted_proxies": ["127.0.0.1"] },
            "roles": [{ "group": "dev", "workspace": "My workspace", "role": "editor" }],
        }] })
        .to_string(),
    )
    .unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--sign-in-file",
            file.to_str().unwrap(),
        ],
        &[],
    );
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let (_, ada) = turn_on(&studio, &ada);
    let workspace = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let required = call(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workspaces/{workspace}/two-factor"),
        Some(r#"{"required": true}"#),
    );
    assert_eq!(required.status, 200, "{}", required.body);

    // Ann, signed in by the proxy: a provider's session, which opens the workspace.
    let proxy = [
        "remote-user: ann",
        "remote-email: ann@example.com",
        "remote-name: Ann Lee",
        "remote-groups: dev",
    ];
    let me = http(&studio, "GET", "/api/session", &proxy, None);
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.body["account"]["signed_in_with"], json!("sso"));
    assert_eq!(me.body["account"]["password"], json!(false));
    assert_eq!(me.body["workspaces"][0]["two_factor_required"], json!(true));
    let cookie = format!("cookie: openduct_session={}", session_set(&me));
    let csrf = format!("x-openduct-csrf: {}", me.body["csrf"].as_str().unwrap());
    let workspace_header = format!("x-openduct-workspace: {workspace}");
    let mut ann: Vec<&str> = proxy.to_vec();
    ann.extend([cookie.as_str(), workspace_header.as_str()]);
    let opened = http(&studio, "GET", "/api/workflows", &ann, None);
    assert_eq!(opened.status, 200, "{}", opened.body);
    // No password of the studio's: no code of the studio's either.
    ann.extend([csrf.as_str(), JSON]);
    let start_it = http(&studio, "POST", "/api/two-factor/start", &ann, Some("{}"));
    assert_eq!(start_it.status, 409, "{}", start_it.body);
    assert!(
        start_it.body["error"]
            .as_str()
            .unwrap()
            .contains("identity provider"),
        "{}",
        start_it.body
    );
    stop(running);
}
