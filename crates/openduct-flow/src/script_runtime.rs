// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `javascript` or `python` step that runs on this machine's own Node.js or Python (`runtime: node`,
//! `runtime: python`), with the packages it names - any package, each at an exact version - and the network:
//!
//! ```yaml
//! - name: enrich
//!   python:
//!     runtime: python
//!     packages: [requests==2.32.3]
//!     code: |
//!       import requests
//!       result = requests.get(value["url"], timeout=10).json()
//! ```
//!
//! It is given what a built-in script is given and answers the same way. Its packages are installed when the
//! workflow is saved, never during a run (see `openduct_script::runtimes`). A test run and a preview do not run it -
//! it may reach other systems - and give its `sample` instead, or say what would run. The built-in engines stay the
//! default: a step without `runtime` reaches nothing outside.

use std::time::Duration;

use openduct_expr::Value;
use openduct_script::runtimes::{Kind, MEMORY, MOST_MEMORY, MOST_TIME, spec};
use serde_json::{Map, Value as Json, json};

/// The settings only a step on this machine's interpreter has.
pub(crate) const SETTINGS: &[&str] = &["runtime", "packages", "memory", "sample"];

/// How a step runs on this machine's interpreter.
#[derive(Debug, Clone, PartialEq)]
pub struct OnMachine {
    /// `python` or `node`.
    pub runtime: &'static str,
    /// Each as written: `requests==2.32.3`, `dayjs@1.11.13`.
    pub packages: Vec<String>,
    pub memory: u64,
    /// What a test run or a preview gives instead of running it.
    pub sample: Option<Json>,
}

/// What a run asks of the effects for such a step, beside the script itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeRequest {
    pub runtime: &'static str,
    pub packages: Vec<String>,
    pub memory: u64,
}

/// The longest a step on this machine's interpreter may run.
pub(crate) const MOST: Duration = MOST_TIME;

/// Reads `runtime`, `packages`, `memory` and `sample` of a `kind` step (`javascript` or `python`). None: it runs on
/// the built-in engine, and names none of them.
pub(crate) fn read(kind: &str, s: Option<&Map<String, Json>>, at: &str) -> Result<Option<OnMachine>, String> {
    let Some(s) = s else { return Ok(None) };
    let own = if kind == "javascript" { "node" } else { "python" };
    let runtime = match s.get("runtime") {
        None | Some(Json::Null) => None,
        Some(Json::String(r)) if r == "built-in" || r == "builtin" => None,
        Some(Json::String(r)) if r == own => Some(own),
        Some(_) => {
            return Err(format!(
                "{at}.runtime: built-in (the default: reaches nothing outside), or {own} (this machine's {}, with \
                 packages and the network)",
                if own == "node" { "Node.js" } else { "Python" }
            ));
        }
    };
    let Some(runtime) = runtime else {
        if let Some(k) = SETTINGS.iter().find(|k| s.contains_key(**k) && **k != "runtime") {
            return Err(format!(
                "{at}.{k}: only a step that runs on this machine's interpreter has it: add runtime: {own}"
            ));
        }
        return Ok(None);
    };
    let kind_of = Kind::parse(runtime).ok_or_else(|| format!("{at}.runtime: {runtime}"))?;
    let packages: Vec<String> = match s.get("packages") {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(items)) => items
            .iter()
            .enumerate()
            .map(|(i, p)| {
                p.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{at}.packages[{i}]: a package and its version, as text"))
            })
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{at}.packages: a list, as [requests==2.32.3]")),
    };
    spec::check(kind_of, &packages).map_err(|e| format!("{at}.packages: {e}"))?;
    let memory = match s.get("memory") {
        None | Some(Json::Null) => MEMORY,
        Some(Json::String(m)) => crate::shell::settings::size(m)
            .filter(|m| (64 * 1024 * 1024..=MOST_MEMORY).contains(m))
            .ok_or_else(|| format!("{at}.memory: a size as 512MB or 2GB, from 64MB to 16GB"))?,
        Some(_) => return Err(format!("{at}.memory: a size as 512MB or 2GB")),
    };
    if s.get("state")
        .is_some_and(|v| v != &Json::Bool(false) && !v.is_null())
    {
        return Err(format!(
            "{at}.state: only a built-in script is given the workflow's state (one on this machine's interpreter may \
             reach other systems, so it is never run twice)"
        ));
    }
    Ok(Some(OnMachine {
        runtime,
        packages,
        memory,
        sample: s.get("sample").cloned(),
    }))
}

