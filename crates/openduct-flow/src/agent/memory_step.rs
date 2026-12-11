// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `memory` step: an agent's conversation read, added to or cleared on purpose, outside the agent's own run.
//!
//! ```yaml
//! - name: earlier
//!   memory: { agent: helper, read: 5 }                 # the last 5 turns (read: true - all that is kept)
//! - name: note
//!   memory: { agent: helper, add: { message: "{{ value.text }}", answer: "{{ steps.reply.text }}" } }
//! - name: forget
//!   memory: { agent: helper, key: "{{ value.chat_id }}", clear: true }   # or clear: 2 - the last two turns
//! ```
//!
//! It names an agent step of the same workflow that has a memory, and reaches that memory as the agent does: the
//! same store, the same key (the agent's own `key` formula, worked out in this step, unless the step gives one), the
//! same window and the same time to forget. A turn added is kept as the agent keeps its own: whole turns, the last
//! `window` of them (or, looked through by meaning, of its `keep`, the message's vector with it). A test run reads nothing and keeps nothing; a preview reads, and shows what it would keep.

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use super::memory::{MAX_KEY, fit, turns_of};
use super::{MemoryDef, REMEMBERED, as_json, cut};
use crate::model::{Kind, Step};
use crate::run::Effects;
use crate::template::Template;

/// The most turns one step reads or clears by count.
pub const MAX_TURNS: usize = 100;
/// How deep the steps are looked through for agents and memory steps.
const MAX_DEPTH: usize = 32;

/// A `memory` step.
#[derive(Debug, Clone)]
pub struct MemoryStep {
    /// The agent step whose memory it is.
    pub agent: String,
    /// Whose conversation: the agent's own key formula when none is given.
    pub key: Option<Template>,
    pub action: MemoryAction,
    /// The agent's memory, found when the workflow is read.
    pub memory: Option<MemoryDef>,
}

/// What a `memory` step does.
#[derive(Debug, Clone)]
pub enum MemoryAction {
    /// The last turns kept: all of them, or this many.
    Read(Option<usize>),
    /// A turn added: a message and its answer.
    Add { message: Template, answer: Template },
    /// The conversation forgotten: all of it, or its last turns.
    Clear(Option<usize>),
}

/// `true`, or a count of turns from 1 to [`MAX_TURNS`].
pub(crate) fn how_many(value: &Json, at: &str) -> Result<Option<usize>, String> {
    match value {
        Json::Bool(true) => Ok(None),
        Json::String(s) if s == "all" => Ok(None),
        Json::Number(n) => n
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| (1..=MAX_TURNS).contains(n))
            .map(Some)
            .ok_or_else(|| format!("{at}: true, or how many of the last turns, 1 to {MAX_TURNS}")),
        _ => Err(format!(
            "{at}: true, or how many of the last turns, 1 to {MAX_TURNS}"
        )),
    }
}

/// Gives each `memory` step of the workflow (in a branch, a loop, a category or an agent's tools too) the memory of
/// the agent it names; says plainly when there is no such agent, or it keeps no memory.
pub(crate) fn link(steps: &mut [Step]) -> Result<(), String> {
    let mut agents: Vec<(String, Option<MemoryDef>)> = Vec::new();
    collect(steps, 0, &mut agents);
    fill(steps, 0, &agents)
}

fn collect(steps: &[Step], depth: usize, out: &mut Vec<(String, Option<MemoryDef>)>) {
    if depth > MAX_DEPTH {
        return;
    }
    for step in steps {
        match &step.kind {
            Kind::Agent(agent) => {
                out.push((step.name.clone(), agent.memory.clone()));
                for tool in &agent.tools {
                    if let super::ToolKind::Step { step, .. } = &tool.does {
                        collect(std::slice::from_ref(step.as_ref()), depth + 1, out);
                    }
                }
            }
            Kind::If { then, otherwise, .. } => {
                collect(then, depth + 1, out);
                collect(otherwise, depth + 1, out);
            }
            Kind::ForEach { steps, .. } => collect(steps, depth + 1, out),
            Kind::Parallel(_) | Kind::Repeat(_) => {
                for held in step.kind.held() {
                    collect(held, depth + 1, out);
                }
            }
            Kind::Switch { cases, otherwise } => {
                for case in cases {
                    collect(&case.steps, depth + 1, out);
                }
                collect(otherwise, depth + 1, out);
            }
            Kind::Ai(ai) => {
                for route in ai.routes() {
                    collect(route, depth + 1, out);
                }
            }
            _ => {}
        }
    }
}

