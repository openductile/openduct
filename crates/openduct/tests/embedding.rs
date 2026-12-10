// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Embedding, end to end: `openduct start`, an admin who names a site, a member, and the site's server with an API
//! token. The server asks for a frame signed in as the member; the frame's one-time address becomes a framed
//! session (taken once), whose pages only that site may frame; the framed session reaches its workspace at most at
//! its role, changes with its token only, and ends when the site is no longer named. A person's session, an
//! unnamed site, a page elsewhere and a token of too little are refused, saying why.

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
use studio::{JSON, call, http, owner, start, stop};

const SITE: &str = "https://portal.example.com";

fn header(answer: &studio::Answer, name: &str) -> Option<String> {
    answer.headers.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_owned())
    })
}

fn bearer(studio: &str, token: &str, method: &str, path: &str, body: &Value) -> studio::Answer {
    let auth = format!("authorization: Bearer {token}");
    http(studio, method, path, &[&auth, JSON], Some(&body.to_string()))
}

fn token(studio: &str, signed: &[String], body: Value) -> String {
    let made = call(studio, signed, "POST", "/api/tokens", Some(&body.to_string()));
    assert_eq!(made.status, 201, "{}", made.body);
    made.body["token"].as_str().unwrap().to_owned()
}

#[test]
fn a_named_site_frames_the_studio_signed_in_as_a_member() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let session = call(&studio, &ada, "GET", "/api/session", None);
    let workspace = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();
    // A member, an editor, and a workflow.
    let added = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workspaces/{workspace}/members"),
        Some(&json!({ "email": "ana@example.com", "name": "Ana", "password": "a long password 1", "role": "editor" }).to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(
            &json!({ "definition": { "name": "Orders", "format": 2, "trigger": "manual", "steps": [
            { "name": "total", "set": { "amount": 1 } } ] } })
            .to_string(),
        ),
    );
    let id = made.body["id"].as_str().unwrap().to_owned();

    // The admin names the site; what is not a site is refused.
    let wrong = call(
        &studio,
        &ada,
        "PUT",
        "/api/embed",
        Some(r#"{"sites": ["http://portal.example.com"]}"#),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    let set = call(
        &studio,
        &ada,
        "PUT",
        "/api/embed",
        Some(&json!({ "sites": [SITE], "minutes": 60 }).to_string()),
    );
    assert_eq!(set.status, 200, "{}", set.body);
    assert_eq!(set.body["sites"], json!([SITE]));

    // The site's server asks, with a token reaching embedding alone.
    let server = token(
        &studio,
        &ada,
        json!({ "name": "portal", "role": "admin", "scopes": ["embedding"] }),
    );
    let ask = |body: Value| bearer(&studio, &server, "POST", "/api/embed/sessions", &body);
    assert_eq!(
        ask(json!({ "email": "ana@example.com", "site": "https://other.example.com" })).status,
        403
    );
    assert_eq!(
        ask(json!({ "email": "nobody@example.com", "site": SITE })).status,
        404
    );
    assert_eq!(
        ask(json!({ "email": "ana@example.com", "site": SITE, "open": "//evil.example.com" })).status,
        422
    );
    let asked = ask(
        json!({ "email": "Ana@example.com", "site": SITE, "open": format!("/workflows/{id}"), "role": "viewer" }),
    );
    assert_eq!(asked.status, 201, "{}", asked.body);
    assert_eq!(asked.body["expires_in"], 60);
    assert_eq!(asked.body["role"], "viewer");
    let url = asked.body["url"].as_str().unwrap().to_owned();
    // The token reaches nothing else; a person signed in asks for no frame.
    assert_eq!(
        bearer(&studio, &server, "GET", "/api/workflows", &json!({})).status,
        403
    );
    let by_person = call(
        &studio,
        &ada,
        "POST",
        "/api/embed/sessions",
        Some(&json!({ "email": "ana@example.com", "site": SITE }).to_string()),
    );
    assert_eq!(by_person.status, 403, "{}", by_person.body);

    // The frame's first load: a framed session, on to the page, framed by the site alone; then the address is used.
    let landed = http(&studio, "GET", &url, &[], None);
    assert_eq!(landed.status, 303, "{}", landed.headers);
    assert_eq!(header(&landed, "location").unwrap(), format!("/workflows/{id}"));
    let cookie = header(&landed, "set-cookie").unwrap();
    assert!(
        cookie.starts_with("openduct_embed=")
            && cookie.contains("SameSite=None")
            && cookie.contains("Partitioned")
    );
    assert!(
        cookie.contains("Secure") && cookie.contains("HttpOnly") && cookie.contains("Max-Age=3600"),
        "{cookie}"
    );
    assert_eq!(http(&studio, "GET", &url, &[], None).status, 410, "used once");
    let framed = format!("cookie: {}", cookie.split(';').next().unwrap());

    let page = http(&studio, "GET", &format!("/workflows/{id}"), &[&framed], None);
    assert_eq!(page.status, 200);
    let policy = header(&page, "content-security-policy").unwrap();
    assert!(policy.ends_with(&format!("frame-ancestors {SITE}")), "{policy}");
    assert!(header(&page, "x-frame-options").is_none());
    // A form's page too, whatever it answers.
    let form = http(&studio, "GET", "/forms/no-such-form", &[&framed], None);
    let policy = header(&form, "content-security-policy").unwrap();
    assert!(policy.ends_with(&format!("frame-ancestors {SITE}")), "{policy}");
    let plain = http(&studio, "GET", &format!("/workflows/{id}"), &[], None);
    assert!(
        header(&plain, "content-security-policy")
            .unwrap()
            .contains("frame-ancestors 'none'")
    );
    assert_eq!(header(&plain, "x-frame-options").unwrap(), "DENY");

    // The framed session: its one workspace, at most its role; a change needs its token, and its role.
    let me = http(&studio, "GET", "/api/session", &[&framed], None);
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.body["account"]["email"], "ana@example.com");
    assert_eq!(me.body["embedded"]["site"], SITE);
    assert_eq!(me.body["workspaces"].as_array().unwrap().len(), 1);
    assert_eq!(me.body["workspaces"][0]["role"], "viewer");
    let csrf = format!("x-openduct-csrf: {}", me.body["csrf"].as_str().unwrap());
    assert_eq!(
        http(&studio, "GET", &format!("/api/workflows/{id}"), &[&framed], None).status,
        200
    );
    let change = |extra: &[&str]| {
        let mut headers = vec![framed.as_str(), JSON];
        headers.extend_from_slice(extra);
        http(
            &studio,
            "PUT",
            &format!("/api/workflows/{id}/tags"),
            &headers,
            Some(r#"{"tags": ["x"]}"#),
        )
    };
    assert_eq!(change(&[]).status, 403, "no token: refused");
    let refused = change(&[&csrf]);
    assert_eq!(refused.status, 403);
    assert!(
        refused.body["error"].as_str().unwrap().contains("role"),
        "{}",
        refused.body
    );
    let password = http(
        &studio,
        "POST",
        "/api/password",
        &[&framed, JSON, &csrf],
        Some(r#"{"password": "a long password 1", "new_password": "another long one 2"}"#),
    );
    assert_eq!(
        password.status, 401,
        "a frame never changes the account: {}",
        password.body
    );
    assert_eq!(password.body["error"], "sign in first");
    let elsewhere = http(
        &studio,
        "GET",
        "/api/workflows",
        &[&framed, "x-openduct-workspace: another"],
        None,
    );
    assert_eq!(elsewhere.status, 403);

    // As an editor, a frame changes what an editor may: written to the audit log as the person, framed.
    let asked = ask(json!({ "email": "ana@example.com", "site": SITE }));
    let landed = http(&studio, "GET", asked.body["url"].as_str().unwrap(), &[], None);
    let editor = format!(
        "cookie: {}",
        header(&landed, "set-cookie").unwrap().split(';').next().unwrap()
    );
    let me = http(&studio, "GET", "/api/session", &[&editor], None);
    let token = format!("x-openduct-csrf: {}", me.body["csrf"].as_str().unwrap());
    let tagged = http(
        &studio,
        "PUT",
        &format!("/api/workflows/{id}/tags"),
        &[&editor, JSON, &token],
        Some(r#"{"tags": ["framed"]}"#),
    );
    assert_eq!(tagged.status, 200, "{}", tagged.body);
    let log = call(&studio, &ada, "GET", "/api/audit", None);
    let entry = log.body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e.to_string().contains("framed_by"));
    assert!(
        entry.is_some_and(|e| e.to_string().contains("ana@example.com")),
        "{}",
        log.body
    );

    // The site no longer named: its frames end.
    let unset = call(&studio, &ada, "PUT", "/api/embed", Some(r#"{"sites": []}"#));
    assert_eq!(unset.status, 200);
    assert_eq!(
        http(&studio, "GET", &format!("/api/workflows/{id}"), &[&editor], None).status,
        401
    );
    stop(running);
}
