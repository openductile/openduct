// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;

/// The places switched off in a workflow whose steps are `steps`.
fn places(steps: Json) -> Vec<String> {
    off(&json!({ "name": "W", "trigger": "manual", "steps": steps }))
        .into_iter()
        .map(|o| o.at)
        .collect()
}

fn settings(fields: Json) -> Json {
    json!({ "name": "settings", "set": fields })
}

fn when(condition: &str) -> Json {
    json!({ "name": "branch", "if": { "when": condition,
        "then": [ { "name": "yes", "http": { "url": "https://a.example", "credential": "a" } } ],
        "else": [ { "name": "no", "http": { "url": "https://b.example", "credential": "b" } } ] } })
}

#[test]
fn a_branch_its_settings_decide_against_is_switched_off() {
    let set = settings(json!({ "account": "{{ \"\" }}", "own": "{{ false }}", "days": 14, "on": true }));
    for (condition, switched_off) in [
        ("{{ Not(IsBlank(steps.settings.account)) }}", "/steps/1/if/then"),
        ("{{ IsBlank(steps.settings.account) }}", "/steps/1/if/else"),
        ("{{ steps.settings.own }}", "/steps/1/if/then"),
        ("{{ steps.settings.days > 7 }}", "/steps/1/if/else"),
        (
            "{{ And(steps.settings.on, Not(steps.settings.own)) }}",
            "/steps/1/if/else",
        ),
        (
            "{{ If(steps.settings.own, true, Len(steps.settings.account) > 0) }}",
            "/steps/1/if/then",
        ),
    ] {
        assert_eq!(
            places(json!([set, when(condition)])),
            vec![switched_off],
            "{condition}"
        );
    }
    // Only true takes `then`: anything else - null, a text - takes `else`.
    assert_eq!(
        places(json!([set, when("{{ steps.settings.account }}")])),
        vec!["/steps/1/if/then"]
    );
}

#[test]
fn what_may_differ_in_a_run_is_never_decided() {
    let set = settings(json!({
        "account": "{{ \"\" }}",
        "from_event": "{{ value.account }}",
        "later": "{{ Now() }}",
        "cel": "'text'",
    }));
    for condition in [
        // the event, a step that reaches outside, the whole of a step, a field the settings do not fix
        "{{ IsBlank(value.account) }}",
        "{{ IsBlank(account) }}",
        "{{ IsBlank(steps.lookup.account) }}",
        "{{ IsBlank(steps.settings) }}",
        "{{ IsBlank(steps.settings.from_event) }}",
        "{{ IsBlank(steps.settings.later) }}",
        "{{ IsBlank(steps.settings.cel) }}",
        "{{ IsBlank(steps.settings.missing) }}",
        "{{ IsBlank(steps.settings[\"account\"]) }}",
        // the time, a random value, a list gone through item by item
        "{{ Hour(Now()) > 25 }}",
        "{{ IsBlank(RandomText(4)) }}",
        "{{ CountRows(Filter([steps.settings.account], x -> IsBlank(x))) = 0 }}",
        "{{ IsBlank(trigger.account) }}",
        // not one formula: CEL, or text around the formula
        "steps.settings.account != ''",
        "x {{ IsBlank(steps.settings.account) }}",
        // a formula that fails is a run's to fail
        "{{ steps.settings.account / 0 > 1 }}",
    ] {
        assert_eq!(
            places(json!([set, when(condition)])),
            Vec::<String>::new(),
            "{condition}"
        );
    }
}

#[test]
fn only_settings_made_before_the_question_count() {
    let set = settings(json!({ "account": "{{ \"\" }}" }));
    let ask = when("{{ Not(IsBlank(steps.settings.account)) }}");
    assert_eq!(places(json!([ask, set])), Vec::<String>::new());
    // A set step inside a branch may not run: it fixes nothing.
    let inner = json!({ "name": "outer", "if": { "when": "{{ value.go }}", "then": [set, ask] } });
    assert_eq!(places(json!([inner])), Vec::<String>::new());
    // A set step with no name of its own is read by no condition.
    let unnamed = json!({ "set": { "account": "{{ \"\" }}" } });
    assert_eq!(
        places(json!([unnamed, when("{{ Not(IsBlank(steps.set_1.account)) }}")])),
        Vec::<String>::new()
    );
}

#[test]
fn nested_branches_and_loops_are_looked_into_and_the_outermost_said() {
    let set = settings(json!({ "a": "{{ \"x\" }}", "b": "{{ \"\" }}" }));
    let nested = json!({ "name": "outer", "if": { "when": "{{ value.go }}", "then": [
        { "name": "each", "for_each": { "items": "{{ value.list }}", "steps": [
            when("{{ IsBlank(steps.settings.a) }}"),
        ] } },
    ], "else": [
        { "name": "inner", "if": { "when": "{{ IsBlank(steps.settings.a) }}", "then": [
            { "name": "deeper", "if": { "when": "{{ IsBlank(steps.settings.b) }}", "then": [ { "name": "z", "set": { "x": 1 } } ] } },
        ] } },
    ] } });
    assert_eq!(
        places(json!([set, nested])),
        vec![
            "/steps/1/if/then/0/for_each/steps/0/if/then",
            "/steps/1/if/else/0/if/then"
        ]
    );
    let found = off(
        &json!({ "name": "W", "steps": [settings(json!({ "a": "{{ \"x\" }}" })), when("{{ IsBlank(steps.settings.a) }}")] }),
    );
    assert_eq!(found[0].by, "branch");
}

#[test]
fn a_switch_runs_the_first_case_that_holds() {
    let set = settings(json!({ "plan": "{{ \"pro\" }}" }));
    let case = |c: &str, step: &str| json!({ "when": c, "steps": [ { "name": step, "set": { "x": 1 } } ] });
    let switch = json!({ "name": "pick", "switch": { "cases": [
        case("{{ steps.settings.plan = \"free\" }}", "free"),
        case("{{ value.vip }}", "vip"),
        case("{{ steps.settings.plan = \"pro\" }}", "pro"),
        case("{{ steps.settings.plan = \"pro\" }}", "pro_again"),
    ], "default": [ { "name": "other", "set": { "x": 2 } } ] } });
    assert_eq!(
        places(json!([set, switch])),
        vec![
            "/steps/1/switch/cases/0/steps",
            "/steps/1/switch/cases/3/steps",
            "/steps/1/switch/default"
        ]
    );
}

#[test]
fn a_workflow_in_another_language_is_not_looked_into() {
    let definition = json!({ "name": "W", "language": "other", "steps": [
        settings(json!({ "a": "{{ \"\" }}" })), when("{{ Not(IsBlank(steps.settings.a)) }}"),
    ] });
    assert!(off(&definition).is_empty());
}
