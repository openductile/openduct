// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's contract (`contract:` beside its trigger): what it takes and what it answers, held for every way in -
//! another workflow's `run_workflow` step, a webhook, a form, an AI assistant's call (MCP) - so one workflow can
//! serve the others, the website and agents alike, and moving it to a service of its own later changes no caller.
//!
//! ```yaml
//! contract:
//!   input:
//!     lead_id:  { type: string, required: true }
//!     service:  { type: string, required: true, choices: [consult, repair, install] }
//!     timezone: { type: string, required: true, format: timezone }
//!   outcomes:
//!     booked:  { slot_start: { format: datetime, required: true }, assignee: { required: true } }
//!     no_slot: { reason: { required: true } }
//! ```
//!
//! - **Input** is checked before anything runs: unknown fields are refused (`strict: false` lets them through), each
//!   field of its type, format and choices. A `run_workflow` step fails naming the field and its caller; a webhook
//!   answers 422 with every problem; an MCP call gets what to correct.
//! - **The answer** - the last respond step's body, or the last step's result - is checked when the run ends: one
//!   without a required field, or with a required text left blank, fails the run ("answer missing `slot_start`") and
//!   goes to CatchErr, never a quiet success. A workflow with nothing to give in some cases says so with `outcomes`:
//!   its answer names one in `outcome`, and that outcome's fields are the ones required.
//! - A workflow offered as a tool (`tool:`) takes its contract's input when it states none of its own.

pub mod callers;
mod format;
pub mod once;
#[cfg(test)]
#[path = "tests.rs"]
mod tests;

use serde_json::{Map, Value as Json, json};

pub(crate) use format::FORMATS;
pub use format::Format;
pub use once::Once;

use crate::tool::{Input, Tool};

/// The most outcomes a contract names.
const MAX_OUTCOMES: usize = 20;

/// What a workflow takes and what it answers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Contract {
    /// The fields it takes; none stated: whatever it is given.
    pub input: Option<Vec<Input>>,
    /// Whether input fields it does not name are refused (by default they are).
    pub strict: bool,
    /// The fields every answer has.
    pub answer: Vec<Input>,
    /// Its answers by outcome, each with its own fields: the answer names the one it is in `outcome`.
    pub outcomes: Vec<(String, Vec<Input>)>,
}

/// A workflow's `contract:` setting, read: none when it has none. A tool that states no input takes the contract's;
/// one that states its own beside a contract's is refused, so the input is said once.
pub(crate) fn read(value: Option<&Json>, tool: Option<&mut Tool>) -> Result<Option<Contract>, String> {
    let contract = match value {
        None | Some(Json::Null) => return Ok(None),
        Some(v) => Contract::read(v).map_err(|e| match e.strip_prefix(':') {
            Some(whole) => format!("contract:{whole}"),
            None => format!("contract.{e}"),
        })?,
    };
    if let (Some(tool), Some(input)) = (tool, &contract.input) {
        if !tool.inputs.is_empty() {
            return Err(
                "tool.input: the workflow's contract says what it takes: say it once, in contract.input"
                    .to_owned(),
            );
        }
        tool.inputs.clone_from(input);
    }
    Ok(Some(contract))
}

