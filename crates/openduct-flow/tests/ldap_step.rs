// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `ldap` step as a workflow runs it, against a stand-in directory that speaks LDAP with BER of its own
//! (tests/stand_in/ldap.rs): StartTLS and ldaps checked against the CA given, a simple bind, entries searched, added,
//! changed and deleted; a value that tries to widen a search only ever matches itself; a wrong password, a server
//! whose certificate is not trusted and plain LDAP to a directory that wants TLS each refused plainly; a preview that
//! searches and writes nothing; a test run that sends nothing.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod stand_in;

use std::collections::BTreeMap;
use std::sync::Arc;

use openduct_expr::Value;
use openduct_flow::{
    Credential, DryRun, Effects, Event, Live, Outcome, Preview, RunRecord, Secrets, Workflow, run,
};
use serde_json::{Value as Json, json};
use stand_in::ldap::{self, BIND_DN, Entry, PASSWORD};

#[derive(Debug)]
struct Kept(BTreeMap<String, Credential>);

impl Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        self.0.get(name).cloned()
    }
}

fn live(fields: &[(&str, &str)]) -> Live {
    let directory = Credential {
        kind: "ldap".to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    };
    Live::new("127.0.0.1:1", true)
        .unwrap()
        .with_secrets(Arc::new(Kept([("directory".to_owned(), directory)].into())))
}

async fn go(workflow: &str, input: Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}\n{workflow}"));
    let event = Event {
        value: Value::parse_json(&input.to_string()).unwrap(),
        details: Value::Null,
    };
    run(&workflow, &event, effects).await
}

