// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Devices on Device Connect in the studio: the `device_connect` trigger's events listened to beside the workflow's
//! runner, on every node, together as one NATS queue group - each event is written to the workflow's topic once; and
//! the registry's devices listed for the builder's choice of device, function and event
//! (`POST /api/devices/discover` with the `nats` credential's name).

use std::sync::Arc;

use hyper::{Method, StatusCode};
use openduct_flow::{Trigger, Workflow};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    match (&call.method, call.path.as_str()) {
        (&Method::POST, "/api/devices/discover") => Some(discover(state, call).await),
        _ => None,
    }
}

/// The devices the registry knows, on the workspace's `nats` credential the body names: an editor's choice.
async fn discover(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(name) = call
        .body
        .get("credential")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
    else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "credential: the nats credential that reaches the devices",
        );
    };
    let effects = match state.effects_for(&access.workspace.id) {
        Ok(e) => e,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    match effects.credential(name) {
        Ok(c) if c.kind == "nats" => {}
        Ok(c) => {
            let why = format!(
                "{name} is a {} credential: devices are reached with a nats credential",
                c.kind
            );
            return problem(StatusCode::UNPROCESSABLE_ENTITY, &why);
        }
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
    match openduct_flow::devices::registry(effects.as_ref(), name).await {
        Ok(devices) => json(StatusCode::OK, &json!({ "devices": devices })),
        Err(e) => problem(StatusCode::BAD_GATEWAY, &e),
    }
}

/// The listener each of a workflow's `device_connect` triggers needs; none for another trigger.
pub(crate) fn tasks(
    id: &str,
    workflow: &Workflow,
    state: &State,
    effects: &Arc<dyn openduct_flow::Effects>,
    stopping: &watch::Receiver<bool>,
) -> Vec<tokio::task::JoinHandle<()>> {
    workflow
        .triggers
        .iter()
        .filter_map(|named| match &named.trigger {
            Trigger::Devices(events) => Some(tokio::spawn(openduct_flow::devices::listen(
                id.to_owned(),
                named.name.clone(),
                (**events).clone(),
                Arc::clone(&state.shared),
                Arc::clone(effects),
                stopping.clone(),
            ))),
            _ => None,
        })
        .collect()
}
