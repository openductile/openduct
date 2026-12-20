// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Custom roles, end to end: a "Builder" changes and runs workflows but does not turn them on, nor change or delete
//! one that is on, nor touch credentials or read the audit log; a member manager through a custom role gives only
//! what they have and never changes their own role; a role someone holds is not removed. And an identity provider's
//! group gives a custom role (here a proxy in front of the studio, as the sign-in file's rule says).

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::json;
use studio::{JSON, call, http, owner, start, start_with, stop};

fn sign_in(studio: &str, email: &str, workspace: &str) -> (Vec<String>, serde_json::Value) {
    let signed = http(
        studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(&json!({ "email": email, "password": "a long first password" }).to_string()),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    (
        vec![
            format!("cookie: {}", signed.cookie()),
            format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
            JSON.to_owned(),
            format!("x-openduct-workspace: {workspace}"),
        ],
        signed.body,
    )
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_custom_role_does_what_it_holds_and_no_more() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let ws = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut ada = ada;
    ada.push(format!("x-openduct-workspace: {ws}"));

    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/roles",
        Some(r#"{"name": "Builder", "permissions": ["edit_workflows", "run_workflows"]}"#),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    assert_eq!(made.body["level"], "viewer");
    let builder = made.body["id"].as_str().unwrap().to_owned();
    let unknown = call(
        &studio,
        &ada,
        "POST",
        "/api/roles",
        Some(r#"{"name": "X", "permissions": ["everything"]}"#),
    );
    assert_eq!(unknown.status, 422, "{}", unknown.body);
    for (email, role) in [("grace@example.com", &builder), ("bob@example.com", &builder)] {
        let added = call(
            &studio,
            &ada,
            "POST",
            &format!("/api/workspaces/{ws}/members"),
            Some(&json!({ "email": email, "name": "Someone", "password": "a long first password", "custom_role": role }).to_string()),
        );
        assert_eq!(added.status, 201, "{}", added.body);
    }

    // Grace, a builder: her page knows what she may do.
    let (grace, session) = sign_in(&studio, "grace@example.com", &ws);
    assert_eq!(
        session["workspaces"][0]["permissions"],
        json!(["edit_workflows", "run_workflows"])
    );
    assert_eq!(session["workspaces"][0]["custom_role"], json!(true));
    let definition = json!({ "definition": {
        "name": "Orders", "trigger": { "webhook": { "token": "" } },
        "steps": [{ "name": "total", "set": { "total": "value.qty * value.price" } }]
    }});
    let wf = call(
        &studio,
        &grace,
        "POST",
        "/api/workflows",
        Some(&definition.to_string()),
    );
    assert_eq!(wf.status, 201, "{}", wf.body);
    let id = wf.body["id"].as_str().unwrap().to_owned();
    let path = format!("/api/workflows/{id}");
    assert_eq!(
        call(&studio, &grace, "PUT", &path, Some(&definition.to_string())).status,
        200
    );
    let on = call(
        &studio,
        &grace,
        "POST",
        &format!("{path}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 403, "she does not turn it on: {}", on.body);
    let on = call(
        &studio,
        &ada,
        "POST",
        &format!("{path}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    // On, it runs what is saved: she neither changes nor deletes it.
    let changed = call(&studio, &grace, "PUT", &path, Some(&definition.to_string()));
    assert_eq!(changed.status, 403, "{}", changed.body);
    assert!(
        changed.body["error"]
            .as_str()
            .unwrap()
            .contains("turn it off first")
    );
    assert_eq!(call(&studio, &grace, "DELETE", &path, None).status, 403);
    let ran = call(
        &studio,
        &grace,
        "POST",
        &format!("{path}/run"),
        Some(r#"{"input": {}}"#),
    );
    assert_ne!(ran.status, 403, "she runs it by hand: {}", ran.body);
    // Credentials she sees, never changes; the audit log is not hers.
    assert_eq!(call(&studio, &grace, "GET", "/api/credentials", None).status, 200);
    let credential = json!({ "name": "shop", "kind": "bearer", "fields": { "token": "made-up" } });
    assert_eq!(
        call(
            &studio,
            &grace,
            "POST",
            "/api/credentials",
            Some(&credential.to_string())
        )
        .status,
        403
    );
    assert_eq!(call(&studio, &grace, "GET", "/api/audit", None).status, 403);
    // Turned off by Ada, it is hers to change and delete again.
    call(
        &studio,
        &ada,
        "POST",
        &format!("{path}/active"),
        Some(r#"{"active": false}"#),
    );
    assert_eq!(call(&studio, &grace, "DELETE", &path, None).status, 200);

    // Bob manages members through a custom role: he gives only what he has, and not to himself.
    let manager = call(
        &studio,
        &ada,
        "POST",
        "/api/roles",
        Some(r#"{"name": "People", "permissions": ["manage_members", "edit_workflows"]}"#),
    );
    let manager = manager.body["id"].as_str().unwrap().to_owned();
    let (bob, session) = sign_in(&studio, "bob@example.com", &ws);
    let bob_id = session["account"]["id"].as_str().unwrap().to_owned();
    let grace_id = call(&studio, &grace, "GET", "/api/session", None).body["account"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let to_people = call(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workspaces/{ws}/members/{bob_id}"),
        Some(&json!({ "custom_role": manager }).to_string()),
    );
    assert_eq!(to_people.status, 200, "{}", to_people.body);
    let grace_path = format!("/api/workspaces/{ws}/members/{grace_id}");
    let admin = call(&studio, &bob, "PUT", &grace_path, Some(r#"{"role": "admin"}"#));
    assert_eq!(admin.status, 403, "more than he has: {}", admin.body);
    let to_builder = call(
        &studio,
        &bob,
        "PUT",
        &grace_path,
        Some(&json!({ "custom_role": builder }).to_string()),
    );
    assert_eq!(
        to_builder.status, 403,
        "the builder runs workflows, he does not: {}",
        to_builder.body
    );
    let wider = call(
        &studio,
        &bob,
        "POST",
        "/api/roles",
        Some(r#"{"name": "Auditor", "permissions": ["read_audit"]}"#),
    );
    assert_eq!(wider.status, 403, "{}", wider.body);
    let narrow = call(
        &studio,
        &bob,
        "POST",
        "/api/roles",
        Some(r#"{"name": "Editor only", "permissions": ["edit_workflows"]}"#),
    );
    assert_eq!(narrow.status, 201, "{}", narrow.body);
    let narrow = narrow.body["id"].as_str().unwrap().to_owned();
    let given = call(
        &studio,
        &bob,
        "PUT",
        &grace_path,
        Some(&json!({ "custom_role": narrow }).to_string()),
    );
    assert_eq!(given.status, 200, "{}", given.body);
    let own = call(
        &studio,
        &bob,
        "PUT",
        &format!("/api/workspaces/{ws}/members/{bob_id}"),
        Some(r#"{"role": "viewer"}"#),
    );
    assert_eq!(own.status, 403, "{}", own.body);
    let changing_own = call(
        &studio,
        &bob,
        "PUT",
        &format!("/api/roles/{manager}"),
        Some(r#"{"name": "People", "permissions": ["manage_members"]}"#),
    );
    assert_eq!(changing_own.status, 403, "{}", changing_own.body);

    // A role someone holds stays; one no one holds goes.
    assert_eq!(
        call(&studio, &ada, "DELETE", &format!("/api/roles/{narrow}"), None).status,
        409
    );
    assert_eq!(
        call(&studio, &ada, "DELETE", &format!("/api/roles/{builder}"), None).status,
        200
    );
    let listed = call(&studio, &ada, "GET", "/api/roles", None);
    assert_eq!(
        listed.body["roles"].as_array().unwrap().len(),
        2,
        "{}",
        listed.body
    );
    stop(running);
}

#[test]
fn a_provider_s_group_gives_a_custom_role() {
    let data = tempfile::tempdir().unwrap();
    let file = data.path().join("sign-in.json");
    std::fs::write(
        &file,
        json!({ "providers": [{
            "id": "edge", "name": "The proxy",
            "proxy": { "preset": "remote-user", "trusted_proxies": ["127.0.0.1"] },
            "roles": [
                { "group": "*", "workspace": "My workspace", "role": "viewer" },
                { "group": "ops", "workspace": "My workspace", "custom_role": "operator" },
            ],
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
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/roles",
        Some(r#"{"name": "Operator", "permissions": ["publish_workflows", "run_workflows"]}"#),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let operator = made.body["id"].as_str().unwrap().to_owned();

    // Ann is in ops: of the two rules, the role that allows more - the workspace's Operator, named in any case.
    let ann = |groups: &str| {
        vec![
            "remote-user: ann".to_owned(),
            "remote-email: ann@example.com".to_owned(),
            "remote-name: Ann Lee".to_owned(),
            format!("remote-groups: {groups}"),
        ]
    };
    let headers = ann("ops");
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let me = http(&studio, "GET", "/api/session", &headers, None);
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(
        me.body["workspaces"][0]["custom_role"],
        json!(true),
        "{}",
        me.body
    );
    assert_eq!(
        me.body["workspaces"][0]["permissions"],
        json!(["publish_workflows", "run_workflows"])
    );
    let ws = me.body["workspaces"][0]["id"].as_str().unwrap().to_owned();
    let members = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workspaces/{ws}/members"),
        None,
    );
    let held = members.body["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["email"] == "ann@example.com")
        .cloned()
        .unwrap();
    assert_eq!(held["custom_role"], json!(operator));
    assert_eq!(held["by_groups"], json!(true));
    // A role someone holds through a group is not removed either.
    assert_eq!(
        call(&studio, &ada, "DELETE", &format!("/api/roles/{operator}"), None).status,
        409
    );

    // Out of ops, the group's role is taken back: a viewer, by the rule for everyone.
    let headers = ann("sales");
    let headers: Vec<&str> = headers.iter().map(String::as_str).collect();
    let me = http(&studio, "GET", "/api/session", &headers, None);
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(
        me.body["workspaces"][0]["custom_role"],
        json!(false),
        "{}",
        me.body
    );
    assert_eq!(me.body["workspaces"][0]["role"], json!("viewer"));
    stop(running);
}
