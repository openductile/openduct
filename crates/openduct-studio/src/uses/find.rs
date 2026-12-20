// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What one workflow's definition uses of its workspace, by name: credentials, lookup files, data tables and other
//! workflows (as a push checks them, [`crate::workflow_files::needs`]), and beside them the apps its steps and its
//! trigger are, the variables its formulas read (`vars.region`, `vars["region"]`), and the topics it reads (its
//! trigger) and writes (its topic steps). A name worked out in the run (a formula) is not known here.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

/// How deep a definition is followed.
const MAX_DEPTH: usize = 80;
/// The most names of each kind kept for one workflow.
const MAX_NAMES: usize = 500;

/// What a workflow uses, by kind.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Uses {
    pub credentials: BTreeSet<String>,
    pub apps: BTreeSet<String>,
    /// Other workflows it runs, or whose failures start it: by id or by name, as written.
    pub workflows: BTreeSet<String>,
    pub variables: BTreeSet<String>,
    pub topics_read: BTreeSet<String>,
    pub topics_written: BTreeSet<String>,
    pub tables: BTreeSet<String>,
    pub files: BTreeSet<String>,
}

/// What `definition` uses; `is_app` says whether a step's kind is an app.
pub(crate) fn uses(definition: &Value, is_app: &dyn Fn(&str) -> bool) -> Uses {
    let needs = crate::workflow_files::needs(definition);
    let mut out = Uses {
        credentials: needs.credentials,
        workflows: needs.workflows,
        tables: needs.tables,
        files: needs.files,
        ..Uses::default()
    };
    // Its one trigger, or each of its several (`triggers:`).
    let several = definition.get("triggers").and_then(Value::as_array);
    for trigger in definition
        .get("trigger")
        .into_iter()
        .chain(several.into_iter().flatten())
    {
        if let Some(name) = trigger.get("topic").and_then(|t| t.get("name")).and_then(literal) {
            out.topics_read.insert(name.to_owned());
        }
        kinds_of(trigger, is_app, &mut out.apps);
    }
    walk(definition.get("steps"), None, is_app, &mut out, 0);
    strings(definition, &mut out.variables, 0);
    out
}

fn literal(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !openduct_flow::is_worked_out(s))
}

fn kinds_of(item: &Value, is_app: &dyn Fn(&str) -> bool, into: &mut BTreeSet<String>) {
    if let Value::Object(fields) = item {
        for key in fields.keys() {
            if into.len() < MAX_NAMES && is_app(key) {
                into.insert(key.clone());
            }
        }
    }
}

/// Steps, and everything inside them: an item of a list is a step (or a tool, or a case) whose kind may be an app;
/// a `topic` setting with a `name` is a topic written.
fn walk(
    value: Option<&Value>,
    key: Option<&str>,
    is_app: &dyn Fn(&str) -> bool,
    out: &mut Uses,
    depth: usize,
) {
    let Some(value) = value else { return };
    if depth > MAX_DEPTH {
        return;
    }
    match value {
        Value::Array(items) => {
            for item in items {
                kinds_of(item, is_app, &mut out.apps);
                walk(Some(item), key, is_app, out, depth + 1);
            }
        }
        Value::Object(fields) => {
            if key == Some("topic")
                && let Some(name) = fields.get("name").and_then(literal)
                && out.topics_written.len() < MAX_NAMES
            {
                out.topics_written.insert(name.to_owned());
            }
            for (k, v) in fields {
                walk(Some(v), Some(k), is_app, out, depth + 1);
            }
        }
        _ => {}
    }
}

/// The variables every text of the definition reads.
fn strings(value: &Value, into: &mut BTreeSet<String>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    match value {
        Value::String(s) => variables_in(s, into),
        Value::Array(items) => items.iter().for_each(|i| strings(i, into, depth + 1)),
        Value::Object(fields) => fields.values().for_each(|v| strings(v, into, depth + 1)),
        _ => {}
    }
}

