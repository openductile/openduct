// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `device_connect` step: one function called on one device on Device Connect, its parameters worked out from
//! the run - a fixed procedure, such as a morning instrument check or a set point written each hour. Its result is
//! what the device answered.
//!
//! ```yaml
//! - name: move_arm
//!   device_connect:
//!     credential: lab-nats          # a nats credential: the server, the tenant, how to sign in
//!     device: arm-1                 # or "{{ item.device_id }}"
//!     function: move_to
//!     params: { x: "{{ value.x }}", y: 0.2 }
//!     limits: { fields: { x: { min: 0, max: 0.6 } }, rate: 1/s }
//! ```
//!
//! A function the device's driver labels as only reading (`direction: read`, and not `safety: critical`) may be
//! called by any step. Any other - one that changes the device, a safety-critical one, one with no label, or any
//! function of a device the registry does not describe - only when the step names it as written: never a function
//! worked out from a formula. `limits` keeps every call's parameters within bounds, and counts the calls. A preview
//! calls only the functions that only read, and shows the others; a test run calls nothing. A call the device may
//! have carried out - no answer in time, the connection lost - is not sent again by the step's retries unless its
//! function only reads. A person's yes before a call comes from an `approval` step before it.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use openduct_connect::DeviceLimits;
use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use super::fits;
use crate::model::Tree;
use crate::run::Effects;
use crate::template::{Template, is_worked_out};

const SETTINGS: &[&str] = &[
    "credential",
    "device",
    "function",
    "params",
    "limits",
    "timeout",
    "sample",
];
const TIME: Duration = Duration::from_secs(10);
const MAX_TIME: Duration = Duration::from_secs(300);

/// A `device_connect` step, as read.
#[derive(Debug, Clone)]
pub struct DeviceStep {
    /// The workspace's `nats` credential: the NATS server, the tenant, and how to sign in.
    pub credential: String,
    /// The device's id.
    pub device: Template,
    /// The function to call.
    pub function: Template,
    /// The function is named as written, not worked out from a formula: it may be one that does not only read.
    pub named: bool,
    /// The parameters: a record, its texts templates.
    pub params: Option<Tree>,
    /// Bounds on the parameters, and how many calls in a while - counted over every run of the workflow.
    pub limits: Option<Arc<Mutex<DeviceLimits>>>,
    /// How long connecting, and the device's answer, may take.
    pub timeout: Duration,
    /// The device's answer a test run gives in place of calling (and a preview, for a function that changes the
    /// device), so the steps after it read a result as a real run gives one: any JSON, at most 64 KiB.
    pub sample: Option<Json>,
}

/// `device_connect:` as a step, at `at`; `template` and `tree` read its texts and its parameters.
pub(crate) fn read<T, R>(body: &Json, at: &str, template: T, tree: R) -> Result<DeviceStep, String>
where
    T: Fn(&Json, &str) -> Result<Template, String>,
    R: Fn(&Json, &str) -> Result<Tree, String>,
{
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: credential, device, function, params, limits, timeout"))?;
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of device_connect ({})",
            SETTINGS.join(", ")
        ));
    }
    let credential = s
        .get("credential")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("{at}.credential: the nats credential that reaches the devices"))?;
    // A name as written must be one; a formula's is checked when it is worked out.
    let name = |key: &str, what: &str| -> Result<(Template, bool), String> {
        let text = s
            .get(key)
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or_else(|| format!("{at}.{key}: {what}"))?;
        let written = !is_worked_out(text);
        if written && !fits(text) {
            return Err(format!("{at}.{key}: {what} - no dots, spaces or wildcards"));
        }
        Ok((template(&json!(text), &format!("{at}.{key}"))?, written))
    };
    let (device, _) = name("device", "the device's id, as arm-1")?;
    let (function, named) = name("function", "the function to call, as move_to")?;
    let params = match s.get("params") {
        None | Some(Json::Null) => None,
        Some(p @ Json::Object(_)) => Some(tree(p, &format!("{at}.params"))?),
        Some(_) => return Err(format!("{at}.params: a record of named values")),
    };
    let limits = match s.get("limits") {
        None | Some(Json::Null) => None,
        Some(l) => Some(Arc::new(Mutex::new(DeviceLimits::from_json(
            l,
            &format!("{at}.limits"),
            &[],
        )?))),
    };
    let timeout = match s.get("timeout") {
        None | Some(Json::Null) => TIME,
        Some(Json::String(t)) => crate::model::duration(t)
            .filter(|d| *d >= Duration::from_secs(1) && *d <= MAX_TIME)
            .ok_or_else(|| format!("{at}.timeout: a time from 1s to 5m, as 10s"))?,
        Some(_) => return Err(format!("{at}.timeout: a time from 1s to 5m, as 10s")),
    };
    Ok(DeviceStep {
        credential: credential.to_owned(),
        device,
        function,
        named,
        params,
        limits,
        timeout,
        sample: crate::run::http_sample(s.get("sample"), at)?, // test runs
    })
}

