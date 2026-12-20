// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an intake step says, and how it reads what it is told: words compared as they are meant (case, spaces and
//! marks aside), values checked against their fields, and the reply put together from the step's own questions and
//! words - each piece marked as one the model may word in the person's language, or a value it never sees.

use serde_json::{Value as Json, json};

use super::{Field, FieldKind, IntakeStep, MAX_VALUE, Texts};

/// A word or a choice as it is compared: its letters and digits, in small letters - so "Can wait", "can wait!" and
/// "CAN-WAIT" are one. A text with none is compared as it is written, in small letters.
pub(crate) fn plain(text: &str) -> String {
    let kept: String = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if kept.is_empty() {
        text.trim().to_lowercase()
    } else {
        kept
    }
}

/// The choice of `choices` that `said` is, written as the step writes it.
pub(crate) fn choice_of(choices: &[String], said: &str) -> Option<String> {
    let said = plain(said);
    if said.is_empty() {
        return None;
    }
    choices.iter().find(|c| plain(c) == said).cloned()
}

/// Whether `said` is one of `words` ([`plain`] already).
pub(crate) fn is_one_of(words: &[String], said: &str) -> bool {
    let said = plain(said);
    !said.is_empty() && words.contains(&said)
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// A value found for `field`, as the field takes it; or why it does not fit.
pub(crate) fn check(field: &Field, value: &Json) -> Result<Json, String> {
    let as_text = |v: &Json| match v {
        Json::String(t) => t.trim().to_owned(),
        Json::Number(n) => n.to_string(),
        Json::Bool(b) => b.to_string(),
        _ => String::new(),
    };
    let said = as_text(value);
    match &field.kind {
        FieldKind::Choice(choices) => choice_of(choices, &said)
            .map(Json::String)
            .ok_or_else(|| format!("{said:?} is not one of {}", choices.join(", "))),
        FieldKind::Text if !said.is_empty() => Ok(Json::String(cut(&said, MAX_VALUE))),
        FieldKind::Text => Err("not a text".to_owned()),
        FieldKind::Number => match value {
            Json::Number(n) => Ok(Json::Number(n.clone())),
            _ => said
                .replace(' ', "")
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .and_then(serde_json::Number::from_f64)
                .map(Json::Number)
                .ok_or_else(|| format!("{said:?} is not a number")),
        },
        FieldKind::Integer => {
            let whole = match value {
                Json::Number(n) => n.as_i64().or_else(|| {
                    n.as_f64()
                        .filter(|f| f.fract() == 0.0 && f.abs() < 9.0e15)
                        .map(|f| f as i64)
                }),
                _ => said.replace(' ', "").parse::<i64>().ok(),
            };
            whole
                .map(|n| json!(n))
                .ok_or_else(|| format!("{said:?} is not a whole number"))
        }
        FieldKind::Boolean => match value {
            Json::Bool(b) => Ok(Json::Bool(*b)),
            _ => match plain(&said).as_str() {
                "yes" | "true" | "y" => Ok(Json::Bool(true)),
                "no" | "false" | "n" => Ok(Json::Bool(false)),
                _ => Err(format!("{said:?} is not yes or no")),
            },
        },
        FieldKind::Date => chrono::NaiveDate::parse_from_str(&said, "%Y-%m-%d")
            .map(|d| Json::String(d.format("%Y-%m-%d").to_string()))
            .map_err(|_| format!("{said:?} is not a day, as 2026-12-14")),
        FieldKind::File => match value {
            Json::Null => Err("no file".to_owned()),
            Json::String(t) if t.trim().is_empty() => Err("no file".to_owned()),
            other => Ok(other.clone()),
        },
    }
}

/// A value as the summary shows it.
fn shown(field: &Field, value: &Json) -> String {
    match (&field.kind, value) {
        (FieldKind::File, _) => "(a file)".to_owned(),
        (FieldKind::Boolean, Json::Bool(true)) => "yes".to_owned(),
        (FieldKind::Boolean, Json::Bool(false)) => "no".to_owned(),
        (_, Json::String(t)) => t.clone(),
        (_, other) => other.to_string(),
    }
}

/// A reply, in pieces: the step's own words, which a model may word in the person's language, and what it never
/// sees - the values, and what joins the pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Reply {
    pub(crate) pieces: Vec<(String, bool)>,
}

