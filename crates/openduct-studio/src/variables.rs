// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workspace's variables (`GET`/`PUT /api/variables`): named texts its workflows read as `vars`, one record per
//! workspace beside its other records. Every member sees them; editors change them. Not secrets: a key or a password
//! is a credential's, and a test run reads them as a live run does.

use std::collections::BTreeMap;

use hyper::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{Model, Role, SCHEMA, now};

/// Where the variables are kept.
pub(crate) const VARIABLES: &str = "__openduct.model.variables";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Variables {
    pub schema: u32,
    pub workspace: String,
    pub values: BTreeMap<String, String>,
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub by: String,
}

/// A workspace's variables, as its runs read them: no other workspace's.
#[derive(Debug)]
pub(crate) struct Held {
    pub(crate) model: std::sync::Arc<Model>,
    pub(crate) workspace: String,
}

impl openduct_flow::Variables for Held {
    fn values(&self) -> openduct_flow::variables::Values<'_> {
        Box::pin(async move { Ok(values_of(&self.model, &self.workspace).await) })
    }
}

async fn values_of(model: &Model, workspace: &str) -> BTreeMap<String, String> {
    // Another node may have changed them.
    let _ = model.variables.refresh().await;
    model
        .variables
        .get(workspace)
        .await
        .map(|v| v.values)
        .unwrap_or_default()
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    Some(match (&call.method, call.path.as_str()) {
        (&Method::GET, "/api/variables") => get(state, call).await,
        (&Method::PUT, "/api/variables") => put(state, call).await,
        _ => return None,
    })
}

async fn get(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let values = values_of(&state.model, &access.workspace.id).await;
    json(
        StatusCode::OK,
        &json!({ "values": values, "change": access.may(crate::roles::Permission::EditData) }),
    )
}

/// The variables a change sends (`{"values": {"region": "eu-west"}}`): all of them, each a text.
fn read(body: &Value) -> Result<BTreeMap<String, String>, String> {
    let Some(Value::Object(given)) = body.get("values") else {
        return Err("values: the variables by name, as {\"region\": \"eu-west\"}".to_owned());
    };
    let values = given
        .iter()
        .map(|(k, v)| match v {
            Value::String(s) => Ok((k.trim().to_owned(), s.clone())),
            Value::Number(n) => Ok((k.trim().to_owned(), n.to_string())),
            Value::Bool(b) => Ok((k.trim().to_owned(), b.to_string())),
            _ => Err(format!("{k}: a text")),
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    openduct_flow::variables::check(&values)?;
    Ok(values)
}

async fn put(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let values = match read(&call.body) {
        Ok(v) => v,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    let record = Variables {
        schema: SCHEMA,
        workspace: access.workspace.id.clone(),
        values,
        updated: now(),
        by: access.user.id.clone(),
    };
    if let Err(e) = state.model.variables.put(&record.workspace, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    json(
        StatusCode::OK,
        &json!({ "values": record.values, "change": true }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_holds_every_variable_as_text() {
        let read = |v: Value| read(&v);
        let values = read(json!({ "values": { "region": "eu-west", " rate ": 0.2, "on": true } })).unwrap();
        assert_eq!(values.get("rate").map(String::as_str), Some("0.2"));
        assert_eq!(values.get("on").map(String::as_str), Some("true"));
        assert!(
            read(json!({ "values": { "list": [1] } }))
                .unwrap_err()
                .contains("list: a text")
        );
        assert!(
            read(json!({ "values": { "a-b": "x" } }))
                .unwrap_err()
                .contains("letters, digits and '_'")
        );
        assert!(read(json!({ "region": "x" })).unwrap_err().contains("values:"));
        assert!(read(json!({ "values": {} })).unwrap().is_empty());
    }
}
