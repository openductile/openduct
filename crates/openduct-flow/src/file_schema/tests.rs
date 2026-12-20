// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde_json::{Value as Json, json};

use super::*;

/// The schema, made once: it holds every app.
fn schema() -> &'static Json {
    static MADE: OnceLock<Json> = OnceLock::new();
    MADE.get_or_init(workflow)
}

fn check_yaml(text: &str) -> Result<(), Vec<String>> {
    check(schema(), &crate::yaml_to_json(text).unwrap())
}

fn refused(text: &str) -> String {
    match check_yaml(text) {
        Ok(()) => panic!("the schema took it:\n{text}"),
        Err(problems) => problems.join("\n"),
    }
}

/// Refused, saying `word`.
fn refuses(text: &str, word: &str) {
    let said = refused(text);
    assert!(said.contains(word), "{text}\nsaid: {said}\nnot: {word}");
}

fn names<'a>(list: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    list.into_iter().collect()
}

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_list_the_reader_holds_a_file_to_is_said_once_and_nothing_else_is() {
    let mut top = names(crate::WORKFLOW_SETTINGS.iter().copied());
    top.extend(crate::runs::SETTINGS.iter().copied());
    top.insert("on"); // a file's, for a push: see openduct_studio::workflow_files
    assert_eq!(names(SETTINGS_SAID.iter().map(|(k, _)| *k)), top);
    assert_eq!(SETTINGS_SAID.len(), top.len(), "a setting said twice");
    assert_eq!(
        names(STEP_SETTINGS_SAID.iter().map(|(k, _)| *k)),
        names(crate::STEP_SETTINGS.iter().copied())
    );
    let mut kinds = names(crate::STEP_KINDS.iter().copied());
    kinds.extend(crate::apps::APPS.iter().map(|a| a.kind));
    assert_eq!(names(STEPS_SAID.iter().map(|(k, _, _)| *k)), kinds);
    assert_eq!(STEPS_SAID.len(), kinds.len(), "a step said twice");
    assert_eq!(
        names(TRIGGERS_SAID.iter().map(|(k, _, _)| *k)),
        names(crate::TRIGGER_KINDS.iter().copied())
    );
    // Every page named is there, and names what it is named for.
    for (kind, _, page) in STEPS_SAID.iter().chain(TRIGGERS_SAID) {
        let text = std::fs::read_to_string(root().join(page)).unwrap_or_else(|e| panic!("{page}: {e}"));
        let word = |w: &str| {
            text.match_indices(w).any(|(at, _)| {
                let before = text[..at].chars().next_back();
                let after = text[at + w.len()..].chars().next();
                !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                    && !after.is_some_and(|c| c.is_alphanumeric() || c == '_')
            })
        };
        assert!(word(kind), "{page} never names {kind}");
    }
}

#[test]
fn the_reader_takes_each_trigger_listed_and_refuses_any_other() {
    for kind in crate::TRIGGER_KINDS {
        let text = format!("name: T\ntrigger: {{ {kind}: {{ zz_probe: 1 }} }}\n");
        let said = crate::Workflow::parse(&text).map_or_else(|e| e, |_| String::new());
        assert!(!said.contains("is not a trigger"), "{kind}: {said}");
    }
    for name in crate::TRIGGER_NAMES {
        crate::Workflow::parse(&format!("name: T\ntrigger: {name}\n")).unwrap();
    }
    let said = crate::Workflow::parse("name: T\ntrigger: { zz_nothing: {} }\n").unwrap_err();
    assert!(said.contains("is not a trigger"), "{said}");
    assert!(
        crate::Workflow::parse("name: T\ntrigger: schedule\n")
            .unwrap_err()
            .contains("webhook")
    );
}

/// A step's settings, with a wrong step where `setting` holds steps.
fn holding_a_wrong_step(kind: &str, setting: &str) -> Json {
    let wrong = json!([{ "zz_not_a_step": {} }]);
    match (kind, setting) {
        ("if", "then") => json!({ "when": true, "then": wrong }),
        ("if", "else") => json!({ "when": true, "else": wrong }),
        ("for_each", "steps") => json!({ "items": "[]", "steps": wrong }),
        ("repeat", "steps") => json!({ "steps": wrong }),
        ("rounds", "steps") => json!({ "steps": wrong }),
        ("parallel", "branches") => json!({ "branches": { "a": wrong, "b": [] } }),
        ("switch", "cases") => json!({ "cases": [{ "when": "true", "steps": wrong }] }),
        ("switch", "default") => {
            json!({ "cases": [{ "when": "true", "steps": [] }], "default": wrong })
        }
        ("classify", "categories") => {
            json!({ "credential": "m", "text": "x", "categories": [{ "name": "a", "steps": wrong }] })
        }
        ("classify", "default") => {
            json!({ "credential": "m", "text": "x", "categories": ["a"], "default": wrong })
        }
        ("sentiment", "labels") => json!({
            "credential": "m", "text": "x", "labels": [{ "name": "a", "steps": wrong }, { "name": "b" }],
        }),
        _ => panic!("{kind}.{setting}: say here how a wrong step is put there"),
    }
}

