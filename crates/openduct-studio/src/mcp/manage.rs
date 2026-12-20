// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The workspace's own tools on its MCP server, beside its workflows offered as tools: for an outside assistant to
//! see the workflows, try them, run them and read their runs. A token reaches them only when its maker said so - its
//! `workflows` scope: `read` (list them, read their runs, try one in a test run that sends nothing) or `run` (also
//! run one that is on, for real) - and only the workflows the token reaches.
//!
//! Each is named `openduct_...`, so a workflow's tool is not mistaken for one.

use std::time::Duration;

use openduct_flow::Event;
use openduct_flow::runner::{self, Topics};
use serde_json::{Value, json};

use super::calls::{MAX_ANSWER, failed, run_and_wait};
use super::tokens::McpToken;
use crate::State;
use crate::model::WorkflowRecord;
use crate::workflows::{definition_of, now_ms};

/// The scopes a token may have over the workspace's workflows.
pub(crate) const SCOPES: [&str; 2] = ["read", "run"];
/// How many runs `openduct_list_runs` gives at most; how long `openduct_run_workflow` waits for one.
const MAX_RUNS: i64 = 50;
const RUN_WAIT: Duration = Duration::from_secs(60);

fn may_run(token: &McpToken) -> bool {
    token.workflows.as_deref() == Some("run")
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
    })
}

/// The tools the token's scope gives, as `tools/list` shows them.
pub(crate) fn listed(token: &McpToken) -> Vec<Value> {
    if token.workflows.is_none() {
        return Vec::new();
    }
    let workflow =
        json!({ "type": "string", "description": "The workflow's id, as openduct_list_workflows gives it" });
    let input = json!({ "type": "object", "description": "The run's input (its value): a record of fields" });
    let mut out = vec![
        tool(
            "openduct_list_workflows",
            "Lists the workspace's workflows: each one's id, name, what starts it, whether it is on, and its version.",
            json!({}),
            &[],
        ),
        tool(
            "openduct_get_workflow",
            "One workflow: its definition (steps and settings, as its file has them) and its sample input.",
            json!({ "workflow": workflow }),
            &["workflow"],
        ),
        tool(
            "openduct_test_workflow",
            "Tries a workflow on an input (its sample when none) in a test run, which sends nothing: every step's result \
             and what each request would have sent.",
            json!({ "workflow": workflow, "input": input }),
            &["workflow"],
        ),
        tool(
            "openduct_list_runs",
            "A workflow's latest runs, newest first: how each started and ended, when, and how long it took.",
            json!({ "workflow": workflow, "limit": { "type": "integer", "minimum": 1, "maximum": MAX_RUNS } }),
            &["workflow"],
        ),
        tool(
            "openduct_get_run",
            "One run of a workflow, every step with its result and error.",
            json!({ "workflow": workflow, "run": { "type": "string", "description": "The run's id" } }),
            &["workflow", "run"],
        ),
    ];
    if may_run(token) {
        out.push(tool(
            "openduct_run_workflow",
            "Runs a workflow that is on, for real, on an input; waits up to a minute for it to end and gives its record \
             (or its id, to read it later with openduct_get_run).",
            json!({ "workflow": workflow, "input": input }),
            &["workflow"],
        ));
    }
    out
}

/// A tool's answer: a record, as text and structured content, within the largest answer.
fn answered(value: &Value) -> Value {
    let text = value.to_string();
    if text.len() > MAX_ANSWER {
        return failed(&format!(
            "the answer is larger than {} KiB: ask for less (fewer runs)",
            MAX_ANSWER / 1024
        ));
    }
    json!({ "content": [{ "type": "text", "text": text }], "structuredContent": value, "isError": false })
}

/// The workflow a call names, if the token reaches it.
async fn named(state: &State, token: &McpToken, arguments: &Value) -> Result<WorkflowRecord, Value> {
    let id = arguments["workflow"]
        .as_str()
        .ok_or_else(|| failed("workflow: the workflow's id, as openduct_list_workflows gives it"))?;
    let _ = state.model.workflows.refresh().await;
    state
        .model
        .workflows
        .get(id)
        .await
        .filter(|w| w.workspace == token.workspace && w.deleted.is_none() && token.reaches(&w.id))
        .ok_or_else(|| {
            failed(&format!(
                "no workflow {} this token reaches",
                id.chars().take(64).collect::<String>()
            ))
        })
}

