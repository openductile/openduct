// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a workflow keeps of the shape of its steps' answers ([`openduct_flow::shape_change`]), shown, and a change
//! accepted: what is kept of a step's answer is taken away, so its shape is learned again from the next run.

use hyper::StatusCode;
use openduct_expr::Value as Kept;
use openduct_flow::shape_change::{accept, kept_under, shown};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;
use crate::workflows::workflow_in;

/// `GET /api/workflows/<id>/shape`: `{ shape }` - for each step, each path the workflow reads from its answer: its
/// kind, since when, whether it has settled, whether some run found it missing. Names and kinds, never a value.
pub(crate) async fn kept(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = workflow_in(state, &access, id).await {
        return answer;
    }
    match state
        .tables_for(&access.workspace.id)
        .state(&kept_under(id))
        .await
    {
        Ok(kept) => json(StatusCode::OK, &json!({ "shape": shown(&kept) })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// `POST /api/workflows/<id>/shape/accept` `{step?}`: the new shape of `step`'s answer (of every step's, with none
/// named) is taken as it is - what was kept of it is forgotten, and learned again. Answers what is kept now.
pub(crate) async fn accepted(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = workflow_in(state, &access, id).await {
        return answer;
    }
    let step = match call.body.get("step") {
        None | Some(Value::Null) => None,
        Some(Value::String(step)) if !step.trim().is_empty() => Some(step.trim().to_owned()),
        Some(_) => {
            return problem(
                StatusCode::BAD_REQUEST,
                "step: the name of the step whose new answer is accepted",
            );
        }
    };
    let tables = state.tables_for(&access.workspace.id);
    let changed = tables
        .change_state(
            &kept_under(id),
            Box::new(move |current| Ok((accept(current, step.as_deref()), Kept::Null))),
        )
        .await;
    if let Err(e) = changed {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    match tables.state(&kept_under(id)).await {
        Ok(kept) => json(StatusCode::OK, &json!({ "shape": shown(&kept) })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}
