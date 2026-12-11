// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's `guard`: its input checked (and masked) before the model reads it, and its answer checked (and masked)
//! before it is given. A refused input is not sent to the model at all; a refused one, input or answer, is answered
//! with the guard's `refusal`. What each check found is in the step's record under `guard`. With `tool_results`, each
//! tool's result is checked too, before the model reads it: masked, or withheld - the model told so in OpenDuct's
//! words - and what the check found is in that call's record ([`tool_result`]).

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::{Checked, GuardDef, REFUSAL, check};
use crate::run::Effects;

/// The record of a check: everything but the text, which is the input or the answer itself.
fn shown(checked: &Checked) -> Json {
    let mut out = checked.to_json();
    if let Some(fields) = out.as_object_mut() {
        fields.remove("text");
    }
    out
}

/// The input as the model may read it, or - refused - the step's answer, the model not asked.
pub(crate) async fn input(
    effects: &dyn Effects,
    def: &GuardDef,
    input: &str,
) -> Result<Result<(String, Json), Value>, String> {
    let checked = check(effects, def, input).await?;
    if checked.passed {
        return Ok(Ok((checked.text.clone(), shown(&checked))));
    }
    let refusal = def.refusal.as_deref().unwrap_or(REFUSAL);
    Ok(Err(Value::from_json(&json!({
        "text": refusal, "refused": true, "guard": { "input": shown(&checked) },
    }))))
}

/// The agent's answer, checked: masked, or its text the refusal when refused; the input's record beside it.
pub(crate) async fn answer(
    effects: &dyn Effects,
    def: &GuardDef,
    answer: Value,
    input: Json,
) -> Result<Value, String> {
    let Json::Object(mut fields) = crate::ai_steps::as_json(&answer) else {
        return Ok(answer);
    };
    let text = fields
        .get("text")
        .and_then(Json::as_str)
        .unwrap_or_default()
        .to_owned();
    let checked = check(effects, def, &text).await?;
    if !checked.passed {
        let refusal = def.refusal.as_deref().unwrap_or(REFUSAL);
        fields.insert("text".to_owned(), json!(refusal));
        fields.insert("refused".to_owned(), Json::Bool(true));
        if fields.contains_key("json") {
            fields.insert("json".to_owned(), Json::Null);
        }
    } else if checked.masked > 0 {
        fields.insert("text".to_owned(), json!(checked.text));
        if fields.contains_key("json") {
            let masked = serde_json::from_str::<Json>(checked.text.trim()).unwrap_or(Json::Null);
            fields.insert("json".to_owned(), masked);
        }
    }
    let mut guard = Map::new();
    guard.insert("input".to_owned(), input);
    guard.insert("answer".to_owned(), shown(&checked));
    fields.insert("guard".to_owned(), Json::Object(guard));
    Ok(Value::from_json(&Json::Object(fields)))
}

/// A tool's result, checked before the model reads it: the text the model reads - masked, or OpenDuct's word that it
/// was withheld - the record of the check, and whether it was withheld. No model is asked: the guard's topics are not
/// among its checks here.
pub(crate) async fn tool_result(
    effects: &dyn Effects,
    def: &GuardDef,
    text: &str,
) -> Result<(String, Json, bool), String> {
    let checked = check(effects, def, text).await?;
    if checked.passed {
        return Ok((checked.text.clone(), shown(&checked), false));
    }
    let why: Vec<&str> = checked
        .refused
        .iter()
        .filter_map(|r| r.get("why").and_then(Json::as_str))
        .collect();
    let said = format!(
        "OpenDuct withheld this tool's result: it matched the agent's guard ({}).",
        why.join("; ")
    );
    Ok((said, shown(&checked), true))
}