async fn list(state: &State, token: &McpToken) -> Value {
    let _ = state.model.workflows.refresh().await;
    let mut out: Vec<(u64, Value)> = Vec::new();
    for (_, w) in state.model.workflows.all().await {
        if w.workspace != token.workspace || w.deleted.is_some() || !token.reaches(&w.id) {
            continue;
        }
        let definition = definition_of(state, &w).await;
        // Read as it is written, whatever the policies say: a list shows what is there.
        let starts = crate::custom_apps::read(&w.workspace, &definition, Some(&w.id))
            .map_or("unreadable", |f| crate::workflows::trigger_name(&f));
        out.push((
            w.created,
            json!({ "id": w.id, "name": w.name, "trigger": starts, "active": w.active, "version": w.version,
                    "description": definition.get("description") }),
        ));
    }
    out.sort_by_key(|(created, _)| *created);
    answered(&json!({ "workflows": out.into_iter().map(|(_, v)| v).collect::<Vec<_>>() }))
}

async fn test(state: &State, record: &WorkflowRecord, arguments: &Value) -> Value {
    let definition = definition_of(state, record).await;
    // A test run shows every step's values: one that hides its runs' values is not tried here, as in the studio.
    if crate::run_views::hides(&definition) {
        return failed("this workflow hides its runs' values: it can only be tried live");
    }
    let workflow = match crate::custom_apps::workflow(&record.workspace, &definition, Some(&record.id)) {
        Ok(w) => w,
        Err(e) => return failed(&format!("the workflow does not read: {e}")),
    };
    let input = match arguments.get("input") {
        Some(i) if !i.is_null() => i.clone(),
        _ => definition.get("sample").cloned().unwrap_or_else(|| json!({})),
    };
    let event = Event {
        value: openduct_expr::Value::from_json(&input),
        details: openduct_expr::Value::from_json(&json!({ "trigger": "test", "at": runner::iso(now_ms()) })),
    };
    // Its credentials masked, its files, tables and variables read, nothing sent.
    let effects = crate::cases::test_effects(state, &record.workspace);
    let ran = openduct_flow::run(&workflow, &event, &effects).await;
    answered(&json!({ "test": true, "run": ran.to_json() }))
}

async fn runs(state: &State, record: &WorkflowRecord, arguments: &Value) -> Result<Vec<Value>, Value> {
    let n = arguments["limit"].as_i64().unwrap_or(10).clamp(1, MAX_RUNS);
    let found = crate::history::last(state, &record.id, Topics::of(&record.id).runs, n, 0)
        .await
        .map_err(|_| failed("the workflow's runs cannot be read just now: try again in a moment"))?;
    // Shown as the studio shows them: without their values when the workflow hides them.
    let hidden = crate::run_views::hides(&definition_of(state, record).await);
    Ok(crate::history::runs_of(&found)
        .into_iter()
        .map(|run| crate::run_views::shown(run, hidden))
        .collect())
}

/// A run as a list shows it: all but its steps' results.
fn short(run: &Value) -> Value {
    json!({
        "run": run["run"], "status": run["status"], "at": run["at"], "error": run["error"], "ms": run["ms"],
        "trigger": run["trigger"], "steps": run["steps"].as_array().map_or(0, Vec::len),
    })
}