#[test]
fn the_reader_reads_steps_wherever_the_schema_says_a_step_holds_them() {
    for (kind, held) in HELD {
        for (setting, _) in *held {
            let body = holding_a_wrong_step(kind, setting);
            let file = json!({ "name": "T", "steps": [{ "name": "s", *kind: body }] });
            let said = crate::Workflow::from_json(&file, None).unwrap_err();
            assert!(
                said.contains("in each step") && said.contains(setting),
                "{kind}.{setting}: {said}"
            );
            // And the schema finds the same wrong step there.
            let problems = check(schema(), &file).unwrap_err().join("\n");
            assert!(problems.contains("zz_not_a_step"), "{kind}.{setting}: {problems}");
        }
    }
}

#[test]
fn a_right_file_is_taken() {
    check_yaml(
        "format: 2\nname: Large orders\ndescription: An example.\ntrigger: manual\nsample: { total: 250 }\nsteps:\n  \
         - name: large\n    where: \"{{ value.total > 100 }}\"\n  - name: each\n    for_each:\n      items: \
         \"{{ [1, 2] }}\"\n      steps:\n        - name: note\n          set: { n: \"{{ item }}\" }\n          retry: \
         { attempts: 2, wait: 1s }\n          on_error: continue\non: false\n",
    )
    .unwrap();
    check_yaml("name: Hook\ntrigger: { webhook: { token: abc } }\nsteps: []\n").unwrap();
    check_yaml("name: Bare\n").unwrap();
}

#[test]
fn wrong_files_are_refused_saying_where() {
    refuses("steps: []\n", "name is missing");
    refuses("name: A\nnot_a_setting: 1\n", "not_a_setting");
    refuses("name: A\nformat: 3\n", "format");
    refuses("name: A\nsteps: [{ name: s, zz_unknown: {} }]\n", "zz_unknown");
    // Two kinds in one step, and none.
    refuses(
        "name: A\nsteps: [{ set: { a: 1 }, where: true }]\n",
        "more than one",
    );
    refuses("name: A\nsteps: [{ name: s }]\n", "none of the oneOf");
    refuses("name: A\nsteps: [{ name: 1bad, set: { a: 1 } }]\n", "name");
    refuses(
        "name: A\nsteps: [{ set: { a: 1 }, on_error: maybe }]\n",
        "on_error",
    );
    refuses(
        "name: A\nsteps: [{ set: { a: 1 }, retry: { attempts: 11 } }]\n",
        "attempts",
    );
    // Deep inside steps that hold steps.
    let deep = "name: A\nsteps:\n  - if:\n      when: true\n      then:\n        - for_each:\n            items: x\n            \
                steps: [{ zz_deep: {} }]\n";
    refuses(deep, "zz_deep");
    // Triggers.
    refuses("name: A\ntrigger: schedule\n", "trigger");
    refuses("name: A\ntrigger: { zz_trigger: {} }\n", "zz_trigger");
    refuses(
        "name: A\ntrigger: { webhook: {}, schedule: {} }\n",
        "more than one",
    );
}

/// An app with an action that needs an input, and that action.
fn an_app_with_a_needed_input() -> (&'static crate::app_files::AppDef, String, String) {
    let mut all = crate::app_files::all();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    for app in all {
        if app.open || crate::STEP_KINDS.contains(&app.id.as_str()) {
            continue;
        }
        for (name, action) in &app.actions {
            if let Some(input) = action.inputs.iter().find(|i| i.required) {
                return (app, name.clone(), input.name.clone());
            }
        }
    }
    panic!("no app has an action that needs an input");
}

