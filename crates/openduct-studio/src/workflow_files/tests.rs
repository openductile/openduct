// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::collections::HashSet;

use serde_json::{Value, json};

use super::*;

#[test]
fn every_template_written_as_yaml_reads_back_the_same() {
    let templates = crate::templates::all();
    assert!(templates.len() > 10);
    for t in templates {
        let definition = &t["definition"];
        let text = write(definition, false);
        let back = read("t.yaml", &text).unwrap();
        assert_eq!(&back.definition, definition, "{}:\n{text}", t["id"]);
        assert_eq!(back.on, None);
        assert!(text.starts_with("name: "), "the name first: {text}");
    }
}

#[test]
fn awkward_texts_are_quoted_or_kept_in_blocks_and_read_back() {
    let definition = json!({
        "name": "Awkward: ones",
        "steps": [
            { "name": "true", "set": { "a": "yes", "b": "1e5", "c": "0x1F", "d": "2026-11-27", "e": "  padded ",
              "f": "#hash", "g": "- dash", "h": "{{ value.x }}", "i": "key: value", "j": "", "k": "null", "l": "~",
              "m": "inf", "n": "tab\there", "o": "line\r\nbreak", "p": "\u{7f}\u{85}\u{feff}", "q": "Ünïcode 注文",
              "r": "/rates.csv", "s": "it's fine", "t": "ends with newline\n", "u": "two\n\n", "v": "no\nnewline",
              "w": " leading space\nsecond", "x": [[1, 2], []], "y": {}, "z": [{}], "num": 1.5, "big": 12_345_678_901_i64,
              "neg": -3, "nothing": null, "on": false } },
            { "javascript": { "code": "const a = 1;\n\nif (a) {\n  return { a };\n}\n" } },
            ["nested", ["deeper"]],
        ],
        "on-call": "x",
        "with space": 1,
    });
    let text = write(&definition, true);
    let back = read("a.yaml", &text).unwrap();
    assert_eq!(back.definition, definition, "{text}");
    assert_eq!(back.on, Some(true));
    assert!(text.contains("code: |\n"), "a script as a literal block: {text}");
    assert!(text.contains("\non: true\n"));
}