/// Answers a call of one of these tools; none when `name` is not one of them (or the token's scope does not give it).
pub(crate) async fn call(
    state: &State,
    token: &McpToken,
    name: &str,
    arguments: &Value,
    client: &str,
) -> Option<Value> {
    if !listed(token).iter().any(|t| t["name"] == name) {
        return None;
    }
    if name == "openduct_list_workflows" {
        return Some(list(state, token).await);
    }
    let record = match named(state, token, arguments).await {
        Ok(r) => r,
        Err(why) => return Some(why),
    };
    let Some(_running) = state.mcp.start(&token.workspace) else {
        return Some(failed(
            "too many calls are running in this workspace at once: try again in a moment",
        ));
    };
    Some(match name {
        "openduct_get_workflow" => {
            let definition = definition_of(state, &record).await;
            answered(
                &json!({ "id": record.id, "name": record.name, "active": record.active, "version": record.version,
                              "definition": definition }),
            )
        }
        "openduct_test_workflow" => test(state, &record, arguments).await,
        "openduct_list_runs" => match runs(state, &record, arguments).await {
            Ok(all) => answered(&json!({ "runs": all.iter().map(short).collect::<Vec<_>>() })),
            Err(why) => why,
        },
        "openduct_get_run" => {
            let wanted = arguments["run"].as_str().unwrap_or_default();
            let all = match runs(state, &record, &json!({ "limit": MAX_RUNS })).await {
                Ok(all) => all,
                Err(why) => return Some(why),
            };
            match all.into_iter().find(|r| r["run"] == wanted) {
                Some(run) => answered(&run),
                None => failed("no such run among the workflow's latest 50"),
            }
        }
        _ => {
            if !record.active {
                return Some(failed("the workflow is off: it runs only once it is turned on"));
            }
            // installation: while runs are held, none is started - an assistant waits for an answer, and none would come.
            if state.installation.is_held() {
                return Some(failed(
                    "runs are on hold just now: nothing can be run until they resume",
                ));
            }
            // Read as it would be run - its custom apps in reach, its policies applied - so a workflow a policy has come
            // to refuse says why here, where the assistant would otherwise wait for a run that never starts.
            let definition = definition_of(state, &record).await;
            if let Err(why) = crate::custom_apps::workflow(&record.workspace, &definition, Some(&record.id)) {
                return Some(failed(&format!("the workflow is not run: {why}")));
            }
            let hidden = crate::run_views::hides(&definition);
            let value = match arguments.get("input") {
                Some(i) if i.is_object() => i.clone(),
                _ => json!({}),
            };
            let mut details =
                json!({ "trigger": "tool", "tool": name, "token": token.name, "at": runner::iso(now_ms()) });
            if !client.is_empty()
                && let Some(fields) = details.as_object_mut()
            {
                fields.insert("client".to_owned(), json!(client));
            }
            match run_and_wait(state, &record.id, &value, &details, RUN_WAIT).await {
                Ok((_, Some(run))) => answered(&crate::run_views::shown(run, hidden)),
                Ok((run, None)) => answered(&json!({ "run": run, "status": "running",
                    "note": "still running after a minute: read it later with openduct_get_run" })),
                Err(_) => failed("the workflow could not be started just now: try again in a moment"),
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(workflows: Option<&str>) -> McpToken {
        McpToken {
            schema: 1,
            id: "t".to_owned(),
            workspace: "w".to_owned(),
            name: "assistant".to_owned(),
            hash: String::new(),
            hint: String::new(),
            tools: None,
            per_minute: 60,
            created: 0,
            by: "ann@example.com".to_owned(),
            revoked: None,
            workflows: workflows.map(str::to_owned),
        }
    }

    #[test]
    fn a_token_s_scope_gives_its_tools() {
        assert!(listed(&token(None)).is_empty(), "none unless its maker said so");
        let read: Vec<Value> = listed(&token(Some("read")))
            .iter()
            .map(|t| t["name"].clone())
            .collect();
        assert_eq!(
            read,
            [
                "openduct_list_workflows",
                "openduct_get_workflow",
                "openduct_test_workflow",
                "openduct_list_runs",
                "openduct_get_run"
            ]
        );
        let run = listed(&token(Some("run")));
        assert_eq!(run.len(), 6);
        assert_eq!(run[5]["name"], "openduct_run_workflow");
        assert_eq!(run[5]["inputSchema"]["required"], json!(["workflow"]));
    }

    #[test]
    fn a_run_is_listed_without_its_steps_results() {
        let run = json!({ "run": "r1", "status": "done", "at": 1, "ms": 5, "steps": [{ "result": "x" }, { "result": "y" }] });
        assert_eq!(short(&run)["steps"], 2);
        assert!(answered(&json!({ "x": "y".repeat(MAX_ANSWER) }))["isError"] == true);
    }
}