impl Reply {
    /// The step's own words, after a space when there is something before them.
    pub(crate) fn say(&mut self, words: &str) -> &mut Self {
        let words = words.trim();
        if !words.is_empty() {
            if !self.pieces.is_empty() {
                self.pieces.push((" ".to_owned(), false));
            }
            self.pieces.push((words.to_owned(), true));
        }
        self
    }

    fn put(&mut self, text: &str, words: bool) {
        self.pieces.push((text.to_owned(), words));
    }

    /// The reply as it is sent.
    pub(crate) fn text(&self) -> String {
        self.pieces.iter().map(|(t, _)| t.as_str()).collect()
    }

    /// The pieces a model may word, in order.
    pub(crate) fn wordable(&self) -> Vec<String> {
        self.pieces
            .iter()
            .filter(|(_, w)| *w)
            .map(|(t, _)| t.clone())
            .collect()
    }

    /// The reply with its wordable pieces put in `worded`'s words, in order.
    pub(crate) fn worded(&self, worded: &[String]) -> Self {
        let mut next = worded.iter();
        Self {
            pieces: self
                .pieces
                .iter()
                .map(|(t, w)| match (w, next.as_slice().is_empty()) {
                    (true, false) => (next.next().cloned().unwrap_or_default(), true),
                    _ => (t.clone(), *w),
                })
                .collect(),
        }
    }
}

/// The summary a person is asked to confirm: each field filled, by its label, then the question.
pub(crate) fn summary(step: &IntakeStep, fields: &serde_json::Map<String, Json>, texts: &Texts) -> Reply {
    let mut reply = Reply::default();
    reply.say(&texts.check);
    for field in &step.fields {
        let Some(value) = fields.get(&field.name).filter(|v| !v.is_null()) else {
            continue;
        };
        if !reply.pieces.is_empty() {
            reply.put("\n", false);
        }
        reply.put(&field.label, true);
        reply.put(&format!(": {}", shown(field, value)), false);
    }
    if !texts.confirm.trim().is_empty() {
        reply.put("\n\n", false);
        reply.put(texts.confirm.trim(), true);
    }
    reply
}

