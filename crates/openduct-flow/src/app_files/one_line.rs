// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An input its service reads as one line (`one_line`): an address, a subject, a message's id, written into a line
//! of a message. What a line break in it comes to is settled before the request is made, for every app:
//!
//! - `one_line: true` - the step is refused, and nothing is sent. For what names something (an address, an id): a
//!   line break in it means it is not what it should be.
//! - `one_line: joined` - the line break becomes one space. For words a person wrote (a subject): a stray line break
//!   from a form should not stop the message.
//!
//! Mail writes a long header over several lines, each one after the first beginning with a space (RFC 5322, 2.2.3),
//! and a header read from a message may come so. That is one line, and is read as one by both.

use openduct_expr::{Record, Value};
use serde_json::Value as Json;

use super::definition::{Action, AppDef};

/// What a line break in an input comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OneLine {
    /// The step is refused.
    Refused,
    /// It becomes one space.
    Joined,
}

impl OneLine {
    /// Reads an input's `one_line`: `true`, `joined`, or nothing.
    pub(super) fn read(source: &Json, at: &str) -> Result<Option<Self>, String> {
        match source {
            Json::Null | Json::Bool(false) => Ok(None),
            Json::Bool(true) => Ok(Some(Self::Refused)),
            Json::String(s) if s == "joined" => Ok(Some(Self::Joined)),
            _ => Err(format!(
                "{at}: one_line is true (a line break in it is refused) or joined (it becomes a space)"
            )),
        }
    }
}