#[test]
fn an_apps_step_is_held_to_its_actions_and_their_inputs() {
    let (app, action, needed) = an_app_with_a_needed_input();
    let (_, def) = app.action(Some(&action)).unwrap();
    let mut inputs: serde_json::Map<String, Json> = def
        .inputs
        .iter()
        .filter(|i| i.required)
        .map(|i| (i.name.clone(), json!("{{ value.x }}")))
        .collect();
    inputs.insert("credential".to_owned(), json!("mine"));
    inputs.insert("action".to_owned(), json!(action));
    let step = |settings: &Json| json!({ "name": "A", "steps": [{ app.id.clone(): settings }] });
    let right = Json::Object(inputs.clone());
    check(schema(), &step(&right)).unwrap();
    // The reader takes what the schema takes.
    crate::Workflow::from_json(&step(&right), None).unwrap();
    let mut without = inputs.clone();
    without.remove(&needed);
    let said = check(schema(), &step(&Json::Object(without.clone())))
        .unwrap_err()
        .join("\n");
    assert!(said.contains(&format!("{needed} is missing")), "{said}");
    assert!(crate::Workflow::from_json(&step(&Json::Object(without)), None).is_err());
    let mut unknown = inputs.clone();
    unknown.insert("zz_not_an_input".to_owned(), json!(1));
    let said = check(schema(), &step(&Json::Object(unknown)))
        .unwrap_err()
        .join("\n");
    assert!(said.contains("zz_not_an_input"), "{said}");
    let mut wrong_action = inputs.clone();
    wrong_action.insert("action".to_owned(), json!("zz_no_such_action"));
    let said = check(schema(), &step(&Json::Object(wrong_action)))
        .unwrap_err()
        .join("\n");
    assert!(said.contains("zz_no_such_action"), "{said}");
    let mut no_credential = inputs;
    no_credential.remove("credential");
    let said = check(schema(), &step(&Json::Object(no_credential)))
        .unwrap_err()
        .join("\n");
    assert!(said.contains("credential is missing"), "{said}");
}

#[test]
fn an_apps_trigger_is_held_to_its_triggers() {
    let mut all = crate::app_files::all();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let app = all
        .into_iter()
        .find(|a| a.triggers.len() > 1 && !crate::TRIGGER_KINDS.contains(&a.id.as_str()))
        .expect("an app with more than one trigger");
    let (when, trigger) = &app.triggers[0];
    let mut settings: serde_json::Map<String, Json> = trigger
        .inputs
        .iter()
        .filter(|i| i.required)
        .map(|i| (i.name.clone(), json!("x")))
        .collect();
    settings.insert("credential".to_owned(), json!("mine"));
    settings.insert("when".to_owned(), json!(when));
    let file = |s: &serde_json::Map<String, Json>| json!({ "name": "A", "trigger": { app.id.clone(): Json::Object(s.clone()) } });
    check(schema(), &file(&settings)).unwrap();
    crate::Workflow::from_json(&file(&settings), None).unwrap();
    let mut wrong = settings.clone();
    wrong.insert("when".to_owned(), json!("zz_never"));
    assert!(
        check(schema(), &file(&wrong))
            .unwrap_err()
            .join("\n")
            .contains("zz_never")
    );
    let mut without = settings;
    without.remove("when");
    assert!(
        check(schema(), &file(&without)).is_err(),
        "an app of several triggers says which"
    );
}

#[test]
fn a_model_step_is_held_to_its_fields() {
    check_yaml("name: A\nsteps: [{ embed: { credential: m, input: hello } }]\n").unwrap();
    refuses(
        "name: A\nsteps: [{ embed: { credential: m } }]\n",
        "input is missing",
    );
    refuses(
        "name: A\nsteps: [{ embed: { input: x } }]\n",
        "credential is missing",
    );
    refuses(
        "name: A\nsteps: [{ embed: { credential: m, input: x, zz: 1 } }]\n",
        "zz",
    );
    // The ai step takes a schema for its answer, read apart: its settings are left to the reader.
    check_yaml("name: A\nsteps: [{ ai: { credential: m, prompt: hi, schema: { type: object } } }]\n")
        .unwrap();
}

#[test]
fn the_schema_is_one_an_editor_reads_whole() {
    let s = schema();
    assert_eq!(s["$schema"], DRAFT);
    // Every reference is to one of its own definitions, and none stands beside other words (draft-07 reads a
    // $ref alone).
    fn walk(v: &Json, defs: &serde_json::Map<String, Json>, refs: &mut usize) {
        match v {
            Json::Object(fields) => {
                if let Some(target) = fields.get("$ref").and_then(Json::as_str) {
                    *refs += 1;
                    let name = target.strip_prefix("#/definitions/").unwrap();
                    assert!(defs.contains_key(name), "{target}");
                    assert_eq!(fields.len(), 1, "a $ref with words beside it: {v}");
                }
                fields.values().for_each(|f| walk(f, defs, refs));
            }
            Json::Array(items) => items.iter().for_each(|i| walk(i, defs, refs)),
            _ => {}
        }
    }
    let defs = s["definitions"].as_object().unwrap();
    let mut refs = 0;
    walk(s, defs, &mut refs);
    assert!(refs > 100, "{refs}");
    // Every kind of step, and every app with an action, is a step's choice.
    let step = &defs["step"]["properties"];
    for kind in crate::STEP_KINDS
        .iter()
        .chain(crate::apps::APPS.iter().map(|a| &a.kind))
    {
        assert!(step.get(*kind).is_some(), "{kind}");
    }
    for app in crate::app_files::all().iter().filter(|a| !a.actions.is_empty()) {
        assert!(step.get(&app.id).is_some(), "{}", app.id);
    }
}
