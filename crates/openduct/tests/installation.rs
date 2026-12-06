// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The installation's own API, end to end: `openduct start` with an installation token.
//!
//! Runs held: a flood of webhook deliveries is kept - none lost - and every one runs once runs are released; a chat's
//! messages run in the order they came; a webhook whose caller waits for its answer is answered at once; a
//! schedule's times are skipped and written down saying why; a folder's poll waits and catches up; a run going
//! finishes; and the hold outlives a restart. Usage by day and workspace equals the history, AI tokens and bytes
//! included, and survives a restart. Activity tells runs going and what is kept. Nobody without the installation's
//! token or its admin's role gets in, and every change is in the installation's audit log.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use studio::{Answer, JSON, OPENDUCT, Running, call, http, owner, start_with, stop, until};

const TOKEN: &str = "an-installation-token-for-the-tests-0123456789";

/// `openduct start` with the installation's token (kept in `secrets`), and `more` arguments.
fn start_held(data: &std::path::Path, secrets: &std::path::Path, more: &[&str]) -> Running {
    let file = secrets.join("installation-token");
    std::fs::write(&file, format!("{TOKEN}\n")).unwrap();
    let file = file.display().to_string();
    let mut args = vec![
        "--listen",
        "127.0.0.1:0",
        "--studio-listen",
        "127.0.0.1:0",
        "--installation-token-file",
        &file,
    ];
    args.extend_from_slice(more);
    start_with(data, &args, &[])
}

/// A request of the installation's API with its token.
fn inst(studio: &str, method: &str, path: &str, body: Option<&str>) -> Answer {
    let bearer = format!("authorization: Bearer {TOKEN}");
    http(studio, method, path, &[JSON, &bearer], body)
}

/// Runs held, or released, with the token: the hold as answered.
fn hold(studio: &str, on: bool, reason: &str) -> Value {
    let answered = inst(
        studio,
        "POST",
        "/api/installation/hold",
        Some(&json!({ "held": on, "reason": reason }).to_string()),
    );
    assert_eq!(answered.status, 200, "{}", answered.body);
    assert_eq!(answered.body["held"], on);
    answered.body
}

fn activity(studio: &str) -> Value {
    let got = inst(studio, "GET", "/api/installation/activity", None);
    assert_eq!(got.status, 200, "{}", got.body);
    got.body
}

fn usage(studio: &str, query: &str) -> Value {
    let got = inst(studio, "GET", &format!("/api/installation/usage{query}"), None);
    assert_eq!(got.status, 200, "{}", got.body);
    got.body
}

/// A workflow made and turned on: its id.
fn make(studio: &str, signed: &[String], definition: &Value) -> String {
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
    id
}

fn hook_of(studio: &str, signed: &[String], id: &str) -> String {
    let got = call(studio, signed, "GET", &format!("/api/workflows/{id}"), None);
    got.body["hook"].as_str().unwrap().to_owned()
}

/// The newest runs the studio shows (at most 50).
fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

