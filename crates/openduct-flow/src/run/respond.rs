// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The respond step: the answer a webhook's caller gets - a status, headers, and a body or a file. Its result is
//! what the studio answers with (`{status, headers, body}`, or `{status, headers, file, inline}`): the hook that took
//! the delivery reads it from the run's record, and a file's bytes from where the workspace keeps its runs' files.

use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};

use super::{Run, tree};
use crate::model::Respond;

impl Run<'_> {
    pub(super) async fn respond(&self, respond: &Respond, env: &Env<'_>) -> Result<Value, String> {
        let mut headers = serde_json::Map::new();
        for (name, value) in &respond.headers {
            headers.insert(
                name.clone(),
                Json::String(value.render(env).map_err(|e| format!("{name}: {e}"))?),
            );
        }
        let mut answer = serde_json::Map::new();
        answer.insert("status".to_owned(), json!(respond.status));
        answer.insert("headers".to_owned(), Json::Object(headers));
        match &respond.file {
            Some(file) => {
                let value = file.evaluate(env).map_err(|e| format!("file: {e}"))?;
                if !crate::files::is_file(&value) {
                    return Err(format!(
                        "file: {} is not a file - a file is what an HTTP answer, an upload or a convert step gives",
                        value.describe()
                    ));
                }
                answer.insert(
                    "file".to_owned(),
                    serde_json::from_str(&value.to_json()).unwrap_or(Json::Null),
                );
                answer.insert("inline".to_owned(), Json::Bool(respond.inline));
            }
            None => {
                answer.insert(
                    "body".to_owned(),
                    serde_json::from_str::<Json>(&tree(&respond.body, env)?.to_json()).unwrap_or(Json::Null),
                );
            }
        }
        Ok(Value::from_json(&Json::Object(answer)))
    }
}
