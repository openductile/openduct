// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `openduct` step: the studio's own API, from a workflow. It lists the workspace's workflows and reads one, reads
//! a workflow's runs (or every workflow's) and its metrics - how many runs, how they ended, the AI tokens they used -
//! starts a run, and turns a workflow on or off: a watch over what the workspace's own AI workflows spend, with a
//! switch for one that runs away. It lists the workspace's credentials too - each one's name, kind, the names of its
//! fields and when it was made and last changed, never a value - so a workflow can say which keys are due a change.
//!
//! A test run asks the studio nothing: the step's `sample`, when it has one, is its result there, so the steps after
//! it are tried on something shaped like a real answer.
//!
//! It is called with an API token of the workspace (a credential of kind `openduct`), and may do what the token may:
//! a viewer's reads; an editor's also runs and turns workflows on and off. The studio the run is in answers it, as
//! it answers the token over HTTP - the same checks, the same limit a minute, the same audit log.
//!
//! ```yaml
//! - name: off
//!   openduct: { credential: studio, action: turn_off, workflow: "{{ item.id }}" }
//! ```

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use crate::agent::Pending;
use crate::model::Tree;
use crate::run::{Effects, HttpRequest};
use crate::template::Template;

/// What the step can do, in the order the builder offers them.
pub const ACTIONS: &[&str] = &[
    "list_workflows",
    "get_workflow",
    "list_runs",
    "get_run",
    "metrics",
    "run",
    "turn_on",
    "turn_off",
    "list_credentials",
];
/// How long the studio has to answer.
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
/// The settings the step takes.
const SETTINGS: &[&str] = &[
    "credential",
    "action",
    "workflow",
    "run",
    "input",
    "status",
    "since",
    "limit",
    "steps",
    "sample",
];
/// The most runs `list_runs` of one workflow reads, newest first; 50 unless it says.
pub const MAX_RUNS: u64 = 500;

/// The studio a run is in, as the `openduct` step reaches it: a request to its API by path, answered as over HTTP.
pub trait Studio: Send + Sync + std::fmt::Debug {
    /// The studio's answer to `request` (its url a path, `/api/...`): `{status, headers, body}`.
    fn call<'a>(&'a self, request: HttpRequest) -> Pending<'a>;
}

/// An `openduct` step, as read.
#[derive(Debug, Clone)]
pub struct OwnApi {
    pub credential: String,
    pub action: &'static str,
    pub workflow: Option<Template>,
    pub run: Option<Template>,
    pub input: Option<Tree>,
    /// list_runs: only the runs that ended so (`done`, `failed`, `waiting`, `skipped`).
    pub status: Option<Template>,
    /// list_runs: only the runs that started at or after this time.
    pub since: Option<Template>,
    /// list_runs: each run's steps with their results too (by default only their count, names and errors).
    pub steps: bool,
    /// list_runs of one workflow: how many of its newest runs are read (50 unless it says, at most 500).
    pub limit: Option<u64>,
    /// What a test run gives as the step's result in place of asking the studio: any JSON, shaped like the action's
    /// real answer.
    pub sample: Option<Json>,
}

/// What reads a step's settings: their templates and trees, as the workflow's reader reads them.
pub(crate) struct Readers<T, R> {
    pub template: T,
    pub tree: R,
}

