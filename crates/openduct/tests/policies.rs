// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Policies, end to end: the installation's admin limits the steps, apps and credential kinds workspaces use; a
//! workflow with a step refused is not saved, checked, previewed, turned on, pushed or called by its webhook, and
//! one that is on says why it stopped; a credential of a refused kind is not made or named; a workspace's admin
//! reads what applies and changes none of it; removed, what it limited is allowed again.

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

fn with_script(name: &str) -> Value {
    json!({ "definition": {
        "name": name, "trigger": "webhook",
        "steps": [{ "name": "total", "javascript": "return 1" }]
    }})
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_policy_refuses_what_it_limits_wherever_a_workflow_is_read() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let mut ada = owner(&studio);
    let ws = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ada.push(format!("x-openduct-workspace: {ws}"));

    // Before any policy: a workflow with a script, on; a bearer credential.
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(&with_script("Before").to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let before = made.body["id"].as_str().unwrap().to_owned();
    let hook = made.body["hook"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{before}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let token = json!({ "name": "token", "kind": "bearer", "fields": { "token": "made-up-token" } });
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            "/api/credentials",
            Some(&token.to_string())
        )
        .status,
        201
    );
    assert_eq!(
        http(&studio, "POST", &hook, &[JSON], Some("{}")).status,
        202,
        "it runs before"
    );

    // A workspace's admin may not set one.
    let grace = json!({ "email": "grace@example.com", "name": "Grace", "password": "a long first password", "role": "admin" });
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workspaces/{ws}/members"),
            Some(&grace.to_string())
        )
        .status,
        201
    );
    let signed = http(
        &studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(r#"{"email": "grace@example.com", "password": "a long first password"}"#),
    );
    let grace = vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
        format!("x-openduct-workspace: {ws}"),
    ];
    let open = json!({ "steps": { "mode": "all" } }).to_string();
    assert_eq!(
        call(&studio, &grace, "PUT", "/api/policies/installation", Some(&open)).status,
        403
    );
    assert_eq!(call(&studio, &grace, "GET", "/api/policies", None).status, 403);

    // What cannot be one is refused.
    let typo = json!({ "steps": { "mode": "except", "names": ["javascrpt"] } }).to_string();
    assert_eq!(
        call(&studio, &ada, "PUT", "/api/policies/installation", Some(&typo)).status,
        422
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "PUT",
            "/api/policies/no-such-workspace",
            Some(&open)
        )
        .status,
        404
    );

    // The installation's: no scripts. The workspace's: no bearer tokens.
    let no_scripts = json!({ "steps": { "mode": "except", "names": ["javascript", "python"] } }).to_string();
    let set = call(
        &studio,
        &ada,
        "PUT",
        "/api/policies/installation",
        Some(&no_scripts),
    );
    assert_eq!(set.status, 200, "{}", set.body);
    let no_bearer = json!({ "credentials": { "mode": "except", "names": ["bearer"] } }).to_string();
    assert_eq!(
        call(
            &studio,
            &ada,
            "PUT",
            &format!("/api/policies/{ws}"),
            Some(&no_bearer)
        )
        .status,
        200
    );
    let applying = call(&studio, &grace, "GET", "/api/policy", None);
    assert_eq!(applying.status, 200, "{}", applying.body);
    assert_eq!(
        applying.body["installation"]["steps"]["names"],
        json!(["javascript", "python"])
    );
    assert_eq!(
        applying.body["workspace"]["credentials"]["names"],
        json!(["bearer"])
    );

    // Saved, checked, previewed, turned on, pushed: refused, saying why.
    let refused = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(&with_script("After").to_string()),
    );
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert!(
        refused.body["error"]
            .as_str()
            .unwrap()
            .contains("step \"javascript\" is not allowed"),
        "{}",
        refused.body
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            "/api/check",
            Some(&with_script("Checked").to_string())
        )
        .status,
        422
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workflows/{before}/preview"),
            Some(r#"{"input": {}}"#)
        )
        .status,
        422
    );
    let push =
        json!({ "workflows": [{ "file": "after.yaml", "definition": with_script("Pushed")["definition"] }] });
    let pushed = call(&studio, &ada, "POST", "/api/cicd/push", Some(&push.to_string()));
    assert_eq!(pushed.status, 422, "{}", pushed.body);
    assert!(pushed.body.to_string().contains("javascript"), "{}", pushed.body);

    // The one that is on: no longer called by its webhook, says why, cannot be turned on again.
    assert_eq!(http(&studio, "POST", &hook, &[JSON], Some("{}")).status, 404);
    let shown = call(&studio, &ada, "GET", &format!("/api/workflows/{before}"), None);
    assert!(
        shown.body["refused"]
            .as_str()
            .unwrap()
            .contains("installation's policy"),
        "{}",
        shown.body
    );
    call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{before}/active"),
        Some(r#"{"active": false}"#),
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workflows/{before}/active"),
            Some(r#"{"active": true}"#)
        )
        .status,
        422
    );

    // A credential of a refused kind: not made, not named in a workflow saved.
    let another = json!({ "name": "other", "kind": "bearer", "fields": { "token": "made-up" } });
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            "/api/credentials",
            Some(&another.to_string())
        )
        .status,
        403
    );
    let naming = json!({ "definition": {
        "name": "Calls", "trigger": "webhook",
        "steps": [{ "name": "ask", "http": { "url": "https://api.example.com/x", "credential": "token" } }]
    }});
    let named = call(&studio, &ada, "POST", "/api/workflows", Some(&naming.to_string()));
    assert_eq!(named.status, 403, "{}", named.body);
    assert!(
        named.body["error"].as_str().unwrap().contains("kind \"bearer\""),
        "{}",
        named.body
    );

    // Each change is in the audit log.
    let audit = call(
        &studio,
        &ada,
        "GET",
        "/api/audit?scope=installation&q=policy",
        None,
    )
    .body
    .to_string()
        + &call(&studio, &ada, "GET", "/api/audit?q=policy", None)
            .body
            .to_string();
    assert!(audit.contains("policy.set"), "{audit}");

    // Removed: allowed again.
    assert_eq!(
        call(&studio, &ada, "DELETE", "/api/policies/installation", None).status,
        200
    );
    assert_eq!(
        call(&studio, &ada, "DELETE", &format!("/api/policies/{ws}"), None).status,
        200
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            "/api/workflows",
            Some(&with_script("Again").to_string())
        )
        .status,
        201
    );
    assert_eq!(
        call(&studio, &ada, "POST", "/api/workflows", Some(&naming.to_string())).status,
        201
    );
    assert_eq!(
        call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workflows/{before}/active"),
            Some(r#"{"active": true}"#)
        )
        .status,
        200
    );
    assert_eq!(http(&studio, "POST", &hook, &[JSON], Some("{}")).status, 202);
    assert_eq!(
        call(&studio, &ada, "DELETE", "/api/policies/installation", None).status,
        404
    );
    stop(running);
}
