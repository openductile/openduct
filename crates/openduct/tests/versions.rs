// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Named versions, compared and restored, end to end: a workflow saved three times, its first version named; two
//! versions compared step by step and setting by setting; the first restored as a fourth, its name in the history;
//! a name used twice, a version that is not there and a token too small refused.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use serde_json::{Value, json};
use studio::{call, owner, start, stop};

fn send(studio: &str, signed: &[String], method: &str, path: &str, body: &Value) -> studio::Answer {
    call(studio, signed, method, path, Some(&body.to_string()))
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_version_is_named_compared_and_restored() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);

    let first = json!({ "name": "Orders", "trigger": "manual", "steps": [
        { "name": "Check", "if": { "when": "value.total > 100",
            "then": [ { "name": "Big", "set": { "size": "big" } } ],
            "else": [ { "name": "Small", "set": { "size": "small" } } ] } },
        { "name": "Done", "set": { "done": true } }
    ] });
    let made = send(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        &json!({ "definition": first }),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let mut second = first.clone();
    second["steps"][0]["if"]["then"][0]["set"]["size"] = json!("large");
    second["timeout"] = json!("5m");
    assert_eq!(
        send(
            &studio,
            &ada,
            "PUT",
            &format!("/api/workflows/{id}"),
            &json!({ "definition": second })
        )
        .status,
        200
    );
    let mut third = second.clone();
    third["steps"].as_array_mut().unwrap().remove(1);
    third["steps"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "name": "Tell", "set": { "told": true } }));
    let saved = send(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workflows/{id}"),
        &json!({ "definition": third }),
    );
    assert_eq!(saved.body["version"], 3);

    // v1 named.
    let named = send(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workflows/{id}/versions/1/name"),
        &json!({ "name": "Before the big change", "note": "as it ran in May" }),
    );
    assert_eq!(named.status, 200, "{}", named.body);
    let twice = send(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workflows/{id}/versions/2/name"),
        &json!({ "name": "before the BIG change" }),
    );
    assert_eq!(twice.status, 409, "{}", twice.body);
    assert_eq!(
        send(
            &studio,
            &ada,
            "PUT",
            &format!("/api/workflows/{id}/versions/9/name"),
            &json!({ "name": "x" })
        )
        .status,
        404
    );

    // v1 and v3 side by side.
    let compared = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workflows/{id}/compare?from=1&to=3"),
        None,
    );
    assert_eq!(compared.status, 200, "{}", compared.body);
    assert_eq!(compared.body["from"]["name"], "Before the big change");
    let c = &compared.body["compared"];
    assert_eq!(
        c["settings"],
        json!([{ "field": "timeout", "before": null, "after": "5m" }])
    );
    let steps = c["steps"].as_array().unwrap();
    let find = |name: &str| steps.iter().find(|s| s["step"] == name).unwrap().clone();
    assert_eq!(find("Big")["change"], "changed");
    assert_eq!(find("Big")["place"], "Check › then");
    assert_eq!(
        find("Big")["fields"],
        json!([{ "field": "set.size", "before": "big", "after": "large" }])
    );
    assert_eq!(find("Done")["change"], "removed");
    assert_eq!(find("Tell")["change"], "added");
    assert_eq!(c["same"], false);
    // By default: the newest beside the one before it.
    let latest = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workflows/{id}/compare"),
        None,
    );
    assert_eq!(latest.body["from"]["number"], 2);
    assert_eq!(latest.body["to"]["number"], 3);
    assert_eq!(
        call(
            &studio,
            &ada,
            "GET",
            &format!("/api/workflows/{id}/compare?from=0"),
            None
        )
        .status,
        404
    );

    // v1 restored as v4: the versions in between kept, the history saying where it came from.
    let restored = send(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/versions/1/restore"),
        &json!({}),
    );
    assert_eq!(restored.status, 200, "{}", restored.body);
    assert_eq!(restored.body["version"], 4);
    let now = call(&studio, &ada, "GET", &format!("/api/workflows/{id}"), None);
    assert_eq!(now.body["definition"], first);
    let versions = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workflows/{id}/versions"),
        None,
    );
    let list = versions.body["versions"].as_array().unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(
        list[0]["source"]["detail"], "to v1 (Before the big change)",
        "{}",
        list[0]
    );
    assert_eq!(list[3]["name"], "Before the big change");
    assert_eq!(list[3]["note"], "as it ran in May");
    let again = send(
        &studio,
        &ada,
        "POST",
        &format!("/api/workflows/{id}/versions/4/restore"),
        &json!({}),
    );
    assert_eq!(again.body["unchanged"], true);
    assert!(
        call(
            &studio,
            &ada,
            "GET",
            &format!("/api/workflows/{id}/compare?from=1&to=4"),
            None
        )
        .body["compared"]["same"]
            .as_bool()
            .unwrap()
    );

    // A name taken off.
    let off = send(
        &studio,
        &ada,
        "PUT",
        &format!("/api/workflows/{id}/versions/1/name"),
        &json!({ "name": "" }),
    );
    assert_eq!(off.body["name"], Value::Null);
    let versions = call(
        &studio,
        &ada,
        "GET",
        &format!("/api/workflows/{id}/versions"),
        None,
    );
    assert_eq!(versions.body["versions"][3]["name"], Value::Null);

    // A viewer's token compares and does not restore.
    let token = send(
        &studio,
        &ada,
        "POST",
        "/api/tokens",
        &json!({ "name": "look", "role": "viewer" }),
    );
    assert_eq!(token.status, 201, "{}", token.body);
    let bearer = vec![
        format!("authorization: Bearer {}", token.body["token"].as_str().unwrap()),
        studio::JSON.to_owned(),
    ];
    assert_eq!(
        call(
            &studio,
            &bearer,
            "GET",
            &format!("/api/workflows/{id}/compare"),
            None
        )
        .status,
        200
    );
    assert_eq!(
        send(
            &studio,
            &bearer,
            "POST",
            &format!("/api/workflows/{id}/versions/2/restore"),
            &json!({})
        )
        .status,
        403
    );
    stop(running);
}
