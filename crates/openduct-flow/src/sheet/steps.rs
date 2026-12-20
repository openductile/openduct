// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's steps as its file writes them, walked in order - those inside a branch, a loop, a case or an undo
//! too - each with where it sits. The file is read rather than the compiled workflow because a reader is shown the
//! formulas as they were written.

use serde_json::{Map, Value as Json};

use crate::model::COMMON;

/// One step of the file.
pub(super) struct Seen<'a> {
    /// Its name; one that was given none is called by its kind (`the where step`).
    pub name: String,
    pub kind: &'a str,
    /// The settings under its kind.
    pub body: &'a Json,
    /// The whole step: its kind, and `retry`, `on_error`, `undo` beside it.
    pub fields: &'a Map<String, Json>,
    /// The branches it is inside, outermost first: each as `holder: branch`.
    pub within: Vec<String>,
    /// It undoes the step named here.
    pub undoes: Option<String>,
}

/// A list of steps a step holds: its label (`then`, `else`, a case's, a branch's name, `each`), the condition it is
/// taken on when it has one of its own, and the steps.
pub(super) struct Held<'a> {
    pub label: String,
    pub when: Option<&'a str>,
    pub steps: &'a [Json],
}

fn list(value: Option<&Json>) -> &[Json] {
    value.and_then(Json::as_array).map_or(&[], Vec::as_slice)
}

/// A step's kind and the settings under it: the one field that is not a setting every step may have.
pub(super) fn kind_of(fields: &Map<String, Json>) -> Option<(&str, &Json)> {
    fields
        .iter()
        .find(|(k, _)| !COMMON.contains(&k.as_str()))
        .map(|(k, v)| (k.as_str(), v))
}

