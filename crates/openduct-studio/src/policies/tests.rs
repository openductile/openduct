// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Policies: a rule takes what it names and nothing else; the installation's and a workspace's both apply; every
//! step is seen, nested ones and agents' tools; a policy names only what exists, within limits.

use serde_json::json;

use super::*;

fn policy(scope: &str, steps: Rule, apps: Rule, credentials: Rule) -> Policy {
    Policy {
        schema: SCHEMA,
        scope: scope.to_owned(),
        steps,
        apps,
        credentials,
        updated: 0,
        by: String::new(),
        deleted: None,
    }
}

fn rule(mode: Mode, names: &[&str]) -> Rule {
    Rule {
        mode,
        names: names.iter().map(|n| (*n).to_owned()).collect(),
    }
}

#[test]
fn a_rule_takes_all_only_or_all_but_what_it_names() {
    assert!(Rule::default().allows("command"));
    assert!(rule(Mode::Only, &["http"]).allows("http"));
    assert!(!rule(Mode::Only, &["http"]).allows("command"));
    assert!(!rule(Mode::Only, &[]).allows("set"), "only nothing: nothing");
    assert!(!rule(Mode::Except, &["command"]).allows("command"));
    assert!(rule(Mode::Except, &["command"]).allows("http"));
}

#[test]
fn the_installations_policy_and_a_workspaces_both_apply() {
    let all = Rule::default();
    let installation = policy(
        INSTALLATION,
        rule(Mode::Except, &["command", "ssh"]),
        all.clone(),
        all.clone(),
    );
    let workspace = policy(
        "w1",
        all.clone(),
        rule(Mode::Only, &["slack"]),
        rule(Mode::Except, &["s3"]),
    );
    let both = [installation, workspace];
    let refused = step_refused_by(&both, "command").unwrap();
    assert!(
        refused.contains("step \"command\"") && refused.contains("installation's"),
        "{refused}"
    );
    assert!(step_refused_by(&both, "http").is_none());
    let app = step_refused_by(&both, "github").unwrap();
    assert!(
        app.contains("app \"github\"") && app.contains("workspace's"),
        "{app}"
    );
    assert!(step_refused_by(&both, "slack").is_none());
    assert!(credential_refused_by(&both, "s3").is_some());
    assert!(credential_refused_by(&both, "bearer").is_none());
    assert!(step_refused_by(&[], "command").is_none(), "no policy: everything");
}

#[test]
fn every_step_is_seen_nested_ones_and_agents_tools_too() {
    let w = Workflow::parse(
        "name: a
steps:
  - name: check
    if:
      when: value.ok
      then:
        - name: each
          for_each:
            items: value.items
            steps:
              - name: tell
                slack: { action: send, credential: slack, channel: c, text: t }
  - name: helper
    agent:
      credential: model
      input: '{{ value.text }}'
      tools:
        - name: look
          description: Looks.
          browse: {}
        - name: total
          description: Adds.
          javascript: 'return 1'
",
    )
    .unwrap();
    let kinds: Vec<&str> = w.kinds.iter().map(String::as_str).collect();
    assert_eq!(
        kinds,
        ["agent", "browser", "for_each", "if", "javascript", "slack"]
    );
    let workspace = "policies-every-step";
    hold_also(policy(
        workspace,
        rule(Mode::Except, &["javascript"]),
        Rule::default(),
        Rule::default(),
    ));
    let refused = allows(workspace, &w).unwrap_err();
    assert!(refused.contains("\"javascript\""), "{refused}");
    hold_also(policy(
        workspace,
        rule(Mode::Except, &["browser"]),
        Rule::default(),
        Rule::default(),
    ));
    assert!(
        allows(workspace, &w).unwrap_err().contains("\"browser\""),
        "an agent's browse tool is a browser"
    );
    hold_also(policy(
        workspace,
        Rule::default(),
        rule(Mode::Except, &["slack"]),
        Rule::default(),
    ));
    assert!(
        allows(workspace, &w).unwrap_err().contains("app \"slack\""),
        "nested in a loop in a branch"
    );
    hold_also(policy(
        workspace,
        Rule::default(),
        Rule::default(),
        Rule::default(),
    ));
    assert!(allows(workspace, &w).is_ok());
    assert!(
        allows("policies-another-workspace", &w).is_ok(),
        "a workspace's policy is its own"
    );
}

#[test]
fn a_policy_names_only_what_exists_within_limits() {
    let ok = checked(
        INSTALLATION,
        &json!({ "steps": { "mode": "except", "names": ["command", "ssh", "javascript", "python"] },
                 "apps": { "mode": "only", "names": ["slack", "github"] },
                 "credentials": { "mode": "except", "names": ["s3", "ssh"] } }),
    )
    .unwrap();
    assert_eq!(ok.0.names.len(), 4);
    assert_eq!(ok.1.mode, Mode::Only);
    assert_eq!(
        checked(INSTALLATION, &json!({})).unwrap(),
        (Rule::default(), Rule::default(), Rule::default())
    );
    let too_many: Vec<String> = (0..=MOST_NAMES).map(|i| format!("n{i}")).collect();
    for (body, why) in [
        (
            json!({ "steps": { "mode": "except", "names": ["comand"] } }),
            "\"comand\" is not one",
        ),
        (
            json!({ "steps": { "mode": "except", "names": ["slack"] } }),
            "is not one",
        ),
        (
            json!({ "apps": { "mode": "except", "names": ["no-such-app"] } }),
            "is not one",
        ),
        (
            json!({ "apps": { "mode": "except", "names": ["x".repeat(500)] } }),
            "is not one",
        ),
        (
            json!({ "credentials": { "mode": "except", "names": ["made-up"] } }),
            "is not one",
        ),
        (json!({ "steps": { "mode": "some" } }), "steps:"),
        (json!({ "steps": "command" }), "steps:"),
        (
            json!({ "steps": { "mode": "all", "names": ["http"] } }),
            "names are for",
        ),
        (
            json!({ "apps": { "mode": "only", "names": too_many } }),
            "at most 500",
        ),
    ] {
        let refused = checked(INSTALLATION, &body).unwrap_err();
        assert!(refused.contains(why), "{body}: {refused}");
    }
}
