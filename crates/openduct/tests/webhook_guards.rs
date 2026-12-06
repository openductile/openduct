// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Webhook guards in `openduct start`: a webhook that takes calls only from the addresses it lists (a forwarded
//! address believed only from a proxy the installation names), and a caller who keeps failing to sign in shut out for
//! a cool-off - that caller alone, its count cleared by a sign-in that works, nothing of it in a run's record.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::time::Duration;

use serde_json::{Value, json};
use studio::{JSON, call, http, owner, start, start_with, stop, until};

/// A workflow started by a webhook with these settings, turned on: its id and its webhook's address.
fn made(studio: &str, signed: &[String], name: &str, webhook: Value) -> (String, String) {
    let definition = json!({ "name": name, "trigger": { "webhook": webhook },
                             "steps": [{ "name": "seen", "set": { "id": "value.id" } }] });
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
    (id, made.body["hook"].as_str().unwrap().to_owned())
}

fn runs(studio: &str, signed: &[String], id: &str) -> Vec<Value> {
    let answer = call(studio, signed, "GET", &format!("/api/workflows/{id}/runs"), None);
    answer.body["runs"].as_array().cloned().unwrap_or_default()
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim())
    })
}

#[test]
fn a_webhook_takes_calls_from_its_addresses_and_shuts_out_a_caller_who_keeps_failing() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--webhook-sign-in-failures",
            "3",
            "--webhook-cool-off-secs",
            "2",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);

    // Calls only from listed addresses: the test's own (127.0.0.1) is not one, and a forwarded header is not
    // believed - no proxy is named.
    let (_, elsewhere) = made(
        &studio,
        &signed,
        "Partners only",
        json!({ "allow_from": ["198.51.100.0/24", "2001:db8::/32"] }),
    );
    let answer = http(&studio, "POST", &elsewhere, &[JSON], Some(r#"{"id": 1}"#));
    assert_eq!(answer.status, 403, "{}", answer.body);
    let spoofed = http(
        &studio,
        "POST",
        &elsewhere,
        &[JSON, "x-forwarded-for: 198.51.100.7"],
        Some("{}"),
    );
    assert_eq!(spoofed.status, 403, "{}", spoofed.body);
    let (here_id, here) = made(
        &studio,
        &signed,
        "From here",
        json!({ "allow_from": "127.0.0.1, ::1" }),
    );
    assert_eq!(
        http(&studio, "POST", &here, &[JSON], Some(r#"{"id": 2}"#)).status,
        202
    );

    // Three wrong tokens shut this address out: 429, not checked, a right token too, until the cool-off is over.
    let (id, hook) = made(&studio, &signed, "Signed", json!({ "token": "made-up-token" }));
    let send = |token: &str| {
        http(
            &studio,
            "POST",
            &format!("{hook}?token={token}"),
            &[JSON],
            Some(r#"{"id": 3}"#),
        )
    };
    for _ in 0..3 {
        assert_eq!(send("wrong").status, 401);
    }
    let shut = send("made-up-token");
    assert_eq!(shut.status, 429, "{}", shut.body);
    let wait: u64 = header(&shut.headers, "retry-after").unwrap().parse().unwrap();
    assert!((1..=2).contains(&wait), "{}", shut.headers);
    assert_eq!(send("wrong").status, 429);
    // What the trigger's window shows: this node's refusals, and who is shut out now.
    let seen = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/hook"),
        None,
    );
    assert_eq!(seen.status, 200, "{}", seen.body);
    assert_eq!(
        (seen.body["sign_in"].clone(), seen.body["cooling_off"].clone()),
        (json!(3), json!(2))
    );
    assert_eq!(seen.body["shut_out"][0]["address"], "127.0.0.1", "{}", seen.body);
    let elsewhere_id = &made_id(&studio, &signed, "Partners only");
    let refused = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{elsewhere_id}/hook"),
        None,
    );
    assert_eq!(refused.body["not_allowed"], 2, "{}", refused.body);

    std::thread::sleep(Duration::from_millis(2_200));
    assert_eq!(send("made-up-token").status, 202, "the cool-off is over");
    // The right token cleared the count: two wrong ones, a right one, two wrong ones - never shut out.
    for token in [
        "wrong",
        "wrong",
        "made-up-token",
        "wrong",
        "wrong",
        "made-up-token",
    ] {
        let status = send(token).status;
        assert_eq!(status, if token == "wrong" { 401 } else { 202 }, "{token}");
    }
    // Nothing of the refused calls in a run's record: one run for each call let in.
    until(30, "the runs let in", || {
        runs(&studio, &signed, &id).len() == 3 && runs(&studio, &signed, &here_id).len() == 1
    });
    let all = runs(&studio, &signed, &id);
    assert!(!Value::Array(all).to_string().contains("wrong"));
    stop(running);
}

/// A workflow's id, by its name.
fn made_id(studio: &str, signed: &[String], name: &str) -> String {
    let all = call(studio, signed, "GET", "/api/workflows", None);
    all.body["workflows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["name"] == name)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn behind_a_named_proxy_the_forwarded_address_is_the_caller_s() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--trusted-proxy",
            "127.0.0.1",
            "--webhook-sign-in-failures",
            "2",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (_, hook) = made(
        &studio,
        &signed,
        "Partner",
        json!({ "allow_from": ["198.51.100.7"] }),
    );
    let from = |forwarded: &str| http(&studio, "POST", &hook, &[JSON, forwarded], Some("{}")).status;
    // The right-most address the proxy (here, the test itself) did not add: what the caller wrote is to its left.
    assert_eq!(from("x-forwarded-for: 203.0.113.9, 198.51.100.7"), 202);
    assert_eq!(from("x-forwarded-for: 198.51.100.7, 203.0.113.9"), 403);
    assert_eq!(from("forwarded: for=198.51.100.7;proto=https"), 202);
    assert_eq!(
        http(&studio, "POST", &hook, &[JSON], Some("{}")).status,
        403,
        "the proxy's own address"
    );

    // Behind one proxy, each caller counted by its own address: one shut out, the other not.
    let (_, signed_hook) = made(&studio, &signed, "Signed", json!({ "token": "made-up-token" }));
    let send = |address: &str, token: &str| {
        http(
            &studio,
            "POST",
            &format!("{signed_hook}?token={token}"),
            &[JSON, &format!("x-forwarded-for: {address}")],
            Some("{}"),
        )
        .status
    };
    assert_eq!(send("203.0.113.9", "wrong"), 401);
    assert_eq!(send("203.0.113.9", "wrong"), 401);
    assert_eq!(send("203.0.113.9", "made-up-token"), 429);
    assert_eq!(send("2001:db8::7", "made-up-token"), 202);
    stop(running);
}

#[test]
fn a_list_that_is_not_addresses_is_refused_when_saved() {
    let data = tempfile::tempdir().unwrap();
    let running = start(data.path());
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let definition = json!({ "name": "Wrong", "trigger": { "webhook": { "allow_from": ["203.0.113.7/33"] } }, "steps": [] });
    let made = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 422, "{}", made.body);
    assert!(
        made.body
            .to_string()
            .contains("/33 is longer than an IPv4 address"),
        "{}",
        made.body
    );
    stop(running);
}
