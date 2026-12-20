// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an approval's message shows of what is approved (`show:`): named fields only, each with a label and, when it
//! says, a format - "When: Tue 15 Dec, 10:00 (Europe/Madrid)". An agent's `approve.show` names the arguments of the
//! call it asks to make, the values the model gave, which are the ones the call runs with; an approval step's
//! `via.show` names fields of the run's `value`. Off unless named: a message posted to a channel shows nothing of
//! what the run read but what is named, never all of it. A field not given shows "(not given)".

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json};

use crate::template::{Format, Template};

/// The most fields a message shows.
const MOST: usize = 12;
/// The longest label.
const MAX_LABEL: usize = 60;
/// The longest a field's words are, in the message.
const MAX_SHOWN: usize = 300;
/// What a field the call or the value does not have shows.
pub(crate) const NOT_GIVEN: &str = "(not given)";

/// A field a message shows.
#[derive(Debug, Clone)]
pub struct Show {
    /// Its name, or a dotted path in the arguments (`attendee.email`).
    pub field: String,
    pub label: String,
    /// How it is written: `arg` is its value, `args` all of them.
    format: Option<Template>,
}

/// Reads `show`: a list of `{field, label, format}` (or of field names); `how` says what its `{{ }}` hold.
pub(crate) fn read(source: Option<&Json>, at: &str, how: (&str, Format)) -> Result<Vec<Show>, String> {
    let list = match source {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Array(list)) if !list.is_empty() && list.len() <= MOST => list,
        Some(_) => {
            return Err(format!(
                "{at}: 1 to {MOST} fields the message shows, as [{{field: start, label: When}}]"
            ));
        }
    };
    list.iter()
        .enumerate()
        .map(|(i, item)| {
            let at = format!("{at}[{i}]");
            let empty = Map::new();
            let (field, s) = match item {
                Json::String(f) => (f.as_str(), &empty),
                Json::Object(s) => (s.get("field").and_then(Json::as_str).unwrap_or_default(), s),
                _ => return Err(format!("{at}: {{field: start, label: When}}")),
            };
            if let Some(k) = s
                .keys()
                .find(|k| !["field", "label", "format"].contains(&k.as_str()))
            {
                return Err(format!(
                    "{at}.{k}: not a setting of a field shown (field, label, format)"
                ));
            }
            let named = !field.is_empty()
                && field
                    .split('.')
                    .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
            if !named {
                return Err(format!(
                    "{at}.field: the name of one field (or a path such as attendee.email): never all of them"
                ));
            }
            let label = match s.get("label") {
                None => field.to_owned(),
                Some(Json::String(l)) if !l.trim().is_empty() && l.chars().count() <= MAX_LABEL => l.clone(),
                Some(_) => return Err(format!("{at}.label: 1 to {MAX_LABEL} characters")),
            };
            let format = match s.get("format") {
                None => None,
                Some(Json::String(f)) => {
                    Some(Template::read(f, how.0, how.1).map_err(|e| format!("{at}.format: {e}"))?)
                }
                Some(_) => return Err(format!("{at}.format: how it is written, as {{{{ arg }}}}")),
            };
            Ok(Show {
                field: field.to_owned(),
                label,
                format,
            })
        })
        .collect()
}

/// The field at a dotted path, when it is given (not missing, null or empty).
fn field_of<'a>(args: &'a Json, path: &str) -> Option<&'a Json> {
    let found = path.split('.').try_fold(args, |at, part| at.get(part))?;
    match found {
        Json::Null => None,
        Json::String(s) if s.trim().is_empty() => None,
        other => Some(other),
    }
}

/// The lines a message shows, `Label: words`, from `args` - a call's arguments, or a run's value.
pub(crate) fn lines(show: &[Show], args: &Json, env: &Env<'_>) -> Result<String, String> {
    let all = Value::from_json(args);
    let mut out = Vec::with_capacity(show.len());
    for s in show {
        let words = match field_of(args, &s.field) {
            None => NOT_GIVEN.to_owned(),
            Some(given) => match &s.format {
                Some(format) => {
                    let mut names = env.names.to_vec();
                    names.push(("arg".to_owned(), Value::from_json(given)));
                    names.push(("args".to_owned(), all.clone()));
                    let shown = Env {
                        value: env.value,
                        message: env.message,
                        names: &names,
                    };
                    format
                        .render(&shown)
                        .map_err(|e| format!("show {}: {e}", s.field))?
                }
                None => crate::template::as_text(&Value::from_json(given)),
            },
        };
        out.push(format!("{}: {}", s.label, super::cut(words.trim(), MAX_SHOWN)));
    }
    Ok(out.join("\n"))
}

/// The fields shown, by name, as the run's history records them.
pub(crate) fn named(show: &[Show]) -> Vec<String> {
    show.iter().map(|s| s.field.clone()).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    fn shown(source: Json, args: Json) -> String {
        let show = read(
            Some(&source),
            "approve.show",
            (openduct_expr::DEFAULT, Format::Formulas),
        )
        .unwrap();
        let value = Value::Null;
        lines(&show, &args, &Env::of(&value)).unwrap()
    }

    #[test]
    fn named_fields_are_shown_with_their_labels_and_formats_and_a_missing_one_says_so() {
        let args = json!({ "title": "Intro call", "start": "2026-12-15T09:00:00Z", "timezone": "Europe/Madrid",
            "attendee_name": "", "attendee": { "email": "ana@example.com" }, "notes": "private" });
        let text = shown(
            json!([
                { "field": "title", "label": "What" },
                { "field": "start", "label": "When",
                  "format": r#"{{ Text(DateTimeValue(arg), "EEE d MMM, HH:mm", { timeZone: args.timezone }) }} ({{ args.timezone }})"# },
                { "field": "attendee_name", "label": "With" },
                { "field": "attendee.email", "label": "Invite goes to" },
            ]),
            args,
        );
        assert_eq!(
            text,
            "What: Intro call\nWhen: Tue 15 Dec, 10:00 (Europe/Madrid)\nWith: (not given)\nInvite goes to: ana@example.com"
        );
        assert!(!text.contains("private"), "only the fields named");
        assert_eq!(
            shown(json!(["title"]), json!({ "title": "Intro" })),
            "title: Intro"
        );
    }

    #[test]
    fn show_names_fields_never_all_of_them() {
        let wrong = |source: Json| {
            read(
                Some(&source),
                "approve.show",
                (openduct_expr::DEFAULT, Format::Formulas),
            )
            .unwrap_err()
        };
        assert!(wrong(json!([{ "field": "*" }])).contains("never all of them"));
        assert!(wrong(json!([{ "field": "" }])).contains("never all of them"));
        assert!(wrong(json!("title")).contains("1 to 12 fields"));
        assert!(wrong(json!([{ "field": "a", "colour": "red" }])).contains("not a setting"));
    }
}