/// What ends a line, in mail or to what shows it: CR and LF, and the others Unicode names.
fn ends_line(c: char) -> bool {
    matches!(
        c,
        '\r' | '\n' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// `text` on one line: each line break, or several in a row, one space with the spaces beside it; none at its start
/// or its end.
pub(crate) fn joined(text: &str) -> String {
    if !text.contains(ends_line) {
        return text.to_owned();
    }
    let pieces: Vec<&str> = text.split(ends_line).collect();
    let last = pieces.len() - 1;
    let mut out = String::with_capacity(text.len());
    for (i, piece) in pieces.into_iter().enumerate() {
        let space = [' ', '\t'];
        let piece = if i == 0 {
            piece
        } else {
            piece.trim_start_matches(space)
        };
        let piece = if i == last {
            piece
        } else {
            piece.trim_end_matches(space)
        };
        if piece.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(piece);
    }
    out
}

/// Whether every line break of `text` only folds a long line, as mail does: a space or a tab comes after it.
fn only_folded(text: &str) -> bool {
    text.replace("\r\n", "\n")
        .split(ends_line)
        .skip(1)
        .all(|line| line.starts_with([' ', '\t']))
}

/// `value` with each text in it on one line, however deep; none when one is refused.
fn on_one_line(value: &Value, how: OneLine) -> Option<Value> {
    Some(match value {
        Value::Text(t) if t.contains(ends_line) => {
            if how == OneLine::Refused && !only_folded(t) {
                return None;
            }
            Value::text(joined(t))
        }
        Value::List(items) => Value::list(
            items
                .iter()
                .map(|v| on_one_line(v, how))
                .collect::<Option<Vec<_>>>()?,
        ),
        Value::Record(fields) => Value::record(
            fields
                .iter()
                .map(|(k, v)| Some((k.clone(), on_one_line(v, how)?)))
                .collect::<Option<Record>>()?,
        ),
        other => other.clone(),
    })
}

/// The step's `inputs` for `action` of `app`, those it marks `one_line` on one line: an error in plain words, naming
/// the app, the action and the input, when one is refused. What it holds is not repeated.
pub(crate) fn given(app: &AppDef, action: &Action, inputs: &Value) -> Result<Value, String> {
    let Value::Record(record) = inputs else {
        return Ok(inputs.clone());
    };
    if !action.inputs.iter().any(|i| i.one_line.is_some()) {
        return Ok(inputs.clone());
    }
    let mut out = (**record).clone();
    for input in &action.inputs {
        let (Some(how), Some(value)) = (input.one_line, record.get(&input.name)) else {
            continue;
        };
        let value = on_one_line(value, how).ok_or_else(|| {
            format!(
                "{}'s {}: {} ({}) is one line, and it came with a line break",
                app.name, action.label, input.name, input.label
            )
        })?;
        out.insert(input.name.clone(), value);
    }
    Ok(Value::record(out))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    const LETTERS: &str = r#"
format: 2
app: one_line_test
name: Letters
hosts: [api.letters.example]
base_url: https://api.letters.example
sign_in:
  - { id: one_line_test, label: A key, fields: [{ name: key, label: The key, secret: true }], headers: { key: "{{ credential.key }}" } }
actions:
  send:
    label: Send a letter
    method: POST
    path: /send
    inputs:
      - { name: to, label: To, required: true, one_line: true }
      - { name: title, label: Its title, required: true, one_line: joined }
      - { name: text, label: The letter }
    send: { to: "{{ input.to }}", title: "{{ input.title }}", text: "{{ input.text }}" }
    then:
      - { method: POST, path: /log, send: { title: "{{ input.title }}" } }
"#;

    fn letters() -> AppDef {
        AppDef::parse(LETTERS, "letters.yaml").unwrap()
    }

    fn of(inputs: &Json) -> Result<String, String> {
        let app = letters();
        let (_, send) = app.action(Some("send")).unwrap();
        given(&app, send, &Value::from_json(inputs)).map(|v| v.to_json())
    }

    #[test]
    fn a_line_break_in_words_becomes_one_space() {
        for (from, to) in [
            (
                "Your order\r\nBcc: x@example.org",
                "Your order Bcc: x@example.org",
            ),
            ("Your order\nBcc: x@example.org", "Your order Bcc: x@example.org"),
            ("Your order\rBcc: x@example.org", "Your order Bcc: x@example.org"),
            ("Your order \r\n\r\n \t Pay here\n", "Your order Pay here"),
            ("\n\nYour order", "Your order"),
            ("a\u{2028}b\u{2029}c\u{85}d\u{b}e\u{c}f", "a b c d e f"),
            // One without is left as it was, its own spaces too.
            ("  Your  order\t1 ", "  Your  order\t1 "),
            ("\r\n", ""),
        ] {
            assert_eq!(joined(from), to, "{from:?}");
        }
    }

    #[test]
    fn a_line_break_in_an_address_is_refused_and_a_folded_one_is_one_line() {
        let refused = [
            json!("a@example.com\r\nBcc: x@example.org"),
            json!("a@example.com\nBcc: x@example.org"),
            json!("a@example.com\rBcc: x@example.org"),
            json!("a@example.com\n"),
            json!("a@example.com\r\n \r\nBcc: x@example.org"),
            json!(["a@example.com", "b@example.com\r\nBcc: x@example.org"]),
            json!([{ "email": "a@example.com\nBcc: x@example.org" }]),
        ];
        for to in refused {
            let e = of(&json!({ "to": to, "title": "Hi" })).unwrap_err();
            assert_eq!(
                e, "Letters's Send a letter: to (To) is one line, and it came with a line break",
                "{to}"
            );
        }
        assert_eq!(
            of(&json!({ "to": "\"Ann Example\"\r\n <a@example.com>,\r\n\tb@example.com", "title": "Hi" }))
                .unwrap(),
            r#"{"to":"\"Ann Example\" <a@example.com>, b@example.com","title":"Hi"}"#
        );
    }

    #[test]
    fn an_input_not_marked_and_a_value_that_is_no_text_stay_as_they_are() {
        let as_given =
            json!({ "text": "Hello,\r\n\r\nAnn", "title": 7, "to": ["a@example.com", null, true] });
        assert_eq!(of(&as_given).unwrap(), as_given.to_string());
    }

    #[test]
    fn a_request_is_made_of_inputs_on_one_line() {
        let app = letters();
        let (_, send) = app.action(Some("send")).unwrap();
        let credential = crate::apps::Credential {
            kind: "one_line_test".to_owned(),
            fields: [("key".to_owned(), "k".to_owned())].into(),
        };
        let made = |inputs: Json| {
            super::super::request(&app, send, &credential, &Value::from_json(&inputs), &Value::Null)
                .map(|r| String::from_utf8(r.body.unwrap().1).unwrap())
        };
        assert_eq!(
            made(json!({ "to": "a@example.com", "title": "One\nTwo", "text": "One\nTwo" })).unwrap(),
            r#"{"to":"a@example.com","title":"One Two","text":"One\nTwo"}"#
        );
        assert!(
            made(json!({ "to": "a@example.com\nb", "title": "One" }))
                .unwrap_err()
                .contains("is one line")
        );
        // A title of line breaks alone is no title.
        assert!(
            made(json!({ "to": "a@example.com", "title": "\r\n" }))
                .unwrap_err()
                .contains("it came empty")
        );
    }

    #[test]
    fn one_line_is_true_or_joined() {
        let e = AppDef::parse(
            &LETTERS.replace("one_line: joined", "one_line: maybe"),
            "letters.yaml",
        )
        .unwrap_err();
        assert!(
            e.contains("one_line is true (a line break in it is refused) or joined"),
            "{e}"
        );
    }
}