fn result(record: &RunRecord, step: &str) -> Json {
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn failed(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

fn people() -> Vec<Entry> {
    vec![
        Entry::new(
            "ou=people,dc=example,dc=com",
            &[("objectClass", &["organizationalUnit"]), ("ou", &["people"])],
        ),
        Entry::new(
            "uid=ann,ou=people,dc=example,dc=com",
            &[
                ("objectClass", &["inetOrgPerson"]),
                ("uid", &["ann"]),
                ("cn", &["Ann Lee"]),
                ("mail", &["ann@example.com"]),
                ("title", &["Engineer"]),
            ],
        ),
        Entry::new(
            "uid=bo,ou=people,dc=example,dc=com",
            &[
                ("objectClass", &["inetOrgPerson"]),
                ("uid", &["bo"]),
                ("cn", &["Bo Chen"]),
                ("mail", &["bo@example.com"]),
            ],
        ),
    ]
}

const FLOW: &str = r#"format: 2
name: people
steps:
  - name: who
    ldap:
      credential: directory
      action: search
      base: ou=people,dc=example,dc=com
      filter: (&(objectClass=inetOrgPerson)(mail={{ value.email }}))
      attributes: [cn, mail]
  - name: everyone
    ldap: { credential: directory, action: search, base: "ou=people,dc=example,dc=com", scope: one, filter: "(uid=*)", limit: 1 }
  - name: hire
    ldap:
      credential: directory
      action: add
      dn: uid={{ value.uid }},ou=people,dc=example,dc=com
      attributes: { objectClass: [inetOrgPerson], uid: "{{ value.uid }}", cn: "{{ value.name }}", sn: "{{ value.surname }}" }
  - name: promote
    ldap:
      credential: directory
      action: change
      dn: uid=ann,ou=people,dc=example,dc=com
      replace: { title: "{{ value.title }}" }
      add: { mail: ann.lee@example.com }
  - name: leave
    ldap: { credential: directory, action: delete, dn: "uid=bo,ou=people,dc=example,dc=com" }
"#;

fn input() -> Json {
    json!({ "email": "ann@example.com", "uid": "cy", "name": "Cy Diaz", "surname": "Diaz", "title": "Lead engineer" })
}

#[tokio::test]
async fn search_add_change_and_delete_over_starttls() {
    let (ca, cert) = ldap::certificates();
    let (port, dir) = ldap::start(people(), cert, true, false).await;
    let url = format!("ldap://localhost:{port}");
    let effects = live(&[
        ("url", &url),
        ("bind_dn", BIND_DN),
        ("password", PASSWORD),
        ("ca", &ca),
    ]);
    let record = go(FLOW, input(), &effects).await;
    assert_eq!(
        result(&record, "who"),
        json!({ "count": 1, "more": false, "entries": [{
            "dn": "uid=ann,ou=people,dc=example,dc=com",
            "attributes": { "cn": ["Ann Lee"], "mail": ["ann@example.com"] },
        }] })
    );
    let everyone = result(&record, "everyone");
    assert_eq!(
        (everyone["count"].clone(), everyone["more"].clone()),
        (json!(1), json!(true))
    );
    assert_eq!(
        result(&record, "hire"),
        json!({ "added": "uid=cy,ou=people,dc=example,dc=com" })
    );
    assert_eq!(
        result(&record, "promote"),
        json!({ "changed": "uid=ann,ou=people,dc=example,dc=com" })
    );
    assert_eq!(
        result(&record, "leave"),
        json!({ "deleted": "uid=bo,ou=people,dc=example,dc=com" })
    );
    let dir = dir.lock().unwrap();
    let dns: Vec<&str> = dir.entries.iter().map(|e| e.dn.as_str()).collect();
    assert_eq!(
        dns,
        [
            "ou=people,dc=example,dc=com",
            "uid=ann,ou=people,dc=example,dc=com",
            "uid=cy,ou=people,dc=example,dc=com"
        ]
    );
    let ann = &dir.entries[1];
    assert_eq!(ann.get("title"), ["Lead engineer"]);
    assert_eq!(ann.get("mail"), ["ann@example.com", "ann.lee@example.com"]);
    assert_eq!(dir.entries[2].get("sn"), ["Diaz"]);
    assert_eq!(
        dir.log.iter().filter(|l| *l == "starttls").count(),
        5,
        "TLS first, every step: {:?}",
        dir.log
    );
}

#[tokio::test]
async fn ldaps_and_a_value_that_tries_to_widen_a_search() {
    let (ca, cert) = ldap::certificates();
    let (port, _) = ldap::start(people(), cert, true, true).await;
    let url = format!("ldaps://localhost:{port}");
    let effects = live(&[
        ("url", &url),
        ("bind_dn", BIND_DN),
        ("password", PASSWORD),
        ("ca", &ca),
    ]);
    let flow = "format: 2\nname: who\nsteps:\n  - name: who\n    ldap: { credential: directory, action: search, base: \"dc=example,dc=com\", filter: \"(uid={{ value.uid }})\" }\n";
    assert_eq!(
        result(&go(flow, json!({ "uid": "ann" }), &effects).await, "who")["count"],
        1
    );
    let sneaky = result(&go(flow, json!({ "uid": "*)(|(uid=*" }), &effects).await, "who");
    assert_eq!(sneaky["count"], 0, "matched as the text it is: {sneaky}");
    assert_eq!(
        result(&go(flow, json!({ "uid": "*" }), &effects).await, "who")["count"],
        0
    );
}

#[tokio::test]
async fn refusals_are_said_plainly() {
    let (ca, cert) = ldap::certificates();
    let (port, dir) = ldap::start(people(), cert, true, false).await;
    let url = format!("ldap://localhost:{port}");
    let flow = "name: who\nsteps:\n  - name: who\n    ldap: { credential: directory, action: search, base: \"dc=example,dc=com\" }\n";
    let wrong = live(&[
        ("url", &url),
        ("bind_dn", BIND_DN),
        ("password", "not-it"),
        ("ca", &ca),
    ]);
    let why = failed(&go(flow, json!({}), &wrong).await);
    assert!(
        why.contains("LDAP said the user or password was not accepted (49)"),
        "{why}"
    );
    let (other_ca, _) = ldap::certificates();
    let untrusted = live(&[
        ("url", &url),
        ("bind_dn", BIND_DN),
        ("password", PASSWORD),
        ("ca", &other_ca),
    ]);
    let why = failed(&go(flow, json!({}), &untrusted).await);
    assert!(why.contains("certificate was not accepted"), "{why}");
    let plain = live(&[
        ("url", &url),
        ("bind_dn", BIND_DN),
        ("password", PASSWORD),
        ("security", "none"),
    ]);
    let why = failed(&go(flow, json!({}), &plain).await);
    assert!(why.contains("TLS required (13)"), "{why}");
    let anonymous = live(&[("url", &url), ("ca", &ca)]);
    let why = failed(&go(flow, json!({}), &anonymous).await);
    assert!(why.contains("not allowed for this user (50)"), "{why}");
    let gone = "name: gone\nsteps:\n  - name: gone\n    ldap: { credential: directory, action: delete, dn: \"uid=nobody,dc=example,dc=com\" }\n";
    let good = live(&[
        ("url", &url),
        ("bind_dn", BIND_DN),
        ("password", PASSWORD),
        ("ca", &ca),
    ]);
    let why = failed(&go(gone, json!({}), &good).await);
    assert!(
        why.contains("delete uid=nobody,dc=example,dc=com: LDAP said no such entry (32)"),
        "{why}"
    );
    let away = live(&[
        ("url", "ldaps://ldap.example.invalid"),
        ("bind_dn", BIND_DN),
        ("password", PASSWORD),
    ]);
    assert!(!failed(&go(flow, json!({}), &away).await).is_empty());
    assert!(dir.lock().unwrap().entries.len() == 3, "nothing changed");
}

#[tokio::test]
async fn a_preview_searches_and_writes_nothing_and_a_test_run_sends_nothing() {
    let (ca, cert) = ldap::certificates();
    let (port, dir) = ldap::start(people(), cert, true, false).await;
    let url = format!("ldap://localhost:{port}");
    let effects = live(&[
        ("url", &url),
        ("bind_dn", BIND_DN),
        ("password", PASSWORD),
        ("ca", &ca),
    ]);
    let preview = Preview::new(Arc::new(effects));
    let shown = go(FLOW, input(), &preview).await;
    assert_eq!(result(&shown, "who")["count"], 1, "searched for real");
    let hire = result(&shown, "hire");
    assert_eq!(hire["test"], "not written");
    assert_eq!(hire["attributes"]["cn"], json!(["Cy Diaz"]));
    assert_eq!(result(&shown, "promote")["test"], "not written");
    assert_eq!(result(&shown, "leave")["test"], "not written");
    {
        let dir = dir.lock().unwrap();
        assert_eq!(dir.entries.len(), 3);
        assert!(
            !dir.log
                .iter()
                .any(|l| l.starts_with("add") || l.starts_with("change") || l.starts_with("delete")),
            "{:?}",
            dir.log
        );
    }
    let before = dir.lock().unwrap().log.len();
    let tested = go(FLOW, input(), &DryRun::default()).await;
    let who = result(&tested, "who");
    assert_eq!(who["test"], "not sent");
    assert_eq!(
        who["filter"],
        "(&(objectClass=inetOrgPerson)(mail=ann@example.com))"
    );
    assert_eq!(
        dir.lock().unwrap().log.len(),
        before,
        "a test run reaches no server"
    );
}
