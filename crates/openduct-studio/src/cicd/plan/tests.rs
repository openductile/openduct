// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use serde_json::json;

use super::*;

fn current(id: &str, name: &str, active: bool, definition: Value) -> Current {
    Current {
        id: id.into(),
        name: name.into(),
        version: 3,
        active,
        definition,
    }
}

fn incoming(file: &str, definition: Value, on: Option<bool>) -> Incoming {
    Incoming {
        file: file.into(),
        definition,
        on,
    }
}

fn inventory() -> Inventory {
    Inventory {
        credentials: ["shop".to_owned()].into(),
        files: ["/rates.csv".to_owned()].into(),
        tables: ["leads".to_owned()].into(),
    }
}

fn hook(name: &str, url: &str) -> Value {
    json!({ "name": name, "trigger": { "webhook": {} }, "steps": [ { "name": "call", "http": { "url": url } } ] })
}

#[test]
fn new_changed_and_same_workflows_are_told_apart_and_stay_as_they_were_unless_asked() {
    let here = [
        current("a", "Alpha", true, hook("Alpha", "https://a.example")),
        current("b", "Beta", false, hook("Beta", "https://b.example")),
        current("c", "Gamma", true, hook("Gamma", "https://c.example")),
    ];
    let pushed = [
        incoming("alpha.yaml", hook("Alpha", "https://a2.example"), None),
        incoming("beta.yaml", hook("Beta", "https://b.example"), None),
        incoming("delta.yaml", hook("Delta", "https://d.example"), None),
    ];
    let planned = plan(&here, &pushed, &inventory(), &Options::default()).unwrap();
    let by = |n: &str| planned.iter().find(|p| p.name == n).unwrap();
    assert_eq!(by("Alpha").action, Action::Update);
    assert_eq!(
        (by("Alpha").from_version, by("Alpha").to_version),
        (Some(3), Some(4))
    );
    assert!(by("Alpha").on, "on stays on, running its new version");
    assert_eq!(by("Alpha").changes.steps[0].fields, vec!["http.url"]);
    assert_eq!(by("Beta").action, Action::Unchanged);
    assert!(!by("Beta").on && by("Beta").definition.is_none());
    assert_eq!(by("Delta").action, Action::Create);
    assert!(!by("Delta").on, "a new workflow stays off");
    assert!(
        planned.iter().all(|p| p.name != "Gamma"),
        "not pruned unless asked"
    );
    let s = summary(&planned);
    assert_eq!(
        (s["create"].as_u64(), s["update"].as_u64(), s["changes"].as_bool()),
        (Some(1), Some(1), Some(true))
    );
}

#[test]
fn activate_and_on_turn_workflows_on_and_prune_turns_off_those_not_pushed() {
    let here = [
        current("a", "Alpha", false, hook("Alpha", "https://a.example")),
        current("c", "Gamma", true, hook("Gamma", "https://c.example")),
        current(
            "d",
            "Off already",
            false,
            hook("Off already", "https://d.example"),
        ),
    ];
    let pushed = [
        incoming("alpha.yaml", hook("Alpha", "https://a.example"), None),
        incoming("new.yaml", hook("New", "https://n.example"), Some(false)),
    ];
    let options = Options {
        activate: true,
        prune: true,
        scopes: None,
        draft: false,
        workspace: String::new(),
    };
    let planned = plan(&here, &pushed, &inventory(), &options).unwrap();
    let by = |n: &str| planned.iter().find(|p| p.name == n).unwrap();
    assert!(by("Alpha").on && !by("Alpha").was_on && changes_anything(by("Alpha")));
    assert!(!by("New").on, "the file's on: false wins over --activate");
    assert_eq!(by("Gamma").action, Action::TurnOff);
    assert!(
        planned.iter().all(|p| p.name != "Off already"),
        "one off already is left alone"
    );
}

