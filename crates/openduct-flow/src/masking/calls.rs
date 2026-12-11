// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The tool calls of a model's answer whose arguments hold a placeholder that was not put back.
//!
//! A placeholder is put back in a text only as it was given: `[email 1]`. A model may write it another way as a
//! tool's argument - `email 1`, `<email 1>`, `[email_1]` - or make one up (`[email 7]`), and a tool given that would
//! take it for a value: look up nobody, write the words into a record, send them in a message.
//!
//! **Written another way**, an argument that is, as a whole, a placeholder of a value this call masked is that
//! value, and is put back ([`Masker::restore_near`]): the kind and the number say which, and nothing else was given
//! that number. Only a whole argument is read so - never words inside a longer text - and only in a tool call's
//! arguments, never in the answer's text.
//!
//! **Otherwise** - made up, or in a text - the call does not run. It is refused back to the model ([`REFUSED`], read
//! where an agent reads its model's reply), which is told how a masked value is written and may call again. What it
//! is told names no placeholder as it is written: the words stay in the conversation, and one written out there
//! would be taken, in the next request, for one the request held already.

use serde_json::{Value as Json, json};

use super::{Masker, placeholder};
use crate::guard::find::Sensitive;

/// The field of a model's answer (`{status, headers, body}`) that lists its tool calls not to run:
/// `[{call, why}]` - the call's place among the answer's tool calls, and what the model is told.
pub(crate) const REFUSED: &str = "calls_refused";

/// A text that is, as a whole, a placeholder written another way.
struct Near {
    /// The placeholder as it is given: `[email 1]`.
    exact: String,
    /// Written with brackets of some kind - `<email 1>`, `[email_1]` - and so meant as a placeholder whatever it
    /// names; without, it is one only if it names a value this call masked (`phone 2` may be a column's name).
    marked: bool,
}

/// `text` as a placeholder written another way, if the whole of it is one: other brackets or none, quotes around
/// it, capitals, `_`, `-`, `#` or nothing between the kind and its number.
fn near(text: &str) -> Option<Near> {
    const QUOTES: [char; 3] = ['"', '\'', '`'];
    const OPEN: [char; 4] = ['[', '<', '(', '{'];
    const CLOSE: [char; 4] = [']', '>', ')', '}'];
    let bare = text.trim().trim_matches(QUOTES).trim();
    let inner = bare.trim_start_matches(OPEN).trim_end_matches(CLOSE);
    let marked = inner.len() < bare.len();
    let lower = inner.trim().to_ascii_lowercase();
    Sensitive::ALL.into_iter().find_map(|kind| {
        let label = kind.label();
        let rest = [label.to_owned(), label.replace(' ', "_"), label.replace(' ', "-")]
            .iter()
            .find_map(|l| lower.strip_prefix(l.as_str()))?;
        let digits = rest.trim_start_matches([' ', '_', '-', '#', ':']);
        if digits.is_empty() || digits.len() > 6 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u64 = digits.parse().ok()?;
        Some(Near {
            exact: format!("[{label} {n}]"),
            marked,
        })
    })
}

/// Each tool call's arguments in an answer's `body`, in the order the answer makes them: the standard shape's
/// (`function.arguments`, JSON text or - from the servers that write it so - a record) and the `messages` shape's (a
/// `tool_use` block's `input`).
fn arguments(body: &mut Json) -> Vec<&mut Json> {
    let mut found = Vec::new();
    let Some(fields) = body.as_object_mut() else {
        return found;
    };
    for (name, value) in fields.iter_mut() {
        match name.as_str() {
            "choices" => {
                let calls = value
                    .pointer_mut("/0/message/tool_calls")
                    .and_then(Json::as_array_mut);
                for call in calls.into_iter().flatten() {
                    found.extend(call.pointer_mut("/function/arguments"));
                }
            }
            "content" => {
                for part in value.as_array_mut().into_iter().flatten() {
                    if part.get("type").and_then(Json::as_str) == Some("tool_use") {
                        found.extend(part.get_mut("input"));
                    }
                }
            }
            _ => {}
        }
    }
    found
}

impl Masker {
    /// Each tool call's argument that is, as a whole, a placeholder of this call's written another way, put back
    /// as its value.
    pub(super) fn restore_near(&self, body: &mut Json) {
        fn put_back(masker: &Masker, value: &mut Json) -> bool {
            let mut any = false;
            match value {
                Json::String(text) => {
                    if let Some(real) = near(text).and_then(|n| masker.values.get(&n.exact)) {
                        text.clone_from(real);
                        any = true;
                    }
                }
                // Every one of them: not only up to the first put back.
                Json::Array(items) => {
                    for item in items {
                        any |= put_back(masker, item);
                    }
                }
                Json::Object(fields) => {
                    for inner in fields.values_mut() {
                        any |= put_back(masker, inner);
                    }
                }
                _ => {}
            }
            any
        }
        if self.is_empty() {
            return;
        }
        for given in arguments(body) {
            // Arguments as JSON text stay JSON text.
            if let Json::String(text) = given {
                if let Ok(mut parsed @ (Json::Object(_) | Json::Array(_))) =
                    serde_json::from_str::<Json>(text)
                    && put_back(self, &mut parsed)
                {
                    *text = parsed.to_string();
                }
            } else {
                put_back(self, given);
            }
        }
    }

