// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Devices on Device Connect, as an agent's `device_connect` tools ([`crate::agent::kits`]), the `device_connect`
//! step ([`step`]) and the `device_connect` trigger ([`trigger`]) reach them: through the workspace's `nats` credential, on the run's terms. A real run makes every
//! call it may make; a preview reads the registry and calls only the functions labelled as only reading, showing the
//! others; a test run reaches nothing.
//!
//! What a call came to is told to the step's tries ([`crate::delivery`]): a call the device may have carried out is
//! not sent again by a retry, unless the function only reads.

use std::time::Duration;

use openduct_connect::device_connect::{CallEnd, Devices, Reach as Server};
use serde_json::{Map, Value as Json, json};

use crate::apps::Credential;
use crate::delivery::{Delivery, Sent};

#[cfg(test)]
pub(crate) mod lab;
pub mod step; // the device_connect step
pub mod trigger; // the device_connect trigger
pub use step::DeviceStep;
pub use trigger::{DeviceEvents, listen};

/// How a run reaches devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// A test run: nothing is reached; each call says what it would do.
    Shown,
    /// A preview: the registry is read and the functions labelled as only reading are called; the others are shown.
    Reads { private_network: bool },
    /// A real run; `private_network` lets it reach a NATS server on this machine's own network.
    Live { private_network: bool },
}

impl Reach {
    /// A real run's, unless its effects reach nothing outside (a restore test's copy, say).
    #[must_use]
    pub fn of(open: bool, private_network: bool) -> Self {
        if open {
            Self::Live { private_network }
        } else {
            Self::Shown
        }
    }

    /// The same, for a preview: what changes a device is shown, not done.
    #[must_use]
    pub fn read_only(self) -> Self {
        match self {
            Self::Live { private_network } | Self::Reads { private_network } => {
                Self::Reads { private_network }
            }
            Self::Shown => Self::Shown,
        }
    }

    /// Whether a call that is not labelled as only reading is made, not shown.
    pub(crate) fn changes(self) -> bool {
        matches!(self, Self::Live { .. })
    }

    /// The NATS server, connected and signed in to; `None` in a test run, which reaches nothing.
    pub(crate) async fn connect(
        self,
        credential: &Credential,
        timeout: Duration,
    ) -> Result<Option<Devices>, String> {
        let private_network = match self {
            Self::Shown => return Ok(None),
            Self::Reads { private_network } | Self::Live { private_network } => private_network,
        };
        Devices::connect(&server(credential, timeout, private_network)?)
            .await
            .map(Some)
    }
}

/// Whether `name` can be a device's id or a function's name: no dots, spaces or wildcards, as NATS subjects need.
pub(crate) fn fits(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name
            .chars()
            .any(|c| c == '.' || c == '*' || c == '>' || c.is_whitespace() || c.is_control())
}

/// A device's functions, as the registry describes them.
pub(crate) fn functions(device: &Json) -> impl Iterator<Item = &Json> {
    device
        .pointer("/capabilities/functions")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
}

/// Whether the driver labels a function as only reading: `direction: read`, and not `safety: critical`.
pub(crate) fn only_reads(function: &Json) -> bool {
    let label = |k: &str| {
        function
            .get("labels")
            .and_then(|l| l.get(k))
            .and_then(Json::as_str)
    };
    label("direction") == Some("read") && label("safety") != Some("critical")
}

pub(crate) fn no_such_function(device: &Json, id: &str, function: &str) -> String {
    let names: Vec<&str> = functions(device)
        .filter_map(|f| f.get("name").and_then(Json::as_str))
        .take(30)
        .collect();
    format!(
        "{id} has no function {function} (its functions: {})",
        names.join(", ")
    )
}

/// Whether `function` on `device` only reads, as the registry describes it: `None` when the registry does not
/// describe the device (or there is none), so nothing is known of it; an error when it describes the device without
/// that function.
pub(crate) async fn reads(devices: &Devices, device: &str, function: &str) -> Result<Option<bool>, String> {
    let Some(record) = devices.describe(device).await? else {
        return Ok(None);
    };
    functions(&record)
        .find(|f| f.get("name").and_then(Json::as_str) == Some(function))
        .map(|f| Some(only_reads(f)))
        .ok_or_else(|| no_such_function(&record, device, function))
}

