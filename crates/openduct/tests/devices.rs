// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Devices on Device Connect in `openduct start`: the builder's list of the registry's devices, asked through a
//! workspace's `nats` credential as a run reaches them - each device's functions, those that only read marked, and
//! the events it sends - and refused for a credential of another kind or none.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use openduct_connect::FakeNats;
use serde_json::json;
use studio::{call, owner, start_with};

#[test]
fn the_builder_lists_the_registrys_devices_through_a_nats_credential() {
    let nats = tokio::runtime::Runtime::new().unwrap();
    let server = nats.block_on(FakeNats::start(Some("lab-token-7")));
    server.answer("device-connect.lab.discovery", |ask| {
        let incubator = json!({
            "device_id": "incubator-1",
            "identity": { "device_type": "incubator" },
            "capabilities": {
                "functions": [
                    { "name": "read_temperature", "labels": { "direction": "read" } },
                    { "name": "set_temperature", "labels": { "direction": "write" } },
                ],
                "events": [{ "name": "temperature_alarm" }],
            },
        });
        Some(json!({ "jsonrpc": "2.0", "id": ask["id"], "result": { "devices": [incubator], "next_offset": null } }))
    });
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--allow-private-network",
        ],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let credential = |name: &str, kind: &str, fields: serde_json::Value| {
        let kept = call(
            &studio,
            &signed,
            "POST",
            "/api/credentials",
            Some(&json!({ "name": name, "kind": kind, "fields": fields }).to_string()),
        );
        assert_eq!(kept.status, 201, "{}", kept.body);
    };
    let url = format!("nats://127.0.0.1:{}", server.port);
    credential(
        "lab",
        "nats",
        json!({ "url": url, "tenant": "lab", "token": "lab-token-7" }),
    );
    credential("api", "bearer", json!({ "token": "t" }));
    let discover = |body: serde_json::Value| {
        call(
            &studio,
            &signed,
            "POST",
            "/api/devices/discover",
            Some(&body.to_string()),
        )
    };

    let found = discover(json!({ "credential": "lab" }));
    assert_eq!(found.status, 200, "{}", found.body);
    let device = &found.body["devices"][0];
    assert_eq!(device["device_id"], "incubator-1");
    assert_eq!(device["device_type"], "incubator");
    assert_eq!(device["functions"][0]["only_reads"], true);
    assert_eq!(device["functions"][1]["only_reads"], false);
    assert_eq!(device["events"], json!(["temperature_alarm"]));

    let other = discover(json!({ "credential": "api" }));
    assert_eq!(other.status, 422, "{}", other.body);
    assert!(
        other.body.to_string().contains("a nats credential"),
        "{}",
        other.body
    );
    assert_eq!(discover(json!({})).status, 422);
    assert_eq!(discover(json!({ "credential": "nobody" })).status, 422);
    let unsigned = call(
        &studio,
        &[studio::JSON.to_owned()],
        "POST",
        "/api/devices/discover",
        Some(r#"{"credential": "lab"}"#),
    );
    assert!(matches!(unsigned.status, 401 | 403), "{}", unsigned.status);
    drop(running);
}
