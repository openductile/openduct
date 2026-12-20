// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used)]

use serde_json::json;

use super::*;
use crate::model::Workflow;

fn read(yaml: &str) -> Result<Workflow, String> {
    Workflow::parse(yaml)
}

fn refused(yaml: &str) -> String {
    match read(yaml) {
        Ok(_) => panic!("read, but should not have been:\n{yaml}"),
        Err(e) => e,
    }
}

const SHARED_STEPS: &str = "steps:\n  - name: shape\n    set: { channel: trigger.name }\n";

#[test]
fn one_trigger_is_read_as_always_with_no_name() {
    let w = read("name: w\ntrigger: { webhook: { token: t0k } }\nsteps: []\n").unwrap();
    assert_eq!(w.triggers.len(), 1);
    assert_eq!(w.triggers[0].name, None);
    assert!(matches!(w.triggers[0].trigger, Trigger::Webhook { .. }));
    assert!(!w.several(), "its runs say no name");
    assert!(w.trigger_named(None).is_some());
    let none = read("name: w\nsteps: []\n").unwrap();
    assert_eq!(
        none.triggers[0].trigger,
        Trigger::Manual,
        "none written: by hand, as always"
    );
}

#[test]
fn several_triggers_are_read_each_by_its_name() {
    let w = read(&format!(
        "name: w\ntriggers:\n  - name: hook\n    webhook: {{ token: t0k }}\n  - name: daily\n    schedule: {{ every: 1d }}\n  \
         - name: readings\n    topic: {{ name: readings }}\n  - {{ name: by_hand, manual: }}\n{SHARED_STEPS}"
    ))
    .unwrap();
    let names: Vec<_> = w.triggers.iter().map(|t| t.name.clone().unwrap()).collect();
    assert_eq!(names, ["hook", "daily", "readings", "by_hand"]);
    let kinds: Vec<_> = w.triggers.iter().map(|t| t.trigger.kind()).collect();
    assert_eq!(kinds, ["webhook", "schedule", "topic", "manual"]);
    assert!(w.several());
    assert!(matches!(
        w.trigger_named(Some("daily")).map(|t| &t.trigger),
        Some(Trigger::Every(_))
    ));
    assert!(w.trigger_named(None).is_none(), "each has a name");
    assert!(w.trigger_named(Some("readings")).unwrap().trigger.reads_apart());
    // The run says which started it.
    let details = openduct_expr::Value::from_json(&json!({ "trigger": "schedule", "name": "daily" }));
    assert_eq!(
        w.started_by(&details).and_then(|t| t.name.as_deref()),
        Some("daily")
    );
    let unnamed = openduct_expr::Value::from_json(&json!({ "trigger": "manual" }));
    assert!(w.started_by(&unnamed).is_none());
}

