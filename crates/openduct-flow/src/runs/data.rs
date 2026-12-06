// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's own data: a few named values a `run_data` step saves with the run - an order's number, a customer's id -
//! so its runs can be found by them. They are kept in the run's record (`data`) and shown with it, even by a workflow
//! that hides its runs' values: they are what its maker chose to find runs by.

use std::collections::BTreeMap;

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json};

use crate::template::Template;

/// The most names a run saves.
pub const MAX_NAMES: usize = 10;
/// The longest name, in characters.
pub const MAX_NAME: usize = 50;
/// The longest value, in characters: a longer one is cut short.
pub const MAX_VALUE: usize = 255;

/// A `run_data` step: each name and the text it saves.
#[derive(Debug, Clone)]
pub struct RunData {
    pub fields: Vec<(String, Template)>,
}

/// Whether a name is one a run's data takes: letters, digits, `_` and `-`, starting with a letter.
pub fn name_ok(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && name.chars().count() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Reads a `run_data` step's settings: names and their text.
pub(crate) fn read(
    body: &Json,
    at: &str,
    template: impl Fn(&Json, &str) -> Result<Template, String>,
) -> Result<RunData, String> {
    let fields = body.as_object().filter(|f| !f.is_empty()).ok_or_else(|| {
        format!("{at}: names and the text each saves, as {{ order: \"{{{{ value.id }}}}\" }}")
    })?;
    if fields.len() > MAX_NAMES {
        return Err(format!("{at}: at most {MAX_NAMES} names"));
    }
    let mut out = Vec::with_capacity(fields.len());
    for (name, value) in fields {
        if !name_ok(name) {
            return Err(format!(
                "{at}.{name}: a name of letters, digits, '_' and '-', starting with a letter, at most {MAX_NAME}"
            ));
        }
        out.push((name.clone(), template(value, &format!("{at}.{name}"))?));
    }
    Ok(RunData { fields: out })
}

/// The values a `run_data` step saves: its result.
pub(crate) fn run(step: &RunData, env: &Env<'_>) -> Result<Value, String> {
    let mut out = openduct_expr::Record::new();
    for (name, template) in &step.fields {
        let text = template.render(env).map_err(|e| format!("{name}: {e}"))?;
        out.insert(name.clone(), Value::text(cut(&text).as_str()));
    }
    Ok(Value::record(out))
}

fn cut(text: &str) -> String {
    text.chars().take(MAX_VALUE).collect()
}

/// A run's data, from the results of its `run_data` steps (`(kind, result)` in the order they ran): a later value of a
/// name replaces an earlier one; past [`MAX_NAMES`] names, new names are not taken.
pub(crate) fn of<'a>(steps: impl Iterator<Item = (&'a str, &'a Value)>) -> Option<Json> {
    let mut data: BTreeMap<String, String> = BTreeMap::new();
    for (kind, result) in steps {
        let Value::Record(fields) = result else {
            continue;
        };
        if kind != "run_data" {
            continue;
        }
        for (name, value) in fields.iter() {
            if data.len() >= MAX_NAMES && !data.contains_key(name) {
                continue;
            }
            data.insert(name.clone(), cut(&crate::template::as_text(value)));
        }
    }
    (!data.is_empty()).then(|| {
        Json::Object(
            data.into_iter()
                .map(|(k, v)| (k, Json::String(v)))
                .collect::<Map<_, _>>(),
        )
    })
}

/// Whether a run (as its history keeps it) has every value `wanted` names: each the same text, letter case aside.
pub fn matches(run: &Json, wanted: &[(String, String)]) -> bool {
    wanted.iter().all(|(name, value)| {
        run.pointer(&format!("/data/{name}"))
            .and_then(Json::as_str)
            .is_some_and(|v| v.eq_ignore_ascii_case(value.trim()))
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    #[test]
    fn a_runs_data_is_its_run_data_steps_results_the_last_value_kept() {
        let a = Value::from_json(&json!({ "order": "A-1", "customer": "c-9" }));
        let b = Value::from_json(&json!({ "order": "A-2" }));
        let other = Value::from_json(&json!({ "order": "not data" }));
        let data = of([("run_data", &a), ("set", &other), ("run_data", &b)].into_iter()).unwrap();
        assert_eq!(data, json!({ "order": "A-2", "customer": "c-9" }));
        assert_eq!(of([("set", &other)].into_iter()), None);
    }

    #[test]
    fn a_run_keeps_at_most_ten_names_and_short_values() {
        let many: Map<String, Json> = (0..12)
            .map(|i| (format!("n{i:02}"), json!("x".repeat(300))))
            .collect();
        let v = Value::from_json(&Json::Object(many));
        let data = of([("run_data", &v)].into_iter()).unwrap();
        let fields = data.as_object().unwrap();
        assert_eq!(fields.len(), MAX_NAMES);
        assert_eq!(fields["n00"].as_str().unwrap().len(), MAX_VALUE);
    }

    #[test]
    fn runs_are_found_by_their_data() {
        let run = json!({ "data": { "order": "A-1", "customer": "C-9" } });
        assert!(matches(&run, &[("customer".to_owned(), "c-9".to_owned())]));
        assert!(matches(&run, &[]));
        assert!(!matches(&run, &[("order".to_owned(), "A-2".to_owned())]));
        assert!(!matches(&json!({}), &[("order".to_owned(), "A-1".to_owned())]));
    }

    #[test]
    fn names_are_checked() {
        assert!(name_ok("order_id") && name_ok("Order-2"));
        assert!(!name_ok("2nd") && !name_ok("a b") && !name_ok("") && !name_ok(&"a".repeat(51)));
    }
}
