// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps on this machine's Python and Node.js, in the studio: which interpreters this installation has, at which
//! versions (`GET /api/runtimes`); where a step's packages stand - installed with what the lock holds, being
//! installed, or why they could not be - and installing them on request (`POST /api/packages`). A workflow's
//! packages are installed when it is saved, and on every node that runs it (see `openduct_script::runtimes`).

use hyper::{Method, StatusCode};
use openduct_script::runtimes::{Kind, State as Installed};
use serde_json::{Value, json};

use crate::State;
use crate::api::{access, signed_in};
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    Some(match (&call.method, call.path.as_str()) {
        (&Method::GET, "/api/runtimes") => runtimes(state, call).await,
        (&Method::POST, "/api/packages") => packages(state, call).await,
        _ => return None,
    })
}

async fn runtimes(state: &State, call: &Call) -> Answer {
    if let Err(answer) = signed_in(state, call).await {
        return answer;
    }
    json(StatusCode::OK, &state.runtimes.shown())
}

/// Where `{runtime, packages}` stand; with `install: true`, installed (again, if they were).
async fn packages(state: &State, call: &Call) -> Answer {
    if let Err(answer) = access(state, call, Role::Editor).await {
        return answer;
    }
    let runtime = call.body.get("runtime").and_then(Value::as_str).unwrap_or("");
    let Some(kind) = Kind::parse(runtime) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "runtime: python or node");
    };
    let packages: Vec<String> = call
        .body
        .get("packages")
        .and_then(Value::as_array)
        .map(|l| l.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let env = match state.runtimes.environment(kind, &packages) {
        Ok(env) => env,
        Err(why) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &why),
    };
    let install = call.body.get("install").and_then(Value::as_bool).unwrap_or(false);
    let now = if install {
        state.runtimes.ensure(&env, true)
    } else {
        state.runtimes.state(&env)
    };
    let mut shown = now.to_json();
    if let Some(fields) = shown.as_object_mut() {
        fields.insert("runtime".to_owned(), json!(kind.name()));
        fields.insert("packages".to_owned(), json!(env.written()));
    }
    json(StatusCode::OK, &shown)
}

/// Installs, in the background, every set of packages `definition`'s steps name that this machine lacks. Sets that
/// failed are left failed (installed again on request); a set this machine cannot install (no interpreter) waits.
pub(crate) fn ensure(state: &State, definition: &Value) {
    for (runtime, packages) in openduct_flow::script_runtime::packages_of(definition) {
        let Some(kind) = Kind::parse(runtime) else {
            continue;
        };
        if let Ok(env) = state.runtimes.environment(kind, &packages)
            && state.runtimes.ensure(&env, false) == Installed::Installing
        {
            tracing::info!(
                runtime,
                packages = packages.join(" "),
                "installing a step's packages"
            );
        }
    }
}