/// The lists of steps `kind` holds.
pub(super) fn held<'a>(kind: &str, body: &'a Json) -> Vec<Held<'a>> {
    let own = |label: &str, key: &str| Held {
        label: label.to_owned(),
        when: None,
        steps: list(body.get(key)),
    };
    match kind {
        "if" => vec![own("then", "then"), own("else", "else")],
        "for_each" => vec![own("each", "steps")],
        "repeat" | "rounds" => vec![own("each time", "steps")],
        "switch" => {
            let mut out: Vec<Held<'a>> = list(body.get("cases"))
                .iter()
                .enumerate()
                .map(|(i, case)| Held {
                    label: case
                        .get("label")
                        .and_then(Json::as_str)
                        .map_or_else(|| format!("case {}", i + 1), str::to_owned),
                    when: case.get("when").and_then(Json::as_str),
                    steps: list(case.get("steps")),
                })
                .collect();
            out.push(own("default", "default"));
            out
        }
        "parallel" => body
            .get("branches")
            .and_then(Json::as_object)
            .map(|branches| {
                branches
                    .iter()
                    .map(|(name, steps)| Held {
                        label: name.clone(),
                        when: None,
                        steps: list(Some(steps)),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Every step of `steps`, in the file's order, handed to `f`.
pub(super) fn each<'a>(steps: &'a [Json], f: &mut dyn FnMut(&Seen<'a>)) {
    walk(steps, &mut Vec::new(), None, f);
}

fn walk<'a>(steps: &'a [Json], within: &mut Vec<String>, undoes: Option<&str>, f: &mut dyn FnMut(&Seen<'a>)) {
    for step in steps {
        let Some(fields) = step.as_object() else {
            continue;
        };
        let Some((kind, body)) = kind_of(fields) else {
            continue;
        };
        let name = fields
            .get("name")
            .and_then(Json::as_str)
            .map_or_else(|| format!("the {} step", kind.replace('_', " ")), str::to_owned);
        f(&Seen {
            name: name.clone(),
            kind,
            body,
            fields,
            within: within.clone(),
            undoes: undoes.map(str::to_owned),
        });
        for part in held(kind, body) {
            within.push(format!("{name}: {}", part.label));
            walk(part.steps, within, None, f);
            within.pop();
        }
        // What undoes it: one step, or a list of them.
        match fields.get("undo") {
            Some(Json::Array(undo)) => walk(undo, within, Some(&name), f),
            Some(one @ Json::Object(_)) => walk(std::slice::from_ref(one), within, Some(&name), f),
            _ => {}
        }
    }
}

/// The app a step's kind names, when it is one defined by a file.
pub(super) fn app(kind: &str) -> Option<&'static crate::app_files::AppDef> {
    crate::app_files::find(kind)
}

/// Whether a step of `kind` asks a model.
pub(super) fn asks_a_model(kind: &str) -> bool {
    matches!(
        kind,
        "classify" | "extract" | "summarise" | "sentiment" | "agent" | "ask_documents" | "computer"
    ) || crate::apps::app(kind).is_some()
}

/// What a step does, in a few plain words: `Slack: send`, `asks a model`, `works out values`.
pub(super) fn does(seen: &Seen<'_>) -> String {
    let text = |key: &str| seen.body.get(key).and_then(Json::as_str);
    if let Some(app) = app(seen.kind) {
        let action = text("action").or(app.default_action.as_deref());
        return match action {
            Some(action) => format!("{}: {}", app.name, action.replace('_', " ")),
            None => app.name.clone(),
        };
    }
    if asks_a_model(seen.kind) {
        return match seen.kind {
            "agent" => "an AI agent works towards its goal".to_owned(),
            "classify" => "a model sorts it into a category".to_owned(),
            "extract" => "a model picks fields out of a text".to_owned(),
            "summarise" => "a model writes a summary".to_owned(),
            "sentiment" => "a model reads the mood of a text".to_owned(),
            "ask_documents" => "a model answers from documents".to_owned(),
            "computer" => "a model works a desktop".to_owned(),
            _ => "asks a model".to_owned(),
        };
    }
    match seen.kind {
        "set" => "works out values".to_owned(),
        "where" => "lets the run go on only when its condition holds".to_owned(),
        "if" | "switch" => "chooses what happens next".to_owned(),
        "for_each" => "does its steps for each item of a list".to_owned(),
        "parallel" => "does its branches at the same time".to_owned(),
        "repeat" | "rounds" => "does its steps again until it is good".to_owned(),
        "http" => "calls a web address".to_owned(),
        "email" => "sends an e-mail".to_owned(),
        "javascript" | "python" => "runs a script".to_owned(),
        "form" => "asks a person through a form, and waits".to_owned(),
        "approval" => "asks a person to approve, and waits".to_owned(),
        "wait" => "waits".to_owned(),
        "stop" if seen.body.get("error").is_some() => "ends the run as failed".to_owned(),
        "stop" => "ends the run".to_owned(),
        "respond" => "answers the caller".to_owned(),
        "run_workflow" => format!("runs the workflow {}", text("workflow").unwrap_or("it names")),
        "table" => format!(
            "works with the data table {}",
            text("table").unwrap_or("it names")
        ),
        "state" => "reads or keeps the workflow's own values".to_owned(),
        "topic" => format!(
            "writes a message to the topic {}",
            text("name").unwrap_or("it names")
        ),
        "postgres" | "mysql" | "sqlserver" => "runs SQL on a database".to_owned(),
        "lookup" => "looks rows up in a file".to_owned(),
        other => other.replace('_', " "),
    }
}

/// A step as a branch's line names it: `refund (Shopify: refund order)`.
pub(super) fn named(seen: &Seen<'_>) -> String {
    format!("{} ({})", seen.name, does(seen))
}

/// The steps directly in `steps`, each as [`named`] has it.
pub(super) fn direct(steps: &[Json]) -> Vec<String> {
    let mut out = Vec::new();
    for step in steps {
        let Some(fields) = step.as_object() else {
            continue;
        };
        let Some((kind, body)) = kind_of(fields) else {
            continue;
        };
        let name = fields
            .get("name")
            .and_then(Json::as_str)
            .map_or_else(|| format!("the {} step", kind.replace('_', " ")), str::to_owned);
        out.push(named(&Seen {
            name,
            kind,
            body,
            fields,
            within: Vec::new(),
            undoes: None,
        }));
    }
    out
}

/// The names of the steps directly in `steps` that were given one.
pub(super) fn direct_names(steps: &[Json]) -> Vec<&str> {
    steps
        .iter()
        .filter_map(|s| s.get("name").and_then(Json::as_str))
        .collect()
}
