// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The whole exchange of an agent's run, kept with its record: every message of the conversation as the model was
//! given it - the instructions, the input, each turn's words and tool calls with their whole arguments, and each
//! tool's result as the model read it - so a person can see why the agent did what it did. The record's `turns`,
//! `calls` and `transcript` cut each text at 2,000 characters; the exchange does not.
//!
//! It is kept only where the installation keeps its runs' values: an installation that keeps none gets nothing
//! more than before. It is **masked as a request to a model is** - what has the shape of personal data or a secret
//! is a placeholder, the same value the same placeholder throughout - unless the installation has turned the
//! masking of model calls off. And it is bounded: at most [`MAX_EXCHANGE`] in all; past that the largest texts are
//! left out, each saying how long it was, until it fits.

use serde_json::{Value as Json, json};

/// The most an exchange holds, in bytes as JSON: 512 KiB.
pub const MAX_EXCHANGE: usize = 512 * 1024;

/// A text left out to keep the exchange within its limit says so, with its length.
fn left_out(characters: usize) -> String {
    format!(
        "(left out: {characters} characters - the exchange is kept up to {} KiB)",
        MAX_EXCHANGE / 1024
    )
}

/// The longest text in `message`, as a path to it and its length in bytes.
fn longest(message: &Json, path: &mut Vec<String>, best: &mut Option<(Vec<String>, usize)>) {
    match message {
        Json::String(text) if !text.starts_with("(left out: ") => {
            if best.as_ref().is_none_or(|(_, size)| text.len() > *size) {
                *best = Some((path.clone(), text.len()));
            }
        }
        Json::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                path.push(i.to_string());
                longest(item, path, best);
                path.pop();
            }
        }
        Json::Object(fields) => {
            for (name, value) in fields {
                // What says who spoke and which call a result answers is never left out.
                if matches!(name.as_str(), "role" | "tool_call_id" | "id" | "name" | "type") {
                    continue;
                }
                path.push(name.clone());
                longest(value, path, best);
                path.pop();
            }
        }
        _ => {}
    }
}

fn at<'a>(value: &'a mut Json, path: &[String]) -> Option<&'a mut Json> {
    path.iter().try_fold(value, |v, part| match v {
        Json::Array(items) => items.get_mut(part.parse::<usize>().ok()?),
        other => other.get_mut(part),
    })
}

/// The exchange as the record keeps it: `conversation` (the messages, oldest first), masked when `masked`, within
/// the limit.
pub(crate) fn kept(conversation: &[Json], masked: bool) -> Json {
    // A model's thinking blocks are its service's to read back, not a person's: the exchange leaves them out.
    let mut messages = Json::Array(
        conversation
            .iter()
            .map(|m| {
                let mut m = m.clone();
                if let Some(fields) = m.as_object_mut() {
                    fields.remove("thinking");
                }
                m
            })
            .collect(),
    );
    if masked {
        crate::masking::Masker::new().mask_json(&mut messages);
    }
    let mut cut = 0u32;
    // The largest text first, until it fits: what is left is the most of the exchange that the limit allows.
    while messages.to_string().len() > MAX_EXCHANGE {
        let mut best = None;
        longest(&messages, &mut Vec::new(), &mut best);
        let Some((path, _)) = best else { break };
        let Some(text) = at(&mut messages, &path) else {
            break;
        };
        let characters = text.as_str().map_or(0, |t| t.chars().count());
        *text = json!(left_out(characters));
        cut += 1;
    }
    let mut out = json!({
        "messages": messages,
        "masked": masked,
        "limit_bytes": MAX_EXCHANGE,
    });
    if cut > 0 {
        crate::apps::put(&mut out, "left_out", json!(cut));
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn conversation(result: &str) -> Vec<Json> {
        vec![
            json!({ "role": "system", "content": "You answer the shop's customers." }),
            json!({ "role": "user", "content": "Where is my order? Write to ada@shop.example or call 555-010-1234." }),
            json!({ "role": "assistant", "content": "I will look.", "tool_calls": [
                { "id": "c1", "type": "function", "function": { "name": "order_status", "arguments": "{\"email\":\"ada@shop.example\"}" } },
            ] }),
            json!({ "role": "tool", "tool_call_id": "c1", "content": result }),
            json!({ "role": "assistant", "content": "It was sent on Monday to ada@shop.example." }),
        ]
    }

    #[test]
    fn the_whole_exchange_is_kept_masked_with_the_same_value_the_same_placeholder() {
        let long = "x".repeat(9_000);
        let kept = kept(&conversation(&long), true);
        assert_eq!(kept["masked"], true);
        assert_eq!(kept["limit_bytes"], 524_288);
        assert!(kept.get("left_out").is_none());
        let messages = kept["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 5);
        assert_eq!(
            messages[3]["content"].as_str().unwrap().len(),
            9_000,
            "not cut at 2,000"
        );
        let text = kept.to_string();
        assert!(
            !text.contains("ada@shop.example") && !text.contains("555-010-1234"),
            "{text}"
        );
        // The same address is the same placeholder wherever it was said.
        for said in [
            &messages[1]["content"],
            &messages[4]["content"],
            &messages[2]["tool_calls"][0]["function"]["arguments"],
        ] {
            assert!(said.as_str().unwrap().contains("[email 1]"), "{said}");
        }
        assert!(messages[1]["content"].as_str().unwrap().contains("[phone 1]"));
        // With the installation's masking of model calls off, it is kept as it was sent.
        let unmasked = super::kept(&conversation("ok"), false);
        assert_eq!(unmasked["masked"], false);
        assert!(unmasked.to_string().contains("ada@shop.example"));
    }

    #[test]
    fn past_the_limit_the_largest_texts_are_left_out_saying_how_long_they_were() {
        let mut conversation = conversation(&"y".repeat(400_000));
        conversation.push(json!({ "role": "tool", "tool_call_id": "c2", "content": "z".repeat(300_000) }));
        conversation.push(json!({ "role": "assistant", "content": "Done." }));
        let kept = kept(&conversation, true);
        assert!(kept.to_string().len() <= MAX_EXCHANGE + 200);
        assert_eq!(kept["left_out"], 1);
        let messages = kept["messages"].as_array().unwrap();
        assert_eq!(
            messages[3]["content"],
            "(left out: 400000 characters - the exchange is kept up to 512 KiB)"
        );
        assert_eq!(messages[3]["role"], "tool");
        assert_eq!(messages[3]["tool_call_id"], "c1");
        assert_eq!(
            messages[5]["content"].as_str().unwrap().len(),
            300_000,
            "the next largest fits, and is whole"
        );
        assert_eq!(messages[6]["content"], "Done.");
    }
}
