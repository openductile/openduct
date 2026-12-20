// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `device_connect`: devices on Device Connect (Arm's open protocol for devices, robots and agents), as two tools of
//! an agent. `list_devices` gives the devices it may use, with their functions and events; `call_device` calls one
//! function of one of them and gives its result.
//!
//! ```yaml
//! tools:
//!   - device_connect:
//!       credential: lab-nats       # a nats credential: the server, the tenant, how to sign in
//!       devices: [arm-*, cam-1]    # by id, or the start of their ids; none: every device
//!       functions: [move_to]       # functions it may call beyond those that only read
//!       limits: { fields: { x: { min: 0, max: 0.6 } }, rate: 2/s }
//! approve: [call_device]
//! ```
//!
//! A function the device's driver labels as only reading (`direction: read`, and not `safety: critical`) may be
//! called by the agent; any other - one that changes the device, a safety-critical one, or one with no label - only
//! when `functions` names it. A device the registry does not describe has no labels, so only the functions named are
//! called on it. `limits` keeps every call's parameters within bounds, and counts the calls. A preview calls only the
//! functions that only read, and shows the others; a test run calls nothing.

use std::time::Duration;

use openduct_connect::DeviceLimits;
use openduct_connect::device_connect::Devices;
use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::super::{Pending, Tool, ToolDef, ToolKind, ToolSpec};
use crate::apps::Credential;
use crate::devices::{Reach, fits, functions, no_such_function, only_reads, summary};
use crate::run::Effects;

/// The tool listing the devices.
pub const LIST: &str = "list_devices";
/// The tool calling a device's function.
pub const CALL: &str = "call_device";
const SETTINGS: &[&str] = &["credential", "devices", "functions", "limits", "timeout"];
const TIME: Duration = Duration::from_secs(10);
const MAX_TIME: Duration = Duration::from_secs(300);
/// The most devices or functions a list names.
const MAX_NAMES: usize = 200;
/// The most devices `list_devices` describes to the model at once.
const MAX_LISTED: usize = 100;

/// An agent's devices on Device Connect.
#[derive(Debug, Clone)]
pub struct DevicesDef {
    /// The workspace's `nats` credential: the NATS server, the tenant, and how to sign in.
    pub credential: String,
    /// The devices it may use, by id or the start of their ids (`arm-*`); none: every device.
    pub devices: Vec<String>,
    /// The functions it may call that do not only read.
    pub functions: Vec<String>,
    /// Bounds on every call's parameters, and how many calls in a while.
    pub limits: Option<DeviceLimits>,
    /// How long connecting, and each call's answer, may take.
    pub timeout: Duration,
}

/// `device_connect:` among an agent's tools, at `at`.
pub(crate) fn read(entry: &Map<String, Json>, at: &str) -> Result<ToolDef, String> {
    if let Some(k) = entry.keys().find(|k| *k != "device_connect") {
        return Err(format!(
            "{at}.{k}: the device tools have their own names ({LIST}, {CALL}) - device_connect stands alone"
        ));
    }
    let at = format!("{at}.device_connect");
    let s = entry
        .get("device_connect")
        .and_then(Json::as_object)
        .ok_or_else(|| format!("{at}: credential, devices, functions, limits, timeout"))?;
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of the device tools ({})",
            SETTINGS.join(", ")
        ));
    }
    let credential = s
        .get("credential")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("{at}.credential: the nats credential that reaches the devices"))?;
    let names = |key: &str, what: &str| -> Result<Vec<String>, String> {
        match s.get(key) {
            None | Some(Json::Null) => Ok(Vec::new()),
            Some(Json::Array(list)) if list.len() <= MAX_NAMES => list
                .iter()
                .map(|n| {
                    n.as_str()
                        .map(str::trim)
                        .filter(|n| {
                            fits(n.strip_suffix('*').unwrap_or(n)) && (key == "devices" || !n.ends_with('*'))
                        })
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{at}.{key}: {what}"))
                })
                .collect(),
            Some(_) => Err(format!("{at}.{key}: a list of at most {MAX_NAMES}: {what}")),
        }
    };
    let devices = names(
        "devices",
        "devices' ids, or the start of their ids then * (arm-*)",
    )?;
    let functions = names("functions", "the names of the functions it may call (move_to)")?;
    let limits = match s.get("limits") {
        None | Some(Json::Null) => None,
        Some(l) => Some(DeviceLimits::from_json(l, &format!("{at}.limits"), &[])?),
    };
    let timeout = match s.get("timeout") {
        None | Some(Json::Null) => TIME,
        Some(Json::String(t)) => crate::model::duration(t)
            .filter(|d| *d >= Duration::from_secs(1) && *d <= MAX_TIME)
            .ok_or_else(|| format!("{at}.timeout: a time from 1s to 5m, as 10s"))?,
        Some(_) => return Err(format!("{at}.timeout: a time from 1s to 5m, as 10s")),
    };
    Ok(ToolDef {
        spec: ToolSpec {
            name: String::new(),
            description: String::new(),
            parameters: json!({}),
        },
        does: ToolKind::Devices(Box::new(DevicesDef {
            credential: credential.to_owned(),
            devices,
            functions,
            limits,
            timeout,
        })),
        handoff: false,
    })
}