impl Contract {
    fn read(value: &Json) -> Result<Self, String> {
        let s = value
            .as_object()
            .ok_or(": what it takes and gives: input, answer or outcomes, strict")?;
        if let Some(k) = s
            .keys()
            .find(|k| !matches!(k.as_str(), "input" | "answer" | "outcomes" | "strict"))
        {
            return Err(format!(
                "{k}: not a setting of a contract (input, answer, outcomes, strict)"
            ));
        }
        let outcomes = match s.get("outcomes") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Object(o)) if !o.is_empty() && o.len() <= MAX_OUTCOMES => o
                .iter()
                .map(|(name, fields)| {
                    if !crate::tool::field_name_ok(name) {
                        return Err(format!(
                            "outcomes.{name}: an outcome's name is letters, digits and '_', starting with a letter"
                        ));
                    }
                    Ok((name.clone(), fields_of(Some(fields), &format!("outcomes.{name}"))?.unwrap_or_default()))
                })
                .collect::<Result<_, _>>()?,
            Some(_) => {
                return Err(format!(
                    "outcomes: each outcome by its name, with the fields its answer has (1 to {MAX_OUTCOMES})"
                ));
            }
        };
        let answer = fields_of(s.get("answer"), "answer")?.unwrap_or_default();
        if answer.iter().any(|f| f.name == "outcome") && !outcomes.is_empty() {
            return Err(
                "answer.outcome: with outcomes, the answer's outcome is one of them, named in outcome"
                    .to_owned(),
            );
        }
        Ok(Self {
            input: fields_of(s.get("input"), "input")?,
            strict: match s.get("strict") {
                None | Some(Json::Null) => true,
                Some(Json::Bool(b)) => *b,
                Some(_) => return Err("strict: true or false".to_owned()),
            },
            answer,
            outcomes,
        })
    }

    /// Whether a run may start on `given`: every problem, each in words the caller can correct.
    pub fn check_input(&self, given: &Json) -> Result<(), Vec<String>> {
        match &self.input {
            None => Ok(()),
            Some(fields) => {
                let problems = crate::tool::problems(fields, given, self.strict, "this workflow");
                if problems.is_empty() {
                    Ok(())
                } else {
                    Err(problems)
                }
            }
        }
    }

    /// Whether it says anything of its answer.
    pub fn answers(&self) -> bool {
        !self.answer.is_empty() || !self.outcomes.is_empty()
    }

    /// Whether a run that ended well answered as the contract says: the first problem, as the run's failure says it.
    pub fn check_answer(&self, answer: &Json) -> Result<(), String> {
        if !self.answers() {
            return Ok(());
        }
        let Some(given) = answer.as_object() else {
            return Err(format!(
                "the answer is {}, not a record of the fields the contract names",
                kind_of(answer)
            ));
        };
        let mut fields: Vec<&Input> = self.answer.iter().collect();
        if !self.outcomes.is_empty() {
            let names: Vec<String> = self.outcomes.iter().map(|(n, _)| format!("{n:?}")).collect();
            let outcome = match given.get("outcome") {
                None | Some(Json::Null) => {
                    return Err(format!("answer missing `outcome`: one of {}", names.join(", ")));
                }
                Some(o) => o,
            };
            let Some((_, own)) = self
                .outcomes
                .iter()
                .find(|(n, _)| Some(n.as_str()) == outcome.as_str())
            else {
                return Err(format!(
                    "answer `outcome`: {outcome} is not one of {}",
                    names.join(", ")
                ));
            };
            fields.extend(own);
        }
        for field in fields {
            match given.get(&field.name) {
                None | Some(Json::Null) if field.required => {
                    return Err(format!("answer missing `{}`", field.name));
                }
                Some(Json::String(s)) if field.required && s.trim().is_empty() => {
                    return Err(format!("answer missing `{}`: it is blank", field.name));
                }
                None | Some(Json::Null) => {}
                Some(v) => {
                    if let Some(why) = field.wrong(v) {
                        return Err(format!("answer `{}`: {why}", field.name));
                    }
                }
            }
        }
        Ok(())
    }

    /// The JSON Schema of what it answers: the fields every answer has, and those of each outcome.
    pub fn answer_schema(&self) -> Json {
        let own = |fields: &[Input]| crate::tool::schema_of(fields, false);
        if self.outcomes.is_empty() {
            return own(&self.answer);
        }
        let one_of: Vec<Json> = self
            .outcomes
            .iter()
            .map(|(name, fields)| {
                let mut all: Vec<Input> = self.answer.clone();
                all.extend(fields.iter().cloned());
                let mut schema = own(&all);
                if let Some(o) = schema.as_object_mut() {
                    if let Some(Json::Object(p)) = o.get_mut("properties") {
                        p.insert("outcome".to_owned(), json!({ "const": name }));
                    }
                    let mut required = o
                        .get("required")
                        .and_then(Json::as_array)
                        .cloned()
                        .unwrap_or_default();
                    required.insert(0, json!("outcome"));
                    o.insert("required".to_owned(), Json::Array(required));
                }
                schema
            })
            .collect();
        json!({ "oneOf": one_of })
    }

    /// What it takes and gives, for a person reading the workflow or its callers: its schemas.
    pub fn shown(&self) -> Json {
        let mut out = Map::new();
        if let Some(input) = &self.input {
            let mut schema = crate::tool::schema_of(input, true);
            if !self.strict
                && let Some(o) = schema.as_object_mut()
            {
                o.remove("additionalProperties");
            }
            out.insert("input".to_owned(), schema);
        }
        if self.answers() {
            out.insert("answer".to_owned(), self.answer_schema());
        }
        if !self.outcomes.is_empty() {
            out.insert(
                "outcomes".to_owned(),
                json!(self.outcomes.iter().map(|(n, _)| n).collect::<Vec<_>>()),
            );
        }
        Json::Object(out)
    }
}

