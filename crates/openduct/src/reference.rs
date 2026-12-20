// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct reference` and `openduct app show`: what someone - or an AI coding assistant - writing a workflow file
//! needs to know, printed from public sources only: the workflow reader's own lists and the documentation pages they
//! name ([`openduct_flow::file_schema`]), the apps' definitions (`apps/<id>/app.yaml`, [`openduct_flow::app_files`]),
//! and real steps of the templates this program carries, each a tested example.

use std::collections::BTreeMap;
use std::path::PathBuf;

use clap::Args;
use openduct_flow::app_files::{self, AppDef, Input};
use openduct_flow::file_schema::{HELD, Held, SETTINGS_SAID, STEP_SETTINGS_SAID, STEPS_SAID, TRIGGERS_SAID};
use serde_json::{Map, Value, json};

#[derive(Debug, Args)]
pub(crate) struct ReferenceArgs {
    /// What to show: nothing for the file's settings and an overview, `steps`, `triggers`, `apps`, a kind of step
    /// or trigger (`for_each`, `schedule`), or an app's id.
    pub topic: Option<String>,
    /// Print JSON instead of lines for people.
    #[arg(long)]
    pub json: bool,
    /// A folder of apps of your own (`<dir>/<id>/app.yaml`), shown beside those OpenDuct comes with.
    #[arg(long, env = "OPENDUCT_APPS_DIR")]
    pub apps_dir: Option<PathBuf>,
}

/// How formulas are written, in a few lines: each claim run (crates/openduct/tests/coding_assistant.rs).
pub(crate) const FORMULAS: &str = "With format: 2 at the top of the file, a text field (a URL, a message, a \
subject) is text, with formulas between {{ and }}: \"Order {{ value.id }} is late\". A value that is not text - a \
condition (where, an if's when), a set step's values, a loop's items - is one formula in braces and nothing else: \
where: \"{{ value.total > 100 }}\", set: { label: '{{ \"Order \" & value.id }}' }. Text inside a formula is in \
double quotes, and & joins. Never write a formula without braces, and never start one with =. A formula reads \
value (the record the run started with; its fields by name too), steps.<name> (what an earlier step gave), item \
and index (in a loop) and trigger (how the run started). See docs/formula-guide.md.";

pub(crate) fn command(args: &ReferenceArgs) -> Result<(), String> {
    if let Some(dir) = &args.apps_dir {
        app_files::add_dir(dir)?;
    }
    println!("{}", text(args.topic.as_deref(), args.json)?);
    Ok(())
}

/// What `openduct reference <topic>` prints.
pub(crate) fn text(topic: Option<&str>, as_json: bool) -> Result<String, String> {
    Ok(match topic {
        None => overview(as_json),
        Some("steps") => steps(as_json),
        Some("triggers") => triggers(as_json),
        Some("apps") => apps(as_json),
        Some(topic) => return one(topic, as_json),
    })
}

/// A kind of step or trigger, or an app.
fn one(topic: &str, as_json: bool) -> Result<String, String> {
    let step = STEPS_SAID.iter().find(|(k, _, _)| *k == topic);
    let trigger = TRIGGERS_SAID.iter().find(|(k, _, _)| *k == topic);
    if step.is_none() && trigger.is_none() {
        return app_text(topic, as_json);
    }
    let examples = Examples::of_templates();
    let mut parts = Vec::new();
    if let Some((kind, label, page)) = step {
        parts.push(step_of(kind, label, page, &examples));
    }
    if let Some((kind, label, page)) = trigger {
        parts.push(trigger_of(kind, label, page, &examples));
    }
    if as_json {
        return Ok(Value::Array(parts).to_string());
    }
    let said: Vec<String> = parts.iter().map(said_of).collect();
    Ok(said.join("\n\n"))
}