/// An agent's devices in a run: its two tools, and one connection made at the first call that needs it.
pub(crate) struct DeviceTools<'e> {
    def: &'e DevicesDef,
    reach: Reach,
    credential: Credential,
    connection: tokio::sync::Mutex<Option<Devices>>,
    limits: std::sync::Mutex<Option<DeviceLimits>>,
    specs: [ToolSpec; 2],
}

/// One of the two tools: `at` 0 lists, 1 calls.
pub(crate) struct DeviceTool<'t, 'e> {
    kit: &'t DeviceTools<'e>,
    at: usize,
}

impl<'e> DeviceTools<'e> {
    /// The tools, with the credential read now; nothing is reached until the model calls one.
    pub(crate) fn open(effects: &'e dyn Effects, def: &'e DevicesDef) -> Result<Self, String> {
        let credential = effects.credential(&def.credential)?;
        if !matches!(credential.kind.as_str(), "nats" | "test") {
            return Err(format!(
                "{} is a {} credential: devices on Device Connect are reached with a nats credential",
                def.credential, credential.kind
            ));
        }
        Ok(Self {
            def,
            reach: effects.devices(),
            credential,
            connection: tokio::sync::Mutex::new(None),
            limits: std::sync::Mutex::new(def.limits.clone()),
            specs: specs(),
        })
    }

    /// Its tools, as the agent's turns call them.
    pub(crate) fn tools(&self) -> Vec<DeviceTool<'_, 'e>> {
        (0..2).map(|at| DeviceTool { kit: self, at }).collect()
    }

    /// Whether the agent may use `device`.
    fn allows_device(&self, device: &str) -> bool {
        self.def.devices.is_empty()
            || self.def.devices.iter().any(|d| match d.strip_suffix('*') {
                Some(start) => device.starts_with(start),
                None => d == device,
            })
    }

    /// `f(devices)` on the connection, connecting (again, if it ended) first; `None` in a test run.
    async fn with<T>(&self, f: impl AsyncFnOnce(&Devices) -> Result<T, String>) -> Result<Option<T>, String> {
        let mut held = self.connection.lock().await;
        if held.as_ref().is_none_or(Devices::ended) {
            *held = self.reach.connect(&self.credential, self.def.timeout).await?;
        }
        match held.as_ref() {
            Some(devices) => f(devices).await.map(Some),
            None => Ok(None),
        }
    }

    async fn list(&self) -> Result<Json, String> {
        let Some(found) = self.with(async |d| d.list().await).await? else {
            return Ok(json!({ "devices": [], "not_sent": "a test run reaches no devices" }));
        };
        let mine: Vec<&Json> = found
            .iter()
            .filter(|d| {
                d.get("device_id")
                    .and_then(Json::as_str)
                    .is_some_and(|id| self.allows_device(id))
            })
            .collect();
        let listed: Vec<Json> = mine
            .iter()
            .take(MAX_LISTED)
            .map(|d| summary(d, &self.def.functions))
            .collect();
        let mut out = Map::new();
        out.insert("devices".to_owned(), Json::Array(listed));
        if mine.len() > MAX_LISTED {
            let more = mine.len() - MAX_LISTED;
            out.insert(
                "more".to_owned(),
                json!(format!(
                    "{more} more devices are not listed: the agent's devices setting can name fewer"
                )),
            );
        }
        Ok(Json::Object(out))
    }

