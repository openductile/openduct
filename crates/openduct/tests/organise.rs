// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Folders and tags, end to end: `openduct start`, an owner and a viewer. Folders are made in folders, renamed,
//! moved and deleted (what they held going up); workflows are moved between them and tagged, credentials tagged; the
//! list of workflows is narrowed by folder, tag and words; the limits and a viewer's change are refused, saying why;
//! and moving or tagging a workflow saves no version of it.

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

fn post(studio: &str, signed: &[String], path: &str, body: &Value) -> studio::Answer {
    call(studio, signed, "POST", path, Some(&body.to_string()))
}

fn put(studio: &str, signed: &[String], path: &str, body: &Value) -> studio::Answer {
    call(studio, signed, "PUT", path, Some(&body.to_string()))
}

fn names(list: &studio::Answer) -> Vec<String> {
    let mut out: Vec<String> = list.body["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["name"].as_str().unwrap().to_owned())
        .collect();
    out.sort();
    out
}

fn workflow(studio: &str, signed: &[String], name: &str) -> String {
    let made = post(
        studio,
        signed,
        "/api/workflows",
        &json!({ "definition": { "name": name, "trigger": "manual", "steps": [{ "name": "a", "set": { "x": 1 } }] } }),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    made.body["id"].as_str().unwrap().to_owned()
}

#[test]
#[allow(clippy::too_many_lines)]
fn workflows_are_kept_in_folders_and_found_by_their_tags() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);

    // Clients / Acme, and Internal.
    let clients = post(&studio, &ada, "/api/folders", &json!({ "name": "Clients" }));
    assert_eq!(clients.status, 201, "{}", clients.body);
    let clients = clients.body["id"].as_str().unwrap().to_owned();
    let acme = post(
        &studio,
        &ada,
        "/api/folders",
        &json!({ "name": " Acme ", "parent": clients }),
    );
    assert_eq!(acme.status, 201, "{}", acme.body);
    assert_eq!(acme.body["path"], "Clients / Acme");
    assert_eq!(acme.body["depth"], 2);
    let acme = acme.body["id"].as_str().unwrap().to_owned();
    let internal = post(&studio, &ada, "/api/folders", &json!({ "name": "Internal" }));
    let internal = internal.body["id"].as_str().unwrap().to_owned();

    // Refused, saying why.
    for (body, why) in [
        (json!({ "name": "clients" }), "already"),
        (json!({ "name": "a/b" }), "without /"),
        (json!({ "name": "x", "parent": "nowhere" }), "no such folder"),
    ] {
        let refused = post(&studio, &ada, "/api/folders", &body);
        assert_eq!(refused.status, 422, "{}", refused.body);
        assert!(refused.body.to_string().contains(why), "{}", refused.body);
    }
    let into_itself = put(
        &studio,
        &ada,
        &format!("/api/folders/{clients}"),
        &json!({ "parent": acme }),
    );
    assert_eq!(into_itself.status, 422);
    assert!(
        into_itself.body["error"]
            .as_str()
            .unwrap()
            .contains("into itself")
    );
    // Five deep at most.
    let mut parent = acme.clone();
    for n in 3..=5 {
        let made = post(
            &studio,
            &ada,
            "/api/folders",
            &json!({ "name": format!("Level {n}"), "parent": parent }),
        );
        assert_eq!(made.status, 201, "{}", made.body);
        parent = made.body["id"].as_str().unwrap().to_owned();
    }
    let too_deep = post(
        &studio,
        &ada,
        "/api/folders",
        &json!({ "name": "Level 6", "parent": parent }),
    );
    assert_eq!(too_deep.status, 422);
    assert!(
        too_deep.body["error"]
            .as_str()
            .unwrap()
            .contains("at most 5 deep")
    );

    // Workflows moved into folders and tagged; a credential tagged.
    let invoices = workflow(&studio, &ada, "Daily invoices");
    let report = workflow(&studio, &ada, "Weekly report");
    let _loose = workflow(&studio, &ada, "Loose one");
    let moved = put(
        &studio,
        &ada,
        &format!("/api/workflows/{invoices}/folder"),
        &json!({ "folder": acme }),
    );
    assert_eq!(moved.status, 200, "{}", moved.body);
    assert_eq!(
        put(
            &studio,
            &ada,
            &format!("/api/workflows/{report}/folder"),
            &json!({ "folder": internal })
        )
        .status,
        200
    );
    let tagged = put(
        &studio,
        &ada,
        &format!("/api/workflows/{invoices}/tags"),
        &json!({ "tags": ["Billing", "EU"] }),
    );
    assert_eq!(tagged.body["tags"], json!(["Billing", "EU"]), "{}", tagged.body);
    // A tag the workspace has keeps its spelling.
    let tagged = put(
        &studio,
        &ada,
        &format!("/api/workflows/{report}/tags"),
        &json!({ "tags": ["billing"] }),
    );
    assert_eq!(tagged.body["tags"], json!(["Billing"]));
    let key = json!({ "name": "stripe-live", "kind": "bearer", "fields": { "token": "sk_test_made_up" } });
    assert_eq!(post(&studio, &ada, "/api/credentials", &key).status, 201);
    let tagged = put(
        &studio,
        &ada,
        "/api/credentials/stripe-live/tags",
        &json!({ "tags": ["Billing"] }),
    );
    assert_eq!(tagged.status, 200, "{}", tagged.body);
    let creds = call(&studio, &ada, "GET", "/api/credentials", None);
    assert_eq!(creds.body["credentials"][0]["tags"], json!(["Billing"]));
    assert_eq!(
        put(
            &studio,
            &ada,
            "/api/credentials/nope/tags",
            &json!({ "tags": [] })
        )
        .status,
        404
    );
    let bad = put(
        &studio,
        &ada,
        &format!("/api/workflows/{report}/tags"),
        &json!({ "tags": ["a+b"] }),
    );
    assert_eq!(bad.status, 422);

    // Moving and tagging saved no version.
    let got = call(&studio, &ada, "GET", &format!("/api/workflows/{invoices}"), None);
    assert_eq!(got.body["version"], 1);

    // The list, narrowed.
    let all = call(&studio, &ada, "GET", "/api/workflows", None);
    assert_eq!(names(&all).len(), 3);
    let entry = all.body["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["id"] == invoices.as_str())
        .unwrap()
        .clone();
    assert_eq!(entry["folder"], acme.as_str());
    assert_eq!(entry["folder_path"], "Clients / Acme");
    assert_eq!(entry["tags"], json!(["Billing", "EU"]));
    let list = |query: &str| {
        names(&call(
            &studio,
            &ada,
            "GET",
            &format!("/api/workflows?{query}"),
            None,
        ))
    };
    assert_eq!(list(&format!("folder={acme}")), ["Daily invoices"]);
    assert!(list(&format!("folder={clients}")).is_empty(), "not deep");
    assert_eq!(list(&format!("folder={clients}&deep=true")), ["Daily invoices"]);
    assert_eq!(list("folder=top"), ["Loose one"]);
    assert_eq!(list("tag=billing"), ["Daily invoices", "Weekly report"]);
    assert_eq!(list("tag=billing&tag=eu"), ["Daily invoices"]);
    assert_eq!(list("q=weekly"), ["Weekly report"]);

    // Folders and tags as listed.
    let folders = call(&studio, &ada, "GET", "/api/folders", None);
    assert_eq!(folders.status, 200);
    let paths: Vec<&str> = folders.body["folders"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(paths[0], "Clients");
    assert!(paths.contains(&"Clients / Acme / Level 3"));
    assert_eq!(
        folders.body["tags"],
        json!([
            { "tag": "Billing", "workflows": 2, "credentials": 1 },
            { "tag": "EU", "workflows": 1, "credentials": 0 }
        ])
    );
    assert_eq!(folders.body["limits"]["depth"], 5);

    // A tag renamed everywhere, another taken off everywhere.
    let renamed = put(&studio, &ada, "/api/tags/Billing", &json!({ "name": "Finance" }));
    assert_eq!(renamed.body["changed"], 3, "{}", renamed.body);
    assert_eq!(list("tag=finance"), ["Daily invoices", "Weekly report"]);
    assert_eq!(
        call(&studio, &ada, "DELETE", "/api/tags/EU", Some("{}")).body["changed"],
        1
    );
    assert_eq!(
        call(&studio, &ada, "DELETE", "/api/tags/EU", Some("{}")).status,
        404
    );

    // Renamed and moved; then Acme deleted: its workflow and its folder go up to Clients.
    let renamed = put(
        &studio,
        &ada,
        &format!("/api/folders/{internal}"),
        &json!({ "name": "Our own", "parent": clients }),
    );
    assert_eq!(renamed.body["path"], "Clients / Our own", "{}", renamed.body);
    let gone = call(
        &studio,
        &ada,
        "DELETE",
        &format!("/api/folders/{acme}"),
        Some("{}"),
    );
    assert_eq!(gone.status, 200, "{}", gone.body);
    assert_eq!(gone.body["moved_up"], json!({ "folders": 1, "workflows": 1 }));
    assert_eq!(list(&format!("folder={clients}")), ["Daily invoices"]);
    let folders = call(&studio, &ada, "GET", "/api/folders", None);
    assert!(
        folders.body["folders"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "Clients / Level 3")
    );

    // A viewer sees them and changes nothing.
    let first = call(&studio, &ada, "GET", "/api/session", None).body["workspaces"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let viewer = json!({ "email": "vera@example.com", "name": "Vera", "password": "a viewer's long password", "role": "viewer" });
    assert_eq!(
        post(
            &studio,
            &ada,
            &format!("/api/workspaces/{first}/members"),
            &viewer
        )
        .status,
        201
    );
    let signed_in = studio::http(
        &studio,
        "POST",
        "/api/sign-in",
        &[studio::JSON],
        Some(r#"{"email": "vera@example.com", "password": "a viewer's long password"}"#),
    );
    let vera = vec![
        format!("cookie: {}", signed_in.cookie()),
        format!("x-openduct-csrf: {}", signed_in.body["csrf"].as_str().unwrap()),
        studio::JSON.to_owned(),
    ];
    let seen = call(&studio, &vera, "GET", "/api/folders", None);
    assert_eq!(seen.status, 200);
    assert_eq!(seen.body["change"], false);
    assert_eq!(
        post(&studio, &vera, "/api/folders", &json!({ "name": "Mine" })).status,
        403
    );
    assert_eq!(
        put(
            &studio,
            &vera,
            &format!("/api/workflows/{report}/tags"),
            &json!({ "tags": [] })
        )
        .status,
        403
    );
    stop(running);
}

#[test]
fn notes_and_groups_are_kept_with_a_workflow_and_change_none_of_its_runs() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let plain = json!({ "name": "Sizes", "format": 2, "trigger": "manual", "steps": [
        { "name": "total", "set": { "amount": "{{ value.qty * value.price }}" } },
        { "name": "check", "if": { "when": "{{ steps.total.amount > 100 }}",
            "then": [ { "name": "big", "set": { "size": "big" } } ], "else": [ { "name": "small", "set": { "size": "small" } } ] } }
    ] });
    let mut noted = plain.clone();
    noted["name"] = json!("Sizes with notes");
    noted["notes"] = json!([{ "text": "Totals in euros.", "step": "total" }, { "text": "Checked by Ana.", "colour": "green" }]);
    noted["groups"] = json!([{ "name": "Size it", "steps": ["check", "big", "small"], "colour": "blue" }]);
    let a = post(&studio, &ada, "/api/workflows", &json!({ "definition": plain }));
    let b = post(&studio, &ada, "/api/workflows", &json!({ "definition": noted }));
    assert_eq!(b.status, 201, "{}", b.body);
    assert_eq!(
        b.body["definition"]["notes"][0]["text"], "Totals in euros.",
        "kept as written"
    );
    let ran = |id: &str| {
        let test = post(
            &studio,
            &ada,
            &format!("/api/workflows/{id}/test"),
            &json!({ "input": { "qty": 3, "price": 50 } }),
        );
        assert_eq!(test.status, 200, "{}", test.body);
        let steps: Vec<Value> = test.body["run"]["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| json!({ "name": s["name"], "result": s["result"], "error": s["error"] }))
            .collect();
        (test.body["run"]["status"].clone(), steps)
    };
    assert_eq!(
        ran(a.body["id"].as_str().unwrap()),
        ran(b.body["id"].as_str().unwrap())
    );
    // A group of a step that is not there, or a note too long, is refused, saying why.
    let mut wrong = plain.clone();
    wrong["groups"] = json!([{ "name": "x", "steps": ["nowhere"] }]);
    let refused = post(&studio, &ada, "/api/workflows", &json!({ "definition": wrong }));
    assert_eq!(refused.status, 422);
    assert!(
        refused.body["error"]
            .as_str()
            .unwrap()
            .contains("\"nowhere\" is not a step"),
        "{}",
        refused.body
    );
    let mut long = plain.clone();
    long["notes"] = json!([{ "text": "x".repeat(2001) }]);
    assert_eq!(
        post(&studio, &ada, "/api/workflows", &json!({ "definition": long })).status,
        422
    );
    stop(running);
}
