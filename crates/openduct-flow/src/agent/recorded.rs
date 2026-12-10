// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent run on recorded turns: what the model said in each turn - its words, the tools it called and with which
//! arguments - read from a kept case or from the step's own `sample`, in place of asking a model. Everything else
//! about the agent runs as it does for real: the loop, each tool call checked against the tool's schema and the
//! agent's own limits and allow list, the tools themselves (as a test run runs them, or answered by the case), the
//! turn, call and token limits, the check of a JSON answer and the turn that puts it right.
//!
//! ```yaml
//! - says: I will look the order up.          # what the model said in this turn; may be left out
//!   calls:                                   # the tools it called, in order
//!     - { tool: order_status, args: { id: "1182" } }
//!   tokens: { in: 240, out: 18 }             # what the turn used, counted against the agent's limits
//! - says: Order 1182 was sent on Monday.     # a turn with no call is the answer
//! ```
//!
//! No model is asked, so a recording proves how the agent's steps and limits handle those turns - not that a model
//! would say them. When the agent needs a turn the recording does not have, the step fails saying which.

use serde_json::{Value as Json, json};

use super::wire::{Call, Reply};

/// The most turns one recording holds.
pub const MAX_TURNS: usize = 200;

/// One recorded turn of a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub says: String,
    /// The tools called: each one's name and its arguments, as JSON.
    pub calls: Vec<(String, Json)>,
    pub tokens_in: Option<u64>,
    pub tokens_out: Option<u64>,
}

/// Reads a list of recorded turns written at `at`.
pub fn read(source: &Json, at: &str) -> Result<Vec<Turn>, String> {
    let list = source
        .as_array()
        .ok_or_else(|| format!("{at}: the model's turns, a list - each with says, calls or both"))?;
    if list.is_empty() || list.len() > MAX_TURNS {
        return Err(format!("{at}: 1 to {MAX_TURNS} turns"));
    }
    list.iter()
        .enumerate()
        .map(|(n, turn)| one(turn, &format!("{at}[{n}]")))
        .collect()
}

fn one(source: &Json, at: &str) -> Result<Turn, String> {
    let s = source
        .as_object()
        .ok_or_else(|| format!("{at}: a turn - says, calls or both"))?;
    if let Some(k) = s
        .keys()
        .find(|k| !["says", "calls", "tokens"].contains(&k.as_str()))
    {
        return Err(format!("{at}.{k}: not part of a turn (says, calls, tokens)"));
    }
    let says = match s.get("says") {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(text)) => text.clone(),
        // An answer written as JSON in the file is what the model said, as text.
        Some(other) => other.to_string(),
    };
    let mut calls = Vec::new();
    match s.get("calls") {
        None | Some(Json::Null) => {}
        Some(Json::Array(list)) => {
            for (n, call) in list.iter().enumerate() {
                let at = format!("{at}.calls[{n}]");
                let tool = call
                    .get("tool")
                    .and_then(Json::as_str)
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .ok_or_else(|| format!("{at}.tool: the tool called, by its name"))?;
                let args = match call.get("args") {
                    None | Some(Json::Null) => json!({}),
                    Some(args) => args.clone(),
                };
                if call
                    .as_object()
                    .is_some_and(|c| c.keys().any(|k| k != "tool" && k != "args"))
                {
                    return Err(format!("{at}: a call is a tool and its args"));
                }
                calls.push((tool.to_owned(), args));
            }
        }
        Some(_) => {
            return Err(format!(
                "{at}.calls: the tools called, a list - each a tool and its args"
            ));
        }
    }
    if says.is_empty() && calls.is_empty() {
        return Err(format!("{at}: a turn says something, calls a tool, or both"));
    }
    let tokens = |name: &str| -> Result<Option<u64>, String> {
        match s.get("tokens").and_then(|t| t.get(name)) {
            None | Some(Json::Null) => Ok(None),
            Some(n) => n
                .as_u64()
                .map(Some)
                .ok_or_else(|| format!("{at}.tokens.{name}: a count of tokens")),
        }
    };
    if s.get("tokens").is_some_and(|t| !t.is_object()) {
        return Err(format!("{at}.tokens: in and out, the tokens the turn used"));
    }
    Ok(Turn {
        says,
        calls,
        tokens_in: tokens("in")?,
        tokens_out: tokens("out")?,
    })
}