    async fn call(&self, args: &Json) -> Result<Json, String> {
        let device = args
            .get("device")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .trim();
        let function = args
            .get("function")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .trim();
        let params = match args.get("params") {
            None | Some(Json::Null) => Map::new(),
            Some(Json::Object(p)) => p.clone(),
            Some(_) => return Err("params: the function's parameters, as an object".to_owned()),
        };
        if !fits(device) || !fits(function) {
            return Err(
                "device and function: a device's id and one of its functions, as list_devices gives them"
                    .to_owned(),
            );
        }
        if !self.allows_device(device) {
            return Err(format!(
                "{device} is not one of the devices this agent may use ({})",
                self.def.devices.join(", ")
            ));
        }
        let named = self.def.functions.iter().any(|f| f == function);
        let shown =
            |why: &str| json!({ "not_sent": why, "device": device, "function": function, "params": params });
        let described = self.with(async |d| d.describe(device).await).await?;
        let Some(described) = described else {
            self.check_limits(&params)?;
            return Ok(shown("a test run calls no device"));
        };
        let reads = match &described {
            Some(record) => {
                let f = functions(record)
                    .find(|f| f.get("name").and_then(Json::as_str) == Some(function))
                    .ok_or_else(|| no_such_function(record, device, function))?;
                only_reads(f)
            }
            None => false,
        };
        if !reads && !named {
            let why = match &described {
                Some(_) => "does not only read",
                None => "is not described by the registry, so it is not known to only read",
            };
            return Err(format!(
                "{function} on {device} {why}: this agent may call it only when its device_connect tool lists it \
                 under functions"
            ));
        }
        self.check_limits(&params)?;
        if !reads && !self.reach.changes() {
            return Ok(shown("a preview calls only the functions that only read"));
        }
        self.with(async |d| crate::devices::call(d, device, function, params, reads).await)
            .await?
            .ok_or_else(|| "the devices could not be reached".to_owned())
    }

    fn check_limits(&self, params: &Map<String, Json>) -> Result<(), String> {
        match self.limits.lock() {
            Ok(mut held) => held.as_mut().map_or(Ok(()), |l| l.check_call(params)),
            Err(_) => Err("the device tools' limits could not be read".to_owned()),
        }
    }
}

impl Tool for DeviceTool<'_, '_> {
    fn spec(&self) -> &ToolSpec {
        let [list, call] = &self.kit.specs;
        if self.at == 0 { list } else { call }
    }

    fn call<'b>(&'b self, args: Value) -> Pending<'b> {
        Box::pin(async move {
            let args = serde_json::from_str::<Json>(&args.to_json()).unwrap_or(Json::Null);
            let answer = if self.at == 0 {
                self.kit.list().await?
            } else {
                self.kit.call(&args).await?
            };
            Ok(Value::from_json(&answer))
        })
    }

    fn kind(&self) -> &str {
        "device_connect"
    }

    fn place(&self) -> String {
        "a device on Device Connect".to_owned()
    }
}

/// What the model is told of the two tools.
fn specs() -> [ToolSpec; 2] {
    [
        ToolSpec {
            name: LIST.to_owned(),
            description: "Lists the devices this agent may use: each one's id, type, location and whether it is \
                          online, its functions (their parameters, whether each only reads, and whether this agent \
                          may call it) and the events it sends."
                .to_owned(),
            parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        ToolSpec {
            name: CALL.to_owned(),
            description: "Calls one function of a device with its parameters, and gives the device's answer. Only \
                          the functions list_devices says this agent may call can be called."
                .to_owned(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "device": { "type": "string", "description": "The device's id, as list_devices gives it." },
                    "function": { "type": "string", "description": "The function's name." },
                    "params": { "type": "object", "description": "The function's parameters, as list_devices describes them." },
                },
                "required": ["device", "function"],
                "additionalProperties": false,
            }),
        },
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests;