impl DeviceStep {
    /// The step's result: what the device answered, or (a test run, a preview of a function that changes the device)
    /// the call it would make.
    pub(crate) async fn run(&self, effects: &dyn Effects, env: &Env<'_>) -> Result<Value, String> {
        let worked_out = |t: &Template, key: &str, what: &str| -> Result<String, String> {
            let text = t.render(env).map_err(|e| format!("{key}: {e}"))?;
            let text = text.trim();
            if fits(text) {
                Ok(text.to_owned())
            } else {
                Err(format!("{key}: {what}, not {text:?}"))
            }
        };
        let device = worked_out(&self.device, "device", "a device's id")?;
        let function = worked_out(&self.function, "function", "a function's name")?;
        let params = match &self.params {
            None => Map::new(),
            Some(tree) => {
                let value = crate::run::tree(tree, env).map_err(|e| format!("params: {e}"))?;
                match serde_json::from_str::<Json>(&value.to_json()).unwrap_or(Json::Null) {
                    Json::Null => Map::new(),
                    Json::Object(record) => record,
                    _ => return Err("params: a record of named values".to_owned()),
                }
            }
        };
        let credential = effects.credential(&self.credential)?;
        if !matches!(credential.kind.as_str(), "nats" | "test") {
            return Err(format!(
                "{} is a {} credential: devices on Device Connect are reached with a nats credential",
                self.credential, credential.kind
            ));
        }
        let reach = effects.devices();
        let shown = |why: &str, params: Map<String, Json>| {
            let mut shown =
                json!({ "not_sent": why, "device": device, "function": function, "params": params });
            if let (Some(sample), Some(fields)) = (&self.sample, shown.as_object_mut()) {
                fields.insert("result".to_owned(), sample.clone()); // its sample answer, nothing sent
            }
            Value::from_json(&shown)
        };
        let Some(devices) = reach.connect(&credential, self.timeout).await? else {
            self.within(&params, false)?;
            return Ok(shown("a test run calls no device", params));
        };
        let described = super::reads(&devices, &device, &function).await?;
        let reads = described == Some(true);
        if !reads && !self.named {
            let why = match described {
                Some(_) => "does not only read",
                None => "is not described by the registry, so it is not known to only read",
            };
            return Err(format!(
                "{function} on {device} {why}: a step calls such a function only when it names it as written, not \
                 from a formula"
            ));
        }
        if !reads && !reach.changes() {
            self.within(&params, false)?;
            return Ok(shown("a preview calls only the functions that only read", params));
        }
        self.within(&params, true)?;
        let answer = super::call(&devices, &device, &function, params, reads).await?;
        Ok(Value::from_json(&json!({
            "device": device,
            "function": function,
            "result": answer,
        })))
    }

    /// Whether `params` are within the step's limits; a call to be made (`counted`) counts against its rate.
    fn within(&self, params: &Map<String, Json>, counted: bool) -> Result<(), String> {
        let Some(limits) = &self.limits else {
            return Ok(());
        };
        let mut held = limits
            .lock()
            .map_err(|_| "the step's limits could not be read".to_owned())?;
        if counted {
            held.check_call(params)
        } else {
            held.check_params(params)
        }
    }
}

#[cfg(test)]
mod tests;