fn overview(as_json: bool) -> String {
    let steps: Vec<&str> = STEPS_SAID.iter().map(|(k, _, _)| *k).collect();
    let triggers: Vec<&str> = TRIGGERS_SAID.iter().map(|(k, _, _)| *k).collect();
    if as_json {
        let pairs = |list: &[(&str, &str)]| -> Vec<Value> {
            list.iter()
                .map(|(name, said)| json!({ "name": name, "said": said }))
                .collect()
        };
        return json!({
            "settings": pairs(SETTINGS_SAID), "formulas": FORMULAS, "triggers": triggers, "steps": steps,
            "step_settings": pairs(STEP_SETTINGS_SAID),
        })
        .to_string();
    }
    let mut out = vec![
        "A workflow file is YAML (or JSON). `openduct schema workflow` prints its JSON Schema, for an editor. Its \
         settings:"
            .to_owned(),
    ];
    out.extend(
        SETTINGS_SAID
            .iter()
            .map(|(name, said)| format!("  {name:<17} {said}")),
    );
    out.push(String::new());
    out.push(format!("Formulas. {FORMULAS}"));
    out.push(String::new());
    out.push(format!(
        "Triggers: {}, or an app's own trigger under the app's id. openduct reference triggers",
        triggers.join(", ")
    ));
    out.push(format!(
        "Steps: {}, or an app's action under the app's id. openduct reference steps; openduct reference <kind>",
        steps.join(", ")
    ));
    out.push("Every step may also say:".to_owned());
    out.extend(
        STEP_SETTINGS_SAID
            .iter()
            .map(|(name, said)| format!("  {name:<17} {said}")),
    );
    out.push(String::new());
    out.push(
        "Apps: openduct reference apps lists them; openduct app show <app> shows an app's actions, their inputs, \
         its credentials and its triggers."
            .to_owned(),
    );
    out.push(
        "Check and try a file: openduct workflow check <file>, then openduct workflow test <file> (its sample, \
         nothing sent) or openduct workflow test <file> --cases."
            .to_owned(),
    );
    out.join("\n")
}

fn steps(as_json: bool) -> String {
    let examples = Examples::of_templates();
    let all: Vec<Value> = STEPS_SAID
        .iter()
        .map(|(kind, label, page)| step_of(kind, label, page, &examples))
        .collect();
    if as_json {
        return Value::Array(all).to_string();
    }
    let mut out: Vec<String> = all.iter().map(said_of).collect();
    out.push(format!(
        "\nEvery step may also say: {}. An app's action is a step too: openduct app show <app>.",
        STEP_SETTINGS_SAID
            .iter()
            .map(|(n, _)| *n)
            .collect::<Vec<_>>()
            .join(", ")
    ));
    out.join("\n\n")
}

fn triggers(as_json: bool) -> String {
    let examples = Examples::of_templates();
    let all: Vec<Value> = TRIGGERS_SAID
        .iter()
        .map(|(kind, label, page)| trigger_of(kind, label, page, &examples))
        .collect();
    if as_json {
        return Value::Array(all).to_string();
    }
    let mut out: Vec<String> = all.iter().map(said_of).collect();
    out.push(format!(
        "\nWritten alone, with no settings: {}. An app's own trigger is under the app's id: openduct app show <app>.",
        openduct_flow::TRIGGER_NAMES.join(", ")
    ));
    out.join("\n\n")
}

