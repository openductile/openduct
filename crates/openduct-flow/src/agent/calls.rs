// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A turn's tool calls, one by one: each refused, or run with its arguments checked - a call of a tool `approve`
//! names once a person approves it ([`super::park`]) - and its result said to the model.

use std::time::Instant;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::SHOWN_IN_RECORD;
use super::{Agent, Kept, MAX_ARGUMENTS, Tool, as_json, cut, for_model, millis, park, schema, shown, wire};
use crate::run::Effects;

/// What a turn's tool calls are made with: the tools the model is offered, and the agent and workflow they are of.
pub(super) struct Toolbox<'t> {
    pub effects: &'t dyn Effects,
    pub offered: &'t [&'t dyn Tool],
    pub agent: &'t Agent,
    pub workflow: &'t str,
    /// How a call of a tool `approve` names is asked.
    pub gate: Gate,
    pub progress: Option<&'t (dyn Fn(&Json) + Send + Sync)>,
    /// What a tool the conversation is handed to is given: the person's message and the turns remembered before it.
    pub handed: &'t Json,
    /// The tool the conversation was handed to, and its answer: the step's.
    pub handed_to: std::sync::Mutex<Option<(String, String)>>,
    /// plan, then run it: whether a call that fails stops the calls after it - and the first that did.
    pub planning: bool,
    pub plan_failed: std::sync::Mutex<Option<String>>,
}

impl Toolbox<'_> {
    /// The tool the conversation was handed to in the calls made, and its answer.
    pub(super) fn handed_to(&self) -> Option<(String, String)> {
        self.handed_to.lock().ok().and_then(|mut h| h.take())
    }

    /// The plan's call that failed in the calls made, and stopped the ones after it.
    pub(super) fn plan_failed(&self) -> Option<String> {
        self.plan_failed.lock().ok().and_then(|mut f| f.take())
    }

    fn failed_before(&self) -> Option<String> {
        self.plan_failed.lock().ok().and_then(|f| f.clone())
    }

    fn was_handed(&self) -> Option<String> {
        self.handed_to
            .lock()
            .ok()
            .and_then(|h| h.as_ref().map(|(name, _)| name.clone()))
    }
}

/// How a call of a tool `approve` names is asked: in the studio, or by the run stopping to wait.
#[derive(Clone, Copy)]
pub(super) enum Gate {
    Ask,
    Park,
}

/// What came of a tool call: its result (or `{error}`) and whether it failed; or - its run stopping to wait for a
/// person's yes - what the person is asked.
enum Called {
    /// What the model reads of it, and whether it failed.
    Made(String, bool),
    Waits(park::Asked),
}

/// A turn's calls, one by one, each one's result said to the model; the first answered already by `decided` (a
/// person's answer to it, the run going on from a wait). A call that waits for a person: it and those after it, not
/// made, and what the person is asked.
pub(super) async fn make_calls(
    toolbox: &Toolbox<'_>,
    calls: Vec<wire::Call>,
    mut decided: Option<park::Decision>,
    conversation: &mut Vec<Json>,
    kept: &mut Kept,
    turn: u32,
    deadline: &mut Instant,
) -> Option<(Vec<wire::Call>, park::Asked)> {
    let mut calls = calls.into_iter();
    // This turn's calls so far, by name and arguments: one asked for again in the same turn is not made again.
    let mut asked_for: Vec<(String, Json)> = Vec::new();
    while let Some(call) = calls.next() {
        // The conversation handed on: the calls after it are not made, and each is said so.
        if let Some(name) = toolbox.was_handed() {
            conversation.push(json!({
                "role": "tool", "tool_call_id": call.id,
                "content": format!("not made: the conversation was handed to {name}"),
            }));
            continue;
        }
        // A plan's calls after one that failed are not made, and each is said so.
        if let Some(which) = toolbox.failed_before() {
            conversation.push(json!({
                "role": "tool", "tool_call_id": call.id,
                "content": format!("not made: {which} failed before it"),
            }));
            continue;
        }
        let this = (call.name.clone(), arguments_of(&call));
        if asked_for.contains(&this)
            && !toolbox
                .offered
                .iter()
                .any(|t| t.spec().name == call.name && t.repeats())
        {
            let why = "not made: the same call, with the same arguments, as one earlier in this turn - its result is \
                       above. Make it again in a later turn only if it is needed again";
            kept.calls.push(json!({
                "turn": turn, "tool": call.name, "arguments": shown(&this.1), "result": { "error": why }, "ms": 0,
                "error": why,
            }));
            let mut message = json!({ "role": "tool", "tool_call_id": call.id, "content": for_model(&json!({ "error": why })) });
            crate::apps::put(&mut message, "is_error", Json::Bool(true));
            conversation.push(message);
            continue;
        }
        let (content, failed) = match call_tool(toolbox, &call, kept, turn, deadline, decided.take()).await {
            Called::Made(content, failed) => (content, failed),
            Called::Waits(asked) => return Some((std::iter::once(call).chain(calls).collect(), asked)),
        };
        asked_for.push(this);
        if let (Some(progress), Some(record)) = (toolbox.progress, kept.calls.last()) {
            progress(record); // agent hooks
        }
        let mut message = json!({ "role": "tool", "tool_call_id": call.id, "content": content });
        if failed {
            crate::apps::put(&mut message, "is_error", Json::Bool(true));
            if toolbox.planning
                && let Ok(mut first) = toolbox.plan_failed.lock()
            {
                *first = Some(format!("the plan's call of {}", call.name));
            }
        }
        conversation.push(message);
    }
    None
}

