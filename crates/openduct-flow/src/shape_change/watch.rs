// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a workflow watches in each step's answer: the paths its own text reads from `steps.<name>` - and from
//! `value`, where it is named outright - with the steps that read each, worked out once when the workflow is read.

use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use openduct_expr::PathRead;
use regex::Regex;
use serde_json::{Map, Value as Json};

use super::{EVENT, Mode};
use crate::model::tables::TableAction;
use crate::model::{Kind, Step, StepMore};

/// The paths each field of a workflow reads, by where the field is (`steps[1] (total).set.sum`), as the reader
/// compiles them.
pub(crate) type Reads = Vec<(String, Vec<PathRead>)>;

/// One part of a path: a field's name, and whether what follows is read from each item of the list it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    pub name: String,
    pub each: bool,
}

/// One path watched in an answer.
#[derive(Debug, Clone)]
pub(crate) struct Watched {
    /// As it is written under the answer: `body.rows[].amount`.
    pub path: String,
    pub parts: Vec<Part>,
    /// The steps that read it, in the workflow's order.
    pub read_by: Vec<String>,
}

/// What is watched in one step's answer.
#[derive(Debug, Clone)]
pub(crate) struct OfStep {
    pub paths: Vec<Watched>,
    pub mode: Mode,
    /// The first step after it that writes.
    pub before: Option<String>,
}

/// What a workflow watches, by step; the trigger's event under [`EVENT`].
#[derive(Debug, Clone, Default)]
pub(crate) struct Watch {
    steps: HashMap<String, OfStep>,
}

/// The step a field is in, from where the reader says it is: the last `(name)` after a list's place.
static IN_STEP: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"\] \(([A-Za-z][A-Za-z0-9_]*)\)").ok());

fn reader_of(at: &str) -> String {
    IN_STEP
        .as_ref()
        .and_then(|found| found.captures_iter(at).last())
        .and_then(|c| c.get(1))
        .map_or_else(
            // A field of the workflow's own: its goal, its trigger.
            || at.split(['.', '[']).next().unwrap_or_default().to_owned(),
            |name| name.as_str().to_owned(),
        )
}

/// A path as read, taken apart: whose answer it is in (a step's name, or [`EVENT`]) and the parts under it. None for
/// a path that is no step's answer, or that reads an answer whole.
fn taken_apart(path: &str) -> Option<(String, Vec<Part>)> {
    let mut names = path.split('.');
    let of = match names.next()? {
        "steps" => names.next()?.trim_end_matches("[]").to_owned(),
        "value" => EVENT.to_owned(),
        _ => return None,
    };
    let parts: Vec<Part> = names
        .map(|name| Part {
            name: name.trim_end_matches("[]").to_owned(),
            each: name.ends_with("[]"),
        })
        .collect();
    (!parts.is_empty() && parts.iter().all(|p| !p.name.is_empty())).then_some((of, parts))
}

fn written(parts: &[Part]) -> String {
    parts
        .iter()
        .map(|p| format!("{}{}", p.name, if p.each { "[]" } else { "" }))
        .collect::<Vec<_>>()
        .join(".")
}

/// Whether a step changes something outside the run: an e-mail or a message, a request that is not a read, an app's
/// action marked as a write, rows written, SQL that is not a query.
fn writes(step: &Step) -> bool {
    match &step.kind {
        Kind::Email(_) | Kind::Topic { .. } => true,
        Kind::Http(http) => !matches!(
            http.method.to_ascii_uppercase().as_str(),
            "GET" | "HEAD" | "OPTIONS"
        ),
        Kind::Defined(d) => d.app.action(Some(&d.action)).is_some_and(|(_, a)| a.write),
        Kind::Table(table) => !matches!(table.action, TableAction::Get { .. } | TableAction::Count { .. }),
        Kind::Sql { sql, .. } => {
            let start = sql.trim_start().to_ascii_lowercase();
            !(start.starts_with("select") || start.starts_with("with"))
        }
        _ => false,
    }
}

