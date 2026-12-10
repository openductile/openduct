// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The steps a workflow's own settings switch off, found without running it: those behind an `if`, or a `switch`
//! case, whose condition the values the workflow sets for itself decide against. A template keeps what a person
//! chooses in a first `set` step - `google_account: '{{ "" }}'` - and a branch further on runs only when it is
//! given - `when: "{{ Not(IsBlank(steps.settings.google_account)) }}"` - so what that branch's steps name (a
//! credential, a lookup file, a table, another workflow) is not needed while the setting stays as it is.
//!
//! Only what is certain is decided. A condition is worked out here when it is one formula (`{{ }}`) that reads
//! nothing but fields with a fixed value, and calls only functions whose answer is the same every time for the same
//! values. A field has a fixed value when a `set` step at the top of the workflow, before the step that asks, gives it
//! as a formula that reads nothing (`'{{ "" }}'`, `"{{ false }}"`, `"{{ 14 }}"`), a number, or true or false. A
//! condition that reads the event, a step that reaches outside, a script's answer, the time or a random value, or
//! goes through a list item by item, is not decided: the steps behind it count as able to run, as do the steps of
//! a workflow written in another expression language. A branch is switched off as a run decides it: the steps of an
//! `if`'s `then` run only when its condition is true, those of `else` when it is anything else; a `switch` runs the
//! first case whose condition is true, its `default` when none is.

use openduct_expr::formula::read::{Arg, Expr, Node, parse};
use openduct_expr::formula::{braces, to_cel};
use openduct_expr::{Env, Record, Value};
use serde_json::{Map, Value as Json};

/// A list of steps that cannot run as the workflow is set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Off {
    /// Where the list is in the definition, as a JSON pointer: `/steps/12/if/then`.
    pub at: String,
    /// The `if` or `switch` step whose condition keeps it from running, by name.
    pub by: String,
}

/// The functions a decided condition may call: those whose answer depends on nothing but the values they are given
/// (by their names in small letters, as a formula may write them).
const SAME_EVERY_TIME: &[&str] = &[
    "not",
    "and",
    "or",
    "if",
    "ifs",
    "case",
    "isblank",
    "isempty",
    "is_empty",
    "is_null",
    "blank",
    "coalesce",
    "len",
    "length",
    "lower",
    "upper",
    "trim",
    "proper",
    "value",
    "to_number",
    "left",
    "right",
    "mid",
    "startswith",
    "starts_with",
    "endswith",
    "ends_with",
    "contains",
    "countrows",
    "count_rows",
    "abs",
    "round",
    "int",
    "istext",
    "isnumeric",
];

/// The lists of steps of `definition` that its own settings switch off: the outermost of each, in the order they
/// come. None when it is written in another expression language than the one formulas are read in.
#[must_use]
pub fn off(definition: &Json) -> Vec<Off> {
    if definition
        .get("language")
        .and_then(Json::as_str)
        .is_some_and(|l| l != openduct_expr::DEFAULT)
    {
        return Vec::new();
    }
    let Some(Json::Array(steps)) = definition.get("steps") else {
        return Vec::new();
    };
    let mut fixed = Record::new();
    let mut out = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        inside(step, &format!("/steps/{i}"), &fixed, &mut out);
        // What it sets is known to the steps after it, never to one before.
        if let Some((name, values)) = fixed_set(step) {
            fixed.insert(name, Value::record(values));
        }
    }
    out
}

/// A step's name: its own, or the kind it is.
fn name_of(fields: &Map<String, Json>) -> String {
    match fields.get("name").and_then(Json::as_str) {
        Some(name) => name.to_owned(),
        None => fields
            .keys()
            .find(|k| !matches!(k.as_str(), "name" | "retry" | "on_error"))
            .cloned()
            .unwrap_or_default(),
    }
}

/// The branches of one step (`at` its place) that cannot run, and those inside the branches that can.
fn inside(step: &Json, at: &str, fixed: &Record, out: &mut Vec<Off>) {
    let Some(fields) = step.as_object() else {
        return;
    };
    if let Some(Json::Object(s)) = fields.get("if") {
        let taken = s
            .get("when")
            .and_then(|w| worked_out(w, fixed))
            .map(|v| matches!(v, Value::Bool(true)));
        let by = name_of(fields);
        branch(
            s.get("then"),
            &format!("{at}/if/then"),
            taken != Some(false),
            &by,
            fixed,
            out,
        );
        branch(
            s.get("else"),
            &format!("{at}/if/else"),
            taken != Some(true),
            &by,
            fixed,
            out,
        );
    } else if let Some(Json::Object(s)) = fields.get("switch") {
        let by = name_of(fields);
        // Once a case is sure to be chosen, the cases after it and the default are not.
        let mut chosen = false;
        for (j, case) in s
            .get("cases")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let held = if chosen {
                None
            } else {
                case.get("when").and_then(|w| worked_out(w, fixed))
            };
            let runs = !chosen && held.as_ref().is_none_or(|v| matches!(v, Value::Bool(true)));
            chosen |= matches!(held, Some(Value::Bool(true)));
            branch(
                case.get("steps"),
                &format!("{at}/switch/cases/{j}/steps"),
                runs,
                &by,
                fixed,
                out,
            );
        }
        branch(
            s.get("default"),
            &format!("{at}/switch/default"),
            !chosen,
            &by,
            fixed,
            out,
        );
    } else if let Some(Json::Object(s)) = fields.get("for_each") {
        branch(
            s.get("steps"),
            &format!("{at}/for_each/steps"),
            true,
            "",
            fixed,
            out,
        );
    }
}