fn fill(steps: &mut [Step], depth: usize, agents: &[(String, Option<MemoryDef>)]) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Ok(());
    }
    for step in steps {
        let name = step.name.clone();
        match &mut step.kind {
            Kind::Memory(m) => {
                let at = format!("{name}: memory.agent");
                let Some((_, found)) = agents.iter().find(|(n, _)| *n == m.agent) else {
                    return Err(format!("{at}: no agent step is called {:?}", m.agent));
                };
                let Some(found) = found else {
                    return Err(format!(
                        "{at}: the agent {:?} keeps no memory - give it memory: {{key: ...}} first",
                        m.agent
                    ));
                };
                m.memory = Some(found.clone());
            }
            Kind::Agent(agent) => {
                for tool in &mut agent.tools {
                    if let super::ToolKind::Step { step, .. } = &mut tool.does {
                        fill(std::slice::from_mut(step.as_mut()), depth + 1, agents)?;
                    }
                }
            }
            Kind::If { then, otherwise, .. } => {
                fill(then, depth + 1, agents)?;
                fill(otherwise, depth + 1, agents)?;
            }
            Kind::ForEach { steps, .. } => fill(steps, depth + 1, agents)?,
            Kind::Parallel(_) | Kind::Repeat(_) => {
                for held in step.kind.held_mut() {
                    fill(held, depth + 1, agents)?;
                }
            }
            Kind::Switch { cases, otherwise } => {
                for case in cases.iter_mut() {
                    fill(&mut case.steps, depth + 1, agents)?;
                }
                fill(otherwise, depth + 1, agents)?;
            }
            Kind::Ai(ai) => {
                for route in ai.routes_mut() {
                    fill(route, depth + 1, agents)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The kept conversation's turns, oldest first.
async fn kept(effects: &dyn Effects, memory: &MemoryDef, kept_as: &str) -> Result<Vec<Vec<Json>>, String> {
    let found = super::stores::recall_in(effects, &memory.store, kept_as).await?;
    Ok(match as_json(&found) {
        Json::Array(list) => turns_of(list),
        _ => Vec::new(),
    })
}

/// A turn as the step gives it: the message, the answer, and the tools called to answer it.
fn shown(turn: &[Json]) -> Json {
    let text = |m: Option<&Json>| {
        m.and_then(|m| m.get("content"))
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let tools: Vec<Json> = turn
        .iter()
        .filter_map(|m| m.get("tool_calls").and_then(Json::as_array))
        .flatten()
        .filter_map(|c| c.pointer("/function/name").cloned())
        .collect();
    json!({ "message": text(turn.first()), "answer": text(turn.last()), "tools": tools })
}

/// Runs a `memory` step.
pub(crate) async fn run(
    effects: &dyn Effects,
    step: &MemoryStep,
    workflow: &str,
    env: &Env<'_>,
) -> Result<Value, String> {
    let memory = step
        .memory
        .as_ref()
        .ok_or_else(|| format!("agent: the agent {:?} keeps no memory", step.agent))?;
    let key = step
        .key
        .as_ref()
        .unwrap_or(&memory.key)
        .render(env)
        .map_err(|e| format!("key: {e}"))?;
    let key = key.trim().to_owned();
    if key.is_empty() {
        return Err("key: it is empty in this run - whose conversation is it?".to_owned());
    }
    if key.chars().count() > MAX_KEY {
        return Err(format!("key: at most {MAX_KEY} characters"));
    }
    let kept_as = format!("{workflow}/{}/{key}", step.agent);
    let mut out = Map::new();
    out.insert("key".to_owned(), json!(key));
    let turns = kept(effects, memory, &kept_as).await?;
    let written = match &step.action {
        MemoryAction::Read(last) => {
            let from = last.map_or(0, |n| turns.len().saturating_sub(n));
            let read = turns.get(from..).unwrap_or_default();
            let messages: Vec<Json> = read
                .iter()
                .flat_map(|t| {
                    let s = shown(t);
                    let said = |name: &str| s.get(name).cloned().unwrap_or(Json::Null);
                    [
                        json!({ "role": "user", "content": said("message") }),
                        json!({ "role": "assistant", "content": said("answer") }),
                    ]
                })
                .collect();
            out.insert("turns".to_owned(), read.iter().map(|t| shown(t)).collect());
            out.insert("messages".to_owned(), Json::Array(messages));
            out.insert("count".to_owned(), json!(read.len()));
            return Ok(Value::from_json(&Json::Object(out)));
        }
        MemoryAction::Add { message, answer } => {
            let said = |t: &Template, name: &str| -> Result<String, String> {
                let text = t.render(env).map_err(|e| format!("add.{name}: {e}"))?;
                if text.trim().is_empty() {
                    return Err(format!("add.{name}: it is empty in this run"));
                }
                Ok(cut(&text, REMEMBERED))
            };
            let (message, answer) = (said(message, "message")?, said(answer, "answer")?);
            // Looked through by meaning: the message's vector kept with it, as the agent keeps its own.
            let meaning = match &memory.by_meaning {
                Some(by) => super::meaning::of(effects, by, env, &message).await?,
                None => None,
            };
            let mut messages: Vec<Json> = turns.into_iter().flatten().collect();
            messages.push(super::meaning::asked(&message, meaning.as_ref()));
            messages.push(json!({ "role": "assistant", "content": answer }));
            let mut kept = fit(messages, memory.kept_turns());
            // Kept as the agent keeps its own turns: masked, unless its memory says `masked: false`.
            if memory.masked && effects.model_calls_masked() {
                let mut masker = crate::masking::Masker::new();
                kept = super::meaning::masked(kept, &mut masker);
                if !masker.is_empty() {
                    out.insert("masked".to_owned(), json!(masker.counts()));
                }
            }
            out.insert("added".to_owned(), json!(1));
            out.insert("count".to_owned(), json!(turns_of(kept.clone()).len()));
            Some(kept)
        }
        MemoryAction::Clear(last) => {
            let removed = last.map_or(turns.len(), |n| n.min(turns.len()));
            let left: Vec<Json> = turns
                .get(..turns.len() - removed)
                .unwrap_or_default()
                .iter()
                .flatten()
                .cloned()
                .collect();
            out.insert("removed".to_owned(), json!(removed));
            out.insert("count".to_owned(), json!(turns.len() - removed));
            (!left.is_empty()).then_some(left)
        }
    };
    let turns = written.map(|t| Value::from_json(&Json::Array(t)));
    let answer = super::stores::keep_in(effects, &memory.store, &kept_as, turns, memory.forget_after).await?;
    if let Some(test) = as_json(&answer).get("test") {
        out.insert("test".to_owned(), test.clone());
    }
    Ok(Value::from_json(&Json::Object(out)))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn how_many_turns_is_true_or_a_count_within_bounds() {
        assert_eq!(how_many(&json!(true), "read").unwrap(), None);
        assert_eq!(how_many(&json!("all"), "read").unwrap(), None);
        assert_eq!(how_many(&json!(3), "read").unwrap(), Some(3));
        for wrong in [
            json!(0),
            json!(101),
            json!(-1),
            json!(false),
            json!("two"),
            json!(2.5),
        ] {
            assert!(
                how_many(&wrong, "clear")
                    .unwrap_err()
                    .starts_with("clear: true, or how many"),
                "{wrong}"
            );
        }
    }

    #[test]
    fn a_turn_is_shown_as_its_message_its_answer_and_the_tools_it_called() {
        let turn = [
            json!({ "role": "user", "content": "Where is A-1?" }),
            json!({ "role": "assistant", "content": null, "tool_calls": [{ "id": "c1", "type": "function", "function": { "name": "order_status", "arguments": "{}" } }] }),
            json!({ "role": "tool", "tool_call_id": "c1", "content": "shipped" }),
            json!({ "role": "assistant", "content": "It has shipped." }),
        ];
        assert_eq!(
            shown(&turn),
            json!({ "message": "Where is A-1?", "answer": "It has shipped.", "tools": ["order_status"] })
        );
    }
}
