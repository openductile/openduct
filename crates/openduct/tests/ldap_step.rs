// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `ldap` step in `openduct start`: an LDAP credential sealed by the studio, a workflow that searches a directory
//! and adds an entry run for real over StartTLS against a stand-in (crates/openduct-flow/tests/stand_in/ldap.rs), a
//! test run that sends nothing, and a filter written wrongly refused when the workflow is checked.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

#[path = "../../openduct-flow/tests/stand_in/ldap.rs"]
#[allow(dead_code, unreachable_pub)]
mod ldap;

use serde_json::{Value, json};
use studio::{call, owner, start_with, until};

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

#[test]
fn an_ldap_step_runs_through_the_studio() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (ca, cert) = ldap::certificates();
    let people = vec![ldap::Entry::new(
        "uid=ann,ou=people,dc=example,dc=com",
        &[
            ("objectClass", &["inetOrgPerson"]),
            ("uid", &["ann"]),
            ("cn", &["Ann Lee"]),
            ("mail", &["ann@example.com"]),
        ],
    )];
    let (port, dir) = runtime.block_on(ldap::start(people, cert, true, false));
    let data = tempfile::tempdir().unwrap();
    // The stand-in is on this machine: workflows may reach it only when OpenDuct is told they may.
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

    let sealed = call(
        &studio,
        &signed,
        "POST",
        "/api/credentials",
        Some(
            &json!({ "name": "directory", "kind": "ldap", "fields": {
                "url": format!("ldap://localhost:{port}"), "bind_dn": ldap::BIND_DN, "password": ldap::PASSWORD, "ca": ca,
            } })
            .to_string(),
        ),
    );
    assert_eq!(sealed.status, 201, "{}", sealed.body);
    let listed = call(&studio, &signed, "GET", "/api/credentials", None);
    assert!(!listed.body.to_string().contains(ldap::PASSWORD));

    // A filter written wrongly: refused when the workflow is checked.
    let wrong = call(
        &studio,
        &signed,
        "POST",
        "/api/check",
        Some(
            &json!({ "definition": { "name": "x", "steps": [
                { "name": "q", "ldap": { "credential": "directory", "action": "search", "base": "dc=example,dc=com", "filter": "(mail=a" } },
            ] } })
            .to_string(),
        ),
    );
    assert_eq!(wrong.status, 422, "{}", wrong.body);
    assert!(wrong.body.to_string().contains("ldap.filter"), "{}", wrong.body);

    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(
            &json!({ "definition": { "format": 2, "name": "Joiners", "trigger": { "manual": {} }, "steps": [
                { "name": "who", "ldap": { "credential": "directory", "action": "search", "base": "ou=people,dc=example,dc=com",
                  "filter": "(mail={{ value.manager }})", "attributes": ["cn"] } },
                { "name": "add", "ldap": { "credential": "directory", "action": "add", "dn": "uid={{ value.uid }},ou=people,dc=example,dc=com",
                  "attributes": { "objectClass": ["inetOrgPerson"], "uid": "{{ value.uid }}", "cn": "{{ value.name }}", "sn": "Diaz" } } },
            ] } })
            .to_string(),
        ),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let input = r#"{"input": {"manager": "ann@example.com", "uid": "cy", "name": "Cy Diaz"}}"#;

    // A test run: nothing reaches the directory; each step shows what it would send.
    let tested = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(input),
    );
    assert_eq!(tested.status, 200, "{}", tested.body);
    let run = &tested.body["run"];
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(run["steps"][0]["result"]["filter"], "(mail=ann@example.com)");
    assert_eq!(run["steps"][1]["result"]["test"], "not sent");
    assert_eq!(
        run["steps"][1]["result"]["dn"],
        "uid=cy,ou=people,dc=example,dc=com"
    );
    assert!(dir.lock().unwrap().log.is_empty(), "a test run reaches no server");

    // A run for real.
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let ran = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some(input),
    );
    assert_eq!(ran.status, 202, "{}", ran.body);
    until(30, "the run", || !runs(&studio, &signed, &id).is_empty());
    let run = runs(&studio, &signed, &id)[0].clone();
    assert_eq!(run["status"], "done", "{run}");
    assert_eq!(
        run["steps"][0]["result"]["entries"][0]["attributes"]["cn"],
        json!(["Ann Lee"])
    );
    assert_eq!(
        run["steps"][1]["result"]["added"],
        "uid=cy,ou=people,dc=example,dc=com"
    );
    let dir = dir.lock().unwrap();
    assert_eq!(dir.entries.len(), 2);
    assert!(dir.log.contains(&"starttls".to_owned()), "{:?}", dir.log);

    let kinds = call(&studio, &signed, "GET", "/api/credential-kinds", None);
    let ldap = kinds.body["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .find(|k| k["kind"] == "ldap")
        .unwrap()
        .clone();
    assert!(ldap.to_string().contains("bind_dn"), "{ldap}");
}