/// A path as it is gathered: its parts, who reads it, and whether every read of it only asks if it is there.
type Found = (Vec<Part>, Vec<String>, bool);

impl Watch {
    /// What the workflow written as `top` watches: `reads` are its fields' paths, `steps` its steps, `more` what
    /// each step says besides its kind.
    pub(crate) fn read(
        top: &Map<String, Json>,
        steps: &[Step],
        more: &HashMap<String, StepMore>,
        reads: Reads,
    ) -> Result<Self, String> {
        let whole = Mode::read(top.get("on_shape_change"), "on_shape_change")?;
        let mut order: Vec<&Step> = Vec::new();
        crate::preflight::each(steps, &mut |step| order.push(step));
        // Each answer's paths, with who reads them; a path only ever asked for is not watched.
        let mut found: BTreeMap<String, BTreeMap<String, Found>> = BTreeMap::new();
        for (at, paths) in reads {
            let reader = reader_of(&at);
            for read in paths {
                let Some((of, parts)) = taken_apart(&read.path) else {
                    continue;
                };
                let entry = found
                    .entry(of)
                    .or_default()
                    .entry(written(&parts))
                    .or_insert_with(|| (parts, Vec::new(), true));
                if !entry.1.contains(&reader) {
                    entry.1.push(reader.clone());
                }
                entry.2 &= read.optional;
            }
        }
        let mut out = HashMap::new();
        for (of, paths) in found {
            let place = order.iter().position(|s| s.name == of);
            if place.is_none() && of != EVENT {
                continue; // a name that is no step of this workflow: its check says so elsewhere
            }
            let after = order.iter().skip(place.map_or(0, |p| p + 1));
            let before = after.clone().find(|s| writes(s)).map(|s| s.name.clone());
            let own = more.get(&of).and_then(|m| m.on_shape_change);
            let mode = own.or(whole).unwrap_or(match (&before, of.as_str()) {
                // What started a run differs from run to run more than a service's answer does: said, not stopped
                // for, unless the workflow says.
                (_, EVENT) | (None, _) => Mode::Note,
                (Some(_), _) => Mode::Stop,
            });
            let paths: Vec<Watched> = paths
                .into_iter()
                .filter(|(_, (_, _, optional))| !optional)
                .map(|(path, (parts, read_by, _))| Watched { path, parts, read_by })
                .collect();
            if mode != Mode::Off && !paths.is_empty() {
                out.insert(of, OfStep { paths, mode, before });
            }
        }
        Ok(Self { steps: out })
    }

    /// What is watched in the answer of `step` (or of [`EVENT`]).
    pub(crate) fn of(&self, step: &str) -> Option<&OfStep> {
        self.steps.get(step)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fields_place_names_the_step_it_is_in() {
        assert_eq!(reader_of("steps[1] (total).set.sum"), "total");
        assert_eq!(
            reader_of("steps[1] (size).if.else[0] (pay).http.json.amount"),
            "pay"
        );
        assert_eq!(reader_of("goal.measure"), "goal");
    }

    #[test]
    fn a_path_is_taken_apart_under_the_answer_it_reads() {
        let (of, parts) = taken_apart("steps.bank.body.rows[].amount").unwrap_or_default();
        assert_eq!(of, "bank");
        assert_eq!(written(&parts), "body.rows[].amount");
        assert_eq!(
            parts.iter().map(|p| p.each).collect::<Vec<_>>(),
            [false, true, false]
        );
        assert_eq!(
            taken_apart("value.order.total").map(|(of, _)| of).as_deref(),
            Some(EVENT)
        );
        // An answer read whole, and a name that is no answer's, are not watched.
        assert!(taken_apart("steps.bank").is_none());
        assert!(taken_apart("value").is_none());
        assert!(taken_apart("amount").is_none());
        assert!(taken_apart("vars.rate").is_none());
    }
}