/// One tool call: refused, or run with its arguments checked - for a tool `approve` names, once a person approves it:
/// asked in the studio (the time they take moves `deadline` on), answered already (`decided`), or waited for.
async fn call_tool(
    toolbox: &Toolbox<'_>,
    call: &wire::Call,
    kept: &mut Kept,
    turn: u32,
    deadline: &mut Instant,
    decided: Option<park::Decision>,
) -> Called {
    let Toolbox {
        effects,
        offered,
        agent,
        workflow,
        gate,
        ..
    } = *toolbox;
    let started = Instant::now();
    let mut approval = None;
    let mut waits = None;
    // Whether what comes back is the tool's own (or a kept case's in its place): data from outside, not OpenDuct's.
    let mut from_tool = false;
    let arguments: Json =
        serde_json::from_str(&call.arguments).unwrap_or(Json::String(cut(&call.arguments, 200)));
    let outcome: Result<Json, String> = async {
        if kept.calls_made >= agent.limits.max_tool_calls {
            return Err(format!(
                "no more tool calls: the most is {}. Answer now with what you have",
                agent.limits.max_tool_calls
            ));
        }
        let Some(tool) = offered.iter().find(|t| t.spec().name == call.name) else {
            let names: Vec<&str> = offered.iter().map(|t| t.spec().name.as_str()).collect();
            return Err(format!(
                "there is no tool {:?} you may use: the tools are {}",
                call.name,
                if names.is_empty() {
                    "none".to_owned()
                } else {
                    names.join(", ")
                }
            ));
        };
        kept.calls_made += 1;
        if call.arguments.len() > MAX_ARGUMENTS {
            return Err(format!("arguments of at most {} KiB", MAX_ARGUMENTS / 1024));
        }
        let args = if call.arguments.trim().is_empty() {
            json!({})
        } else {
            serde_json::from_str::<Json>(&call.arguments)
                .map_err(|e| format!("the arguments are not JSON: {e}"))?
        };
        if !args.is_object() {
            return Err("the arguments are a JSON record of names and values".to_owned());
        }
        // A masked value's placeholder that could not be put back never reaches a tool as if it were a value.
        if let Some(why) = &call.refused {
            return Err(why.clone());
        }
        let problems = schema::problems(&args, &tool.spec().parameters);
        if !problems.is_empty() {
            return Err(format!(
                "the arguments do not match the tool's schema: {}",
                problems.join("; ")
            ));
        }
        // A kept case's answer for this tool, or a recording's: given in place of running it.
        if let Some(stand) = effects.stand_in(&call.name) {
            from_tool = true;
            return match stand {
                crate::cases::Stand::Gives(given) => Ok(as_json(&given)),
                crate::cases::Stand::Fails(why, _) => Err(why),
            };
        }
        if agent.approve.iter().any(|n| n == &call.name) {
            match (decided, gate) {
                (Some(decision), _) => {
                    approval = Some(decision.record());
                    if !decision.approved {
                        return Err(decision.why_not());
                    }
                }
                (None, Gate::Park) => {
                    waits = Some(park::Asked::of(*tool, &args));
                    return Err(String::new());
                }
                (None, Gate::Ask) => {
                    let asked = Instant::now();
                    let answer = park::ask(effects, workflow, *tool, &args).await;
                    let waited = asked.elapsed();
                    *deadline += waited;
                    approval = Some(json!({ "approved": answer.is_ok(), "waited_ms": millis(waited) }));
                    answer?;
                }
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        let called = if tool.hands_off() {
            tool.call_handed(Value::from_json(&args), toolbox.handed)
        } else {
            tool.call(Value::from_json(&args))
        };
        match tokio::time::timeout(left, called).await {
            Ok(Ok(v)) => {
                from_tool = true;
                Ok(as_json(&v))
            }
            Ok(Err(e)) => {
                from_tool = true;
                Err(e)
            }
            Err(_) => Err("the agent's time ran out during this call".to_owned()),
        }
    }
    .await;
    // Not made yet: made - and counted - once the person answers.
    if let Some(asked) = waits {
        kept.calls_made = kept.calls_made.saturating_sub(1);
        return Called::Waits(asked);
    }
    let ms = millis(started.elapsed());
    let (result, error) = match outcome {
        Ok(v) => (v, None),
        // A secret a tool's error says is not the model's to read, nor the record's to keep.
        Err(e) => {
            let e = crate::unsaid::said(e);
            (json!({ "error": e }), Some(e))
        }
    };
    let mut record = json!({
        "turn": turn, "tool": call.name, "arguments": shown(&arguments), "result": shown(&result), "ms": ms,
    });
    if let Some(e) = &error {
        crate::apps::put(&mut record, "error", json!(e));
    }
    if let Some(approval) = approval {
        crate::apps::put(&mut record, "approval", approval);
    }
    // What a tool gave back is data from outside: checked by the guard when it says so, read for text that looks like
    // instructions, and wrapped. OpenDuct's own words about a call are none of these.
    let mut content = for_model(&result);
    if from_tool {
        if let Some(def) = &agent.guard_tool_results {
            match crate::guard::agent::tool_result(effects, def, &content).await {
                Ok((checked, said, withheld)) => {
                    content = checked;
                    crate::apps::put(&mut record, "guard", said);
                    if withheld {
                        crate::apps::put(&mut record, "withheld", Json::Bool(true));
                    }
                }
                Err(e) => {
                    content = format!(
                        "OpenDuct withheld this tool's result: the agent's guard could not check it ({e})."
                    );
                    crate::apps::put(&mut record, "withheld", Json::Bool(true));
                }
            }
        }
        let names: Vec<&str> = offered.iter().map(|t| t.spec().name.as_str()).collect();
        let found = super::outside::flags(&content, &names);
        content = super::outside::wrapped(&call.name, &content);
        if !found.is_empty() {
            content = format!("{content}\n{}", super::outside::note(&found));
            crate::apps::put(&mut record, "flagged", json!(found));
        }
    }
    // Handed on: its answer is the step's, unless the guard withheld it - then the model reads that, as any result.
    let withheld = record.get("withheld").is_some();
    if error.is_none()
        && !withheld
        && offered
            .iter()
            .any(|t| t.spec().name == call.name && t.hands_off())
    {
        let answer = result
            .get("text")
            .and_then(Json::as_str)
            .map_or_else(|| for_model(&result), str::to_owned);
        crate::apps::put(&mut record, "handoff", Json::Bool(true));
        if let Ok(mut handed) = toolbox.handed_to.lock() {
            *handed = Some((call.name.clone(), answer));
        }
    }
    kept.calls.push(record);
    kept.transcript.push(json!({
        "role": "tool",
        "tool": call.name,
        "content": cut(&format!("{}({}) -> {}", call.name, arguments, for_model(&result)), SHOWN_IN_RECORD),
    }));
    Called::Made(content, error.is_some())
}

/// A call's arguments as JSON, to tell one call from another: as written when they are not JSON.
fn arguments_of(call: &wire::Call) -> Json {
    if call.arguments.trim().is_empty() {
        return json!({});
    }
    serde_json::from_str(&call.arguments).unwrap_or_else(|_| Json::String(call.arguments.clone()))
}