#[test]
fn what_is_wrong_with_a_list_is_said_with_the_trigger_named() {
    let both = refused("name: w\ntrigger: webhook\ntriggers:\n  - { name: a, webhook: {} }\n");
    assert!(both.contains("trigger or triggers, not both"), "{both}");
    let not_list = refused("name: w\ntriggers: { webhook: {} }\n");
    assert!(not_list.starts_with("triggers: a list"), "{not_list}");
    let empty = refused("name: w\ntriggers: []\n");
    assert!(empty.contains("at least one"), "{empty}");
    let many: String = (0..=MAX_TRIGGERS)
        .map(|i| format!("  - {{ name: h{i}, webhook: {{}} }}\n"))
        .collect();
    let too_many = refused(&format!("name: w\ntriggers:\n{many}"));
    assert!(too_many.contains("at most 10"), "{too_many}");
    let nameless = refused("name: w\ntriggers:\n  - webhook: {}\n");
    assert!(nameless.starts_with("triggers[0].name:"), "{nameless}");
    let bad_name = refused("name: w\ntriggers:\n  - { name: 'my hook', webhook: {} }\n");
    assert!(bad_name.contains("letters, digits"), "{bad_name}");
    let twice = refused("name: w\ntriggers:\n  - { name: a, webhook: {} }\n  - { name: a, manual: }\n");
    assert!(
        twice.starts_with("triggers[1] (a): another trigger has this name"),
        "{twice}"
    );
    let two_kinds = refused("name: w\ntriggers:\n  - { name: a, webhook: {}, manual: }\n");
    assert!(
        two_kinds.starts_with("triggers[0] (a): one kind of trigger"),
        "{two_kinds}"
    );
    let unknown = refused("name: w\ntriggers:\n  - { name: a, carrier_pigeon: {} }\n");
    assert!(
        unknown.starts_with("triggers[0] (a): \"carrier_pigeon\" is not a trigger"),
        "{unknown}"
    );
    let setting = refused("name: w\ntriggers:\n  - { name: a, webhook: { colour: red } }\n");
    assert!(
        setting.starts_with("triggers[0] (a): webhook.colour"),
        "{setting}"
    );
    let itself = Workflow::from_json(
        &json!({ "name": "w", "triggers": [{ "name": "own", "failed": { "workflow": "w1" } }] }),
        Some("w1"),
    )
    .unwrap_err();
    assert!(itself.contains("another workflow, not this one"), "{itself}");
    let unknown_key = refused("name: w\ntriggers:\n  - { name: a, webhook: {} }\ntrigers: []\n");
    assert!(unknown_key.contains("not a workflow setting"), "{unknown_key}");
}

#[test]
fn triggers_that_would_start_two_runs_for_one_thing_are_refused() {
    let pair =
        |a: &str, b: &str| format!("name: w\ntriggers:\n  - {{ name: a, {a} }}\n  - {{ name: b, {b} }}\n");
    for (a, b, said) in [
        ("manual: ", "manual: ", "the workflow's one Run button"),
        ("chat: {}", "chat: {}", "a workflow has one chat"),
        (
            "failed: {}",
            "failed: {}",
            "failed runs other workflows send here",
        ),
        (
            "failed: { workflow: orders }",
            "failed: { workflow: orders }",
            "the failures of workflow orders",
        ),
        (
            "topic: { name: readings }",
            "topic: { name: readings, start: earliest }",
            "both read the topic readings",
        ),
        (
            "schedule: { every: 1h }",
            "schedule: { every: 1h }",
            "the same trigger",
        ),
        (
            "gmail: { when: new_email, credential: inbox, every: 5m }",
            "gmail: { when: new_email, credential: inbox, every: 10m }",
            "look at the same thing",
        ),
    ] {
        let e = refused(&pair(a, b));
        assert!(e.starts_with("triggers[0] (a) and triggers[1] (b)"), "{e}");
        assert!(e.contains(said), "{a} and {b}: {e}");
        assert!(e.contains("keep one"), "it says what to do: {e}");
    }
    // These go together.
    for (a, b) in [
        ("webhook: {}", "webhook: {}"),
        (
            "form: { title: T, fields: [{ name: q }] }",
            "form: { title: T, fields: [{ name: q }] }",
        ),
        ("topic: { name: readings }", "topic: { name: alarms }"),
        ("topic: { name: readings }", "webhook: {}"),
        ("schedule: { every: 1h }", "schedule: { every: day, at: '09:00' }"),
        ("failed: { workflow: orders }", "failed: {}"),
        (
            "gmail: { when: new_email, credential: inbox }",
            "gmail: { when: new_email, credential: other }",
        ),
        ("chat: {}", "webhook: {}"),
    ] {
        assert!(
            read(&pair(a, b)).is_ok(),
            "{a} and {b}: {:?}",
            read(&pair(a, b)).err()
        );
    }
}