#[test]
fn a_file_says_on_or_off_and_json_files_are_read_too() {
    let on = read("a.yaml", "name: A\non: false\nsteps: []\n").unwrap();
    assert_eq!(on.on, Some(false));
    assert_eq!(on.definition, json!({ "name": "A", "steps": [] }));
    let j = read("b.json", r#"{"name": "B", "on": true}"#).unwrap();
    assert_eq!((j.on, j.definition), (Some(true), json!({ "name": "B" })));
    assert!(
        read("c.yaml", "name: C\non: maybe\n")
            .unwrap_err()
            .contains("on: true or false")
    );
    assert!(read("d.json", "{").unwrap_err().starts_with("d.json"));
    let big = format!("name: x\ndescription: {}\n", "a".repeat(MAX_FILE));
    assert!(read("e.yaml", &big).unwrap_err().contains("larger"));
}

#[test]
fn files_are_named_after_their_workflows_and_never_twice() {
    let mut taken = HashSet::new();
    assert_eq!(file_name("Order alerts", &mut taken), "order-alerts.yaml");
    assert_eq!(file_name("Order  Alerts!", &mut taken), "order-alerts-2.yaml");
    assert_eq!(file_name("注文", &mut taken), "workflow.yaml");
    assert_eq!(file_name("", &mut taken), "workflow-2.yaml");
    assert!(is_workflow_file("a.yaml") && is_workflow_file("B.YML") && is_workflow_file("c.json"));
    assert!(!is_workflow_file(".hidden.yaml") && !is_workflow_file("notes.md") && !is_workflow_file(".yaml"));
}

#[test]
fn what_a_workflow_needs_is_found_wherever_it_is_named() {
    let definition = json!({
        "name": "N",
        "trigger": { "failed": { "workflow": "Billing" } },
        "steps": [
            { "http": { "credential": "shop", "url": "https://x.example" } },
            { "lookup": { "file": "/rates.csv", "where": "true" } },
            { "table": { "name": "leads", "action": "get" } },
            { "vector_store": { "credential": "db", "table": "pieces" } },
            { "if": { "when": "true", "then": [ { "run_workflow": { "workflow": "0190-id" } } ] } },
            { "agent": { "credential": "model", "tools": [ { "name": "t", "run_workflow": { "workflow": "Sub" } } ] } },
            { "email": { "credential": "{{ value.which }}" } },
            { "openduct": { "credential": "studio", "action": "run", "workflow": "Notify team" } },
            { "openduct": { "credential": "studio", "action": "turn_off", "workflow": "{{ item.id }}" } },
            { "openduct": { "credential": "studio", "action": "list_runs" } },
        ],
    });
    let n = needs(&definition);
    let set = |v: &[&str]| {
        v.iter()
            .map(|s| (*s).to_owned())
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(n.credentials, set(&["db", "model", "shop", "studio"]));
    assert_eq!(n.files, set(&["/rates.csv"]));
    assert_eq!(
        n.tables,
        set(&["leads"]),
        "a vector store's SQL table is not a data table"
    );
    // An openduct step's workflow too, when it is named and not worked out in the run.
    assert_eq!(n.workflows, set(&["0190-id", "Billing", "Notify team", "Sub"]));
    let mut renamed = definition.clone();
    rename_workflows(&mut renamed, &|w| match w {
        "Sub" => Some("id-of-sub".to_owned()),
        "Notify team" => Some("id-of-notify".to_owned()),
        _ => None,
    });
    assert_eq!(renamed["steps"][7]["openduct"]["workflow"], "id-of-notify");
    assert_eq!(
        renamed["steps"][8]["openduct"]["workflow"], "{{ item.id }}",
        "a formula is worked out in the run"
    );
    assert_eq!(
        renamed["steps"][5]["agent"]["tools"][0]["run_workflow"]["workflow"],
        "id-of-sub"
    );
    assert_eq!(
        renamed["trigger"]["failed"]["workflow"], "Billing",
        "left as it was"
    );
    assert!(needs(&json!({ "name": "x" })).is_empty());
}

#[test]
fn several_triggers_are_written_read_and_renamed_as_one_is() {
    let definition = json!({
        "name": "Intake",
        "triggers": [
            { "name": "mail", "gmail": { "when": "new_email", "credential": "gmail", "every": "5m" } },
            { "name": "broken", "failed": { "workflow": "Billing" } },
            { "name": "hook", "webhook": { "token": "t" }, "sample": { "a": 1 } }
        ],
        "steps": [],
    });
    let n = needs(&definition);
    assert_eq!(n.credentials.into_iter().collect::<Vec<_>>(), ["gmail"]);
    assert_eq!(n.workflows.into_iter().collect::<Vec<_>>(), ["Billing"]);
    let mut renamed = definition.clone();
    rename_workflows(&mut renamed, &|w| {
        (w == "Billing").then(|| "id-of-billing".to_owned())
    });
    assert_eq!(renamed["triggers"][1]["failed"]["workflow"], "id-of-billing");
    let mut gone = definition.clone();
    assert_eq!(rename_credential(&mut gone, "gmail", "gmail-support"), 1);
    assert_eq!(gone["triggers"][0]["gmail"]["credential"], "gmail-support");
    // Written as a file and read back: the same list, in the same order, each with its name.
    let back = read("intake.yaml", &write(&definition, true)).unwrap();
    assert_eq!(back.on, Some(true));
    assert_eq!(back.definition["triggers"], definition["triggers"]);
    // A file's change of triggers is a change of its settings.
    let mut more = definition.clone();
    more["triggers"][2]["webhook"]["token"] = json!("u");
    assert_eq!(changes(&definition, &more).settings, vec!["triggers"]);
}

#[test]
fn what_only_switched_off_steps_name_is_needed_only_when_they_are_switched_on() {
    let definition = json!({
        "name": "Daily",
        "trigger": { "schedule": { "every": "1d" } },
        "steps": [
            { "name": "settings", "set": { "google": "{{ \"\" }}", "own_twilio": "{{ false }}", "sheet": "{{ \"\" }}" } },
            { "name": "crm", "http": { "credential": "crm", "url": "https://crm.example" } },
            { "name": "google", "if": { "when": "{{ Not(IsBlank(steps.settings.google)) }}", "then": [
                { "name": "reviews", "http": { "credential": "google", "url": "https://g.example" } },
                { "name": "answered", "for_each": { "items": "{{ steps.reviews }}", "steps": [
                    { "name": "posted", "http": { "credential": "google", "url": "https://g.example/reply" } },
                    { "name": "rates", "lookup": { "file": "/rates.csv", "where": "true" } },
                ] } },
            ] } },
            { "name": "twilio_side", "if": { "when": "{{ steps.settings.own_twilio }}",
                "then": [ { "name": "brands", "http": { "credential": "twilio", "url": "https://t.example" } } ],
                "else": [ { "name": "numbers", "http": { "credential": "crm", "url": "https://crm.example/n" } } ] } },
            // The same credential beside the branch: needed now.
            { "name": "to_sheet", "if": { "when": "{{ Not(IsBlank(steps.settings.sheet)) }}", "then": [
                { "name": "row", "http": { "credential": "crm", "url": "https://crm.example/row" } },
                { "name": "log", "table": { "name": "log", "action": "add" } },
            ] } },
            { "name": "pick", "switch": { "cases": [
                { "when": "{{ IsBlank(steps.settings.google) }}", "steps": [ { "name": "plain", "set": { "x": 1 } } ] },
            ], "default": [ { "name": "fancy", "run_workflow": { "workflow": "Fancy" } } ] } },
        ],
    });
    let (now, off) = needs_now(&definition);
    let set = |v: &[&str]| {
        v.iter()
            .map(|s| (*s).to_owned())
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(now.credentials, set(&["crm"]));
    assert!(now.files.is_empty() && now.tables.is_empty() && now.workflows.is_empty());
    let said: Vec<(&str, &str, Vec<&str>)> = off
        .iter()
        .map(|o| {
            (
                o.kind,
                o.name.as_str(),
                o.steps.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        said,
        vec![
            ("credential", "google", vec!["reviews", "posted"]),
            ("lookup file", "/rates.csv", vec!["rates"]),
            ("credential", "twilio", vec!["brands"]),
            ("table", "log", vec!["log"]),
            ("workflow", "Fancy", vec!["fancy"]),
        ]
    );
    // With the settings filled in, every one of them is needed now.
    let mut filled = definition.clone();
    filled["steps"][0]["set"] =
        json!({ "google": "{{ \"1001\" }}", "own_twilio": true, "sheet": "{{ \"s\" }}" });
    let (now, off) = needs_now(&filled);
    assert_eq!(now.credentials, set(&["crm", "google", "twilio"]));
    assert_eq!(now.files, set(&["/rates.csv"]));
    assert_eq!(now.tables, set(&["log"]));
    assert_eq!(now.workflows, set(&["Fancy"]));
    assert!(off.is_empty());
    // A setting worked out from the event is not known before a run: everything counts.
    let mut from_event = definition.clone();
    from_event["steps"][0]["set"]["google"] = json!("{{ value.google }}");
    let (now, _) = needs_now(&from_event);
    assert!(now.credentials.contains("google"));
    assert_eq!(
        needs_now(&json!({ "name": "x" })).0,
        needs(&json!({ "name": "x" }))
    );
}

#[test]
fn scopes_are_names_or_beginnings() {
    let scopes = vec!["Billing".to_owned(), "orders-*".to_owned()];
    assert!(in_scope(Some(&scopes), "Billing") && in_scope(Some(&scopes), "orders-eu"));
    assert!(!in_scope(Some(&scopes), "billing") && !in_scope(Some(&scopes), "Order"));
    assert!(in_scope(None, "anything"));
}

#[test]
fn a_change_is_told_setting_by_setting_and_step_by_step() {
    let old = json!({
        "name": "W", "trigger": { "webhook": {} },
        "steps": [
            { "name": "price", "http": { "url": "https://a.example", "method": "GET" } },
            { "name": "old", "set": { "a": 1 } },
            { "where": "value.ok" },
            { "name": "same", "set": { "b": 2 } },
        ],
    });
    let new = json!({
        "name": "W", "trigger": { "schedule": { "every": "1h" } }, "description": "now on a schedule",
        "steps": [
            { "name": "same", "set": { "b": 2 } },
            { "name": "price", "http": { "url": "https://b.example", "method": "GET" }, "retry": 3 },
            { "where": "value.ok" },
            { "name": "notify", "email": { "to": "x@example.com" } },
        ],
    });
    let c = changes(&old, &new);
    assert_eq!(c.settings, vec!["trigger", "description"]);
    assert_eq!(
        c.steps,
        vec![
            StepChange {
                step: "price".into(),
                change: "changed",
                fields: vec!["http.url".into(), "retry".into()]
            },
            StepChange {
                step: "notify".into(),
                change: "added",
                fields: vec![]
            },
            StepChange {
                step: "old".into(),
                change: "removed",
                fields: vec![]
            },
        ]
    );
    assert!(c.reordered);
    assert!(changes(&old, &old).is_empty());
    let unnamed = json!({ "name": "W", "steps": [ { "where": "a" }, { "where": "b" } ] });
    let unnamed_too = json!({ "name": "W", "steps": [ { "where": "a" }, { "where": "c" } ] });
    assert_eq!(changes(&unnamed, &unnamed_too).steps[0].step, "where #2");
    let reordered_keys: Value = serde_json::from_str(r#"{"steps": [], "name": "W"}"#).unwrap();
    assert!(
        changes(&json!({ "name": "W", "steps": [] }), &reordered_keys).is_empty(),
        "the order of settings is no change"
    );
}

#[test]
fn a_credential_renamed_is_renamed_wherever_a_step_or_the_trigger_names_it_and_only_there() {
    let mut definition = json!({
        "name": "Mail",
        "trigger": { "gmail": { "when": "new_email", "credential": "gmail", "q": "credential gmail" } },
        "steps": [
            { "name": "read", "gmail": { "action": "read_email_text", "credential": "gmail" } },
            { "name": "branch", "if": { "condition": "true", "then": [
                { "name": "file", "gmail": { "action": "change_labels", "credential": " gmail " } },
            ], "else": [] } },
            { "name": "ask", "ask_documents": { "credential": "docs", "embed_with": "gmail", "answer_with": "writer" } },
            { "name": "other", "gmail": { "credential": "gmail2" } },
            { "name": "worked", "http": { "credential": "{{ vars.which }}" } },
            { "name": "said", "set": { "note": "gmail" } },
        ],
    });
    assert_eq!(rename_credential(&mut definition, "gmail", "gmail-sorting"), 4);
    assert_eq!(definition["trigger"]["gmail"]["credential"], "gmail-sorting");
    assert_eq!(
        definition["trigger"]["gmail"]["q"], "credential gmail",
        "a setting's text is not a name"
    );
    assert_eq!(definition["steps"][0]["gmail"]["credential"], "gmail-sorting");
    assert_eq!(
        definition["steps"][1]["if"]["then"][0]["gmail"]["credential"],
        "gmail-sorting"
    );
    assert_eq!(
        definition["steps"][2]["ask_documents"]["embed_with"],
        "gmail-sorting"
    );
    assert_eq!(definition["steps"][2]["ask_documents"]["credential"], "docs");
    assert_eq!(
        definition["steps"][3]["gmail"]["credential"], "gmail2",
        "another name that starts the same"
    );
    assert_eq!(definition["steps"][4]["http"]["credential"], "{{ vars.which }}");
    assert_eq!(definition["steps"][5]["set"]["note"], "gmail");
    assert_eq!(rename_credential(&mut definition, "gmail", "x"), 0, "none left");
}

#[test]
fn the_store_a_file_is_shared_through_is_renamed_and_a_messenger_s_credential_inside_its_via() {
    let mut definition = json!({
        "name": "Post",
        "trigger": "manual",
        "steps": [
            { "name": "link", "share_file": { "file": "{{ value.photo }}", "via": "media" } },
            { "name": "ask", "form": { "fields": [], "via": { "app": "slack", "credential": "media", "to": "#ops" } } },
        ],
    });
    assert_eq!(
        needs(&definition).credentials.into_iter().collect::<Vec<_>>(),
        ["media"],
        "the store, and the messenger's credential"
    );
    assert_eq!(rename_credential(&mut definition, "media", "photos"), 2);
    assert_eq!(definition["steps"][0]["share_file"]["via"], "photos");
    assert_eq!(definition["steps"][1]["form"]["via"]["credential"], "photos");
    assert_eq!(definition["steps"][1]["form"]["via"]["app"], "slack");
}