/// `vars.name` and `vars["name"]` (or `'name'`) in a text, where `vars` is a whole word.
pub(crate) fn variables_in(text: &str, into: &mut BTreeSet<String>) {
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut rest = text;
    let mut before: Option<char> = None;
    while let Some(at) = rest.find("vars") {
        let (head, tail) = rest.split_at(at);
        let prior = head.chars().next_back().or(before);
        let after = tail.get(4..).unwrap_or_default();
        if !prior.is_some_and(|c| ident(c) || c == '.') {
            let name: Option<String> = if let Some(dotted) = after.strip_prefix('.') {
                Some(dotted.chars().take_while(|c| ident(*c)).collect())
            } else if let Some(bracket) = after.strip_prefix('[') {
                let quote = bracket.chars().next().filter(|q| *q == '"' || *q == '\'');
                quote.and_then(|q| {
                    let inner = bracket.get(1..).unwrap_or_default();
                    inner
                        .find(q)
                        .map(|end| inner.get(..end).unwrap_or_default().to_owned())
                })
            } else {
                None
            };
            if let Some(name) = name.filter(|n| {
                !n.is_empty() && n.chars().all(ident) && n.chars().next().is_some_and(|c| !c.is_ascii_digit())
            }) && into.len() < MAX_NAMES
            {
                into.insert(name);
            }
        }
        before = Some('s');
        rest = after;
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn apps(kind: &str) -> bool {
        matches!(kind, "slack" | "whatsapp" | "hubspot")
    }

    #[test]
    fn a_definition_s_uses_are_found_by_kind() {
        let definition = json!({
            "name": "Orders", "format": 2,
            "trigger": { "whatsapp": { "when": "new_message", "credential": "wa" } },
            "steps": [
                { "name": "rate", "lookup": { "file": "/rates.csv", "key": "{{ value.region }}" } },
                { "name": "check", "if": { "when": "{{ value.total > Value(vars.free_over) }}",
                    "then": [ { "name": "tell", "slack": { "action": "send", "credential": "slack-bot",
                        "text": "{{ vars[\"region\"] }} and {{ myvars.x }} and {{ vars.region }}" } } ],
                    "else": [ { "name": "run", "run_workflow": { "workflow": "Refunds" } } ] } },
                { "name": "out", "topic": { "name": "orders.done", "value": "{{ value }}" } },
                { "name": "keep", "table": { "name": "orders", "action": "insert" } },
                { "name": "agent", "agent": { "credential": "openai", "tools": [ { "hubspot": { "action": "find" } } ] } },
                { "name": "dyn", "http": { "credential": "{{ vars.which }}" } }
            ]
        });
        let u = uses(&definition, &apps);
        let set = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<BTreeSet<_>>();
        assert_eq!(
            u.credentials,
            set(&["openai", "slack-bot", "wa"]),
            "a formula's credential is not known here"
        );
        assert_eq!(u.apps, set(&["hubspot", "slack", "whatsapp"]));
        assert_eq!(u.workflows, set(&["Refunds"]));
        assert_eq!(u.variables, set(&["free_over", "region", "which"]));
        assert_eq!(u.topics_written, set(&["orders.done"]));
        assert!(u.topics_read.is_empty());
        assert_eq!(u.tables, set(&["orders"]));
        assert_eq!(u.files, set(&["/rates.csv"]));
    }

    #[test]
    fn a_topic_trigger_is_a_topic_read() {
        let u = uses(
            &json!({ "name": "x", "trigger": { "topic": { "name": "orders.done" } }, "steps": [] }),
            &apps,
        );
        assert_eq!(u.topics_read.into_iter().collect::<Vec<_>>(), ["orders.done"]);
    }

    #[test]
    fn each_of_several_triggers_counts_its_topic_its_app_and_its_credential() {
        let u = uses(
            &json!({ "name": "x", "triggers": [
                { "name": "feed", "topic": { "name": "orders.done" } },
                { "name": "chat", "slack": { "when": "message", "credential": "slack-bot" } },
                { "name": "hook", "webhook": {} }
            ], "steps": [] }),
            &apps,
        );
        assert_eq!(u.topics_read.into_iter().collect::<Vec<_>>(), ["orders.done"]);
        assert_eq!(u.apps.into_iter().collect::<Vec<_>>(), ["slack"]);
        assert_eq!(u.credentials.into_iter().collect::<Vec<_>>(), ["slack-bot"]);
    }

    #[test]
    fn variables_are_read_as_formulas_write_them() {
        let mut found = BTreeSet::new();
        variables_in(
            "vars.a vars['b'] vars[\"c\"] myvars.d x.vars.e vars.1f vars[k] vars. varsx.y",
            &mut found,
        );
        assert_eq!(found.into_iter().collect::<Vec<_>>(), ["a", "b", "c"]);
    }
}