/// Call `function` on `device`: its result, or why not - told to the step's tries, so a call that may have been
/// carried out is not sent again unless it only `reads`.
pub(crate) async fn call(
    devices: &Devices,
    device: &str,
    function: &str,
    params: Map<String, Json>,
    reads: bool,
) -> Result<Json, String> {
    devices.call(device, function, params).await.map_err(|failed| {
        let delivery = match failed.ended {
            CallEnd::NotSent => Some(Delivery::NotSent),
            CallEnd::MayHaveActed => Some(Delivery::MayHaveArrived(None)),
            // Refused before it acted: nothing to watch for.
            CallEnd::Refused => None,
        };
        if let Some(delivery) = delivery {
            crate::delivery::note(Sent {
                delivery,
                repeatable: reads,
            });
        }
        failed.said
    })
}

/// A device as a model or the builder is told of it: the registry's description, cut to what it needs; `named`: the
/// functions an agent may call beyond those that only read.
pub(crate) fn summary(device: &Json, named: &[String]) -> Json {
    let functions: Vec<Json> = functions(device)
        .filter_map(|f| {
            let name = f.get("name").and_then(Json::as_str)?;
            let reads = only_reads(f);
            Some(json!({
                "name": name,
                "description": f.get("description").and_then(Json::as_str).unwrap_or_default(),
                "parameters": f.get("parameters").cloned().unwrap_or_else(|| json!({})),
                "only_reads": reads,
                "may_call": reads || named.iter().any(|n| n == name),
            }))
        })
        .collect();
    let events: Vec<&str> = device
        .pointer("/capabilities/events")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|e| e.get("name").and_then(Json::as_str))
        .collect();
    json!({
        "device_id": device.get("device_id"),
        "device_type": device.pointer("/identity/device_type"),
        "location": device.pointer("/status/location"),
        "online": device.pointer("/status/online"),
        "description": device.pointer("/capabilities/description"),
        "functions": functions,
        "events": events,
    })
}

/// The devices the registry knows on the `nats` credential `name`, described for the builder's choice of device,
/// function and event; none on a node that reaches no devices.
pub async fn registry(effects: &dyn crate::run::Effects, name: &str) -> Result<Vec<Json>, String> {
    let credential = effects.credential(name)?;
    if credential.kind != "nats" {
        return Err(format!(
            "{name} is a {} credential: devices on Device Connect are reached with a nats credential",
            credential.kind
        ));
    }
    let Some(devices) = effects
        .devices()
        .connect(&credential, Duration::from_secs(10))
        .await?
    else {
        return Ok(Vec::new());
    };
    Ok(devices.list().await?.iter().map(|d| summary(d, &[])).collect())
}

/// The NATS server a `nats` credential names, and how to sign in to it.
fn server(c: &Credential, timeout: Duration, private_network: bool) -> Result<Server, String> {
    if c.kind != "nats" {
        return Err(format!(
            "the credential is a {} one: devices on Device Connect are reached with a nats credential",
            c.kind
        ));
    }
    let field = |n: &str| {
        c.fields
            .get(n)
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    Ok(Server {
        url: field("url").ok_or("the nats credential has no url (nats://host:4222)")?,
        tenant: field("tenant").unwrap_or_else(|| "default".to_owned()),
        token: field("token"),
        username: field("username"),
        password: field("password"),
        creds: field("creds"),
        nkey_seed: field("nkey_seed"),
        ca: field("ca"),
        timeout,
        private_network,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn a_preview_reads_and_a_test_run_reaches_nothing() {
        let live = Reach::of(true, false);
        assert!(live.changes());
        assert_eq!(
            live.read_only(),
            Reach::Reads {
                private_network: false
            }
        );
        assert!(!live.read_only().changes());
        assert_eq!(Reach::of(false, true), Reach::Shown);
        assert_eq!(Reach::Shown.read_only(), Reach::Shown);
    }

    #[test]
    fn a_nats_credential_names_the_server() {
        let c = |kind: &str, fields: &[(&str, &str)]| Credential {
            kind: kind.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect::<BTreeMap<_, _>>(),
        };
        let s = server(
            &c("nats", &[("url", "nats://lab:4222"), ("token", " t ")]),
            Duration::from_secs(3),
            true,
        )
        .unwrap();
        assert_eq!(
            (s.url.as_str(), s.tenant.as_str(), s.token.as_deref()),
            ("nats://lab:4222", "default", Some("t"))
        );
        assert!(s.private_network && s.password.is_none());
        let wrong = server(&c("bearer", &[("token", "t")]), Duration::from_secs(3), false).unwrap_err();
        assert!(wrong.contains("a nats credential"), "{wrong}");
        let none = server(&c("nats", &[("url", " ")]), Duration::from_secs(3), false).unwrap_err();
        assert!(none.contains("has no url"), "{none}");
    }
}
