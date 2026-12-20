// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The security report's checks: each weakness found where it is, said by name and never by value; what is sound
//! says nothing.

use std::collections::BTreeSet;

use openduct_flow::{Credential, Workflow};
use serde_json::{Value, json};

use super::*;
use crate::model::{CredentialRecord, SCHEMA, WorkflowRecord};

fn record(name: &str, active: bool) -> WorkflowRecord {
    serde_json::from_value(json!({
        "schema": SCHEMA, "id": "w1", "workspace": "ws", "environment": "production", "name": name, "active": active, "version": 1,
        "hash": "h", "hook": "k", "created": 0, "updated": 0, "by": "u"
    }))
    .unwrap()
}

fn codes(findings: &[Finding]) -> Vec<&'static str> {
    findings.iter().map(|f| f.code).collect()
}

fn of(definition: &Value, active: bool) -> Vec<Finding> {
    let workflow = Workflow::from_json(definition, Some("w1")).unwrap();
    workflow_findings("ws", &record("Orders", active), &workflow, definition)
}

#[test]
fn a_sound_installation_says_nothing_and_each_weak_setting_is_named() {
    let sound = Setup {
        public_url: "https://flows.example.com".to_owned(),
        secure_cookies: true,
        ..Setup::default()
    };
    assert!(installation_findings(&sound).is_empty());
    let local = Setup {
        public_url: "http://127.0.0.1:8080".to_owned(),
        ..Setup::default()
    };
    assert!(installation_findings(&local).is_empty(), "this machine only");
    let weak = Setup {
        public_url: "http://flows.example.com".to_owned(),
        allow_private_network: true,
        commands: true,
        shells: true,
        ssh_trust_first_use: true,
        tools_unapproved: true,
        ..Setup::default()
    };
    let found = installation_findings(&weak);
    assert_eq!(
        codes(&found),
        [
            "studio-over-http",
            "private-network",
            "commands-on",
            "agent-commands-unapproved",
            "ssh-trust-first-use"
        ]
    );
    assert_eq!(found[2].severity, Severity::High, "a shell can do anything");
    let cookies = Setup {
        public_url: "https://flows.example.com".to_owned(),
        ..Setup::default()
    };
    assert_eq!(codes(&installation_findings(&cookies)), ["cookies-not-secure"]);
}

#[test]
fn a_workflow_open_to_anyone_with_a_key_written_in_over_plain_http_running_code_is_found() {
    let definition = json!({
        "name": "Orders", "trigger": "webhook",
        "steps": [
            { "name": "ask", "http": { "url": "http://api.example.com/orders?key=abc", "headers": { "Authorization": "Bearer sk_live_4111111111111111111111" } } },
            { "name": "local", "http": { "url": "http://localhost:9000/x" } },
            { "name": "total", "javascript": "return 1" },
            { "name": "list", "command": { "program": "df" } }
        ]
    });
    let found = of(&definition, true);
    assert_eq!(
        codes(&found),
        [
            "open-webhook",
            "key-in-step",
            "plain-http",
            "runs-commands",
            "runs-code"
        ],
        "{found:?}"
    );
    assert_eq!(found[0].severity, Severity::High);
    let plain = &found[2];
    assert!(
        plain.text.contains("api.example.com") && !plain.text.contains("localhost"),
        "{}",
        plain.text
    );
    let said = serde_json::to_string(&found).unwrap();
    assert!(
        !said.contains("sk_live") && !said.contains("key=abc"),
        "a value was said: {said}"
    );
    assert_eq!(
        of(&definition, false)[0].severity,
        Severity::Low,
        "off: open to no one yet"
    );
    let sound = json!({
        "name": "Orders", "trigger": { "webhook": { "token": "{{ vars.hook_token }}" } },
        "steps": [{ "name": "ask", "http": { "url": "https://api.example.com/orders", "credential": "shop" } }]
    });
    assert!(of(&sound, true).is_empty(), "{:?}", of(&sound, true));
}

fn credential(kind: &str, fields: &[(&str, &str)], shared: bool) -> (CredentialRecord, Credential) {
    let record: CredentialRecord = serde_json::from_value(json!({
        "schema": SCHEMA, "workspace": "ws", "environment": "production", "name": "db", "kind": kind,
        "fields": [], "sealed": "", "updated": 0, "by": "u", "workspaces": if shared { json!(["w2"]) } else { json!([]) }
    }))
    .unwrap();
    let held = Credential {
        kind: kind.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };
    (record, held)
}

#[test]
fn a_credential_named_nowhere_shared_or_without_tls_is_found() {
    let named: BTreeSet<String> = ["db".to_owned()].into();
    let (r, c) = credential(
        "postgres",
        &[("url", "postgres://db.example.com/shop"), ("tls", "require")],
        false,
    );
    assert!(credential_findings(&r, Some(&c), &named).is_empty());
    assert_eq!(
        codes(&credential_findings(&r, Some(&c), &BTreeSet::new())),
        ["credential-unused"]
    );
    let (r, c) = credential(
        "postgres",
        &[("tls", "disable"), ("password", "made-up-password")],
        true,
    );
    let found = credential_findings(&r, Some(&c), &named);
    assert_eq!(codes(&found), ["credential-shared", "credential-unencrypted"]);
    assert!(
        !serde_json::to_string(&found)
            .unwrap()
            .contains("made-up-password")
    );
    let (r, c) = credential(
        "smtp",
        &[("host", "mail.example.com"), ("security", "none")],
        false,
    );
    assert_eq!(
        codes(&credential_findings(&r, Some(&c), &named)),
        ["credential-unencrypted"]
    );
    let (r, c) = credential(
        "hashicorp_vault",
        &[("address", "https://vault.example.com")],
        false,
    );
    assert!(
        credential_findings(&r, Some(&c), &BTreeSet::new()).is_empty(),
        "a store is named by credentials"
    );
}

#[test]
fn a_pipelines_secrets_are_named_by_their_credential() {
    let source = "name: copy\nfrom:\n  http:\n    url: https://shop.example.com/orders\n    headers: { Authorization: secret:shop.value, X-Other: secret:other }\nto:\n  topic: orders\n";
    let mut names = checks::pipeline_names(source);
    names.sort();
    assert_eq!(names, ["other", "shop"]);
    assert!(checks::pipeline_names("not: a pipeline").is_empty());
}
