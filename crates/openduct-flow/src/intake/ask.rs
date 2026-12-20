// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The model's two narrow jobs, and what stands in for it.
//!
//! - **What a message gives.** The model is given the message, the fields - their names, types and choices - and
//!   the question just asked; never the key, the record kept or anything said before. Its answer is JSON held to a
//!   schema made from the fields, every one of them null unless the message states it, read and asked once more as
//!   the `extract` step's is ([`crate::ai_steps`]). Personal data in the message is masked on the way, as in every
//!   request to a model, and put back in the answer.
//! - **The reply in the person's language** (`word_with_model`): the step's own words, never a value, put in the
//!   language of the person's message.
//!
//! In a kept case, the model's recorded answers stand in, one for each message read, in order. With no model - a step
//! with no credential, a test run, the studio's preview played without one - the rules read the message as the
//! answer to the field asked ([`super::rules::stand_in`]).

use std::collections::BTreeMap;

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::rules::{self, Record, Stage};
use super::words::Reply;
use super::{FieldKind, IntakeStep};
use crate::ai_steps::{Answered, Call};
use crate::run::Effects;

/// Whether the step's model is asked: as the step says, or the rules alone (a preview played without a model).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asking {
    AsSet,
    Rules,
}

/// What a message's words gave, and how they were read.
#[derive(Debug, Clone, Default)]
pub(crate) struct Found {
    pub(crate) values: Map<String, Json>,
    /// `model`, `recording` or `rules`.
    pub(crate) by: &'static str,
    /// The model call's `model`, `usage` and `metrics`, when one was made.
    pub(crate) call: Option<Json>,
    /// What a test run says in place of the model's answer.
    pub(crate) test: Option<String>,
}

/// The JSON schema a model's reading must meet: a record of the fields a message can state (not a file), each one
/// null when it does not - and a number, a whole number or a yes taken as words too, the step checking each itself.
fn schema(step: &IntakeStep) -> Json {
    let mut properties = Map::new();
    for field in step.fields.iter().filter(|f| f.kind != FieldKind::File) {
        let kinds = match field.kind {
            FieldKind::Number => json!(["number", "string", "null"]),
            FieldKind::Integer => json!(["integer", "string", "null"]),
            FieldKind::Boolean => json!(["boolean", "string", "null"]),
            _ => json!(["string", "null"]),
        };
        properties.insert(
            field.name.clone(),
            json!({ "type": kinds, "description": described(field) }),
        );
    }
    let names: Vec<&String> = properties.keys().collect();
    json!({ "type": "object", "properties": properties, "required": names, "additionalProperties": false })
}

/// A field as the model is told of it: what it holds, then its question and description.
fn described(field: &super::Field) -> String {
    let holds = match &field.kind {
        FieldKind::Choice(choices) => format!("one of: {}", choices.join(", ")),
        FieldKind::Date => "a day, as 2026-12-14".to_owned(),
        FieldKind::Boolean => "yes or no (true or false)".to_owned(),
        FieldKind::Integer => "a whole number".to_owned(),
        FieldKind::Number => "a number".to_owned(),
        FieldKind::Text | FieldKind::File => "text".to_owned(),
    };
    let mut said = holds;
    for more in [field.ask.as_deref(), field.description.as_deref()]
        .into_iter()
        .flatten()
    {
        said.push_str(". ");
        said.push_str(more);
    }
    said
}

/// What the model is told: its job, the fields, the question just asked, and the schema.
fn told(step: &IntakeStep, record: &Record, schema: &Json) -> String {
    let fields: Vec<String> = step
        .fields
        .iter()
        .filter(|f| f.kind != FieldKind::File)
        .map(|f| format!("- {} ({})", f.name, described(f)))
        .collect();
    let asked = match (record.stage, record.asked.as_deref().and_then(|a| step.field(a))) {
        (Stage::Confirm | Stage::Change, _) => {
            "The person was just shown what they gave and asked to confirm it: a \
             message that changes a value gives the new value."
                .to_owned()
        }
        (_, Some(field)) => format!(
            "The person was just asked: \"{}\" ({}). A short answer - a number, a word or two - is the value of \
             that field.",
            field.ask.as_deref().unwrap_or_default(),
            field.name
        ),
        _ => "Nothing has been asked yet.".to_owned(),
    };
    format!(
        "You read one message from a person who is filling in a form by chat. Give the values this message itself \
         states for the fields below; a field it does not state is null. Take each value from the message and \
         invent none. When the message changes a value given before (\"actually it is flat 12\"), give the new \
         value.\n\nThe fields:\n{}\n\n{asked}\n\nAnswer with JSON only: one value that meets this JSON schema:\n{}",
        fields.join("\n"),
        serde_json::to_string_pretty(schema).unwrap_or_default()
    )
}

/// The step's model, ready to be asked on `credential`.
fn model_call<'a>(
    step: &IntakeStep,
    effects: &'a dyn Effects,
    credential: &'a crate::apps::Credential,
) -> Call<'a> {
    let mut fields = BTreeMap::new();
    if let Some(model) = &step.model {
        fields.insert("model".to_owned(), Value::text(model.as_str()));
    }
    Call {
        effects,
        credential,
        fields,
        instructions: step.instructions.clone().unwrap_or_default(),
        given: Vec::new(),
        fallbacks: Vec::new(),
        chosen: std::sync::atomic::AtomicUsize::new(0),
    }
}