#[test]
fn every_wrong_file_is_said_and_nothing_is_planned() {
    let here = [
        current("x1", "Twice", false, hook("Twice", "https://x.example")),
        current("x2", "Twice", false, hook("Twice", "https://y.example")),
    ];
    let pushed = [
        incoming("a.yaml", json!({ "steps": [] }), None),
        incoming(
            "b.yaml",
            json!({ "name": "B", "trigger": { "nonsense": {} } }),
            None,
        ),
        incoming("c.yaml", hook("C", "https://c.example"), None),
        incoming("c-again.yaml", hook("C", "https://c.example"), None),
        incoming("twice.yaml", hook("Twice", "https://x.example"), None),
    ];
    let Err(Refusal::Problems(problems)) = plan(&here, &pushed, &inventory(), &Options::default()) else {
        panic!("refused");
    };
    let files: Vec<&str> = problems.iter().map(|p| p["file"].as_str().unwrap()).collect();
    assert_eq!(files, vec!["a.yaml", "c-again.yaml", "twice.yaml", "b.yaml"]);
    assert!(problems[3]["problem"].as_str().unwrap().contains("nonsense"));
}

#[test]
fn what_the_workspace_lacks_is_said_by_name_for_each_workflow() {
    let needs_all = json!({
        "name": "Needs", "steps": [
            { "http": { "credential": "shop", "url": "https://x.example" } },
            { "email": { "credential": "mail", "to": "a@example.com", "subject": "s", "text": "t" } },
            { "lookup": { "file": "/missing.csv", "where": { "code": "{{ value.code }}" } } },
            { "table": { "name": "nowhere", "action": "count" } },
            { "run_workflow": { "workflow": "Not here" } },
        ],
    });
    let Err(Refusal::Missing(missing)) = plan(
        &[],
        &[incoming("n.yaml", needs_all, None)],
        &inventory(),
        &Options::default(),
    ) else {
        panic!("refused");
    };
    assert_eq!(missing[0]["credentials"], json!(["mail"]));
    assert_eq!(missing[0]["files"], json!(["/missing.csv"]));
    assert_eq!(missing[0]["tables"], json!(["nowhere"]));
    assert_eq!(missing[0]["workflows"], json!(["Not here"]));
    let body = Refusal::Missing(missing).body();
    assert!(body["error"].as_str().unwrap().contains("nothing was changed"));
}

/// A workflow whose settings say whether a step that uses the credential `twilio` runs.
fn behind_a_setting(own_twilio: &str) -> Value {
    json!({
        "name": "Texts", "trigger": { "schedule": { "every": "1d" } },
        "steps": [
            { "name": "settings", "set": { "own_twilio": own_twilio } },
            { "name": "orders", "http": { "credential": "shop", "url": "https://shop.example" } },
            { "name": "twilio_side", "if": { "when": "{{ steps.settings.own_twilio }}", "then": [
                { "name": "brands", "http": { "credential": "twilio", "url": "https://t.example/brands" } },
                { "name": "texts", "http": { "credential": "twilio", "url": "https://t.example/texts" } },
            ] } },
        ],
    })
}

#[test]
fn every_credential_there_pushes_with_nothing_to_say() {
    let mut held = inventory();
    held.credentials.insert("twilio".to_owned());
    for setting in ["{{ true }}", "{{ false }}"] {
        let planned = plan(
            &[],
            &[incoming("texts.yaml", behind_a_setting(setting), None)],
            &held,
            &Options::default(),
        )
        .unwrap();
        assert_eq!(planned[0].action, Action::Create, "{setting}");
        assert!(planned[0].switched_off.is_empty(), "{setting}");
        assert!(warnings(&planned).is_empty(), "{setting}");
    }
}

