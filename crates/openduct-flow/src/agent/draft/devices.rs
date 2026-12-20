// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A call an agent made to a device on Device Connect, as a draft makes it: a `device_connect` step
//! ([`crate::devices::step`]) with the agent's credential, limits and timeout. Its device and function are written as
//! the agent called them, never worked out from the trigger - a draft reaches no device the agent was not given, and
//! calls no other function - and the step is held to the rules the agent was. A function the agent could call only
//! because its tool names it under `functions` (one that does not only read) is asked of a person first, as is every
//! call when the agent asked a person before each.

use serde_json::{Map, Value as Json, json};

use super::Maker;
use crate::agent::Agent;
use crate::agent::kits::devices::{CALL, DevicesDef};

impl Maker {
    /// A call to `tool` (`call_device`) with `args`, by an agent whose device tools are `def`, written as `entry`.
    pub(super) fn device_tool(
        &mut self,
        tool: &str,
        entry: &Map<String, Json>,
        def: &DevicesDef,
        args: &Map<String, Json>,
        agent: &Agent,
    ) -> Result<(), String> {
        let text = |key: &str| {
            args.get(key)
                .and_then(Json::as_str)
                .map(str::trim)
                .filter(|t| crate::devices::fits(t))
        };
        let (Some(device), Some(function)) = (text("device"), text("function")) else {
            return Err(format!(
                "a call to {tool} names no device or function a step can call: write this workflow by hand"
            ));
        };
        let name = self.name(function);
        let mut body = Map::new();
        body.insert("credential".to_owned(), json!(def.credential));
        body.insert("device".to_owned(), json!(device));
        body.insert("function".to_owned(), json!(function));
        if let Some(params) = args
            .get("params")
            .and_then(Json::as_object)
            .filter(|p| !p.is_empty())
        {
            let fixed = self.fix(&Json::Object(params.clone()), &name);
            body.insert("params".to_owned(), self.tree(&fixed, &format!("{tool}.params"))?);
        }
        for key in ["limits", "timeout"] {
            if let Some(v) = entry.get(key).filter(|v| !v.is_null()) {
                body.insert(key.to_owned(), v.clone());
            }
        }
        let approved_each = agent.approve.iter().any(|n| n == CALL);
        if approved_each || def.functions.iter().any(|f| f == function) {
            let why = if approved_each {
                "A person approved each call to a device before the agent made it.".to_owned()
            } else {
                format!(
                    "{function} does not only read: the agent could call it because its device tools name it."
                )
            };
            self.asked(
                &name,
                &format!("Call {function} on {device}?"),
                &format!(
                    "{why} The step after this calls it as the agent did in one run, with the same parameters."
                ),
            );
        }
        self.steps.push(json!({ "name": name, "device_connect": body }));
        Ok(())
    }
}