/// A list of steps: switched off as a whole, or each of its steps looked into.
fn branch(steps: Option<&Json>, at: &str, runs: bool, by: &str, fixed: &Record, out: &mut Vec<Off>) {
    let Some(Json::Array(steps)) = steps else {
        return;
    };
    if steps.is_empty() {
        return;
    }
    if !runs {
        out.push(Off {
            at: at.to_owned(),
            by: by.to_owned(),
        });
        return;
    }
    for (j, step) in steps.iter().enumerate() {
        inside(step, &format!("{at}/{j}"), fixed, out);
    }
}

/// A `set` step's fields that have a fixed value, under its name; none for another step, or one with no name of its
/// own (what a condition would read it by is not written).
fn fixed_set(step: &Json) -> Option<(String, Record)> {
    let name = step.get("name")?.as_str()?.trim();
    let Json::Object(fields) = step.get("set")? else {
        return None;
    };
    let mut values = Record::new();
    for (k, v) in fields {
        let value = match v {
            Json::Bool(_) | Json::Number(_) => Value::from_json(v),
            Json::String(_) => match worked_out(v, &Record::new()) {
                Some(value) => value,
                None => continue,
            },
            _ => continue,
        };
        values.insert(k.clone(), value);
    }
    Some((name.to_owned(), values))
}

/// What a condition (or a field of a `set` step) comes to, when it reads only `fixed` and calls only functions whose
/// answer is the same every time; none when that cannot be known before a run.
fn worked_out(written: &Json, fixed: &Record) -> Option<Value> {
    let formula = match written {
        Json::Bool(b) => return Some(Value::Bool(*b)),
        Json::String(s) => braces::whole(s)?,
        _ => return None,
    };
    let tree = parse(formula, &to_cel::each_item).ok()?;
    if !reads_only(&tree, fixed) {
        return None;
    }
    let compiled = openduct_expr::compile_formula(formula).ok()?;
    let names = [("steps".to_owned(), Value::record(fixed.clone()))];
    compiled
        .evaluate(&Env {
            value: &Value::Null,
            message: &Value::Null,
            names: &names,
        })
        .ok()
}

/// Whether a formula reads nothing but `fixed` (as `steps.<step>.<field>`) and calls only functions whose answer is
/// the same every time for the same values.
fn reads_only(e: &Expr, fixed: &Record) -> bool {
    match &e.node {
        Node::Literal(_) => true,
        // A name alone is the event's field, or something else a run has (`trigger`, `vars`, the whole `steps`).
        Node::Name(_) => false,
        Node::Field(..) => {
            let (base, path) = read_of(e);
            match &base.node {
                Node::Name(name) => {
                    name == "steps"
                        && path.first().and_then(|step| fixed.get(*step)).is_some_and(
                            |set| matches!(set, Value::Record(r) if path.get(1).is_some_and(|f| r.contains_key(*f))),
                        )
                }
                _ => reads_only(base, fixed),
            }
        }
        Node::Index(a, b) | Node::And(a, b) | Node::Or(a, b) | Node::Binary(_, a, b) => {
            reads_only(a, fixed) && reads_only(b, fixed)
        }
        Node::Negate(a) | Node::Not(a) => reads_only(a, fixed),
        Node::Call(function, args) => {
            SAME_EVERY_TIME.contains(&function.to_lowercase().as_str())
                && args
                    .iter()
                    .all(|a| matches!(a, Arg::Value(v) if reads_only(v, fixed)))
        }
        Node::List(items) => items.iter().all(|i| reads_only(i, fixed)),
        Node::Record(fields) => fields.iter().all(|(_, v)| reads_only(v, fixed)),
    }
}

/// What a run of field reads starts from, and the fields read of it in order: `steps.settings.google_account` is
/// `steps` and `[settings, google_account]`.
fn read_of(e: &Expr) -> (&Expr, Vec<&str>) {
    let mut path = Vec::new();
    let mut at = e;
    while let Node::Field(inner, field) = &at.node {
        path.push(field.as_str());
        at = inner;
    }
    path.reverse();
    (at, path)
}

#[cfg(test)]
#[path = "switched_off_tests.rs"]
mod tests;
