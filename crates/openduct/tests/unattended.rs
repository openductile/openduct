// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A studio set up without a first visit: the admin and its token given as it starts, the first visit's setup refused,
//! the token working and nothing else; passwords turned off; the studio's key in a file of its own - credentials
//! reopening after a restart with it, refused plainly with a wrong one or none; and nothing changed without the flags.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(feature = "studio")]

mod studio;

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use studio::{JSON, OPENDUCT, OWNER, call, http, owner, start_with, stop};

const ADMIN: &str = "ops@example.com";
const TOKEN: &str = "6f1c0a52d7e94b3a8e1f2c9d0b7a4e3f5c6d8e9fa0b1c2d3e4f5a6b7c8d9e0f1";
const PORTS: [&str; 4] = ["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"];

/// The token's file, in a folder apart from the data.
fn token_file(dir: &Path) -> String {
    let file = dir.join("admin.token");
    std::fs::write(&file, format!("{TOKEN}\n")).unwrap();
    file.display().to_string()
}

fn args<'a>(more: &[&'a str]) -> Vec<&'a str> {
    PORTS.iter().copied().chain(more.iter().copied()).collect()
}

fn bearer(token: &str) -> String {
    format!("authorization: Bearer {token}")
}

/// A request with the admin token (a change as JSON, with no session and no session's token).
fn with_token(studio: &str, method: &str, path: &str, more: &[&str], body: Option<&Value>) -> studio::Answer {
    let auth = bearer(TOKEN);
    let mut headers = vec![auth.as_str(), JSON];
    headers.extend_from_slice(more);
    let body = body.map(Value::to_string);
    http(studio, method, path, &headers, body.as_deref())
}

/// `openduct start` that must not start: what it said on standard error.
fn refused_start(data: &Path, more: &[&str]) -> String {
    let mut child = Command::new(OPENDUCT)
        .arg("start")
        .args(args(more))
        .arg("--data-dir")
        .arg(data)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(!status.success(), "it should not have started");
            let mut said = String::new();
            std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut said).unwrap();
            return said;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("it started, and should not have");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(unix)]