#[test]
fn a_credential_only_switched_off_steps_use_is_said_and_refuses_nothing() {
    let planned = plan(
        &[],
        &[incoming("texts.yaml", behind_a_setting("{{ false }}"), None)],
        &inventory(),
        &Options::default(),
    )
    .unwrap();
    assert_eq!(planned[0].action, Action::Create);
    let shown = serde_json::to_value(&planned[0]).unwrap();
    assert_eq!(
        shown["switched_off"],
        json!([{ "kind": "credential", "name": "twilio", "steps": ["brands", "texts"] }])
    );
    let said = warnings(&planned);
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with("Texts: the workspace has no credential twilio")
            && said[0].contains("(brands, texts)")
            && said[0].contains("before switching them on"),
        "{}",
        said[0]
    );
    // A workflow there already, changed the same way: the same.
    let here = [current("t", "Texts", true, hook("Texts", "https://old.example"))];
    let planned = plan(
        &here,
        &[incoming("texts.yaml", behind_a_setting("{{ false }}"), None)],
        &inventory(),
        &Options::default(),
    )
    .unwrap();
    assert_eq!(
        (planned[0].action, planned[0].switched_off.len()),
        (Action::Update, 1)
    );
}

#[test]
fn a_credential_steps_that_can_run_use_still_refuses_the_push() {
    // Switched on, or a setting only a run knows: the steps can run, and the push is refused as before.
    for setting in ["{{ true }}", "{{ value.own_twilio }}"] {
        let Err(Refusal::Missing(missing)) = plan(
            &[],
            &[incoming("texts.yaml", behind_a_setting(setting), None)],
            &inventory(),
            &Options::default(),
        ) else {
            panic!("refused: {setting}");
        };
        assert_eq!(missing[0]["credentials"], json!(["twilio"]), "{setting}");
        let body = Refusal::Missing(missing).body();
        assert!(
            body["error"]
                .as_str()
                .unwrap()
                .contains("Texts needs credential twilio"),
            "{body}"
        );
    }
}

#[test]
fn other_workflows_named_by_name_land_as_their_ids_here() {
    let here = [current("sub-id", "Sub", false, hook("Sub", "https://s.example"))];
    let caller = json!({ "name": "Caller", "steps": [ { "run_workflow": { "workflow": "Sub" } }, { "run_workflow": { "workflow": "Also new" } } ] });
    let pushed = [
        incoming("caller.yaml", caller, None),
        incoming("also.yaml", hook("Also new", "https://n.example"), None),
    ];
    let planned = plan(&here, &pushed, &inventory(), &Options::default()).unwrap();
    let kept = planned[0].definition.as_ref().unwrap();
    assert_eq!(kept["steps"][0]["run_workflow"]["workflow"], "sub-id");
    assert_eq!(
        kept["steps"][1]["run_workflow"]["workflow"],
        json!(planned[1].id),
        "a new one's id as it will be"
    );
    // The same file pushed again, once Caller holds the ids: the same.
    let again = [
        current("sub-id", "Sub", false, hook("Sub", "https://s.example")),
        current(&planned[0].id, "Caller", false, kept.clone()),
        current(
            &planned[1].id,
            "Also new",
            false,
            hook("Also new", "https://n.example"),
        ),
    ];
    let caller = json!({ "name": "Caller", "steps": [ { "run_workflow": { "workflow": "Sub" } }, { "run_workflow": { "workflow": "Also new" } } ] });
    let second = plan(
        &again,
        &[incoming("caller.yaml", caller, None)],
        &inventory(),
        &Options::default(),
    )
    .unwrap();
    assert_eq!(second[0].action, Action::Unchanged);
}