/// Reads an `openduct` step's settings.
pub(crate) fn read<T, R>(body: &Json, at: &str, readers: &Readers<T, R>) -> Result<OwnApi, String>
where
    T: Fn(&Json, &str) -> Result<Template, String>,
    R: Fn(&Json, &str) -> Result<Tree, String>,
{
    let s = body.as_object().ok_or_else(|| {
        format!("{at}: a credential and an action, as {{ credential: studio, action: list_workflows }}")
    })?;
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of openduct ({})",
            SETTINGS.join(", ")
        ));
    }
    let credential = s
        .get("credential")
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("{at}.credential: the credential holding an API token of the workspace"))?
        .to_owned();
    let said = s.get("action").and_then(Json::as_str).unwrap_or_default().trim();
    let action = *ACTIONS
        .iter()
        .find(|a| **a == said)
        .ok_or_else(|| format!("{at}.action: one of {}, not {said:?}", ACTIONS.join(", ")))?;
    let template = |name: &str| -> Result<Option<Template>, String> {
        s.get(name)
            .filter(|v| !v.is_null())
            .map(|v| (readers.template)(v, &format!("{at}.{name}")))
            .transpose()
    };
    let step = OwnApi {
        credential,
        action,
        workflow: template("workflow")?,
        run: template("run")?,
        input: s
            .get("input")
            .filter(|v| !v.is_null())
            .map(|v| (readers.tree)(v, &format!("{at}.input")))
            .transpose()?,
        status: template("status")?,
        since: template("since")?,
        steps: match s.get("steps") {
            None | Some(Json::Null) => false,
            Some(Json::Bool(b)) => *b,
            Some(_) => {
                return Err(format!(
                    "{at}.steps: true to have each run's steps with their results"
                ));
            }
        },
        limit: match s.get("limit") {
            None | Some(Json::Null) => None,
            Some(n) => Some(n.as_u64().filter(|n| (1..=MAX_RUNS).contains(n)).ok_or_else(|| {
                format!("{at}.limit: how many of the workflow's newest runs are read, 1 to {MAX_RUNS}")
            })?),
        },
        sample: crate::run::http_sample(s.get("sample"), at)?,
    };
    let needs_workflow = !matches!(action, "list_workflows" | "list_runs" | "list_credentials");
    if needs_workflow && step.workflow.is_none() {
        return Err(format!(
            "{at}.workflow: the id of the workflow to {}",
            action.replace('_', " ")
        ));
    }
    if action == "get_run" && step.run.is_none() {
        return Err(format!("{at}.run: the run to read, as its id"));
    }
    let only = |name: &str, given: bool, for_actions: &str| -> Result<(), String> {
        if given {
            Err(format!("{at}.{name}: only for {for_actions}, not {action}"))
        } else {
            Ok(())
        }
    };
    only(
        "workflow",
        step.workflow.is_some() && action == "list_credentials",
        "a workflow's actions",
    )?;
    only("input", step.input.is_some() && action != "run", "run")?;
    only("run", step.run.is_some() && action != "get_run", "get_run")?;
    let lists = action == "list_runs";
    only("status", step.status.is_some() && !lists, "list_runs")?;
    only("since", step.since.is_some() && !lists, "list_runs")?;
    only(
        "steps",
        step.steps && !matches!(action, "list_runs" | "get_run"),
        "list_runs and get_run",
    )?;
    only(
        "limit",
        step.limit.is_some() && !(lists && step.workflow.is_some()),
        "list_runs of one workflow",
    )?;
    Ok(step)
}

/// Asks the studio for an `openduct` step: its answer, or why the studio refused.
pub(crate) async fn run(effects: &dyn Effects, step: &OwnApi, env: &Env<'_>) -> Result<Value, String> {
    let credential = effects.credential(&step.credential)?;
    if !matches!(credential.kind.as_str(), "openduct" | "test") {
        return Err(format!(
            "{} is a {} credential: an openduct step takes an openduct one (an API token of the workspace)",
            step.credential, credential.kind
        ));
    }
    let token = credential
        .fields
        .get("token")
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        // A test run with no such credential stands in with a hidden one: nothing is sent.
        .or_else(|| (credential.kind == "test").then(|| crate::apps::MASK.to_owned()))
        .ok_or_else(|| {
            format!(
                "{}: its token, an API token made in the studio's Settings",
                step.credential
            )
        })?;
    let request = request(step, env, &token)?;
    let answer = effects.studio(request).await?;
    // A test run's: the sample the step was given, shaped like a real answer, beside what would have been asked.
    if let Some(sample) = &step.sample
        && effects.samples()
        && not_asked(&answer)
    {
        return Ok(Value::from_json(sample));
    }
    let filters = Filters {
        status: rendered(step.status.as_ref(), env)?,
        since: match rendered(step.since.as_ref(), env)? {
            Some(t) => Some(time(&t).ok_or_else(|| format!("since: {t:?} is not a time"))?),
            None => None,
        },
        run: rendered(step.run.as_ref(), env)?,
        steps: step.steps,
    };
    answered(step.action, answer, &filters)
}

/// Whether `answer` is a request shown and not sent (a test run's): it has no status.
fn not_asked(answer: &Value) -> bool {
    !matches!(answer, Value::Record(r) if r.get("status").is_some_and(|s| !matches!(s, Value::Null)))
}