/// The summary's lines alone, for the step's result.
pub(crate) fn lines(step: &IntakeStep, fields: &serde_json::Map<String, Json>) -> String {
    step.fields
        .iter()
        .filter_map(|f| {
            let v = fields.get(&f.name).filter(|v| !v.is_null())?;
            Some(format!("{}: {}", f.label, shown(f, v)))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The buttons a field's choices are: each choice's id is the choice itself.
pub(crate) fn choice_buttons(field: &Field) -> Vec<Json> {
    match &field.kind {
        FieldKind::Choice(choices) => choices.iter().map(|c| json!({ "id": c, "title": c })).collect(),
        FieldKind::Boolean => vec![
            json!({ "id": "yes", "title": "Yes" }),
            json!({ "id": "no", "title": "No" }),
        ],
        _ => Vec::new(),
    }
}

/// The summary's buttons: yes, and change something.
pub(crate) fn confirm_buttons(texts: &Texts) -> Vec<Json> {
    vec![
        json!({ "id": YES, "title": texts.yes_button }),
        json!({ "id": CHANGE, "title": texts.change_button }),
    ]
}

/// The ids of the summary's buttons, and of a field offered to change (`change:<field>`).
pub(crate) const YES: &str = "yes";
pub(crate) const CHANGE: &str = "change";
pub(crate) const CHANGE_FIELD: &str = "change:";

/// The fields a person may choose to change, as buttons: each one that has a question.
pub(crate) fn change_buttons(step: &IntakeStep) -> Vec<Json> {
    step.fields
        .iter()
        .filter(|f| f.ask.is_some())
        .map(|f| json!({ "id": format!("{CHANGE_FIELD}{}", f.name), "title": f.label }))
        .collect()
}

/// The reply with its choices written out, for a channel with no buttons: "How urgent is it? (Emergency, Soon)".
pub(crate) fn with_choices(reply: &str, buttons: &[Json]) -> String {
    let titles: Vec<&str> = buttons
        .iter()
        .filter_map(|b| b.get("title").and_then(Json::as_str))
        .collect();
    if titles.is_empty() {
        reply.to_owned()
    } else {
        format!("{reply} ({})", titles.join(", "))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn field(kind: FieldKind) -> Field {
        Field {
            name: "f".into(),
            label: "F".into(),
            ask: Some("F?".into()),
            kind,
            required: true,
            description: None,
        }
    }

    #[test]
    fn words_and_choices_are_compared_with_case_spaces_and_marks_aside() {
        let choices: Vec<String> = ["Emergency", "Soon", "Can wait"].map(String::from).to_vec();
        assert_eq!(choice_of(&choices, "  can WAIT! "), Some("Can wait".into()));
        assert_eq!(choice_of(&choices, "canwait"), Some("Can wait".into()));
        assert_eq!(choice_of(&choices, "later"), None);
        assert_eq!(choice_of(&choices, "   "), None);
        assert!(is_one_of(&[plain("start over")], "Start over."));
        assert!(!is_one_of(&[plain("start over")], "start"));
    }

    #[test]
    fn values_are_checked_against_their_fields() {
        let choice = field(FieldKind::Choice(vec!["Plumbing".into(), "Heating".into()]));
        assert_eq!(check(&choice, &json!(" plumbing ")), Ok(json!("Plumbing")));
        assert!(
            check(&choice, &json!("Roof"))
                .unwrap_err()
                .contains("not one of Plumbing, Heating")
        );
        assert_eq!(check(&field(FieldKind::Number), &json!("2.5")), Ok(json!(2.5)));
        assert!(check(&field(FieldKind::Number), &json!("lots")).is_err());
        assert_eq!(check(&field(FieldKind::Integer), &json!(3.0)), Ok(json!(3)));
        assert_eq!(check(&field(FieldKind::Integer), &json!("12")), Ok(json!(12)));
        assert!(check(&field(FieldKind::Integer), &json!(2.5)).is_err());
        assert_eq!(check(&field(FieldKind::Boolean), &json!("Yes")), Ok(json!(true)));
        assert_eq!(
            check(&field(FieldKind::Date), &json!("2026-12-14")),
            Ok(json!("2026-12-14"))
        );
        assert!(check(&field(FieldKind::Date), &json!("next Tuesday")).is_err());
        assert_eq!(check(&field(FieldKind::Text), &json!(12)), Ok(json!("12")));
        assert!(check(&field(FieldKind::Text), &json!("  ")).is_err());
        assert_eq!(
            check(&field(FieldKind::File), &json!({ "id": "m1" })),
            Ok(json!({ "id": "m1" }))
        );
    }

    #[test]
    fn a_reply_is_worded_piece_by_piece_and_its_values_are_left_as_they_are() {
        let mut reply = Reply::default();
        reply.say("Sorry.").say("Which unit?");
        reply.put("\n12", false);
        assert_eq!(reply.text(), "Sorry. Which unit?\n12");
        assert_eq!(reply.wordable(), ["Sorry.", "Which unit?"]);
        let worded = reply.worded(&["Perdón.".into(), "¿Qué unidad?".into()]);
        assert_eq!(worded.text(), "Perdón. ¿Qué unidad?\n12");
    }
}