#[test]
fn an_openduct_step_s_workflow_named_by_name_lands_as_its_id_or_the_push_says_it_is_not_here() {
    let here = [current(
        "notify-id",
        "Notify team",
        false,
        hook("Notify team", "https://s.example"),
    )];
    let step = |workflow: &str| json!({ "openduct": { "credential": "shop", "action": "run", "workflow": workflow } });
    let desk =
        json!({ "name": "Desk", "steps": [step("Notify team"), step("notify-id"), step("{{ value.id }}")] });
    let planned = plan(
        &here,
        &[incoming("desk.yaml", desk, None)],
        &inventory(),
        &Options::default(),
    )
    .unwrap();
    let kept = planned[0].definition.as_ref().unwrap();
    assert_eq!(kept["steps"][0]["openduct"]["workflow"], "notify-id");
    assert_eq!(
        kept["steps"][1]["openduct"]["workflow"], "notify-id",
        "an id stays"
    );
    assert_eq!(kept["steps"][2]["openduct"]["workflow"], "{{ value.id }}");
    // A name no workflow here has: said when it is pushed, not when it runs.
    let lost = json!({ "name": "Desk", "steps": [step("Notify nobody")] });
    let Err(Refusal::Missing(missing)) = plan(
        &here,
        &[incoming("desk.yaml", lost, None)],
        &inventory(),
        &Options::default(),
    ) else {
        panic!("refused");
    };
    assert_eq!(missing[0]["workflows"], json!(["Notify nobody"]));
}

#[test]
fn a_token_limited_to_some_workflows_pushes_and_prunes_only_those() {
    let here = [
        current("a", "billing-eu", true, hook("billing-eu", "https://a.example")),
        current("b", "Other", true, hook("Other", "https://b.example")),
    ];
    let options = Options {
        activate: false,
        prune: true,
        scopes: Some(vec!["billing-*".to_owned()]),
        draft: false,
        workspace: String::new(),
    };
    let Err(Refusal::Problems(p)) = plan(
        &here,
        &[incoming("o.yaml", hook("Other", "https://b2.example"), None)],
        &inventory(),
        &options,
    ) else {
        panic!("refused");
    };
    assert!(p[0]["problem"].as_str().unwrap().contains("outside"));
    let planned = plan(&here, &[], &inventory(), &options).unwrap();
    assert_eq!(planned.len(), 1);
    assert_eq!(
        (planned[0].name.as_str(), planned[0].action),
        ("billing-eu", Action::TurnOff)
    );
}

#[test]
fn a_draft_push_saves_new_and_switched_off_workflows_off_and_refuses_a_live_one() {
    let here = [
        current("a", "Alpha", true, hook("Alpha", "https://a.example")),
        current("b", "Beta", false, hook("Beta", "https://b.example")),
    ];
    let draft = Options {
        draft: true,
        ..Options::default()
    };
    let planned = plan(
        &here,
        &[
            incoming("beta.yaml", hook("Beta", "https://b2.example"), None),
            incoming("new.yaml", hook("New", "https://n.example"), Some(false)),
        ],
        &inventory(),
        &draft,
    )
    .unwrap();
    let by = |n: &str| planned.iter().find(|p| p.name == n).unwrap();
    assert_eq!(by("Beta").action, Action::Update);
    assert_eq!(by("New").action, Action::Create);
    assert!(planned.iter().all(|p| !p.on && !p.was_on), "every one stays off");
    // A live workflow: its new version would run at once. And a file that asks to run.
    let Err(Refusal::Problems(p)) = plan(
        &here,
        &[
            incoming("alpha.yaml", hook("Alpha", "https://a2.example"), None),
            incoming("on.yaml", hook("On", "https://o.example"), Some(true)),
            incoming("beta.yaml", hook("Beta", "https://b2.example"), None),
        ],
        &inventory(),
        &draft,
    ) else {
        panic!("refused");
    };
    assert_eq!(p.len(), 2, "{p:?}");
    assert!(p[0]["problem"].as_str().unwrap().contains("it is live"), "{p:?}");
    assert!(
        p[1]["problem"].as_str().unwrap().contains("turns nothing on"),
        "{p:?}"
    );
    // The same file, unchanged, of a live workflow is refused too: a draft push never touches one that runs.
    assert!(
        plan(
            &here,
            &[incoming("alpha.yaml", hook("Alpha", "https://a.example"), None)],
            &inventory(),
            &draft
        )
        .is_err()
    );
}