/// A setting worked out, trimmed: none when empty.
fn rendered(t: Option<&Template>, env: &Env<'_>) -> Result<Option<String>, String> {
    Ok(t.map(|t| t.render(env))
        .transpose()?
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty()))
}

/// A time as milliseconds since 1970: from an ISO time, a day, or a number of milliseconds.
fn time(text: &str) -> Option<i64> {
    if let Ok(ms) = text.parse::<i64>() {
        return Some(ms);
    }
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(text) {
        return Some(t.timestamp_millis());
    }
    chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d")
        .ok()
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .map(|t| t.and_utc().timestamp_millis())
}

/// The request an `openduct` step makes.
fn request(step: &OwnApi, env: &Env<'_>, token: &str) -> Result<HttpRequest, String> {
    let workflow = || -> Result<String, String> {
        let said = rendered(step.workflow.as_ref(), env)?.unwrap_or_default();
        if said.is_empty()
            || !said
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!(
                "workflow: {said:?} is not a workflow's id. A step names a workflow by its id (list_workflows gives \
                 each one's); a workflow file may name it by its name, which a push turns into its id"
            ));
        }
        Ok(said)
    };
    let (method, path, body) = match step.action {
        "list_workflows" => ("GET", "/api/workflows".to_owned(), None),
        "get_workflow" => ("GET", format!("/api/workflows/{}", workflow()?), None),
        "list_runs" if step.workflow.is_none() => ("GET", "/api/runs".to_owned(), None),
        "list_runs" | "get_run" => ("GET", format!("/api/workflows/{}/runs", workflow()?), None),
        "metrics" => ("GET", format!("/api/workflows/{}/metrics", workflow()?), None),
        "list_credentials" => ("GET", "/api/credentials".to_owned(), None),
        "run" => {
            let input = match &step.input {
                Some(t) => crate::run::tree(t, env)?.to_json(),
                None => "{}".to_owned(),
            };
            let body = format!("{{\"input\":{input}}}");
            ("POST", format!("/api/workflows/{}/run", workflow()?), Some(body))
        }
        "turn_on" | "turn_off" => {
            let body = json!({ "active": step.action == "turn_on" }).to_string();
            (
                "POST",
                format!("/api/workflows/{}/active", workflow()?),
                Some(body),
            )
        }
        other => return Err(format!("{other}: not an action of openduct")),
    };
    let path = match step.limit {
        Some(limit) if step.action == "list_runs" => format!("{path}?limit={limit}"),
        _ => path,
    };
    Ok(HttpRequest {
        read: method == "GET",
        method: method.to_owned(),
        url: path,
        headers: vec![
            ("authorization".to_owned(), format!("Bearer {token}")),
            ("accept".to_owned(), "application/json".to_owned()),
        ],
        query: Vec::new(),
        body: body.map(|b| ("application/json".to_owned(), b.into_bytes())),
        timeout: TIMEOUT,
    })
}

/// What `list_runs` and `get_run` keep of the runs the studio gives.
struct Filters {
    status: Option<String>,
    since: Option<i64>,
    run: Option<String>,
    steps: bool,
}