/// Whether the runs `trigger` starts are given their input by a caller, and so held to the contract as the other ways
/// in are: a webhook, a form, a run started by hand. A schedule, a topic or an app gives what it gives.
pub fn takes_input(trigger: &crate::Trigger) -> bool {
    matches!(
        trigger,
        crate::Trigger::Webhook { .. } | crate::Trigger::Form(_) | crate::Trigger::Manual
    )
}

fn fields_of(value: Option<&Json>, at: &str) -> Result<Option<Vec<Input>>, String> {
    match value {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Object(fields)) => {
            if fields.len() > crate::tool::MAX_INPUTS {
                return Err(format!("{at}: at most {} fields", crate::tool::MAX_INPUTS));
            }
            fields
                .iter()
                .map(|(name, v)| Input::read(name, v).map_err(|e| format!("{at}.{name}: {e}")))
                .collect::<Result<Vec<_>, _>>()
                .map(Some)
        }
        Some(_) => Err(format!(
            "{at}: each field by its name: its type, whether it is required"
        )),
    }
}

/// What a value is, in words.
fn kind_of(value: &Json) -> &'static str {
    match value {
        Json::Null => "empty",
        Json::Bool(_) => "true or false",
        Json::Number(_) => "a number",
        Json::String(_) => "text",
        Json::Array(_) => "a list",
        Json::Object(_) => "a record",
    }
}

/// A run's outcome once its answer is checked: one that ended well without the answer its contract says fails, at
/// its last step, saying what is missing. A run held back by a step (skipped) says so itself; one that failed or
/// waits is as it was.
pub(crate) fn ended(
    workflow: &crate::Workflow,
    steps: &[crate::run::StepRecord],
    outcome: crate::run::Outcome,
) -> crate::run::Outcome {
    let Some(contract) = workflow.contract.as_ref().filter(|c| c.answers()) else {
        return outcome;
    };
    if !matches!(outcome, crate::run::Outcome::Done) {
        return outcome;
    }
    match contract.check_answer(&answer_of(steps)) {
        Ok(()) => outcome,
        Err(error) => crate::run::Outcome::Failed {
            at: workflow.steps.last().map(|s| s.name.clone()).unwrap_or_default(),
            error,
        },
    }
}

/// A run's answer, as a caller gets it: the last respond step's body that did not fail, or else the last step's
/// result - as the studio's MCP server and webhooks give it.
pub(crate) fn answer_of(steps: &[crate::run::StepRecord]) -> Json {
    let json = |v: &openduct_expr::Value| serde_json::from_str(&v.to_json()).unwrap_or(Json::Null);
    steps
        .iter()
        .rev()
        .find(|s| s.kind == "respond" && s.error.is_none())
        .map(|s| json(&s.result).get("body").cloned().unwrap_or(Json::Null))
        .or_else(|| steps.last().map(|s| json(&s.result)))
        .unwrap_or(Json::Null)
}
