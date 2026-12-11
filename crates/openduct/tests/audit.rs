// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The audit log, end to end: `openduct start`, two workspaces, three people and an API token. Every change is
//! written down with who made it - a person or a token - and how it was answered; a try or a read is not; a secret
//! is never in an entry; a workspace's admins read their own entries and nobody else's; an editor reads none; the
//! installation's sign-ins are its admin's to read; and the entries are still there after a restart.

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
use studio::{call, owner, start, stop, until};

const SECRET: &str = "sk-live-do-not-write-this-down";

fn in_ws(signed: &[String], workspace: &str) -> Vec<String> {
    let mut out = signed.to_vec();
    out.push(format!("x-openduct-workspace: {workspace}"));
    out
}

fn sign_in(studio: &str, email: &str, password: &str, workspace: &str) -> Vec<String> {
    let signed_in = studio::http(
        studio,
        "POST",
        "/api/sign-in",
        &[studio::JSON],
        Some(&json!({ "email": email, "password": password }).to_string()),
    );
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    vec![
        format!("cookie: {}", signed_in.cookie()),
        format!("x-openduct-csrf: {}", signed_in.body["csrf"].as_str().unwrap()),
        studio::JSON.to_owned(),
        format!("x-openduct-workspace: {workspace}"),
    ]
}

/// A workspace's entries, oldest first, as `action` and the entry.
fn entries(studio: &str, signed: &[String], query: &str) -> Vec<Value> {
    let listed = call(studio, signed, "GET", &format!("/api/audit{query}"), None);
    assert_eq!(listed.status, 200, "{}", listed.body);
    let mut all = listed.body["entries"].as_array().unwrap().clone();
    all.reverse();
    all
}

