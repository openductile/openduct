// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an installation allows its workflows, given as `openduct start` starts: how many scripts run at once (the
//! rest wait, none refused), how much memory each may take, and how often a schedule may run - refused when saved,
//! pushed or turned on, accepted at the floor.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(feature = "studio")]

mod studio;

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start_with, stop};

const PORTS: [&str; 4] = ["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"];

fn args<'a>(more: &[&'a str]) -> Vec<&'a str> {
    PORTS.iter().copied().chain(more.iter().copied()).collect()
}

/// The owner (made by [`owner`] before a restart) signed in again.
fn sign_in_owner(studio: &str) -> Vec<String> {
    let signed = http(
        studio,
        "POST",
        "/api/sign-in",
        &[JSON],
        Some(r#"{"email": "ada@example.com", "password": "correct horse battery"}"#),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    vec![
        format!("cookie: {}", signed.cookie()),
        format!("x-openduct-csrf: {}", signed.body["csrf"].as_str().unwrap()),
        JSON.to_owned(),
    ]
}

fn save(studio: &str, signed: &[String], definition: &Value) -> studio::Answer {
    call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    )
}

/// The [start, end] times each of `count` test runs' script gave, run all at once.
fn spans_of_test_runs(studio: &str, signed: &[String], id: &str, count: usize) -> Vec<(i64, i64)> {
    let threads: Vec<_> = (0..count)
        .map(|_| {
            let (studio, signed, id) = (studio.to_owned(), signed.to_vec(), id.to_owned());
            std::thread::spawn(move || {
                let tested = call(
                    &studio,
                    &signed,
                    "POST",
                    &format!("/api/workflows/{id}/test"),
                    Some(r#"{"input": {}}"#),
                );
                assert_eq!(tested.status, 200, "{}", tested.body);
                let step = &tested.body["run"]["steps"][0];
                assert_eq!(step["error"], Value::Null, "{}", tested.body);
                let span = step["result"].as_array().cloned().unwrap_or_else(|| {
                    step["result"]["result"]
                        .as_array()
                        .cloned()
                        .unwrap_or_else(|| panic!("{}", tested.body))
                });
                (span[0].as_i64().unwrap(), span[1].as_i64().unwrap())
            })
        })
        .collect();
    threads.into_iter().map(|t| t.join().unwrap()).collect()
}

fn most_at_once(spans: &[(i64, i64)]) -> usize {
    spans
        .iter()
        .map(|(start, _)| spans.iter().filter(|(s, e)| s <= start && start < e).count())
        .max()
        .unwrap_or(0)
}

#[cfg(unix)]
#[test]
fn scripts_beyond_the_number_at_once_wait_their_turn_and_all_finish() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(data.path(), &args(&["--scripts-at-once", "1"]), &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let made = save(
        &studio,
        &signed,
        &json!({
            "name": "busy", "trigger": "manual",
            "steps": [{
                "name": "busy",
                "javascript": {
                    "code": "const start = Date.now(); while (Date.now() - start < 500) {} return [start, Date.now()];",
                    "timeout": "2s",
                },
            }],
        }),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    // Four runs at once, each with 2 s of its own: the last waits about 1.5 s for its turn, and is not stopped.
    let spans = spans_of_test_runs(&studio, &signed, &id, 4);
    assert_eq!(spans.len(), 4, "every one finished");
    assert_eq!(most_at_once(&spans), 1, "one at a time: {spans:?}");
    stop(running);
}

#[cfg(target_os = "linux")]
#[test]
fn a_script_is_held_to_the_memory_the_installation_gives() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(data.path(), &args(&["--script-memory-mib", "512"]), &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let made = save(
        &studio,
        &signed,
        &json!({
            "name": "big", "trigger": "manual",
            "steps": [{
                "name": "big",
                "python": { "code": "x = 'a' * (700 * 1024 ** 2)\nresult = len(x)", "timeout": "20s" },
            }],
        }),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap();
    let tested = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/test"),
        Some(r#"{"input": {}}"#),
    );
    assert!(
        tested.body.to_string().contains("more memory than a script may"),
        "{}",
        tested.body
    );
    stop(running);
}

fn schedule(name: &str, settings: &Value) -> Value {
    json!({
        "name": name, "trigger": { "schedule": settings },
        "steps": [{ "name": "n", "set": { "n": "1" } }],
    })
}

#[cfg(unix)]
#[test]
fn a_schedule_under_the_floor_is_refused_when_saved_pushed_or_turned_on_and_one_at_it_is_not() {
    let data = tempfile::tempdir().unwrap();
    // Saved before there was a floor: every minute.
    let running = start_with(data.path(), &PORTS, &[]);
    let signed = owner(&running.studio);
    let before = save(
        &running.studio,
        &signed,
        &schedule("older", &json!({ "every": "1m" })),
    );
    assert_eq!(before.status, 201, "{}", before.body);
    let older = before.body["id"].as_str().unwrap().to_owned();
    stop(running);

    let running = start_with(data.path(), &args(&["--fastest-schedule-secs", "300"]), &[]);
    let studio = running.studio.clone();
    let signed = sign_in_owner(&studio);
    let refused = save(&studio, &signed, &schedule("fast", &json!({ "every": "1m" })));
    assert_eq!(refused.status, 422, "{}", refused.body);
    assert_eq!(
        refused.body["error"],
        "trigger: this studio runs a schedule at most once every 5m, and this one runs as often as every 1m: \
         choose a slower one"
    );
    let cron = save(
        &studio,
        &signed,
        &schedule("cron", &json!({ "cron": "*/2 * * * *" })),
    );
    assert_eq!(cron.status, 422, "{}", cron.body);
    let feed = save(
        &studio,
        &signed,
        &json!({
            "name": "feed", "trigger": { "feed": { "url": "https://example.com/feed.xml", "every": "1m" } },
            "steps": [{ "name": "n", "set": { "n": "1" } }],
        }),
    );
    assert_eq!(feed.status, 422, "{}", feed.body);
    assert!(
        feed.body["error"]
            .as_str()
            .unwrap()
            .contains("looks for new items"),
        "{}",
        feed.body
    );

    // At the floor: kept, changed, turned on.
    let at = save(
        &studio,
        &signed,
        &schedule("at the floor", &json!({ "every": "5m" })),
    );
    assert_eq!(at.status, 201, "{}", at.body);
    let id = at.body["id"].as_str().unwrap().to_owned();
    let faster = call(
        &studio,
        &signed,
        "PUT",
        &format!("/api/workflows/{id}"),
        Some(&json!({ "definition": schedule("at the floor", &json!({ "every": "30s" })) }).to_string()),
    );
    assert_eq!(faster.status, 422, "a change under it: {}", faster.body);
    let on = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);

    // One saved before the floor stays, and is not turned on under it.
    let turned = call(
        &studio,
        &signed,
        "POST",
        &format!("/api/workflows/{older}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(turned.status, 422, "{}", turned.body);

    // A push says which file, and changes nothing.
    let pushed = call(
        &studio,
        &signed,
        "POST",
        "/api/cicd/push",
        Some(
            &json!({ "workflows": [
                { "file": "hourly.yaml", "definition": schedule("hourly", &json!({ "every": "1h" })) },
                { "file": "fast.yaml", "definition": schedule("pushed fast", &json!({ "every": "10s" })) },
            ] })
            .to_string(),
        ),
    );
    assert_eq!(pushed.status, 422, "{}", pushed.body);
    assert_eq!(pushed.body["problems"][0]["file"], "fast.yaml", "{}", pushed.body);
    let names: Vec<String> = call(&studio, &signed, "GET", "/api/workflows", None).body["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(
        !names.contains(&"hourly".to_owned()),
        "nothing was pushed: {names:?}"
    );
    stop(running);
}
