// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The parts of the schema that come from definitions: the model steps' fields ([`crate::apps::APPS`]), and each
//! app's actions, inputs, sign-ins and triggers ([`crate::app_files`]) - as the reader holds a step or a trigger to
//! them.

use serde_json::{Map, Value as Json, json};

use crate::app_files::{AppDef, Input, triggers::TriggerDef};

/// A model's step (`ai`, `embed`, ...) and its schema: its fields and its credential, those without `?` needed. The
/// `ai` step also takes a `schema` its answer must meet, read apart, so its settings are left open.
pub(super) fn model_steps() -> Vec<(String, Json)> {
    crate::apps::APPS
        .iter()
        .map(|app| {
            let mut properties = Map::new();
            properties.insert(
                "credential".to_owned(),
                json!({ "type": "string", "description": credential_said(app.credentials) }),
            );
            let mut required = vec![json!("credential")];
            for field in app.fields {
                let name = field.trim_end_matches('?');
                properties.insert(name.to_owned(), json!({}));
                if !field.ends_with('?') {
                    required.push(json!(name));
                }
            }
            let mut schema = json!({
                "description": format!("{}. See {}, or openduct reference {}.", label_of(app.kind), page_of(app.kind), app.kind),
                "type": "object",
                "properties": properties,
                "required": required,
            });
            if app.kind != "ai"
                && let Some(fields) = schema.as_object_mut()
            {
                fields.insert("additionalProperties".to_owned(), json!(false));
            }
            (app.kind.to_owned(), schema)
        })
        .collect()
}

fn label_of(kind: &str) -> &'static str {
    super::STEPS_SAID
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map_or("A model's step", |(_, label, _)| label)
}

fn page_of(kind: &str) -> &'static str {
    super::STEPS_SAID
        .iter()
        .find(|(k, _, _)| *k == kind)
        .map_or("docs/ai-steps.md", |(_, _, page)| page)
}

fn credential_said(kinds: &[&str]) -> String {
    format!(
        "The name of a credential of the workspace, of kind {}: never the secret itself.",
        kinds.join(" or ")
    )
}

/// Every app, sorted by id.
fn apps() -> Vec<&'static AppDef> {
    let mut all = crate::app_files::all();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    all
}

/// What an app is, for the editor: its name, what it does, and where its own documentation is.
fn app_said(app: &AppDef) -> String {
    let mut said = format!("{}: {}", app.name, app.description.trim());
    if let Some(docs) = app.docs.as_deref().filter(|d| !d.is_empty()) {
        said.push_str(&format!(" ({docs})"));
    }
    said.push_str(&format!(". openduct app show {} lists its actions.", app.id));
    said
}

/// What an input of a step's action takes: its kind's value, or a formula (`{{ ... }}`) worked out when the step runs.
fn input_type(input: &Input) -> Json {
    match input.kind.as_str() {
        "number" => json!(["number", "string", "null"]),
        "boolean" => json!(["boolean", "string", "null"]),
        "list" => json!(["array", "string", "null"]),
        "record" => json!(["object", "string", "null"]),
        _ => json!(["string", "number", "boolean", "null"]),
    }
}

/// An input, as an editor shows it.
fn input_said(input: &Input) -> String {
    let mut said = input.label.trim().to_owned();
    let more = input.description.trim();
    if !more.is_empty() && more != said {
        if !said.is_empty() {
            said.push_str(": ");
        }
        said.push_str(more);
    }
    let kind = if input.kind.is_empty() {
        "text"
    } else {
        input.kind.as_str()
    };
    format!("{said} ({kind}{})", if input.required { ", needed" } else { "" })
}

/// The steps of the apps that have actions: `<app>: {credential, action, and the action's inputs}`.
pub(super) fn app_steps() -> Vec<(String, Json)> {
    apps()
        .into_iter()
        .filter(|app| !app.actions.is_empty())
        .map(|app| (app.id.clone(), app_step(app)))
        .collect()
}

fn app_step(app: &AppDef) -> Json {
    let names: Vec<&str> = app.actions.iter().map(|(n, _)| n.as_str()).collect();
    let kinds: Vec<&str> = app.sign_ins.iter().map(|s| s.id.as_str()).collect();
    let mut properties = Map::new();
    properties.insert(
        "action".to_owned(),
        json!({ "enum": names, "description": match &app.default_action {
            Some(d) => format!("What the step does: one of {}'s actions ({d} when left out).", app.name),
            None => format!("What the step does: one of {}'s actions.", app.name),
        } }),
    );
    properties.insert(
        "credential".to_owned(),
        json!({ "type": "string", "description": credential_said(&kinds) }),
    );
    // Each action's inputs, when the step names it - or names none, for the app's default action.
    let mut each = Vec::new();
    for (name, action) in &app.actions {
        let (mut own, needed) = inputs(&action.inputs, &mut properties);
        own.insert("action".to_owned(), json!({}));
        own.insert("credential".to_owned(), json!({}));
        let default = app.default_action.as_deref() == Some(name.as_str());
        let named = if default {
            json!({ "properties": { "action": { "const": name } } })
        } else {
            json!({ "properties": { "action": { "const": name } }, "required": ["action"] })
        };
        each.push(json!({
            "if": named,
            "then": { "properties": own, "required": needed, "additionalProperties": false },
        }));
    }
    let mut required = Vec::new();
    if !app.open {
        required.push(json!("credential"));
    }
    if app.action(None).is_none() {
        required.push(json!("action"));
    }
    json!({
        "description": app_said(app),
        "type": "object",
        "properties": properties,
        "required": required,
        "allOf": each,
    })
}

