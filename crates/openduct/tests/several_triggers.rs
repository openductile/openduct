// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Several triggers on one workflow, in `openduct start`: two webhooks each at its own address with its own token, a
//! schedule, a topic, a form and the Run button on one workflow - each run saying which trigger started it, branched on
//! it into one shape; a failed run of the topic run again as the topic's still; the combinations that cannot be refused
//! with the trigger named; and one `trigger:` alone as it always was.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::process::Command;

use serde_json::{Value, json};
use studio::{JSON, OPENDUCT, call, http, owner, start, stop, until, workspace_topic};

fn make(studio: &str, signed: &[String], definition: &Value) -> Value {
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    on.body
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    assert_eq!(answer.status, 200, "{}", answer.body);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

/// The runs of the trigger called `name`.
fn runs_of(studio: &str, signed: &[String], id: &str, name: &str) -> Vec<Value> {
    runs(studio, signed, id)
        .into_iter()
        .filter(|r| r["trigger"]["name"] == name)
        .collect()
}

fn checked(studio: &str, signed: &[String], definition: &Value) -> (u16, Value) {
    let answer = call(
        studio,
        signed,
        "POST",
        "/api/check",
        Some(&json!({ "definition": definition }).to_string()),
    );
    (answer.status, answer.body)
}

/// A workflow topic, made on the broker.
fn topic(running: &studio::Running, signed: &[String], name: &str) -> String {
    let topic = workspace_topic(&running.studio, signed, name);
    let made = Command::new(OPENDUCT)
        .args(["topic", "create", &topic, "--bootstrap", &running.broker])
        .output()
        .unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    topic
}

fn send(running: &studio::Running, topic: &str, record: &str) {
    let sent = Command::new(OPENDUCT)
        .args(["send", topic, record, "--bootstrap", &running.broker])
        .output()
        .unwrap();
    assert!(sent.status.success(), "{}", String::from_utf8_lossy(&sent.stderr));
}

/// Each trigger mapped into one shape: who it is from, and by which way it came.
fn intake() -> Value {
    json!({
        "format": 2,
        "name": "Intake",
        "triggers": [
            { "name": "shop", "webhook": { "token": "s3cret" } },
            { "name": "desk", "webhook": {} },
            { "name": "beat", "schedule": { "every": "2s" } },
            { "name": "orders", "topic": { "name": "intake.orders", "start": "earliest" } },
            { "name": "ask", "form": { "title": "Ask", "fields": [{ "name": "email", "type": "email", "required": true }] } },
            { "name": "by_hand", "manual": null },
        ],
        "steps": [
            { "name": "sort", "switch": {
                "cases": [
                    { "label": "shop", "when": "{{ trigger.name = \"shop\" }}",
                      "steps": [{ "name": "from_shop", "set": { "who": "{{ value.customer }}" } }] },
                    { "label": "desk", "when": "{{ trigger.name = \"desk\" }}",
                      "steps": [{ "name": "from_desk", "set": { "who": "{{ value.requester.name }}" } }] },
                    { "label": "orders", "when": "{{ trigger.name = \"orders\" }}",
                      "steps": [{ "name": "from_orders", "set": { "who": "{{ value.buyer }}" } }] },
                    { "label": "ask", "when": "{{ trigger.name = \"ask\" }}",
                      "steps": [{ "name": "from_ask", "set": { "who": "{{ value.email }}" } }] },
                ],
                "default": [{ "name": "from_elsewhere", "set": { "who": "{{ trigger.name }}" } }],
            } },
            { "name": "one", "merge": {
                "of": [
                    "{{ steps.from_shop }}", "{{ steps.from_desk }}", "{{ steps.from_orders }}", "{{ steps.from_ask }}",
                    "{{ steps.from_elsewhere }}",
                ],
                "mode": "choose",
            } },
            { "name": "intake", "set": { "who": "{{ steps.one.who }}", "via": "{{ trigger.name }}" } },
        ],
    })
}

/// What a run of the intake made of its event.
fn made_of(run: &Value) -> Value {
    run["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["name"] == "intake")
        .map(|s| s["result"].clone())
        .unwrap_or(Value::Null)
}

#[test]
fn several_triggers_on_one_workflow_each_start_its_runs_and_say_which() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);

    // Checked: each trigger by its name and kind.
    let (status, body) = checked(&studio, &signed, &intake());
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["trigger"], "webhook", "its first's kind");
    assert_eq!(body["triggers"][3], json!({ "name": "orders", "kind": "topic" }));

    let orders = topic(&running, &signed, "intake.orders");
    let shown = make(&studio, &signed, &intake());
    let id = shown["id"].as_str().unwrap().to_owned();
    // Two webhooks: no one address for both - each has its own, by its name.
    assert_eq!(shown["hook"], Value::Null, "{shown}");
    let address = |name: &str, key: &str| {
        shown["triggers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .and_then(|t| t[key].as_str())
            .map(str::to_owned)
    };
    let shop = address("shop", "hook").unwrap();
    let desk = address("desk", "hook").unwrap();
    let ask = address("ask", "form").unwrap();
    assert!(shop.ends_with("/shop") && desk.ends_with("/desk"), "{shown}");
    assert_eq!(
        shown["form"],
        json!(ask.trim_end_matches("/ask")),
        "its only form: at the hook's form address alone too"
    );
    assert_eq!(address("beat", "hook"), None);
    let hook = shop.trim_end_matches("/shop").to_owned();

    // Each webhook signs in as it says: the shop's token is not the desk's.
    assert_eq!(
        http(&studio, "POST", &shop, &[JSON], Some(r#"{"customer": "Ann"}"#)).status,
        401
    );
    let token = "x-openduct-token: s3cret";
    let sent = http(
        &studio,
        "POST",
        &shop,
        &[JSON, token],
        Some(r#"{"customer": "Ann"}"#),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    let sent = http(
        &studio,
        "POST",
        &format!("{desk}/tickets/9"),
        &[JSON],
        Some(r#"{"requester": {"name": "Bo"}}"#),
    );
    assert_eq!(sent.status, 202, "{}", sent.body);
    // The hook alone is neither webhook's; a name it has no trigger of is no address.
    assert_eq!(http(&studio, "POST", &hook, &[JSON], Some("{}")).status, 404);
    assert_eq!(
        http(&studio, "POST", &format!("{hook}/beat"), &[JSON], Some("{}")).status,
        404
    );
    // The topic, the Run button, and the form's page at its own address.
    send(&running, &orders, r#"{"buyer": "Cy"}"#);
    let pressed = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/run"),
        Some("{}"),
    );
    assert_eq!(pressed.status, 202, "{}", pressed.body);
    let page = http(&studio, "GET", &ask, &[], None);
    assert_eq!(page.status, 200);

    until(60, "a run of each trigger", || {
        ["shop", "desk", "orders", "by_hand", "beat"]
            .iter()
            .all(|name| !runs_of(&studio, &signed, &id, name).is_empty())
    });
    let one = |name: &str| runs_of(&studio, &signed, &id, name).remove(0);
    for (name, who) in [
        ("shop", "Ann"),
        ("desk", "Bo"),
        ("orders", "Cy"),
        ("by_hand", "by_hand"),
        ("beat", "beat"),
    ] {
        let run = one(name);
        assert_eq!(run["status"], "done", "{run}");
        assert_eq!(made_of(&run), json!({ "who": who, "via": name }), "{run}");
    }
    assert_eq!(
        one("desk")["trigger"]["path"],
        "/tickets/9",
        "the rest of its address"
    );
    assert_eq!(one("shop")["trigger"]["trigger"], "webhook");
    assert_eq!(one("beat")["trigger"]["trigger"], "schedule");
    assert_eq!(one("by_hand")["trigger"]["trigger"], "manual");
    let of_topic = one("orders");
    assert_eq!(of_topic["trigger"]["trigger"], "topic");
    assert!(
        of_topic["run"].as_str().unwrap().starts_with("orders."),
        "a run of a topic read apart has an id of its own: {of_topic}"
    );

    // The workspace's triggers: each of the workflow's, by its name.
    let listed = call(&studio, &signed, "GET", "/api/triggers", None);
    let mine: Vec<&Value> = listed.body["triggers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["workflow"] == id.as_str())
        .collect();
    assert_eq!(mine.len(), 6, "{}", listed.body);
    let orders_listed = mine.iter().find(|t| t["trigger"] == "orders").unwrap();
    assert_eq!(orders_listed["topic"], "intake.orders");
    assert_eq!(
        mine.iter().find(|t| t["trigger"] == "beat").unwrap()["every_ms"],
        2000
    );

    // A test of one trigger: its name, and its own sample when it has one.
    let tested = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(r#"{"trigger": "desk", "input": {"requester": {"name": "Di"}}}"#),
    );
    assert_eq!(tested.status, 200, "{}", tested.body);
    assert_eq!(
        made_of(&tested.body["run"]),
        json!({ "who": "Di", "via": "desk" })
    );
    let unknown = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(r#"{"trigger": "fax"}"#),
    );
    assert_eq!(unknown.status, 422, "{}", unknown.body);
    stop(running);
}

#[test]
fn a_failed_run_of_one_of_several_triggers_run_again_is_still_that_trigger_s() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let feed = topic(&running, &signed, "again.feed");
    // The call is to this machine, which a workflow may not reach: each run fails at it.
    let shown = make(
        &studio,
        &signed,
        &json!({
            "name": "Again",
            "triggers": [
                { "name": "hook", "webhook": {} },
                { "name": "feed", "topic": { "name": "again.feed", "start": "earliest" } },
            ],
            "steps": [{ "name": "call", "http": { "method": "POST", "url": "http://127.0.0.1:9/{{ trigger.name }}" } }],
        }),
    );
    let id = shown["id"].as_str().unwrap().to_owned();
    send(&running, &feed, r#"{"n": 1}"#);
    until(60, "the failed run, set aside", || {
        let failed = call(
            &studio,
            &signed,
            "GET",
            &format!("/api/workflows/{id}/failed"),
            None,
        );
        failed.body["failed"].as_array().is_some_and(|f| !f.is_empty())
    });
    let again = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/failed/run"),
        Some(r#"{"from": "start"}"#),
    );
    assert_eq!(again.status, 202, "{}", again.body);
    until(60, "the run again", || runs(&studio, &signed, &id).len() >= 2);
    let all = runs(&studio, &signed, &id);
    assert!(
        all.iter()
            .all(|r| r["trigger"]["name"] == "feed" && r["trigger"]["trigger"] == "topic"),
        "run again, it is the topic's still: {all:?}"
    );
    let ids: Vec<&str> = all.iter().map(|r| r["run"].as_str().unwrap()).collect();
    assert!(ids.contains(&"feed.0-0"), "{ids:?}");
    assert!(
        ids.iter().any(|r| !r.starts_with("feed.")),
        "run again from the workflow's own topic: {ids:?}"
    );
    stop(running);
}

#[test]
fn what_cannot_be_is_refused_with_the_trigger_named_and_one_trigger_alone_is_as_it_was() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let steps = json!([{ "name": "a", "set": { "x": "1" } }]);
    let refused = |definition: Value, says: &str| {
        let (status, body) = checked(&studio, &signed, &definition);
        assert_eq!(status, 422, "{definition}: {body}");
        let error = body["error"].as_str().unwrap_or_default();
        assert!(error.contains(says), "{definition}: {error}");
    };
    refused(
        json!({ "name": "w", "trigger": "manual", "triggers": [{ "name": "a", "manual": null }], "steps": steps }),
        "trigger",
    );
    refused(
        json!({ "name": "w", "triggers": [{ "name": "a", "webhook": {} }, { "name": "a", "webhook": {} }], "steps": steps }),
        "triggers[1]",
    );
    refused(
        json!({ "name": "w", "triggers": [{ "webhook": {} }], "steps": steps }),
        "triggers[0]",
    );
    refused(
        json!({ "name": "w", "triggers": [{ "name": "a", "manual": null }, { "name": "b", "manual": null }], "steps": steps }),
        "triggers[0] (a) and triggers[1] (b) are both by hand",
    );
    refused(
        json!({ "name": "w", "triggers": [
            { "name": "a", "schedule": { "every": "1h" } }, { "name": "b", "schedule": { "every": "1h" } },
        ], "steps": steps }),
        "triggers[0] (a) and triggers[1] (b)",
    );
    refused(json!({ "name": "w", "triggers": [], "steps": steps }), "triggers");

    // One trigger, as always: its webhook at the hook, its runs saying no name.
    let shown = make(
        &studio,
        &signed,
        &json!({ "name": "Alone", "trigger": { "webhook": {} }, "steps": steps }),
    );
    assert_eq!(shown["triggers"], Value::Null, "{shown}");
    let hook = shown["hook"].as_str().unwrap().to_owned();
    let id = shown["id"].as_str().unwrap().to_owned();
    assert_eq!(
        http(&studio, "POST", &format!("{hook}/a/b"), &[JSON], Some("{}")).status,
        202
    );
    until(60, "its run", || !runs(&studio, &signed, &id).is_empty());
    let run = &runs(&studio, &signed, &id)[0];
    assert_eq!(run["trigger"]["path"], "/a/b");
    assert!(run["trigger"].get("name").is_none(), "{run}");
    stop(running);
}