#[test]
fn steps_that_wait_are_refused_under_a_topic_that_does_not_say_it_may_and_the_trigger_is_named() {
    let steps = "steps:\n  - name: ok\n    approval: { title: Fine? }\n";
    let without = refused(&format!(
        "name: w\ntriggers:\n  - {{ name: hook, webhook: {{}} }}\n  - {{ name: refunds, topic: {{ name: refunds }} }}\n{steps}"
    ));
    assert!(
        without.starts_with("triggers[1] (refunds): steps.ok:"),
        "{without}"
    );
    assert!(without.contains("may_wait: true"), "{without}");
    let with = format!(
        "name: w\ntriggers:\n  - {{ name: hook, webhook: {{}} }}\n  - {{ name: refunds, topic: {{ name: refunds, may_wait: true }} }}\n{steps}"
    );
    assert!(read(&with).is_ok(), "{:?}", read(&with).err());
}

#[test]
fn a_webhook_s_and_a_chat_s_streamed_step_is_checked_for_each_trigger() {
    let missing = refused(
        "name: w\ntriggers:\n  - { name: ask, webhook: { stream: answer } }\n  - { name: daily, schedule: { every: 1d } }\nsteps: []\n",
    );
    assert!(
        missing.starts_with("triggers[0] (ask): webhook.stream:"),
        "{missing}"
    );
    let one = refused("name: w\ntrigger: { webhook: { stream: answer } }\nsteps: []\n");
    assert!(
        one.starts_with("trigger: webhook.stream:"),
        "the one trigger, as always: {one}"
    );
}

#[test]
fn a_workflow_with_several_triggers_is_offered_as_a_tool_even_when_one_reads_a_topic() {
    let tool = "tool: { description: Looks things up }\n";
    let several = format!(
        "name: w\ntriggers:\n  - {{ name: readings, topic: {{ name: readings }} }}\n  - {{ name: hook, webhook: {{}} }}\n{tool}"
    );
    assert!(read(&several).unwrap().tool.is_some());
    let one = refused(&format!(
        "name: w\ntrigger: {{ topic: {{ name: readings }} }}\n{tool}"
    ));
    assert!(one.starts_with("tool: a workflow started by a topic"), "{one}");
}

#[test]
fn a_test_runs_as_started_by_the_first_trigger_or_the_one_asked_for() {
    let w =
        read("name: w\ntriggers:\n  - { name: mail, webhook: {} }\n  - { name: form, manual: }\n").unwrap();
    assert_eq!(
        test_details(&w.triggers, None).unwrap(),
        json!({ "trigger": "test", "name": "mail" })
    );
    assert_eq!(
        test_details(&w.triggers, Some("form")).unwrap(),
        json!({ "trigger": "test", "name": "form" })
    );
    let wrong = test_details(&w.triggers, Some("chat")).unwrap_err();
    assert_eq!(wrong, "no trigger is called \"chat\": it has mail, form");
    let one = read("name: w\ntrigger: webhook\n").unwrap();
    assert_eq!(
        test_details(&one.triggers, None).unwrap(),
        json!({ "trigger": "test" })
    );
    assert!(test_details(&one.triggers, Some("mail")).is_err());

    let definition = json!({
        "sample": { "from": "top" },
        "triggers": [{ "name": "mail", "webhook": {}, "sample": { "from": "mail" } }, { "name": "form", "manual": null }],
    });
    assert_eq!(
        sample_of(&definition, None),
        Some(&json!({ "from": "mail" })),
        "the first's own"
    );
    assert_eq!(
        sample_of(&definition, Some("form")),
        Some(&json!({ "from": "top" })),
        "else the workflow's"
    );
    assert_eq!(sample_of(&json!({ "sample": 1 }), None), Some(&json!(1)));
}

#[test]
fn a_trigger_s_name_is_letters_digits_underscores_and_dashes() {
    for good in ["mail", "web_form", "slack-events", "a1"] {
        assert!(name_ok(good), "{good}");
    }
    for bad in ["", "1st", "_x", "my hook", "a/b", "é", &"x".repeat(41)] {
        assert!(!name_ok(bad), "{bad}");
    }
}