#[test]
fn set_up_unattended_the_first_visit_makes_nothing_and_the_token_acts_as_the_admin() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let token = token_file(secrets.path());
    let flags = ["--setup-admin", "Ops@Example.com", "--admin-token-file", &token];
    let running = start_with(data.path(), &args(&flags), &[]);
    let studio = running.studio.clone();

    let status = http(&studio, "GET", "/api/status", &[], None).body;
    assert_eq!(status["setup"], false, "{status}");
    assert_eq!(status["password_sign_in"], true);
    let visit = http(&studio, "POST", "/api/setup", &[JSON], Some(OWNER));
    assert_eq!(visit.status, 403, "{}", visit.body);
    assert!(
        visit.body["error"]
            .as_str()
            .unwrap()
            .contains("not on a first visit"),
        "{}",
        visit.body
    );

    // The token is the admin's.
    let session = with_token(&studio, "GET", "/api/session", &[], None);
    assert_eq!(session.status, 200, "{}", session.body);
    assert_eq!(session.body["account"]["email"], ADMIN);
    assert_eq!(session.body["account"]["admin"], true);
    assert_eq!(session.body["workspaces"][0]["name"], "My workspace");
    let first = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();

    // Nothing else is.
    let other = format!("{}0", &TOKEN[..TOKEN.len() - 1]);
    for wrong in [
        other.as_str(),
        "odapi_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    ] {
        let refused = http(&studio, "GET", "/api/session", &[&bearer(wrong)], None);
        assert_eq!(refused.status, 401, "{wrong}: {}", refused.body);
        let refused = http(
            &studio,
            "POST",
            "/api/workspaces",
            &[&bearer(wrong), JSON],
            Some(r#"{"name": "x"}"#),
        );
        assert!(matches!(refused.status, 401 | 403), "{wrong}: {}", refused.body);
    }
    assert_eq!(http(&studio, "GET", "/api/workflows", &[], None).status, 401);

    // It manages the installation: a workspace, a member, an API token of the workspace's.
    let made = with_token(
        &studio,
        "POST",
        "/api/workspaces",
        &[],
        Some(&json!({ "name": "Client A" })),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let client = made.body["id"].as_str().unwrap().to_owned();
    let member = with_token(
        &studio,
        "POST",
        &format!("/api/workspaces/{client}/members"),
        &[],
        Some(&json!({
            "email": "grace@example.com", "name": "Grace", "password": "a first password", "role": "editor",
        })),
    );
    assert_eq!(member.status, 201, "{}", member.body);
    let in_client = format!("x-openduct-workspace: {client}");
    let api_token = with_token(
        &studio,
        "POST",
        "/api/tokens",
        &[&in_client],
        Some(&json!({ "name": "deploys", "role": "editor" })),
    );
    assert_eq!(api_token.status, 201, "{}", api_token.body);
    let ci = api_token.body["token"].as_str().unwrap().to_owned();
    let listed = http(
        &studio,
        "GET",
        "/api/workflows",
        &[&bearer(&ci), &in_client],
        None,
    );
    assert_eq!(listed.status, 200, "the token it made works: {}", listed.body);

    // What only a person does, it does not.
    for path in ["/api/sign-out", "/api/password"] {
        let refused = with_token(&studio, "POST", path, &[], Some(&json!({})));
        assert_eq!(refused.status, 403, "{path}: {}", refused.body);
    }

    // The audit log names it as the token it is.
    let entries = with_token(
        &studio,
        "GET",
        "/api/audit?q=client",
        &[&format!("x-openduct-workspace: {first}")],
        None,
    );
    assert_eq!(entries.status, 200, "{}", entries.body);
    assert!(
        entries
            .body
            .to_string()
            .contains("the installation's admin token"),
        "{}",
        entries.body
    );

    // Where passwords are taken, the admin's first password is the token: signed in with it, then changed.
    let signed = http(
        &studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(&json!({ "email": ADMIN, "password": TOKEN }).to_string()),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    let headers = [
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ];
    let changed = call(
        &studio,
        &headers,
        "POST",
        "/api/password",
        Some(&json!({ "password": TOKEN, "new_password": "the admin's own password" }).to_string()),
    );
    assert_eq!(changed.status, 200, "{}", changed.body);
    let again = http(
        &studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(&json!({ "email": ADMIN, "password": TOKEN }).to_string()),
    );
    assert_eq!(again.status, 401, "the token is no longer the password");
    assert_eq!(
        with_token(&studio, "GET", "/api/session", &[], None).status,
        200,
        "and still the admin's token"
    );
    stop(running);

    // Started again: the same admin, nothing made twice.
    let running = start_with(data.path(), &args(&flags), &[]);
    let studio = running.studio.clone();
    let session = with_token(&studio, "GET", "/api/session", &[], None);
    assert_eq!(session.status, 200, "{}", session.body);
    let mut names: Vec<&str> = session.body["workspaces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["name"].as_str().unwrap())
        .collect();
    // Listed by when they were made, to the second: two made in the same second come in either order.
    names.sort_unstable();
    assert_eq!(names, ["Client A", "My workspace"]);
    stop(running);

    // Started without the flags, it is the installation it was: set up, no first visit, no token.
    let running = start_with(data.path(), &PORTS, &[]);
    let studio = running.studio.clone();
    assert_eq!(
        http(&studio, "GET", "/api/status", &[], None).body["setup"],
        false
    );
    assert_eq!(
        http(&studio, "POST", "/api/setup", &[JSON], Some(OWNER)).status,
        409
    );
    assert_eq!(
        with_token(&studio, "GET", "/api/session", &[], None).status,
        401,
        "the token works only while it is given"
    );
    stop(running);
}

#[cfg(unix)]
#[test]
fn with_no_password_sign_in_no_password_is_taken_and_members_have_none() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let token = token_file(secrets.path());
    let running = start_with(
        data.path(),
        &args(&[
            "--no-password-sign-in",
            "--setup-admin",
            ADMIN,
            "--admin-token-file",
            &token,
        ]),
        &[],
    );
    let studio = running.studio.clone();
    let status = http(&studio, "GET", "/api/status", &[], None).body;
    assert_eq!(status["setup"], false);
    assert_eq!(status["password_sign_in"], false, "{status}");
    for (path, body) in [
        ("/api/setup", OWNER.to_owned()),
        (
            "/api/sign-in",
            json!({ "email": ADMIN, "password": TOKEN }).to_string(),
        ),
    ] {
        let refused = http(&studio, "POST", path, &[JSON], Some(&body));
        assert_eq!(refused.status, 403, "{path}: {}", refused.body);
        assert!(
            refused.body.to_string().contains(if path == "/api/setup" {
                "not on a first visit"
            } else {
                "takes no passwords"
            }),
            "{}",
            refused.body
        );
    }
    let first = with_token(&studio, "GET", "/api/session", &[], None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let member = with_token(
        &studio,
        "POST",
        &format!("/api/workspaces/{first}/members"),
        &[],
        Some(&json!({ "email": "grace@example.com", "name": "Grace", "role": "viewer" })),
    );
    assert_eq!(member.status, 201, "a member needs no password: {}", member.body);
    let members = with_token(
        &studio,
        "GET",
        &format!("/api/workspaces/{first}/members"),
        &[],
        None,
    );
    assert!(
        members.body.to_string().contains("grace@example.com"),
        "{}",
        members.body
    );
    let no_way = http(
        &studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(r#"{"email": "grace@example.com", "password": ""}"#),
    );
    assert_eq!(no_way.status, 403);
    stop(running);

    // Passwords off without an admin set up: no first visit either.
    let empty = tempfile::tempdir().unwrap();
    let running = start_with(empty.path(), &args(&["--no-password-sign-in"]), &[]);
    let studio = running.studio.clone();
    assert_eq!(
        http(&studio, "GET", "/api/status", &[], None).body["setup"],
        false
    );
    assert_eq!(
        http(&studio, "POST", "/api/setup", &[JSON], Some(OWNER)).status,
        403
    );
    stop(running);
}

#[cfg(unix)]
#[test]
fn what_is_wrong_with_the_setup_flags_stops_the_start_in_plain_words() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let said = refused_start(data.path(), &["--setup-admin", ADMIN]);
    assert!(said.contains("--admin-token-file"), "{said}");
    let missing = secrets.path().join("none.token").display().to_string();
    let said = refused_start(
        data.path(),
        &["--setup-admin", ADMIN, "--admin-token-file", &missing],
    );
    assert!(said.contains("cannot read it"), "{said}");
    let short = secrets.path().join("short.token");
    std::fs::write(&short, "short").unwrap();
    let said = refused_start(
        data.path(),
        &[
            "--setup-admin",
            ADMIN,
            "--admin-token-file",
            &short.display().to_string(),
        ],
    );
    assert!(said.contains("32 to 256"), "{said}");
    let token = token_file(secrets.path());
    let said = refused_start(
        data.path(),
        &["--setup-admin", "not an address", "--admin-token-file", &token],
    );
    assert!(said.contains("an e-mail address"), "{said}");

    // An account of that address that is not the admin is not made one.
    let running = start_with(data.path(), &PORTS, &[]);
    let signed = owner(&running.studio);
    let first = call(&running.studio, &signed, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let added = call(
        &running.studio,
        &signed,
        "POST",
        &format!("/api/workspaces/{first}/members"),
        Some(&json!({ "email": ADMIN, "name": "Ops", "password": "a first password" }).to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    stop(running);
    let said = refused_start(
        data.path(),
        &["--setup-admin", ADMIN, "--admin-token-file", &token],
    );
    assert!(said.contains("not the installation's admin"), "{said}");
}

/// A credential, kept by the signed-in owner.
fn keep_credential(studio: &str, signed: &[String]) {
    let kept = call(
        studio,
        signed,
        "POST",
        "/api/credentials",
        Some(
            &json!({ "name": "shop", "kind": "basic", "fields": { "username": "shop", "password": "made-up pass" } })
                .to_string(),
        ),
    );
    assert_eq!(kept.status, 201, "{}", kept.body);
}

/// Whether credential shop opens: one that does is an `basic` credential (not an AI one, so it lists no models); one
/// that does not is not found.
fn opens(studio: &str, signed: &[String]) -> bool {
    let asked = call(studio, signed, "GET", "/api/credentials/shop/models", None);
    match asked.status {
        422 => true,
        404 => false,
        other => panic!("{other}: {}", asked.body),
    }
}

fn sign_in(studio: &str) -> Vec<String> {
    let signed = http(
        studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(r#"{"email": "ada@example.com", "password": "correct horse battery"}"#),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
}

fn key_file(dir: &Path, name: &str, key: &[u8; 32]) -> String {
    use base64::Engine as _;
    let file = dir.join(name);
    std::fs::write(
        &file,
        base64::engine::general_purpose::STANDARD.encode(key) + "\n",
    )
    .unwrap();
    file.display().to_string()
}

#[cfg(unix)]
#[test]
fn credentials_reopen_with_the_key_file_and_a_wrong_or_missing_one_is_refused() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let key = key_file(secrets.path(), "studio.key", &[7u8; 32]);
    let flags = ["--studio-key-file", key.as_str()];
    let running = start_with(data.path(), &args(&flags), &[]);
    let signed = owner(&running.studio);
    keep_credential(&running.studio, &signed);
    assert!(opens(&running.studio, &signed));
    stop(running);
    assert!(
        !data.path().join("studio/credentials.key").exists()
            && !data.path().join("studio/session.key").exists(),
        "no key in the data directory"
    );

    let running = start_with(data.path(), &args(&flags), &[]);
    assert_eq!(
        call(&running.studio, &signed, "GET", "/api/session", None).status,
        200,
        "a session lasts across a restart: its key comes from the file"
    );
    assert!(
        opens(&running.studio, &signed),
        "the credential reopens with the same file"
    );
    stop(running);

    let other = key_file(secrets.path(), "other.key", &[8u8; 32]);
    let said = refused_start(data.path(), &["--studio-key-file", &other]);
    assert!(
        said.contains("not the key this installation's credentials are sealed with"),
        "{said}"
    );
    let said = refused_start(data.path(), &[]);
    assert!(said.contains("start it with --studio-key-file"), "{said}");
    let gone = secrets.path().join("gone.key").display().to_string();
    let said = refused_start(data.path(), &["--studio-key-file", &gone]);
    assert!(said.contains("no such file"), "{said}");
    assert!(!Path::new(&gone).exists(), "a key file is never made");
    let not_key = secrets.path().join("not.key");
    std::fs::write(&not_key, "not a key at all").unwrap();
    let said = refused_start(
        data.path(),
        &["--studio-key-file", &not_key.display().to_string()],
    );
    assert!(said.contains("not a key"), "{said}");

    // Refused, it changed nothing: the right file still opens everything.
    let running = start_with(data.path(), &args(&flags), &[]);
    let signed = sign_in(&running.studio);
    assert!(opens(&running.studio, &signed));
    stop(running);
}

#[cfg(unix)]
#[test]
fn a_studio_that_kept_its_key_in_the_data_directory_moves_it_to_a_file() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let running = start_with(data.path(), &PORTS, &[]);
    let signed = owner(&running.studio);
    keep_credential(&running.studio, &signed);
    stop(running);
    let kept = data.path().join("studio/credentials.key");
    assert!(
        kept.exists(),
        "without the flag the key is kept with the data, as before"
    );

    let wrong = key_file(secrets.path(), "fresh.key", &[3u8; 32]);
    let said = refused_start(data.path(), &["--studio-key-file", &wrong]);
    assert!(
        said.contains("sealed with another key") && said.contains("studio/credentials.key"),
        "{said}"
    );

    let moved = secrets.path().join("studio.key");
    std::fs::copy(&kept, &moved).unwrap();
    std::fs::remove_file(&kept).unwrap();
    let moved = moved.display().to_string();
    let running = start_with(data.path(), &args(&["--studio-key-file", &moved]), &[]);
    let signed = sign_in(&running.studio);
    assert!(
        opens(&running.studio, &signed),
        "the credentials sealed before open with the key moved to the file"
    );
    stop(running);
}

#[cfg(unix)]
#[test]
fn without_the_flags_nothing_changes() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(data.path(), &PORTS, &[]);
    let studio = running.studio.clone();
    let status = http(&studio, "GET", "/api/status", &[], None).body;
    assert_eq!(status["setup"], true);
    assert_eq!(status["password_sign_in"], true);
    let signed = owner(&studio);
    keep_credential(&studio, &signed);
    assert!(opens(&studio, &signed));
    let fast = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": { "name": "often", "trigger": { "schedule": { "every": "1s" } }, "steps": [{ "name": "n", "set": { "n": "1" } }] } }).to_string()),
    );
    assert_eq!(fast.status, 201, "no floor unless set: {}", fast.body);
    assert_eq!(
        with_token(&studio, "GET", "/api/session", &[], None).status,
        401,
        "no admin token unless given"
    );
    stop(running);
    assert!(data.path().join("studio/credentials.key").exists());
    assert!(data.path().join("studio/session.key").exists());
}