fn apps(as_json: bool) -> String {
    let mut all = app_files::all();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    if as_json {
        let listed: Vec<Value> = all
            .iter()
            .map(|a| {
                json!({
                    "id": a.id, "name": a.name, "category": a.category, "description": a.description,
                    "actions": a.actions.len(), "triggers": a.triggers.len(),
                })
            })
            .collect();
        return Value::Array(listed).to_string();
    }
    all.iter()
        .map(|a| format!("{} - {} ({}): {}", a.id, a.name, a.category, a.description.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A kind of step: what it is, where it is documented, the settings it takes (a model step's from its definition;
/// another's as the bundled templates give them), and the smallest real example.
fn step_of(kind: &str, label: &str, page: &str, examples: &Examples) -> Value {
    let mut out = json!({ "kind": kind, "is": "step", "label": label, "page": page });
    if let Some(model) = openduct_flow::apps::APPS.iter().find(|a| a.kind == kind) {
        let mut settings =
            vec![json!({ "name": "credential", "needed": true, "kind": model.credentials.join(" or ") })];
        settings.extend(
            model
                .fields
                .iter()
                .map(|f| json!({ "name": f.trim_end_matches('?'), "needed": !f.ends_with('?') })),
        );
        put(&mut out, "settings", Value::Array(settings));
    }
    examples.add_to(&mut out, &Seen::Step(kind.to_owned()));
    out
}

fn trigger_of(kind: &str, label: &str, page: &str, examples: &Examples) -> Value {
    let mut out = json!({ "kind": kind, "is": "trigger", "label": label, "page": page });
    examples.add_to(&mut out, &Seen::Trigger(kind.to_owned()));
    out
}

/// A kind of step or trigger said for people.
fn said_of(v: &Value) -> String {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    let mut out = vec![format!(
        "{}: {} - a {}. See {}.",
        text("kind"),
        text("label"),
        text("is"),
        text("page")
    )];
    if let Some(settings) = v.get("settings").and_then(Value::as_array) {
        let listed: Vec<String> = settings
            .iter()
            .map(|s| {
                let name = s.get("name").and_then(Value::as_str).unwrap_or_default();
                if s.get("needed").and_then(Value::as_bool) == Some(true) {
                    format!("{name} (needed)")
                } else {
                    name.to_owned()
                }
            })
            .collect();
        out.push(format!("  settings, from its definition: {}", listed.join(", ")));
    }
    if let Some(seen) = v.get("seen").and_then(Value::as_object) {
        let listed: Vec<String> = seen.iter().map(|(name, n)| format!("{name} ({n})")).collect();
        out.push(format!(
            "  settings the bundled templates give it, and how many times: {}",
            listed.join(", ")
        ));
    }
    match v.get("example") {
        Some(example) => {
            out.push(format!(
                "  an example, from the template {}:",
                example
                    .get("template")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
            ));
            let yaml = example.get("yaml").and_then(Value::as_str).unwrap_or_default();
            out.extend(yaml.lines().map(|l| format!("    {l}")));
        }
        None => out.push(format!(
            "  no bundled template uses it: {} shows how",
            text("page")
        )),
    }
    out.join("\n")
}

/// What a template's step or trigger is of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Seen {
    Step(String),
    Trigger(String),
}

/// What the bundled templates show of each kind of step and trigger, and of each app: the settings they give it,
/// counted, and the smallest of them, with the template it is from.
#[derive(Debug, Default)]
pub(crate) struct Examples {
    settings: BTreeMap<Seen, BTreeMap<String, usize>>,
    smallest: BTreeMap<Seen, (usize, String, Value)>,
}

impl Examples {
    pub(crate) fn of_templates() -> Self {
        let mut found = Self::default();
        for (id, text) in openduct_studio::bundled_templates() {
            let Ok(definition) = openduct_flow::yaml_to_json(text) else {
                continue;
            };
            match definition.get("trigger") {
                Some(Value::String(name)) => {
                    found.add(id, Seen::Trigger(name.clone()), &json!({ "trigger": name }));
                }
                Some(Value::Object(one)) => {
                    if let Some((kind, _)) = one.iter().next() {
                        let trigger = json!({ "trigger": Value::Object(one.clone()) });
                        found.add(id, Seen::Trigger(kind.clone()), &trigger);
                    }
                }
                _ => {}
            }
            if let Some(steps) = definition.get("steps") {
                found.steps(id, steps);
            }
        }
        found
    }

    /// Every step of a list, and those they hold: where the reader reads steps ([`HELD`], and `undo`).
    fn steps(&mut self, template: &str, list: &Value) {
        let one = [list.clone()];
        let items = match list {
            Value::Array(items) => items.as_slice(),
            Value::Object(_) => &one[..],
            _ => return,
        };
        for step in items {
            let Some(fields) = step.as_object() else {
                continue;
            };
            let kinds: Vec<&String> = fields.keys().filter(|k| is_kind(k)).collect();
            let [kind] = kinds[..] else {
                continue;
            };
            self.add(template, Seen::Step(kind.clone()), step);
            if let Some(undo) = fields.get("undo") {
                self.steps(template, undo);
            }
            let body = fields.get(kind.as_str());
            for (setting, how) in HELD.iter().filter(|(k, _)| k == kind).flat_map(|(_, h)| h.iter()) {
                let Some(held) = body.and_then(|b| b.get(setting)) else {
                    continue;
                };
                match how {
                    Held::List => self.steps(template, held),
                    Held::Named => held
                        .as_object()
                        .into_iter()
                        .flat_map(|branches| branches.values())
                        .for_each(|b| self.steps(template, b)),
                    Held::Records | Held::Labels => held
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|r| r.get("steps"))
                        .for_each(|b| self.steps(template, b)),
                }
            }
        }
    }

    fn add(&mut self, template: &str, seen: Seen, example: &Value) {
        let body = match (&seen, example) {
            (Seen::Step(kind), Value::Object(step)) => step.get(kind),
            (Seen::Trigger(kind), Value::Object(t)) => t.get("trigger").and_then(|t| t.get(kind)),
            _ => None,
        };
        if let Some(Value::Object(settings)) = body {
            let counted = self.settings.entry(seen.clone()).or_default();
            for name in settings.keys() {
                *counted.entry(name.clone()).or_default() += 1;
            }
        }
        let size = example.to_string().len();
        let smaller = self.smallest.get(&seen).is_none_or(|(s, _, _)| size < *s);
        if smaller {
            self.smallest
                .insert(seen, (size, template.to_owned(), example.clone()));
        }
    }

    /// Adds what the templates show of `seen` to a description: `seen` (settings, counted) and `example`.
    fn add_to(&self, out: &mut Value, seen: &Seen) {
        if let Some(counted) = self.settings.get(seen) {
            let mut by_count: Vec<(&String, &usize)> = counted.iter().collect();
            by_count.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
            let shown: Map<String, Value> = by_count
                .into_iter()
                .map(|(name, n)| (name.clone(), json!(n)))
                .collect();
            put(out, "seen", Value::Object(shown));
        }
        if let Some((_, template, example)) = self.smallest.get(seen) {
            let shown = match (seen, example) {
                (Seen::Step(_), step) => openduct_studio::workflow_files::to_yaml(&json!([step])),
                (Seen::Trigger(_), trigger) => openduct_studio::workflow_files::to_yaml(trigger),
            };
            put(
                out,
                "example",
                json!({ "template": template, "yaml": shown.trim_end() }),
            );
        }
    }
}

/// `value[key] = said`, for a record.
fn put(value: &mut Value, key: &str, said: Value) {
    if let Some(fields) = value.as_object_mut() {
        fields.insert(key.to_owned(), said);
    }
}

/// Whether a key names a kind of step: a built-in one, a model's, or an app's.
fn is_kind(key: &str) -> bool {
    openduct_flow::STEP_KINDS.contains(&key)
        || openduct_flow::apps::app(key).is_some()
        || app_files::find(key).is_some()
}

/// What `openduct app show <app>` (and `openduct reference <app>`) prints.
pub(crate) fn app_text(id: &str, as_json: bool) -> Result<String, String> {
    let app = app_files::find(id).ok_or_else(|| {
        let shown: String = id.chars().take(64).collect();
        format!("{shown}: no such app, kind of step or trigger here (openduct reference apps lists the apps)")
    })?;
    let described = app_json(app, &Examples::of_templates());
    Ok(if as_json {
        described.to_string()
    } else {
        app_said(&described)
    })
}

fn input_json(i: &Input) -> Value {
    json!({
        "name": i.name, "label": i.label, "kind": if i.kind.is_empty() { "text" } else { i.kind.as_str() },
        "needed": i.required, "description": i.description,
    })
}

/// An app as its definition says, and how the templates use it.
pub(crate) fn app_json(app: &AppDef, examples: &Examples) -> Value {
    let credentials: Vec<Value> = app
        .sign_ins
        .iter()
        .map(|s| {
            let fields: Vec<Value> = s
                .fields
                .iter()
                .map(|f| json!({ "name": f.name, "label": f.label, "secret": f.secret, "optional": f.optional }))
                .collect();
            json!({ "kind": s.id, "label": s.label, "fields": fields })
        })
        .collect();
    let actions: Vec<Value> = app
        .actions
        .iter()
        .map(|(name, a)| {
            let gives: Vec<Value> = a
                .output
                .iter()
                .map(|(field, kind)| json!({ "field": field, "kind": kind }))
                .collect();
            json!({
                "name": name, "label": a.label, "description": a.description, "writes": a.write,
                "inputs": a.inputs.iter().map(input_json).collect::<Vec<_>>(), "gives": gives,
            })
        })
        .collect();
    let triggers: Vec<Value> = app
        .triggers
        .iter()
        .map(|(name, t)| {
            let how = match t.polls() {
                Some(p) => format!("asks the app every {}s (every: changes it)", p.every.as_secs()),
                None => "the app calls the workflow's address".to_owned(),
            };
            json!({
                "name": name, "label": t.label, "description": t.description, "how": how,
                "settings": t.inputs.iter().map(input_json).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut out = json!({
        "id": app.id, "name": app.name, "category": app.category, "description": app.description, "docs": app.docs,
        "credentials": credentials, "needs_credential": !app.open, "default_action": app.default_action,
        "actions": actions, "triggers": triggers, "step": step_example(app),
    });
    let mut from_templates = json!({});
    examples.add_to(&mut from_templates, &Seen::Step(app.id.clone()));
    if let Some(example) = from_templates.get("example") {
        put(&mut out, "template_example", example.clone());
    }
    out
}

/// A step of the app's default action (else its first that changes nothing, else its first), its needed inputs read
/// from the event: a start to change.
fn step_example(app: &AppDef) -> Option<String> {
    let (name, action) = app
        .action(None)
        .or_else(|| {
            app.actions
                .iter()
                .find(|(_, a)| !a.write)
                .map(|(n, a)| (n.as_str(), a))
        })
        .or_else(|| app.actions.first().map(|(n, a)| (n.as_str(), a)))?;
    let mut settings = Map::new();
    if !app.open {
        settings.insert(
            "credential".to_owned(),
            json!(format!("<the name of your {} credential>", app.name)),
        );
    }
    settings.insert("action".to_owned(), json!(name));
    for input in action.inputs.iter().filter(|i| i.required) {
        settings.insert(
            input.name.clone(),
            json!(format!("{{{{ value.{} }}}}", input.name)),
        );
    }
    let step = json!([{ "name": format!("{}_{}", app.id, name), app.id.clone(): settings }]);
    Some(
        openduct_studio::workflow_files::to_yaml(&step)
            .trim_end()
            .to_owned(),
    )
}

/// An app said for people.
fn app_said(v: &Value) -> String {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned();
    let list = |v: &Value, k: &str| v.get(k).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out = vec![format!(
        "{} - {} ({})",
        text(v, "id"),
        text(v, "name"),
        text(v, "category")
    )];
    out.push(text(v, "description").trim().to_owned());
    if let Some(docs) = v.get("docs").and_then(Value::as_str) {
        out.push(format!("Its API's documentation: {docs}"));
    }
    if v.get("needs_credential").and_then(Value::as_bool) == Some(false) {
        out.push("Credential: none needed.".to_owned());
    }
    for c in list(v, "credentials") {
        let fields: Vec<String> = list(&c, "fields")
            .iter()
            .map(|f| {
                let mut said = text(f, "name");
                if f.get("secret").and_then(Value::as_bool) == Some(true) {
                    said.push_str(" (secret)");
                }
                if f.get("optional").and_then(Value::as_bool) == Some(true) {
                    said.push_str(" (optional)");
                }
                said
            })
            .collect();
        out.push(format!(
            "Credential of kind {}: {} - its fields: {}",
            text(&c, "kind"),
            text(&c, "label"),
            fields.join(", ")
        ));
    }
    out.push("Actions (the step's action):".to_owned());
    for a in list(v, "actions") {
        let writes = if a.get("writes").and_then(Value::as_bool) == Some(true) {
            " - changes something"
        } else {
            ""
        };
        out.push(format!("  {}: {}{writes}", text(&a, "name"), text(&a, "label")));
        let description = text(&a, "description");
        if !description.trim().is_empty() {
            out.push(format!("      {}", description.trim()));
        }
        let inputs = inputs_said(&list(&a, "inputs"));
        if !inputs.is_empty() {
            out.push(format!("      inputs: {inputs}"));
        }
        let gives: Vec<String> = list(&a, "gives")
            .iter()
            .map(|g| format!("{} ({})", text(g, "field"), text(g, "kind")))
            .collect();
        if !gives.is_empty() {
            out.push(format!("      gives: {}", gives.join(", ")));
        }
    }
    let triggers = list(v, "triggers");
    if !triggers.is_empty() {
        out.push("Triggers (trigger: { <app>: { when: <name>, credential, ... } }):".to_owned());
        for t in triggers {
            out.push(format!(
                "  {}: {} - {}",
                text(&t, "name"),
                text(&t, "label"),
                text(&t, "how")
            ));
            let settings = inputs_said(&list(&t, "settings"));
            if !settings.is_empty() {
                out.push(format!("      settings: {settings}"));
            }
        }
    }
    if let Some(step) = v.get("step").and_then(Value::as_str) {
        out.push("A step to start from:".to_owned());
        out.extend(step.lines().map(|l| format!("  {l}")));
    }
    if let Some(example) = v.get("template_example") {
        out.push(format!("A step of the template {}:", text(example, "template")));
        out.extend(text(example, "yaml").lines().map(|l| format!("  {l}")));
    }
    out.join("\n")
}

fn inputs_said(inputs: &[Value]) -> String {
    inputs
        .iter()
        .map(|i| {
            let text = |k: &str| i.get(k).and_then(Value::as_str).unwrap_or_default();
            let needed = if i.get("needed").and_then(Value::as_bool) == Some(true) {
                ", needed"
            } else {
                ""
            };
            format!("{} ({}{needed})", text("name"), text("kind"))
        })
        .collect::<Vec<_>>()
        .join(", ")
}