    /// Why a tool's argument `text` may not reach the tool, when it holds a placeholder that was not put back.
    fn unreadable(&self, text: &str) -> Option<&'static str> {
        const AS_GIVEN: &str =
            "a masked value is written exactly as it appears above, square brackets and all";
        const NO_VALUE: &str = "it stands for no value in this conversation";
        // One as it is given, still here after the answer's were put back: it is none of this call's.
        if placeholder().is_some_and(|re| re.is_match(text)) {
            return Some(NO_VALUE);
        }
        let near = near(text)?;
        if self.values.contains_key(&near.exact) {
            return Some(AS_GIVEN);
        }
        near.marked.then_some(NO_VALUE)
    }

    /// The first argument of a call that may not reach its tool: what the model is told of it.
    fn refusal(&self, arguments: &Json) -> Option<String> {
        fn first<'j>(
            masker: &Masker,
            name: &'j str,
            value: &'j Json,
        ) -> Option<(&'j str, &'j str, &'static str)> {
            match value {
                Json::String(text) => masker.unreadable(text).map(|why| (name, text.as_str(), why)),
                Json::Array(items) => items.iter().find_map(|item| first(masker, name, item)),
                Json::Object(fields) => fields.values().find_map(|inner| first(masker, name, inner)),
                _ => None,
            }
        }
        let (name, wrote, why) = arguments
            .as_object()?
            .iter()
            .find_map(|(name, value)| first(self, name, value))?;
        let wrote: String = wrote.chars().take(80).collect();
        Some(format!(
            "the tool was not run: the argument {name:?} holds {wrote:?}, which is not a value - {why}. Call the \
             tool again with the masked value written as it was given, or with a value you were given"
        ))
    }

    /// The tool calls of an answer's `body` (its placeholders put back already) that may not run, each with its
    /// place among the answer's calls - in the standard shape and the `messages` one - and what the model is told.
    pub(super) fn calls_refused(&self, body: &Json) -> Vec<Json> {
        if self.is_empty() {
            return Vec::new();
        }
        let standard = body
            .pointer("/choices/0/message/tool_calls")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .map(|call| match call.pointer("/function/arguments") {
                Some(Json::String(text)) => serde_json::from_str(text).unwrap_or(Json::Null),
                Some(other) => other.clone(),
                None => Json::Null,
            });
        let messages = body
            .get("content")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter(|part| part.get("type").and_then(Json::as_str) == Some("tool_use"))
            .map(|part| part.get("input").cloned().unwrap_or(Json::Null));
        standard
            .chain(messages)
            .enumerate()
            .filter_map(|(call, arguments)| {
                let why = self.refusal(&arguments)?;
                Some(json!({ "call": call, "why": why }))
            })
            .collect()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn masker() -> Masker {
        let mut masker = Masker::new();
        let masked = masker.mask_text("Mail ann@mail.example or bo@mail.example, call +44 20 7946 0958.");
        assert_eq!(masked, "Mail [email 1] or [email 2], call [phone 1].");
        masker
    }

    #[test]
    fn a_placeholder_written_another_way_is_known_for_one() {
        for wrote in [
            "email 1",
            "Email 1",
            " EMAIL 1 ",
            "[email 1",
            "email 1]",
            "<email 1>",
            "(email 1)",
            "{email 1}",
            "{{email 1}}",
            "[email_1]",
            "[email-1]",
            "[email1]",
            "email_1",
            "email #1",
            "\"[email 1]\"",
            "`email 1`",
            "[ email 1 ]",
            "[email 01]",
        ] {
            assert_eq!(near(wrote).unwrap().exact, "[email 1]", "{wrote}");
        }
        assert_eq!(near("NATIONAL_ID 3").unwrap().exact, "[national id 3]");
        assert_eq!(near("<national-id 3>").unwrap().exact, "[national id 3]");
        assert!(near("<phone 2>").unwrap().marked && !near("phone 2").unwrap().marked);
        // Words around it, no number, a number too long, another word: not one.
        for wrote in [
            "send to email 1",
            "email",
            "email one",
            "email 1234567",
            "mail 1",
            "emails 1",
            "email 1 2",
            "",
        ] {
            assert!(near(wrote).is_none(), "{wrote}");
        }
    }

    #[test]
    fn an_argument_that_holds_a_placeholder_not_put_back_is_told_from_one_that_holds_a_value() {
        let masker = masker();
        // Written another way, and naming a value this call masked.
        for wrote in ["email 1", "<email 2>", "[phone_1]", "PHONE 1"] {
            assert!(
                masker.unreadable(wrote).unwrap().contains("square brackets"),
                "{wrote}"
            );
        }
        // As it is given, or in brackets of some kind, and naming none: made up.
        for wrote in ["[email 7]", "Write to [email 7] today", "<email 7>", "[card_1]"] {
            assert!(masker.unreadable(wrote).unwrap().contains("no value"), "{wrote}");
        }
        // Values, and words that may be values: a column called phone 2, a text that speaks of an email.
        for wrote in [
            "ann@mail.example",
            "phone 2",
            "email_3",
            "the email 1 of 2",
            "[draft 1]",
            "A-1",
        ] {
            assert_eq!(masker.unreadable(wrote), None, "{wrote}");
        }
    }

    #[test]
    fn the_calls_refused_are_found_in_either_shape_by_their_place() {
        let masker = masker();
        let standard = json!({ "choices": [{ "message": { "tool_calls": [
            { "id": "a", "function": { "name": "find", "arguments": "{\"email\":\"ann@mail.example\"}" } },
            { "id": "b", "function": { "name": "find", "arguments": "{\"who\":{\"emails\":[\"x\",\"email 2\"]}}" } },
            { "id": "c", "function": { "name": "find", "arguments": { "email": "[email 9]" } } },
            { "id": "d", "function": { "name": "find", "arguments": "not json" } },
        ] } }] });
        let refused = masker.calls_refused(&standard);
        assert_eq!(refused.len(), 2, "{refused:?}");
        assert_eq!((&refused[0]["call"], &refused[1]["call"]), (&json!(1), &json!(2)));
        let why = refused[0]["why"].as_str().unwrap();
        assert!(
            why.starts_with("the tool was not run: the argument \"who\" holds \"email 2\""),
            "{why}"
        );
        // What the model is told holds no value, and no placeholder as it is written.
        for told in &refused {
            let told = told["why"].as_str().unwrap();
            assert!(!told.contains("mail.example") && !told.contains("7946"), "{told}");
        }
        assert!(!placeholder().unwrap().is_match(why), "{why}");
        let messages = json!({ "content": [
            { "type": "text", "text": "Looking up email 1." },
            { "type": "tool_use", "id": "t1", "name": "find", "input": { "email": "(email 1)" } },
            { "type": "tool_use", "id": "t2", "name": "find", "input": { "email": "bo@mail.example" } },
        ] });
        let refused = masker.calls_refused(&messages);
        assert_eq!(refused.len(), 1);
        assert_eq!(refused[0]["call"], 0, "its place among the calls, not the blocks");
        // A call that masked nothing has no placeholders to mistake.
        assert!(Masker::new().calls_refused(&standard).is_empty());
    }

    #[test]
    fn an_argument_that_is_a_placeholder_written_another_way_is_put_back_as_its_value() {
        let masker = masker();
        let mut standard = json!({ "choices": [{ "message": { "content": "Looking up email 1.", "tool_calls": [
            { "id": "a", "function": { "name": "find", "arguments": "{\"email\":\"email 1\",\"note\":\"ask email 2 too\"}" } },
            { "id": "b", "function": { "name": "find", "arguments": { "who": { "emails": ["<email 2>", "PHONE_1"] } } } },
            { "id": "c", "function": { "name": "find", "arguments": "{\"email\":\"email 9\",\"column\":\"phone 2\"}" } },
            { "id": "d", "function": { "name": "find", "arguments": "email 1" } },
        ] } }] });
        masker.restore_near(&mut standard);
        let calls = &standard["choices"][0]["message"]["tool_calls"];
        // The whole argument, and only that: words inside a longer text are left.
        let first: Json = serde_json::from_str(calls[0]["function"]["arguments"].as_str().unwrap()).unwrap();
        assert_eq!(
            first,
            json!({ "email": "ann@mail.example", "note": "ask email 2 too" })
        );
        assert_eq!(
            calls[1]["function"]["arguments"]["who"]["emails"],
            json!(["bo@mail.example", "+44 20 7946 0958"])
        );
        // A number this call gave no value, and arguments that are not a record: as they were written.
        assert_eq!(
            calls[2]["function"]["arguments"],
            "{\"email\":\"email 9\",\"column\":\"phone 2\"}"
        );
        assert_eq!(calls[3]["function"]["arguments"], "email 1");
        // The answer's own text is not read so.
        assert_eq!(
            standard["choices"][0]["message"]["content"],
            "Looking up email 1."
        );
        // Put back, nothing is left to refuse; the made-up ones would still be.
        assert!(masker.calls_refused(&standard).is_empty());
        let mut messages = json!({ "content": [
            { "type": "text", "text": "email 1" },
            { "type": "tool_use", "id": "t1", "name": "find", "input": { "email": "(email 1)", "cc": "[email 7]" } },
        ] });
        masker.restore_near(&mut messages);
        assert_eq!(messages["content"][0]["text"], "email 1");
        assert_eq!(
            messages["content"][1]["input"],
            json!({ "email": "ann@mail.example", "cc": "[email 7]" })
        );
        assert_eq!(masker.calls_refused(&messages).len(), 1);
        // A call that masked nothing puts nothing back.
        let mut plain = json!({ "content": [{ "type": "tool_use", "input": { "email": "email 1" } }] });
        Masker::new().restore_near(&mut plain);
        assert_eq!(plain["content"][0]["input"]["email"], "email 1");
    }
}