impl Turn {
    /// The turn as the agent's loop takes a model's answer; `n` is the turn's number, from 1.
    pub(crate) fn reply(&self, n: u32) -> Reply {
        Reply {
            text: self.says.clone(),
            calls: self
                .calls
                .iter()
                .enumerate()
                .map(|(i, (tool, args))| Call {
                    id: format!("recorded-{n}-{}", i + 1),
                    name: tool.clone(),
                    arguments: args.to_string(),
                    refused: None,
                })
                .collect(),
            thinking: Vec::new(),
            finish: if self.calls.is_empty() {
                "stop".to_owned()
            } else {
                "tool_calls".to_owned()
            },
            prompt_tokens: self.tokens_in,
            completion_tokens: self.tokens_out,
            cache_read: 0,
            cache_write: 0,
            model: None,
        }
    }
}

/// What the result of an agent run on recorded turns says, so nobody takes it for a model's answer.
pub(crate) const SAID: &str = "recorded turns: no model was asked";

/// Turn `n` (from 1) of `turns`, recorded for the agent step `step`; or why there is none.
pub(crate) fn turn(turns: &[Turn], step: &str, n: u32) -> Result<Reply, String> {
    usize::try_from(n)
        .ok()
        .and_then(|i| turns.get(i.checked_sub(1)?))
        .map(|t| t.reply(n))
        .ok_or_else(|| {
            format!(
                "the recording has no turn {n} for the agent {step}: it holds {}. The agent went on - after a tool's \
                 result, or to put an answer right - where the recording stops",
                turns.len()
            )
        })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn turns_read_as_the_loop_takes_a_models_answers() {
        let turns = read(
            &json!([
                { "says": "Looking.", "calls": [{ "tool": "order_status", "args": { "id": "1182" } }, { "tool": "think" }], "tokens": { "in": 240, "out": 18 } },
                { "says": { "status": "sent" } },
            ]),
            "turns.helper",
        )
        .unwrap();
        let first = turn(&turns, "helper", 1).unwrap();
        assert_eq!(first.text, "Looking.");
        assert_eq!(first.finish, "tool_calls");
        assert_eq!(first.calls[0].name, "order_status");
        assert_eq!(first.calls[0].arguments, r#"{"id":"1182"}"#);
        assert_eq!(first.calls[1].arguments, "{}");
        assert_ne!(first.calls[0].id, first.calls[1].id);
        assert_eq!(
            (first.prompt_tokens, first.completion_tokens),
            (Some(240), Some(18))
        );
        let last = turn(&turns, "helper", 2).unwrap();
        assert_eq!(
            (last.text.as_str(), last.finish.as_str()),
            (r#"{"status":"sent"}"#, "stop")
        );
        assert_eq!(
            turn(&turns, "helper", 3).unwrap_err(),
            "the recording has no turn 3 for the agent helper: it holds 2. The agent went on - after a tool's result, \
             or to put an answer right - where the recording stops"
        );
    }

    #[test]
    fn what_is_wrong_with_a_recording_is_said() {
        for (wrong, said) in [
            (json!({}), "the model's turns, a list"),
            (json!([]), "1 to 200 turns"),
            (json!([{}]), "a turn says something, calls a tool, or both"),
            (
                json!([{ "said": "x" }]),
                "turns.helper[0].said: not part of a turn",
            ),
            (
                json!([{ "calls": [{ "args": {} }] }]),
                "calls[0].tool: the tool called",
            ),
            (
                json!([{ "calls": [{ "tool": "a", "with": {} }] }]),
                "a call is a tool and its args",
            ),
            (json!([{ "calls": "a" }]), "calls: the tools called, a list"),
            (
                json!([{ "says": "x", "tokens": { "in": "many" } }]),
                "tokens.in: a count of tokens",
            ),
            (json!([{ "says": "x", "tokens": 12 }]), "tokens: in and out"),
        ] {
            let e = read(&wrong, "turns.helper").unwrap_err();
            assert!(e.contains(said), "{wrong}: {e}");
        }
    }
}