/// An action's (or a trigger's) inputs: each with what it takes, and those needed; each is added to `shown` too, the
/// names an editor offers whatever the action.
fn inputs(of: &[Input], shown: &mut Map<String, Json>) -> (Map<String, Json>, Vec<Json>) {
    let mut own = Map::new();
    let mut needed = Vec::new();
    for input in of {
        own.insert(input.name.clone(), json!({ "type": input_type(input) }));
        shown
            .entry(input.name.clone())
            .or_insert_with(|| json!({ "description": input_said(input) }));
        if input.required {
            needed.push(json!(input.name));
        }
    }
    (own, needed)
}

/// The triggers of the apps that have any: `<app>: {when, credential, and the trigger's settings}`.
pub(super) fn app_triggers() -> Vec<(String, Json)> {
    apps()
        .into_iter()
        .filter(|app| !app.triggers.is_empty())
        .map(|app| (app.id.clone(), app_trigger(app)))
        .collect()
}

fn app_trigger(app: &AppDef) -> Json {
    let names: Vec<&str> = app.triggers.iter().map(|(n, _)| n.as_str()).collect();
    let kinds: Vec<&str> = app.sign_ins.iter().map(|s| s.id.as_str()).collect();
    let mut properties = Map::new();
    properties.insert(
        "when".to_owned(),
        json!({ "enum": names, "description": format!("Which of {}'s triggers starts the run.", app.name) }),
    );
    properties.insert(
        "credential".to_owned(),
        json!({ "type": "string", "description": credential_said(&kinds) }),
    );
    let only_one = app.triggers.len() == 1;
    let each: Vec<Json> = app
        .triggers
        .iter()
        .map(|(name, trigger)| trigger_settings(name, trigger, only_one, &mut properties))
        .collect();
    let mut required = vec![json!("credential")];
    if !only_one {
        required.push(json!("when"));
    }
    json!({
        "description": app_said(app),
        "type": "object",
        "properties": properties,
        "required": required,
        "allOf": each,
    })
}

/// A trigger's settings, when `when` names it (or names none, for an app's only trigger).
fn trigger_settings(name: &str, trigger: &TriggerDef, only_one: bool, shown: &mut Map<String, Json>) -> Json {
    let (mut own, needed) = inputs(&trigger.inputs, shown);
    // A trigger's settings are values, not formulas: there is no event yet to work them out of.
    for input in &trigger.inputs {
        if !matches!(input.kind.as_str(), "list" | "record") {
            own.insert(
                input.name.clone(),
                json!({ "type": ["string", "number", "boolean", "null"] }),
            );
        }
    }
    own.insert("when".to_owned(), json!({}));
    own.insert("credential".to_owned(), json!({}));
    if trigger.polls().is_some() {
        own.insert("every".to_owned(), json!({ "type": "string" }));
        own.insert("max_items".to_owned(), json!({ "type": "integer", "minimum": 1 }));
        for (setting, said) in [
            ("every", "How often it asks the app, as 5m or 1h: from 1m to 1d."),
            ("max_items", "How many items one asking runs at most."),
        ] {
            shown
                .entry(setting.to_owned())
                .or_insert_with(|| json!({ "description": said }));
        }
    }
    // Its events lined up by who sent them (model/lane.rs): written beside the trigger's own settings.
    for (setting, shape, said) in [
        (
            "key",
            json!({ "type": "string" }),
            "Who sent an event, as a formula over it in {{ }}: one sender's runs go one after another.",
        ),
        (
            "gather",
            json!({ "anyOf": [
                { "type": "boolean" },
                { "type": "object", "additionalProperties": false, "properties": {
                    "wait": { "type": "string" }, "most": { "type": "string" }, "text": { "type": "string" },
                    "max_events": { "type": "integer", "minimum": 1 },
                } },
            ] }),
            "A sender's quick messages gathered into one run: true, or { wait: 4s, most: 30s, max_events: 20 }.",
        ),
        (
            "one_at_a_time",
            json!({ "type": "boolean" }),
            "A sender's run that waits still holds the sender: what they send meanwhile runs after it.",
        ),
    ] {
        own.insert(setting.to_owned(), shape);
        shown
            .entry(setting.to_owned())
            .or_insert_with(|| json!({ "description": said }));
    }
    let named = if only_one {
        json!({ "properties": { "when": { "const": name } } })
    } else {
        json!({ "properties": { "when": { "const": name } }, "required": ["when"] })
    };
    json!({
        "if": named,
        "then": { "properties": own, "required": needed, "additionalProperties": false },
    })
}
