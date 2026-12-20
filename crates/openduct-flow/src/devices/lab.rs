// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A lab for the tests of devices: a NATS server on this machine with a registry and a robot arm on it, and the
//! effects of a run that reach it through a `nats` credential.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use serde_json::json;

use super::Reach;
use crate::agent::Pending;
use crate::apps::Credential;
use crate::run::Effects;

/// The effects of a run of the kind `reach` says, with a `nats` credential for the fake server.
pub(crate) struct Lab {
    pub(crate) reach: Reach,
    pub(crate) port: u16,
}

impl Effects for Lab {
    fn http<'a>(&'a self, _: crate::run::HttpRequest) -> Pending<'a> {
        Box::pin(async { Err("no web here".to_owned()) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no writes here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        let url = format!("nats://127.0.0.1:{}", self.port);
        match name {
            "lab-nats" => Ok(Credential {
                kind: "nats".to_owned(),
                fields: [("url", url.as_str()), ("tenant", "lab")]
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.to_owned()))
                    .collect(),
            }),
            "token" => Ok(Credential {
                kind: "bearer".to_owned(),
                fields: Default::default(),
            }),
            _ => Err(format!("no credential {name} here")),
        }
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path} here")) })
    }
    fn devices(&self) -> Reach {
        self.reach
    }
}

/// The registry and one arm: `get_pose` only reads, `move_to` and `home` change it (home has no labels). arm-9 answers
/// and is not described; arm-slow is described as arm-1 is, and never answers a call.
pub(crate) fn lab() -> openduct_connect::FakeNats {
    let arm = json!({
        "device_id": "arm-1",
        "capabilities": { "functions": [
            { "name": "get_pose", "labels": { "direction": "read" } },
            { "name": "move_to", "labels": { "direction": "write", "safety": "critical" } },
            { "name": "home" },
        ] },
    });
    let server = futures_free_start();
    let listed = arm.clone();
    server.answer("device-connect.lab.discovery", move |ask| {
        let result = match ask["method"].as_str() {
            Some("discovery/getDevice") if ask["params"]["device_id"] == "arm-1" => {
                json!({ "device": listed })
            }
            Some("discovery/getDevice") if ask["params"]["device_id"] == "arm-slow" => {
                let mut slow = listed.clone();
                slow["device_id"] = json!("arm-slow");
                json!({ "device": slow })
            }
            Some("discovery/getDevice") => json!({ "device": null }),
            _ => json!({ "devices": [listed, { "device_id": "cam-1" }], "next_offset": null }),
        };
        Some(json!({ "jsonrpc": "2.0", "id": ask["id"], "result": result }))
    });
    for device in ["arm-1", "arm-9"] {
        server.answer(&format!("device-connect.lab.{device}.cmd"), move |ask| {
            Some(json!({ "jsonrpc": "2.0", "id": ask["id"], "result": { "did": ask["method"], "with": ask["params"] } }))
        });
    }
    server.answer("device-connect.lab.arm-slow.cmd", |_| None);
    server
}

fn futures_free_start() -> openduct_connect::FakeNats {
    tokio::task::block_in_place(|| {
        tokio::runtime::Handle::current().block_on(openduct_connect::FakeNats::start(None))
    })
}
