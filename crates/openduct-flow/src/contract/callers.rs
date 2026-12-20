// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Who calls a workflow, and whether they would break: the `run_workflow` steps of saved definitions that name it,
//! wherever they are (in a branch, a loop, an undo), and what of their input can be told before anything runs. An
//! input written as a record (`input: "{{ { lead_id: value.id, service: \"repair\" } }}"`, or the same record as an
//! expression in a file without `format: 2`) names its fields, and gives some of them as they are written: a field the
//! contract needs and the step does not give, a field it does not take, a value written into the step that is not of
//! its type, format or choices - each is a problem. A field's value worked out by a formula, and an input that is not
//! a record (`input: "{{ value }}"`, or none: the run's own value), are checked when it runs.

use openduct_expr::formula::read::Node;
use serde_json::{Map, Value as Json};

use super::Contract;

/// The `run_workflow` steps of a workflow's definition, each by its step's name with the workflow it names.
pub fn calls(definition: &Json) -> Vec<(String, String)> {
    let mut out = Vec::new();
    walk(definition, &mut |step, settings| {
        if let Some(w) = settings.get("workflow").and_then(Json::as_str) {
            out.push((step.to_owned(), w.trim().to_owned()));
        }
    });
    out
}

/// What would break in the calls `definition` makes to the workflow `callee` (by any of its names), held to
/// `contract`: each problem with the step it is in.
pub fn problems(definition: &Json, callee: &[&str], contract: &Contract) -> Vec<String> {
    let Some(fields) = &contract.input else {
        return Vec::new();
    };
    let formulas = definition.get("format").and_then(Json::as_u64) == Some(2);
    let mut out = Vec::new();
    walk(definition, &mut |step, settings| {
        let named = settings.get("workflow").and_then(Json::as_str).map(str::trim);
        if !named.is_some_and(|n| callee.contains(&n)) {
            return;
        }
        // Its own value, untouched, or one a formula works out whole: known only when it runs.
        let Some(given) = settings.get("input").and_then(|i| record_of(i, formulas)) else {
            return;
        };
        for f in fields {
            match given.iter().find(|(name, _)| *name == f.name) {
                None if f.required => out.push(format!("{step}: it does not give `{}`", f.name)),
                None | Some((_, None | Some(Json::Null))) => {}
                Some((_, Some(v))) => {
                    if let Some(why) = f.wrong(v) {
                        out.push(format!("{step}: `{}` is {v}: {why}", f.name));
                    }
                }
            }
        }
        if contract.strict {
            for (k, _) in given.iter().filter(|(k, _)| !fields.iter().any(|f| &f.name == k)) {
                out.push(format!("{step}: `{k}` is not a field it takes"));
            }
        }
    });
    out
}

/// The fields of an input written as a record, each with its value when it is written as it is (a text, a number, true
/// or false) and none when a formula works it out. None when the input is not a record: a formula's value, known only
/// when it runs. `formulas`: the definition says `format: 2` - else the input is an expression of the older kind.
fn record_of(input: &Json, formulas: bool) -> Option<Vec<(String, Option<Json>)>> {
    let source = input.as_str()?;
    let formula = if formulas {
        openduct_expr::formula::braces::whole(source)?.to_owned()
    } else {
        let field = openduct_expr::formula::from_cel::expression(source).ok()?.field;
        openduct_expr::formula::braces::whole(&field)?.to_owned()
    };
    let tree = openduct_expr::formula::read::parse(&formula, &|_, _| false).ok()?;
    let Node::Record(fields) = tree.node else {
        return None;
    };
    Some(
        fields
            .into_iter()
            .map(|(name, value)| {
                let written = match value.node {
                    Node::Literal(v) => serde_json::from_str(&v.to_json()).ok(),
                    _ => None,
                };
                (name, written)
            })
            .collect(),
    )
}

/// Each `run_workflow` step in `definition`, its name and its settings, wherever it is.
fn walk(value: &Json, found: &mut dyn FnMut(&str, &Map<String, Json>)) {
    match value {
        Json::Object(o) => {
            if let Some(Json::Object(settings)) = o.get("run_workflow") {
                let step = o
                    .get("name")
                    .and_then(Json::as_str)
                    .unwrap_or("a run_workflow step");
                found(step, settings);
            }
            for v in o.values() {
                walk(v, found);
            }
        }
        Json::Array(list) => {
            for v in list {
                walk(v, found);
            }
        }
        _ => {}
    }
}