/// The step's credential, when it names one: an `ai` one (or a test run's stand-in).
fn credential(step: &IntakeStep, effects: &dyn Effects) -> Result<Option<crate::apps::Credential>, String> {
    let Some(name) = &step.credential else {
        return Ok(None);
    };
    let credential = effects.credential(name)?;
    if !matches!(credential.kind.as_str(), "ai" | "test") {
        return Err(format!(
            "{name} is a {} credential: intake takes an ai one",
            credential.kind
        ));
    }
    Ok(Some(credential))
}

/// The model call's record, as an AI step's result keeps it.
fn call_of(result: &Json) -> Json {
    let mut out = Map::new();
    for name in ["model", "usage", "metrics"] {
        if let Some(v) = result.get(name) {
            out.insert(name.to_owned(), v.clone());
        }
    }
    Json::Object(out)
}

/// The values a JSON answer gives: its fields that are not null.
fn values_of(answer: &Json) -> Map<String, Json> {
    answer
        .as_object()
        .map(|o| {
            o.iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default()
}

/// What `message` gives for the step's fields: read by a recording, the model, or the rules alone.
pub(crate) async fn found(
    step: &IntakeStep,
    effects: &dyn Effects,
    record: &Record,
    message: &str,
    recorded: Option<(std::sync::Arc<Vec<crate::agent::recorded::Turn>>, usize)>,
    asking: Asking,
) -> Result<Found, String> {
    let rules_alone = |test: Option<String>| Found {
        values: rules::stand_in(step, record, message),
        by: "rules",
        call: None,
        test,
    };
    // A kept case's recorded answers stand in for the model's, one for each message read.
    if let Some((turns, n)) = recorded {
        let turn = turns.get(n).ok_or_else(|| {
            format!(
                "the recording has no answer for the {} message read: it has {}",
                ordinal(n + 1),
                turns.len()
            )
        })?;
        let answer = crate::ai_steps::json_in(&turn.says)
            .filter(Json::is_object)
            .ok_or_else(|| format!("the recorded answer {:?} is not a record of fields", turn.says))?;
        return Ok(Found {
            values: values_of(&answer),
            by: "recording",
            call: None,
            test: None,
        });
    }
    let credential = match (asking, credential(step, effects)?) {
        (Asking::AsSet, Some(c)) => c,
        _ => return Ok(rules_alone(None)),
    };
    let call = model_call(step, effects, &credential);
    let schema = schema(step);
    // A field left out is one the message does not state, and one the step does not have is dropped.
    let tidy = |answer: &mut Json| {
        let Some(properties) = schema.get("properties").and_then(Json::as_object) else {
            return;
        };
        if let Some(fields) = answer.as_object_mut() {
            fields.retain(|k, _| properties.contains_key(k));
            for name in properties.keys() {
                fields.entry(name.clone()).or_insert(Json::Null);
            }
        }
    };
    let asked = call.fields(&told(step, record, &schema), message, true);
    match call.ask_json(asked, &schema, &tidy).await? {
        Answered::Shown(_) => Ok(rules_alone(Some(
            "no model is asked in a test run: the message was read as the answer to the field asked"
                .to_owned(),
        ))),
        Answered::Json { json, result } => Ok(Found {
            values: values_of(&json),
            by: "model",
            call: Some(call_of(&result)),
            test: None,
        }),
    }
}

fn ordinal(n: usize) -> String {
    match n {
        1 => "first".to_owned(),
        2 => "second".to_owned(),
        3 => "third".to_owned(),
        n => format!("{n}th"),
    }
}

/// The reply put in the language of the person's `message` by the step's model: its own words, never a value. None
/// when it is not to be worded, or no model is asked (a test run, a recording, a preview without one).
pub(crate) async fn worded(
    step: &IntakeStep,
    effects: &dyn Effects,
    reply: &Reply,
    message: &str,
    asking: Asking,
) -> Result<Option<(Reply, Json)>, String> {
    let texts = reply.wordable();
    if !step.word_with_model || asking == Asking::Rules || texts.is_empty() || message.trim().is_empty() {
        return Ok(None);
    }
    let Some(credential) = credential(step, effects)? else {
        return Ok(None);
    };
    let call = model_call(step, effects, &credential);
    let schema = json!({
        "type": "array", "items": { "type": "string" }, "minItems": texts.len(), "maxItems": texts.len(),
    });
    let system = format!(
        "Put each of these texts in the language the person writes in - their message is what follows - keeping \
         what each says and asks. Change no number, name or choice, add nothing and leave nothing out. Answer with \
         JSON only: a list of the texts, in the same order.\n{}",
        serde_json::to_string_pretty(&texts).unwrap_or_default()
    );
    let asked = call.fields(&system, message, true);
    match call.ask_json(asked, &schema, &|_: &mut Json| {}).await? {
        Answered::Shown(_) => Ok(None),
        Answered::Json { json, result } => {
            let worded: Vec<String> = json
                .as_array()
                .map(|l| {
                    l.iter()
                        .map(|t| t.as_str().unwrap_or_default().trim().to_owned())
                        .collect()
                })
                .unwrap_or_default();
            if worded.len() != texts.len() || worded.iter().any(String::is_empty) {
                return Err("the model gave the replies back not one for one".to_owned());
            }
            Ok(Some((reply.worded(&worded), call_of(&result))))
        }
    }
}