/// Runs the step on this machine's interpreter - or, in a test run or a preview, gives its sample or says what would
/// run. Answers its result and its logs.
pub(crate) async fn run(
    effects: &dyn crate::Effects,
    (language, code, time): (&'static str, &str, Duration),
    on: &OnMachine,
    env: &openduct_expr::Env<'_>,
) -> Result<(Value, Vec<String>), String> {
    if matches!(effects.shell(), crate::shell::Reach::Shown) {
        if let Some(sample) = &on.sample {
            return Ok((Value::from_json(sample), Vec::new()));
        }
        return Ok((
            Value::from_json(&json!({
                "test": "not run",
                "runtime": on.runtime,
                "packages": on.packages,
                "why": "it runs on this machine's interpreter and may reach other systems: a test run gives its sample",
            })),
            Vec::new(),
        ));
    }
    // What a built-in script is given: the record, and the earlier steps, the trigger, a loop's item and index.
    let as_json = |v: &Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
    let mut names = serde_json::Map::new();
    names.insert("value".to_owned(), as_json(env.value));
    for (name, value) in env.names {
        names.insert(name.clone(), as_json(value));
    }
    let answer = effects
        .script(crate::ScriptRequest {
            language,
            code: code.to_owned(),
            names,
            time,
            runtime: Some(RuntimeRequest {
                runtime: on.runtime,
                packages: on.packages.clone(),
                memory: on.memory,
            }),
        })
        .await?;
    let Value::Record(fields) = answer else {
        return Err("the script gave no answer".to_owned());
    };
    let logs = match fields.get("logs") {
        Some(Value::List(lines)) => lines.iter().map(crate::template::as_text).collect(),
        _ => Vec::new(),
    };
    Ok((fields.get("result").cloned().unwrap_or(Value::Null), logs))
}

/// Every set of packages a workflow's steps name, by runtime (`python` or `node`): what saving it installs. Read
/// from its definition, steps inside branches, loops and agents' tools included.
#[must_use]
pub fn packages_of(definition: &Json) -> Vec<(&'static str, Vec<String>)> {
    let mut out = Vec::new();
    walk(definition, &mut out, 0);
    out.sort();
    out.dedup();
    out
}

fn walk(json: &Json, out: &mut Vec<(&'static str, Vec<String>)>, depth: usize) {
    if depth > 64 {
        return;
    }
    match json {
        Json::Object(fields) => {
            for (key, value) in fields {
                if let ("javascript" | "python", Json::Object(s)) = (key.as_str(), value)
                    && let Ok(Some(on)) = read(key, Some(s), key)
                    && !on.packages.is_empty()
                {
                    out.push((on.runtime, on.packages));
                }
                walk(value, out, depth + 1);
            }
        }
        Json::Array(items) => items.iter().for_each(|i| walk(i, out, depth + 1)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn settings(json: Json) -> Map<String, Json> {
        json.as_object().cloned().unwrap()
    }

    #[test]
    fn a_step_on_this_machines_interpreter_is_read_and_checked() {
        let on = read(
            "python",
            Some(&settings(json!({ "runtime": "python", "packages": ["requests==2.32.3"], "memory": "2GB", "code": "x" }))),
            "steps[0].python",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            (on.runtime, on.packages.len(), on.memory),
            ("python", 1, 2 * 1024 * 1024 * 1024)
        );
        assert_eq!(
            read("javascript", Some(&settings(json!({ "code": "x" }))), "a").unwrap(),
            None
        );
        for (kind, wrong, says) in [
            ("javascript", json!({ "runtime": "python" }), "built-in"),
            (
                "javascript",
                json!({ "packages": ["dayjs@1.11.13"] }),
                "add runtime: node",
            ),
            (
                "javascript",
                json!({ "runtime": "node", "packages": ["dayjs@^1"] }),
                "exact version",
            ),
            (
                "python",
                json!({ "runtime": "python", "packages": "requests" }),
                "a list",
            ),
            (
                "python",
                json!({ "runtime": "python", "memory": "8KB" }),
                "from 64MB",
            ),
            (
                "python",
                json!({ "runtime": "python", "state": true }),
                "built-in script",
            ),
        ] {
            let said = read(kind, Some(&settings(wrong.clone())), "s").unwrap_err();
            assert!(said.contains(says), "{wrong}: {said}");
        }
    }

    #[test]
    fn every_set_of_packages_a_workflow_names_is_found() {
        let definition = json!({ "steps": [
            { "name": "a", "python": { "runtime": "python", "packages": ["b==1", "a==2"], "code": "x" } },
            { "name": "b", "if": { "when": "true", "then": [
                { "name": "c", "javascript": { "runtime": "node", "packages": ["dayjs@1.11.13"], "code": "x" } },
                { "name": "d", "javascript": { "code": "built in" } },
            ] } },
        ] });
        assert_eq!(
            packages_of(&definition),
            [
                ("node", vec!["dayjs@1.11.13".to_owned()]),
                ("python", vec!["b==1".to_owned(), "a==2".to_owned()])
            ]
        );
    }
}