/// Every record of a workflow's history, read from the broker: one per run as it ended (a run that waited, once).
fn history(running: &Running, id: &str) -> Vec<Value> {
    let read = Command::new(OPENDUCT)
        .args([
            "read",
            &format!("__openduct.flow.{id}.runs"),
            "--bootstrap",
            &running.broker,
        ])
        .output()
        .unwrap();
    assert!(read.status.success(), "{}", String::from_utf8_lossy(&read.stderr));
    String::from_utf8_lossy(&read.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}

/// How many runs ended each way, as a history says.
fn by_status(runs: &[Value]) -> BTreeMap<String, u64> {
    let mut out = BTreeMap::new();
    for run in runs {
        *out.entry(run["status"].as_str().unwrap().to_owned()).or_default() += 1;
    }
    out
}

/// What usage says of one workspace, today.
fn today_of(usage: &Value, workspace: &str) -> Value {
    let days: Vec<&Value> = usage["days"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["workspace"]["id"] == workspace)
        .collect();
    assert_eq!(days.len(), 1, "one day, today: {usage}");
    days[0].clone()
}

#[test]
#[allow(clippy::too_many_lines)]
fn nobody_without_the_token_or_the_installation_s_admin_role_uses_the_installation_s_api() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let running = start_held(data.path(), secrets.path(), &[]);
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let session = call(&studio, &ada, "GET", "/api/session", None);
    let first = session.body["workspaces"][0]["id"].as_str().unwrap().to_owned();

    for path in [
        "/api/installation/usage",
        "/api/installation/activity",
        "/api/installation/hold",
    ] {
        assert_eq!(
            http(&studio, "GET", path, &[], None).status,
            401,
            "{path} with nothing"
        );
        let wrong = http(
            &studio,
            "GET",
            path,
            &["authorization: Bearer not-the-installation-token-at-all"],
            None,
        );
        assert_eq!(wrong.status, 401, "{path} with a wrong token: {}", wrong.body);
        assert_eq!(
            inst(&studio, "GET", path, None).status,
            200,
            "{path} with the token"
        );
        assert_eq!(
            call(&studio, &ada, "GET", path, None).status,
            200,
            "{path}: the installation's admin"
        );
    }
    let refused = http(
        &studio,
        "POST",
        "/api/installation/hold",
        &[JSON],
        Some(r#"{"held": true}"#),
    );
    assert_eq!(refused.status, 401, "{}", refused.body);
    // A workspace's API token is not the installation's.
    let token = call(
        &studio,
        &ada,
        "POST",
        "/api/tokens",
        Some(r#"{"name": "CI deploy", "role": "admin"}"#),
    );
    assert_eq!(token.status, 201, "{}", token.body);
    let api_token = format!("authorization: Bearer {}", token.body["token"].as_str().unwrap());
    let by_api_token = http(&studio, "GET", "/api/installation/usage", &[&api_token], None);
    assert_eq!(by_api_token.status, 401, "{}", by_api_token.body);
    // A change from the admin's session needs the session's token, as every change does.
    let no_csrf: Vec<String> = ada
        .iter()
        .filter(|h| !h.starts_with("x-openduct-csrf"))
        .cloned()
        .collect();
    let unsigned = call(
        &studio,
        &no_csrf,
        "POST",
        "/api/installation/hold",
        Some(r#"{"held": true}"#),
    );
    assert_eq!(unsigned.status, 403, "{}", unsigned.body);
    assert_eq!(
        inst(
            &studio,
            "POST",
            "/api/installation/hold",
            Some(r#"{"reason": "no word"}"#)
        )
        .status,
        422
    );
    let long = json!({ "held": true, "reason": "x".repeat(201) }).to_string();
    assert_eq!(
        inst(&studio, "POST", "/api/installation/hold", Some(&long)).status,
        422
    );

    // A member who is not the installation's admin reads whether runs are held, and nothing else.
    let grace = json!({ "email": "grace@example.com", "name": "Grace", "password": "another horse battery", "role": "admin" });
    let added = call(
        &studio,
        &ada,
        "POST",
        &format!("/api/workspaces/{first}/members"),
        Some(&grace.to_string()),
    );
    assert_eq!(added.status, 201, "{}", added.body);
    let signed_in = http(
        &studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(r#"{"email": "grace@example.com", "password": "another horse battery"}"#),
    );
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    let graces = vec![
        format!("cookie: {}", signed_in.cookie()),
        format!("x-openduct-csrf: {}", signed_in.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ];
    assert_eq!(
        call(&studio, &graces, "GET", "/api/installation/usage", None).status,
        403
    );
    assert_eq!(
        call(&studio, &graces, "GET", "/api/installation/activity", None).status,
        403
    );
    let held_by_grace = call(
        &studio,
        &graces,
        "POST",
        "/api/installation/hold",
        Some(r#"{"held": true}"#),
    );
    assert_eq!(held_by_grace.status, 403, "{}", held_by_grace.body);

    // Held by the token and by the admin, released: each in the installation's audit log, with who.
    let held = hold(&studio, true, "Upgrade to 0.3");
    assert!(
        held["words"].as_str().unwrap().contains("Upgrade to 0.3"),
        "{held}"
    );
    assert_eq!(held["by"], "installation token");
    let seen = call(&studio, &graces, "GET", "/api/installation/hold", None);
    assert_eq!(seen.status, 200, "{}", seen.body);
    assert_eq!(seen.body["held"], true);
    assert!(
        seen.body.get("by").is_none(),
        "who held runs is not a member's to read: {}",
        seen.body
    );
    let again = hold(&studio, true, "");
    assert_eq!(again["since"], held["since"], "held again: nothing changes");
    let released = call(
        &studio,
        &ada,
        "POST",
        "/api/installation/hold",
        Some(r#"{"held": false}"#),
    );
    assert_eq!(released.status, 200, "{}", released.body);
    assert_eq!(released.body["by"], "ada@example.com");
    let audit = call(&studio, &ada, "GET", "/api/audit?scope=installation", None);
    assert_eq!(audit.status, 200, "{}", audit.body);
    let entries: Vec<(String, String)> = audit.body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"].as_str().unwrap().starts_with("installation."))
        .map(|e| {
            (
                e["action"].as_str().unwrap().to_owned(),
                e["by"]["kind"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    for wanted in [
        ("installation.held", "installation-token"),
        ("installation.released", "person"),
    ] {
        assert!(
            entries.contains(&(wanted.0.to_owned(), wanted.1.to_owned())),
            "{wanted:?} in {entries:?}"
        );
    }
    assert!(
        !audit.body.to_string().contains(TOKEN),
        "the token is never in the log"
    );
    // Wrong tokens, again and again: the address waits.
    let mut last = 0;
    for _ in 0..12 {
        last = http(
            &studio,
            "GET",
            "/api/installation/usage",
            &["authorization: Bearer wrong-wrong-wrong-wrong-wrong-wrong"],
            None,
        )
        .status;
    }
    assert_eq!(last, 429);
    stop(running);

    // An installation started without a token takes none: its admin, signed in, still may.
    let other = tempfile::tempdir().unwrap();
    let running = studio::start(other.path());
    let studio = running.studio.clone();
    let ada = owner(&studio);
    let without = inst(&studio, "GET", "/api/installation/usage", None);
    assert_eq!(without.status, 401, "{}", without.body);
    assert!(
        without.body["error"]
            .as_str()
            .unwrap()
            .contains("--installation-token-file")
    );
    assert_eq!(
        call(&studio, &ada, "GET", "/api/installation/usage", None).status,
        200
    );
    stop(running);

    // A token too short is refused before anything starts.
    let short = secrets.path().join("short");
    std::fs::write(&short, "too-short").unwrap();
    let refused = Command::new(OPENDUCT)
        .args(["start", "--memory", "--installation-token-file"])
        .arg(&short)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("at least 32 characters"));
}

/// A chat message, in conversation `session`: its answer.
fn chat(studio: &str, address: &str, session: &str, message: &str) -> Answer {
    http(
        studio,
        "POST",
        &format!("{address}/messages"),
        &[JSON],
        Some(&json!({ "message": message, "session": session }).to_string()),
    )
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_webhook_flood_while_held_loses_none_and_all_run_after_release_and_a_chat_s_messages_in_order() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let running = start_held(data.path(), secrets.path(), &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let flood = make(
        &studio,
        &signed,
        &json!({ "name": "Flood", "trigger": { "webhook": {} }, "steps": [{ "name": "n", "set": { "n": "value.n" } }] }),
    );
    let answers = make(
        &studio,
        &signed,
        &json!({ "name": "Answers", "trigger": { "webhook": {} }, "steps": [
            { "name": "a", "set": { "n": "value.n" } },
            { "name": "back", "respond": { "body": { "got": "{{ steps.a.n }}" } } },
        ] }),
    );
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": { "name": "Desk", "trigger": { "chat": {} }, "steps": [{ "name": "echo", "set": { "said": "value.message" } }] } }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let desk = made.body["id"].as_str().unwrap().to_owned();
    let address = made.body["chat"].as_str().unwrap().to_owned();
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{desk}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    let hook = hook_of(&studio, &signed, &flood);
    let answering = hook_of(&studio, &signed, &answers);
    // Running before the hold: one delivery runs at once.
    assert_eq!(
        http(&studio, "POST", &hook, &[JSON], Some(r#"{"n": -1}"#)).status,
        202
    );
    until(30, "the first run", || runs(&studio, &signed, &flood).len() == 1);
    let before = chat(&studio, &address, "conversation-before-1", "hello");
    assert_eq!(before.status, 200, "{}", before.body);

    hold(&studio, true, "Upgrade in progress");
    // A flood, from four callers at once: every delivery taken, and said to be kept.
    const EACH: u64 = 75;
    let callers: Vec<_> = (0..4)
        .map(|c| {
            let (studio, hook) = (studio.clone(), hook.clone());
            std::thread::spawn(move || {
                for i in 0..EACH {
                    let n = c * EACH + i;
                    let sent = http(&studio, "POST", &hook, &[JSON], Some(&format!(r#"{{"n": {n}}}"#)));
                    assert_eq!(sent.status, 202, "{}", sent.body);
                    assert_eq!(sent.body["held"], true, "{}", sent.body);
                }
            })
        })
        .collect();
    for caller in callers {
        caller.join().unwrap();
    }
    // A caller that waits for its run's answer is answered at once: kept.
    let begun = Instant::now();
    let waited = http(&studio, "POST", &answering, &[JSON], Some(r#"{"n": 7}"#));
    assert_eq!(waited.status, 202, "{}", waited.body);
    assert_eq!(waited.body["held"], true);
    assert!(
        begun.elapsed() < Duration::from_secs(5),
        "it did not wait for a run"
    );
    // A chat's messages, kept and said so, in one conversation.
    for n in 1..=5 {
        let said = chat(&studio, &address, "conversation-held-1", &format!("message {n}"));
        assert_eq!(said.status, 202, "{}", said.body);
        assert_eq!(said.body["held"], true);
        assert!(
            said.body["answer"].as_str().unwrap().contains("kept"),
            "{}",
            said.body
        );
    }
    // Nothing ran while held; everything is kept.
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(runs(&studio, &signed, &flood).len(), 1, "nothing ran while held");
    assert!(runs(&studio, &signed, &answers).is_empty());
    assert_eq!(runs(&studio, &signed, &desk).len(), 1);
    let now = activity(&studio);
    assert_eq!(now["held"], true);
    assert_eq!(now["kept"], 4 * EACH + 1 + 5, "{now}");
    assert_eq!(now["runs_going"], 0);

    hold(&studio, false, "");
    // The flood, and the delivery before the hold.
    let deliveries = 4 * EACH + 1;
    until(90, "every delivery run", || {
        history(&running, &flood).len() as u64 >= deliveries
    });
    let kept = history(&running, &flood);
    assert_eq!(kept.len() as u64, deliveries, "each delivery run once");
    let ns: BTreeSet<i64> = kept.iter().map(|r| r["event"]["n"].as_i64().unwrap()).collect();
    let all: BTreeSet<i64> = (-1..i64::try_from(4 * EACH).unwrap()).collect();
    assert_eq!(ns, all, "none lost, none run twice");
    assert!(kept.iter().all(|r| r["status"] == "done"));
    until(30, "the answer's run and the chat's", || {
        runs(&studio, &signed, &answers).len() == 1 && runs(&studio, &signed, &desk).len() == 6
    });
    // The conversation's messages ran in the order they came.
    let mut chats: Vec<(i64, String)> = history(&running, &desk)
        .iter()
        .filter(|r| r["trigger"]["session"] == "conversation-held-1")
        .map(|r| {
            (
                r["at"].as_i64().unwrap(),
                r["event"]["message"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    chats.sort();
    let order: Vec<String> = chats.into_iter().map(|(_, m)| m).collect();
    assert_eq!(order, (1..=5).map(|n| format!("message {n}")).collect::<Vec<_>>());
    until(10, "nothing kept", || activity(&studio)["kept"] == 0);
    // Usage equals the history.
    let total = &usage(&studio, "")["total"]["runs"];
    assert_eq!(total["done"], 4 * EACH + 1 + 1 + 6, "{total}");
    stop(running);
}

#[test]
fn a_schedule_s_times_are_skipped_and_said_while_held_and_go_on_after() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let running = start_held(data.path(), secrets.path(), &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let tick = make(
        &studio,
        &signed,
        &json!({ "name": "Tick", "trigger": { "schedule": { "every": "1s" } }, "steps": [ { "set": { "at": "value.scheduled_at" } } ] }),
    );
    until(30, "two times run", || runs(&studio, &signed, &tick).len() >= 2);
    let held_at = now_ms();
    hold(&studio, true, "");
    std::thread::sleep(Duration::from_millis(4500));
    let released_at = now_ms();
    hold(&studio, false, "");
    until(30, "a time run after the release", || {
        runs(&studio, &signed, &tick)
            .iter()
            .any(|r| r["status"] == "done" && r["trigger"]["slot"].as_i64().unwrap() > released_at)
    });
    let kept = history(&running, &tick);
    let held: Vec<&Value> = kept.iter().filter(|r| r["status"] == "held").collect();
    assert!(held.len() >= 3, "the times while held are written down: {held:?}");
    for r in &held {
        let slot = r["trigger"]["slot"].as_i64().unwrap();
        assert!(slot >= held_at - 1000 && slot <= released_at + 1000, "{r}");
        let note = r["note"].as_str().unwrap();
        assert!(note.starts_with("Not run: runs were on hold"), "{note}");
        assert!(r["steps"].as_array().unwrap().is_empty());
    }
    // No time due while held ran - late or at all.
    for r in kept.iter().filter(|r| r["status"] == "done") {
        let slot = r["trigger"]["slot"].as_i64().unwrap();
        assert!(
            slot < held_at + 1000 || slot > released_at - 1000,
            "a time due while held ran: {r}"
        );
    }
    // Each time once: run, or skipped.
    let slots: Vec<i64> = kept
        .iter()
        .map(|r| r["trigger"]["slot"].as_i64().unwrap())
        .collect();
    assert_eq!(
        slots.len(),
        slots.iter().collect::<BTreeSet<_>>().len(),
        "a time twice: {slots:?}"
    );
    // A skipped time is no run: shown, and counted apart.
    let metrics = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{tick}/metrics"),
        None,
    );
    assert_eq!(metrics.status, 200, "{}", metrics.body);
    let measured = &metrics.body["metrics"];
    assert_eq!(measured["by_status"]["held"], held.len(), "{measured}");
    assert_eq!(measured["runs"], measured["by_status"]["done"], "{measured}");
    let counted = usage(&studio, "");
    let statuses = by_status(&history(&running, &tick));
    let total = &counted["total"]["runs"];
    assert_eq!(total["held"], statuses["held"], "{counted}");
    stop(running);
}

#[test]
fn a_poll_waits_while_held_and_catches_up_after() {
    let (data, secrets, files) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    std::fs::create_dir_all(files.path().join("in")).unwrap();
    let root = format!("inbox={}", files.path().display());
    let running = start_held(data.path(), secrets.path(), &["--files-root", &root]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let watch = make(
        &studio,
        &signed,
        &json!({
            "name": "New files",
            "trigger": { "storage": { "root": "inbox", "folder": "in", "pattern": "*.csv", "every": "10s" } },
            "steps": [{ "name": "name", "set": { "name": "value.name" } }],
        }),
    );
    // The first look notes the folder as it is; a file after it runs.
    std::thread::sleep(Duration::from_secs(12));
    std::fs::write(files.path().join("in/first.csv"), "id\n1\n").unwrap();
    until(40, "the first file run", || {
        runs(&studio, &signed, &watch).len() == 1
    });
    hold(&studio, true, "");
    std::fs::write(files.path().join("in/second.csv"), "id\n2\n").unwrap();
    // Two looks' time: none made while held, nothing run, nothing written down.
    std::thread::sleep(Duration::from_secs(22));
    assert_eq!(
        runs(&studio, &signed, &watch).len(),
        1,
        "a poll was made while held"
    );
    assert_eq!(activity(&studio)["polls_going"], 0);
    hold(&studio, false, "");
    until(40, "the file that came while held, run after", || {
        runs(&studio, &signed, &watch)
            .iter()
            .any(|r| r["event"]["name"] == "second.csv")
    });
    let kept = history(&running, &watch);
    assert_eq!(
        kept.len(),
        2,
        "a poll's times leave nothing in the history: {kept:?}"
    );
    stop(running);
}

#[test]
#[allow(clippy::too_many_lines)]
fn a_run_going_finishes_under_hold_activity_says_so_and_the_hold_outlives_a_restart() {
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let running = start_held(data.path(), secrets.path(), &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let quiet = activity(&studio);
    assert_eq!(quiet["busy"], false);
    assert!(
        quiet["last_run_began"].is_null() && quiet["last_run_ended"].is_null(),
        "{quiet}"
    );
    let slow = make(
        &studio,
        &signed,
        &json!({ "name": "Slow", "trigger": { "webhook": {} }, "steps": [{ "name": "w", "wait": "3s" }] }),
    );
    let hook = hook_of(&studio, &signed, &slow);
    assert_eq!(
        http(&studio, "POST", &hook, &[JSON], Some(r#"{"n": 1}"#)).status,
        202
    );
    until(20, "the run going", || activity(&studio)["runs_going"] == 1);
    let going = activity(&studio);
    assert_eq!(going["busy"], true);
    assert!(going["last_run_began"].is_string(), "{going}");
    hold(&studio, true, "Upgrade");
    let kept = http(&studio, "POST", &hook, &[JSON], Some(r#"{"n": 2}"#));
    assert_eq!(kept.status, 202);
    assert_eq!(kept.body["held"], true);
    // The run going finishes, held or not.
    until(20, "the run going finished", || {
        runs(&studio, &signed, &slow).len() == 1
    });
    assert_eq!(runs(&studio, &signed, &slow)[0]["status"], "done");
    until(10, "nothing going", || activity(&studio)["busy"] == false);
    let after = activity(&studio);
    assert_eq!(after["runs_going"], 0);
    assert!(after["last_run_ended"].is_string(), "{after}");
    // The finished run's place is committed within a second: then only the delivery that came while held is kept.
    until(10, "one delivery kept", || activity(&studio)["kept"] == 1);
    // A restart: still held, the delivery still kept, nothing run.
    stop(running);
    let running = start_held(data.path(), secrets.path(), &[]);
    let studio = running.studio.clone();
    let signed = sign_in_owner(&studio);
    let hold_now = inst(&studio, "GET", "/api/installation/hold", None);
    assert_eq!(hold_now.body["held"], true, "{}", hold_now.body);
    assert_eq!(hold_now.body["reason"], "Upgrade");
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!(runs(&studio, &signed, &slow).len(), 1, "nothing ran while held");
    assert_eq!(activity(&studio)["kept"], 1);
    // The studio says so on every page, in words; released, it does not.
    let notice = call(&studio, &signed, "GET", "/api/installation/hold", None);
    assert!(
        notice.body["words"]
            .as_str()
            .unwrap()
            .starts_with("Runs are on hold (Upgrade).")
    );
    hold(&studio, false, "");
    until(20, "the kept delivery run", || {
        runs(&studio, &signed, &slow).len() == 2
    });
    assert!(call(&studio, &signed, "GET", "/api/installation/hold", None).body["words"].is_null());
    stop(running);
}

/// A model's API on this machine: answers every request with "ok", 9 tokens in and 4 out.
fn model() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || answer(stream));
        }
    });
    addr
}

fn answer(stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
        if line == "\r\n" {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let whole = json!({
        "model": "m-1",
        "choices": [{ "message": { "role": "assistant", "content": "ok" }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 9, "completion_tokens": 4 },
    })
    .to_string();
    let mut out = stream;
    let _ = out.write_all(
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{whole}",
            whole.len()
        )
        .as_bytes(),
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn usage_by_day_and_workspace_equals_the_history_and_survives_a_restart() {
    let model = model();
    let (data, secrets) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let running = start_held(data.path(), secrets.path(), &["--allow-private-network"]);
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
    let in_ws = |ws: &str| {
        let mut out = ada.clone();
        out.push(format!("x-openduct-workspace: {ws}"));
        out
    };
    let (one, two) = (in_ws(&first), in_ws(&second));
    let credential = json!({
        "name": "model", "kind": "ai",
        "fields": { "base_url": format!("http://{model}/v1"), "api_key": "k-secret", "model": "m-1" },
    });
    assert_eq!(
        call(
            &studio,
            &one,
            "POST",
            "/api/credentials",
            Some(&credential.to_string())
        )
        .status,
        201
    );
    let asks = make(
        &studio,
        &one,
        &json!({ "name": "Asks", "trigger": { "webhook": {} }, "steps": [
            { "where": "value.go" },
            { "name": "ask", "ai": { "credential": "model", "prompt": "{{ value.q }}" } },
            { "name": "share", "set": { "share": "100 / value.parts" } },
        ] }),
    );
    let counts = make(
        &studio,
        &two,
        &json!({ "name": "Counts", "trigger": { "webhook": {} }, "steps": [{ "name": "n", "set": { "n": "value.n" } }] }),
    );
    let (asks_hook, counts_hook) = (hook_of(&studio, &one, &asks), hook_of(&studio, &two, &counts));
    for body in [
        r#"{"go": true, "q": "hello", "parts": 1}"#,
        r#"{"go": false}"#,
        r#"{"go": true, "q": "again", "parts": 0}"#,
    ] {
        assert_eq!(http(&studio, "POST", &asks_hook, &[JSON], Some(body)).status, 202);
    }
    for n in 0..3 {
        assert_eq!(
            http(
                &studio,
                "POST",
                &counts_hook,
                &[JSON],
                Some(&format!(r#"{{"n": {n}}}"#))
            )
            .status,
            202
        );
    }
    until(30, "six runs", || {
        runs(&studio, &one, &asks).len() == 3 && runs(&studio, &two, &counts).len() == 3
    });
    let counted = usage(&studio, "");
    // Each workspace's day equals its history: done, failed, stopped at a condition.
    let (a, b) = (today_of(&counted, &first), today_of(&counted, &second));
    assert_eq!(a["workspace"]["name"], "My workspace");
    assert_eq!(b["workspace"]["name"], "Second");
    let asks_history = by_status(&history(&running, &asks));
    assert_eq!(
        asks_history,
        BTreeMap::from([
            ("done".to_owned(), 1),
            ("failed".to_owned(), 1),
            ("skipped".to_owned(), 1)
        ])
    );
    assert_eq!(
        a["runs"],
        json!({ "done": 1, "failed": 1, "skipped": 1, "held": 0 })
    );
    assert_eq!(
        b["runs"],
        json!({ "done": 3, "failed": 0, "skipped": 0, "held": 0 })
    );
    // The AI calls of the two runs that asked, with the tokens the model said; the bytes they sent and were given.
    assert_eq!(a["ai"], json!({ "calls": 2, "tokens_in": 18, "tokens_out": 8 }));
    assert!(a["bytes"]["out"].as_u64().unwrap() > 0, "{a}");
    let received = a["bytes"]["in"].as_u64().unwrap();
    assert!(
        received > 2 * 100,
        "what started the runs and what the model answered: {a}"
    );
    assert_eq!(b["ai"]["calls"], 0);
    assert_eq!(b["bytes"]["out"], 0, "no step of it sent anything");
    assert!(b["bytes"]["in"].as_u64().unwrap() > 0);
    // Kept with each run in its history: counts only.
    let one_run = history(&running, &asks)
        .into_iter()
        .find(|r| r["status"] == "done")
        .unwrap();
    assert_eq!(one_run["usage"]["ai_tokens_in"], 9);
    // One workspace asked for; days asked for; days given wrongly.
    let only = usage(&studio, &format!("?workspace={second}"));
    assert_eq!(only["days"].as_array().unwrap().len(), 1);
    assert_eq!(only["total"]["runs"]["done"], 3);
    assert_eq!(
        usage(&studio, "?from=2020-01-01&to=2020-01-31")["days"],
        json!([])
    );
    assert_eq!(
        inst(&studio, "GET", "/api/installation/usage?from=2026-13-01", None).status,
        422
    );
    assert_eq!(
        inst(
            &studio,
            "GET",
            "/api/installation/usage?from=2026-02-02&to=2026-02-01",
            None
        )
        .status,
        422
    );
    assert_eq!(counted["kept_days"], 400);
    assert!(counted["counted_to"].is_string());

    // A restart loses nothing and counts nothing twice.
    let days_before = counted["days"].clone();
    stop(running);
    let running = start_held(data.path(), secrets.path(), &["--allow-private-network"]);
    let studio = running.studio.clone();
    let after = usage(&studio, "");
    assert_eq!(after["days"], days_before, "the same after a restart");
    let ada = sign_in_owner(&studio);
    let mut two = ada.clone();
    two.push(format!("x-openduct-workspace: {second}"));
    assert_eq!(
        http(&studio, "POST", &counts_hook, &[JSON], Some(r#"{"n": 9}"#)).status,
        202
    );
    until(30, "the run after the restart", || {
        runs(&studio, &two, &counts).len() == 4
    });
    let later = usage(&studio, &format!("?workspace={second}"));
    assert_eq!(later["total"]["runs"]["done"], 4, "{later}");
    assert_eq!(
        by_status(&history(&running, &counts)).get("done").copied(),
        Some(4)
    );
    stop(running);
}

/// The owner, signed in again (after a restart).
fn sign_in_owner(studio: &str) -> Vec<String> {
    let signed_in = http(
        studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(r#"{"email": "ada@example.com", "password": "correct horse battery"}"#),
    );
    assert_eq!(signed_in.status, 200, "{}", signed_in.body);
    vec![
        format!("cookie: {}", signed_in.cookie()),
        format!("x-openduct-csrf: {}", signed_in.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
}

fn now_ms() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}