fn actions(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|e| e["action"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
#[allow(clippy::too_many_lines)]
fn every_change_is_written_down_with_who_made_it_and_read_only_by_its_workspace_s_admins() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let session = call(&studio, &ada, "GET", "/api/session", None);
    let first = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workspaces",
        Some(r#"{"name": "Second"}"#),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let second = made.body["id"].as_str().unwrap().to_owned();
    let (one, two) = (in_ws(&ada, &first), in_ws(&ada, &second));

    // In the first workspace: a credential with a secret, a workflow made, saved, turned on, and a try of it.
    let credential = json!({
        "name": "shop", "kind": "bearer", "fields": { "token": SECRET }
    });
    let added = call(
        &studio,
        &one,
        "POST",
        "/api/credentials",
        Some(&credential.to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let definition = json!({ "definition": {
        "name": "Orders", "trigger": { "webhook": { "token": "" } },
        "steps": [{ "name": "total", "set": { "total": "value.qty * value.price" } }]
    }});
    let workflow = call(
        &studio,
        &one,
        "POST",
        "/api/workflows",
        Some(&definition.to_string()),
    );
    assert_eq!(workflow.status, 201, "{}", workflow.body);
    let id = workflow.body["id"].as_str().unwrap().to_owned();
    let saved = call(
        &studio,
        &one,
        "PUT",
        &format!("/api/workflows/{id}"),
        Some(&definition.to_string()),
    );
    assert_eq!(saved.status, 200, "{}", saved.body);
    let on = call(
        &studio,
        &one,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let tried = json!({ "definition": definition["definition"], "input": { "qty": 2, "price": 3 } });
    let test = call(
        &studio,
        &one,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(&tried.to_string()),
    );
    assert_eq!(test.status, 200, "{}", test.body);
    // Reading changes nothing; nor does saying what a push would change (`openduct workflow diff`).
    assert_eq!(call(&studio, &one, "GET", "/api/workflows", None).status, 200);
    let diff = json!({
        "workflows": [{ "file": "orders.yaml", "definition": definition["definition"], "on": false }],
        "dry_run": true
    });
    let shown = call(&studio, &one, "POST", "/api/cicd/push", Some(&diff.to_string()));
    assert_eq!(shown.status, 200, "{}", shown.body);

    // A member added as an editor, and an API token made and used.
    let grace = json!({
        "email": "grace@example.com", "name": "Grace", "password": "another horse battery", "role": "editor"
    });
    let member = call(
        &studio,
        &one,
        "POST",
        &format!("/api/workspaces/{first}/members"),
        Some(&grace.to_string()),
    );
    assert_eq!(member.status, 201, "{}", member.body);
    let token = call(
        &studio,
        &one,
        "POST",
        "/api/tokens",
        Some(r#"{"name": "CI deploy", "role": "editor"}"#),
    );
    assert_eq!(token.status, 201, "{}", token.body);
    let token = token.body["token"].as_str().unwrap().to_owned();
    let by_token = studio::http(
        &studio,
        "POST",
        &format!("/api/workflows/{id}/active"),
        &[&format!("authorization: Bearer {token}"), studio::JSON],
        Some(r#"{"active": false}"#),
    );
    assert_eq!(by_token.status, 200, "{}", by_token.body);

    // A change that is refused is written down too: the editor may not add a member.
    let graces = sign_in(&studio, "grace@example.com", "another horse battery", &first);
    let refused = call(
        &studio,
        &graces,
        "POST",
        &format!("/api/workspaces/{first}/members"),
        Some(
            r#"{"email": "mallory@example.com", "name": "M", "password": "a third horse battery", "role": "admin"}"#,
        ),
    );
    assert_eq!(refused.status, 403, "{}", refused.body);

    // In the second workspace, one change of its own.
    let other = json!({ "definition": { "name": "Invoices", "trigger": "manual", "steps": [] } });
    assert_eq!(
        call(&studio, &two, "POST", "/api/workflows", Some(&other.to_string())).status,
        201
    );

    // A sign-in that is refused.
    let wrong = studio::http(
        &studio,
        "POST",
        "/api/sign-in",
        &[studio::JSON],
        Some(r#"{"email": "ada@example.com", "password": "not the password at all"}"#),
    );
    assert_eq!(wrong.status, 401);

    // The first workspace's entries: each change, in order, and nothing that was only a try or a read.
    let mut log = Vec::new();
    until(20, "the first workspace's entries", || {
        log = entries(&studio, &one, "");
        log.len() >= 9
    });
    // Making the second workspace was a change made from the first: it is the first entry there.
    assert_eq!(log[0]["action"], "workspace.added");
    assert_eq!(log[0]["target"]["name"], "Second");
    log.remove(0);
    assert_eq!(
        actions(&log),
        [
            "credential.added",
            "workflow.added",
            "workflow.saved",
            "workflow.turned-on",
            "member.added",
            "api-token.made",
            "workflow.turned-off",
            "member.added",
        ],
        "{log:#?}"
    );
    // Who: a person by their address; a token by its name and its maker.
    assert_eq!(log[0]["by"]["kind"], "person");
    assert_eq!(log[0]["by"]["email"], "ada@example.com");
    assert_eq!(
        log[0]["target"],
        json!({ "kind": "credential", "id": null, "name": "shop" })
    );
    assert_eq!(log[2]["target"]["id"], id);
    assert_eq!(log[2]["target"]["name"], "Orders");
    // A request that names a workflow only by its id is written down with the workflow's name.
    assert_eq!(log[3]["action"], "workflow.turned-on");
    assert_eq!(log[3]["target"]["name"], "Orders");
    assert_eq!(log[6]["by"]["kind"], "token");
    assert_eq!(log[6]["by"]["name"], "CI deploy");
    assert_eq!(log[6]["by"]["made_by"], "ada@example.com");
    assert!(log[6]["by"].get("token").is_none() && !log[6].to_string().contains(&token));
    // How each was answered: done, or refused.
    assert_eq!(log[0]["done"], true);
    assert_eq!(log[7]["done"], false);
    assert_eq!(log[7]["answered"], 403);
    assert_eq!(log[7]["by"]["email"], "grace@example.com");
    assert_eq!(log[7]["said"]["email"], "mallory@example.com");
    // Each has when, from where, and a place to read on from.
    for entry in &log {
        assert!(entry["at"].as_u64().unwrap() > 1_700_000_000_000, "{entry}");
        assert_eq!(entry["address"], "127.0.0.1");
        assert_eq!(entry["workspace"], first.as_str());
        assert!(entry["place"].is_number() && entry["id"].is_string());
    }
    // Never a secret: not the credential's, not a password.
    let everything = log.iter().map(Value::to_string).collect::<String>();
    assert!(
        !everything.contains(SECRET),
        "a credential's secret is in the log"
    );
    assert!(!everything.contains("horse battery"), "a password is in the log");

    // Words narrow it; a place reads further back; a limit holds.
    assert_eq!(
        actions(&entries(&studio, &one, "?q=turned")),
        ["workflow.turned-on", "workflow.turned-off"]
    );
    assert_eq!(
        actions(&entries(&studio, &one, "?q=grace%40example.com+added")),
        ["member.added", "member.added"]
    );
    assert_eq!(
        actions(&entries(&studio, &one, "?limit=2")),
        ["workflow.turned-off", "member.added"]
    );
    let place = log[2]["place"].as_i64().unwrap();
    assert_eq!(
        actions(&entries(&studio, &one, &format!("?before={place}"))),
        ["workspace.added", "credential.added", "workflow.added"]
    );

    // The second workspace reads its own entry and none of the first's; the first none of the second's.
    let theirs = entries(&studio, &two, "");
    assert_eq!(actions(&theirs), ["workflow.added"]);
    assert_eq!(theirs[0]["target"]["name"], "Invoices");
    assert!(!everything.contains("Invoices"));

    // An editor reads none; nobody signed out reads any; a token of an editor's role reads none.
    assert_eq!(call(&studio, &graces, "GET", "/api/audit", None).status, 403);
    assert_eq!(studio::http(&studio, "GET", "/api/audit", &[], None).status, 401);
    let with_token = studio::http(
        &studio,
        "GET",
        "/api/audit",
        &[&format!("authorization: Bearer {token}")],
        None,
    );
    assert_eq!(with_token.status, 403, "{}", with_token.body);
    // An admin of one workspace asking for another's is asking for one that is not theirs.
    let graces_in_second = in_ws(&graces[..3], &second);
    assert_ne!(
        call(&studio, &graces_in_second, "GET", "/api/audit", None).status,
        200
    );

    // The installation's: its setup and sign-ins, the refused one among them - its admin's to read, not an
    // editor's.
    let installation = entries(&studio, &one, "?scope=installation");
    let signing: Vec<String> = actions(&installation);
    assert_eq!(signing.first().map(String::as_str), Some("installation.set-up"));
    assert!(signing.contains(&"account.signed-in".to_owned()), "{signing:?}");
    let refused = installation
        .iter()
        .find(|e| e["action"] == "account.sign-in-refused")
        .unwrap_or_else(|| panic!("no refused sign-in among {signing:?}"));
    assert_eq!(refused["by"]["email"], "ada@example.com");
    assert_eq!(refused["answered"], 401);
    assert!(
        !installation
            .iter()
            .map(Value::to_string)
            .collect::<String>()
            .contains("not the password")
    );
    assert_eq!(
        call(&studio, &graces, "GET", "/api/audit?scope=installation", None).status,
        403
    );

    // No request changes or removes an entry.
    for method in ["POST", "PUT", "DELETE"] {
        let answer = call(&studio, &one, method, "/api/audit", Some("{}"));
        assert!(
            answer.status == 404 || answer.status == 405,
            "{method}: {}",
            answer.status
        );
    }

    // Still there after a restart: the log is on the broker's disk.
    stop(running);
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = sign_in(&studio, "ada@example.com", "correct horse battery", &first);
    let after = entries(&studio, &ada, "");
    assert_eq!(actions(&after)[1..9], actions(&log)[..]);
    stop(running);
}

/// The rest of a workspace's life: things changed and removed, a member's role, a token revoked, a table made - and
/// many changes at the same moment, none lost. Each entry's answer is the answer the request got.
#[test]
#[allow(clippy::too_many_lines)]
fn changes_and_removals_are_each_written_once_with_the_answer_they_got_and_none_is_lost() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let session = call(&studio, &ada, "GET", "/api/session", None);
    let workspace = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();

    // What was asked, in order, with the answer each got.
    let mut asked: Vec<(&str, u16)> = Vec::new();
    let mut ask = |action: &'static str, method: &str, path: &str, body: Option<Value>| {
        let answer = call(
            &studio,
            &ada,
            method,
            path,
            body.map(|b| b.to_string()).as_deref(),
        );
        asked.push((action, answer.status));
        answer
    };
    let secret = json!({ "name": "shop", "kind": "bearer", "fields": { "token": SECRET } });
    ask(
        "credential.added",
        "POST",
        "/api/credentials",
        Some(secret.clone()),
    );
    ask("credential.changed", "PUT", "/api/credentials/shop", Some(secret));
    ask("credential.removed", "DELETE", "/api/credentials/shop", None);
    let definition = json!({ "definition": { "name": "Orders", "trigger": "manual", "steps": [] } });
    let made = ask("workflow.added", "POST", "/api/workflows", Some(definition));
    let id = made.body["id"].as_str().unwrap().to_owned();
    ask(
        "workflow.removed",
        "DELETE",
        &format!("/api/workflows/{id}"),
        None,
    );
    let grace = json!({
        "email": "grace@example.com", "name": "Grace", "password": "another horse battery", "role": "editor"
    });
    let member = ask(
        "member.added",
        "POST",
        &format!("/api/workspaces/{workspace}/members"),
        Some(grace),
    );
    let grace_id = member.body["user"].as_str().unwrap().to_owned();
    let members = format!("/api/workspaces/{workspace}/members/{grace_id}");
    ask(
        "member.changed",
        "PUT",
        &members,
        Some(json!({ "role": "viewer" })),
    );
    ask("member.removed", "DELETE", &members, None);
    let token = ask(
        "api-token.made",
        "POST",
        "/api/tokens",
        Some(json!({ "name": "CI", "role": "editor" })),
    );
    let token_id = token.body["id"].as_str().unwrap_or_default().to_owned();
    ask(
        "api-token.revoked",
        "DELETE",
        &format!("/api/tokens/{token_id}"),
        None,
    );
    ask(
        "table.added",
        "POST",
        "/api/tables",
        Some(json!({ "name": "leads", "csv": "Email,Score\nada@example.com,12\n" })),
    );
    // Something that is not there: asked for, refused, and written down as refused.
    ask(
        "workflow.removed",
        "DELETE",
        "/api/workflows/no-such-workflow",
        None,
    );

    let mut log = Vec::new();
    until(20, "every change's entry", || {
        log = entries(&studio, &ada, "?limit=500");
        log.len() >= asked.len()
    });
    let written: Vec<(String, u16)> = log
        .iter()
        .map(|e| {
            (
                e["action"].as_str().unwrap().to_owned(),
                u16::try_from(e["answered"].as_u64().unwrap()).unwrap(),
            )
        })
        .collect();
    let wanted: Vec<(String, u16)> = asked.iter().map(|(a, s)| ((*a).to_owned(), *s)).collect();
    assert_eq!(written, wanted, "{log:#?}");
    // Done is said of an answer in the 200s, and of no other.
    for entry in &log {
        let answered = entry["answered"].as_u64().unwrap();
        assert_eq!(entry["done"], json!((200..300).contains(&answered)), "{entry}");
    }
    let last = log.last().unwrap();
    assert_eq!(
        (last["done"].as_bool(), last["answered"].as_u64()),
        (Some(false), Some(404))
    );
    // A workflow that is gone is still named in the entry of its removal: its name was read before.
    let removed = log
        .iter()
        .find(|e| e["action"] == "workflow.removed" && e["done"] == true)
        .unwrap();
    assert_eq!(
        removed["target"],
        json!({ "kind": "workflow", "id": id, "name": "Orders" })
    );
    // A member's role is in the entry; a secret changed twice is in neither.
    let role = log.iter().find(|e| e["action"] == "member.changed").unwrap();
    assert_eq!(role["said"], json!({ "role": "viewer" }));
    assert_eq!(role["target"]["id"], grace_id.as_str());
    let everything = log.iter().map(Value::to_string).collect::<String>();
    assert!(!everything.contains(SECRET) && !everything.contains("horse battery"));
    assert!(
        !everything.contains("ada@example.com,12"),
        "a table's rows are in the log"
    );

    // Twenty changes at the same moment: twenty entries, none lost and none twice.
    let made = call(
        &studio,
        &ada,
        "POST",
        "/api/workflows",
        Some(r#"{"definition": {"name": "Busy", "trigger": "manual", "steps": []}}"#),
    );
    let busy = made.body["id"].as_str().unwrap().to_owned();
    let before = entries(&studio, &ada, "?limit=500").len();
    std::thread::scope(|scope| {
        for n in 0..20 {
            let (studio, ada, busy) = (&studio, &ada, &busy);
            scope.spawn(move || {
                let body = json!({ "active": n % 2 == 0 }).to_string();
                let answer = call(
                    studio,
                    ada,
                    "POST",
                    &format!("/api/workflows/{busy}/active"),
                    Some(&body),
                );
                assert_eq!(answer.status, 200, "{}", answer.body);
            });
        }
    });
    let mut after = Vec::new();
    until(20, "the twenty entries", || {
        after = entries(&studio, &ada, "?limit=500");
        after.len() >= before + 20
    });
    let turned: Vec<&Value> = after
        .iter()
        .skip(before)
        .filter(|e| e["target"]["id"] == busy.as_str())
        .collect();
    assert_eq!(turned.len(), 20);
    assert_eq!(
        turned
            .iter()
            .filter(|e| e["action"] == "workflow.turned-on")
            .count(),
        10
    );
    assert_eq!(
        turned
            .iter()
            .filter(|e| e["action"] == "workflow.turned-off")
            .count(),
        10
    );
    let ids: std::collections::BTreeSet<&str> = after.iter().map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), after.len(), "an entry was written twice");
    let places: Vec<i64> = after.iter().map(|e| e["place"].as_i64().unwrap()).collect();
    assert!(places.windows(2).all(|w| w[0] < w[1]), "{places:?}");
    stop(running);
}