/// The studio's answer as the step's result; a refusal is the step's failure, in the studio's words.
fn answered(action: &str, answer: Value, filters: &Filters) -> Result<Value, String> {
    let shown: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
    // A test run's, or a preview's change: what would have been asked - a list empty beside it, so the steps after
    // it run as they would on a workspace with nothing in it.
    let Some(status) = shown.get("status").and_then(Json::as_u64) else {
        let mut stand_in = shown.as_object().cloned().unwrap_or_default();
        match action {
            "list_workflows" => {
                stand_in.insert("workflows".to_owned(), json!([]));
            }
            "list_credentials" => {
                stand_in.insert("credentials".to_owned(), json!([]));
            }
            "list_runs" => {
                stand_in.extend([
                    ("count".to_owned(), json!(0)),
                    ("tokens".to_owned(), json!(0)),
                    ("runs".to_owned(), json!([])),
                ]);
            }
            _ => return Ok(answer),
        }
        return Ok(Value::from_json(&Json::Object(stand_in)));
    };
    let body = shown.get("body").cloned().unwrap_or(Json::Null);
    if !(200..300).contains(&status) {
        let why = body
            .get("detail")
            .or_else(|| body.get("title"))
            .or_else(|| body.get("error"))
            .and_then(Json::as_str)
            .map_or_else(|| body.to_string().chars().take(300).collect(), str::to_owned);
        return Err(format!("the studio answered {status}: {why}"));
    }
    let runs = || {
        body.get("runs")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default()
    };
    Ok(Value::from_json(&match action {
        "list_runs" => {
            let kept: Vec<Json> = runs()
                .into_iter()
                .filter(|r| {
                    filters
                        .status
                        .as_deref()
                        .is_none_or(|s| r.get("status").and_then(Json::as_str) == Some(s))
                })
                .filter(|r| {
                    filters
                        .since
                        .is_none_or(|t| r.get("at").and_then(Json::as_i64).is_some_and(|at| at >= t))
                })
                .map(|r| shown_run(r, filters.steps))
                .collect();
            json!({ "count": kept.len(), "tokens": kept.iter().map(|r| r.get("tokens").and_then(Json::as_u64).unwrap_or(0)).sum::<u64>(), "runs": kept })
        }
        "get_run" => {
            let wanted = filters.run.as_deref().unwrap_or_default();
            match runs()
                .into_iter()
                .find(|r| r.get("run").and_then(Json::as_str) == Some(wanted))
            {
                Some(run) => shown_run(run, filters.steps),
                None => {
                    return Err(format!(
                        "no run {wanted:?} of this workflow (or it is no longer kept)"
                    ));
                }
            }
        }
        "metrics" => body.get("metrics").cloned().unwrap_or(body),
        _ => body,
    }))
}

/// A run as the step gives it: its id, workflow, status, error, start, time taken, the AI tokens its steps used, its
/// goal as measured (when its workflow has one) -
/// and its steps by name, with their results only when asked for (they hold the run's data).
fn shown_run(run: Json, with_results: bool) -> Json {
    let steps = run
        .get("steps")
        .and_then(Json::as_array)
        .cloned()
        .unwrap_or_default();
    let tokens: u64 = steps
        .iter()
        .filter_map(|s| s.pointer("/result/usage"))
        .map(|u| {
            ["prompt_tokens", "completion_tokens"]
                .iter()
                .map(|k| u.get(*k).and_then(Json::as_u64).unwrap_or(0))
                .sum::<u64>()
        })
        .sum();
    let failed = steps
        .iter()
        .find(|s| s.get("error").is_some_and(|e| !e.is_null()))
        .and_then(|s| s.get("name").and_then(Json::as_str))
        .map(str::to_owned);
    let shown_steps: Vec<Json> = steps
        .into_iter()
        .map(|s| {
            if with_results {
                s
            } else {
                {
                    let of = |k: &str| s.get(k).cloned().unwrap_or(Json::Null);
                    json!({ "name": of("name"), "kind": of("kind"), "ms": of("ms"), "error": of("error") })
                }
            }
        })
        .collect();
    let mut out = Map::new();
    for key in ["run", "workflow", "status", "error", "at", "ms"] {
        if let Some(v) = run.get(key) {
            out.insert(key.to_owned(), v.clone());
        }
    }
    // What the workflow is for, measured: whether this run met its goal, in numbers and one sentence - and what the
    // run cost, where the installation has prices for its models.
    for name in ["goal", "cost"] {
        if let Some(given) = run.get(name).filter(|g| g.is_object()) {
            out.insert(name.to_owned(), given.clone());
        }
    }
    out.insert("failed_step".to_owned(), failed.map_or(Json::Null, Json::String));
    out.insert("tokens".to_owned(), json!(tokens));
    out.insert("steps".to_owned(), Json::Array(shown_steps));
    Json::Object(out)
}

/// The settings a new `openduct` step starts with in the builder, by action.
pub fn example(action: &str) -> Map<String, Json> {
    let mut m = Map::new();
    m.insert("credential".to_owned(), json!("studio"));
    m.insert("action".to_owned(), json!(action));
    if !matches!(action, "list_workflows" | "list_runs" | "list_credentials") {
        m.insert("workflow".to_owned(), json!("{{ value.workflow }}"));
    }
    m
}

#[cfg(test)]
#[path = "own_api_tests.rs"]
mod tests;
