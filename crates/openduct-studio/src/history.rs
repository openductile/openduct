// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's history: its runs (each step's result, an AI step's transcript among them), its metrics worked out
//! from them, and the events set aside when their run failed - which can be run again once the cause is fixed.

use std::collections::BTreeMap;

use hyper::StatusCode;
use kafka_protocol::records::{Record, RecordBatchDecoder};
use openduct_broker::client::{LATEST, Routed, records};
use openduct_flow::runner::{self, Topics};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;
use crate::workflows::workflow_in;

/// The most runs shown from a history at once.
const SHOWN_RUNS: i64 = 50;
/// The most runs the Runs page shows, across a workspace's workflows.
const SHOWN_ALL: usize = 300;
/// The runs metrics are worked out from.
const MEASURED_RUNS: i64 = 500;
/// The runs of a workflow looked through for those a search wants (by how they ended, by their own data).
const SEARCHED: i64 = 5_000;

/// The runs of `topic` the Runs page shows: the newest `limit`, or the newest `limit` of those `wanted` among the
/// last [`SEARCHED`]; without their values when the workflow hides them.
async fn wanted_runs(
    state: &State,
    w: &crate::model::WorkflowRecord,
    wanted: &crate::run_views::Wanted,
    limit: i64,
) -> Result<Vec<Value>, String> {
    let n = if wanted.any() { SEARCHED.max(limit) } else { limit };
    let found = last(state, &w.id, Topics::of(&w.id).runs, n, 0).await?;
    let hidden = crate::run_views::hides(&crate::workflows::definition_of(state, w).await);
    // What each cost, by the installation's prices: worked out here, as the run is read, and never kept with it.
    let prices = crate::costs::list(state).await;
    Ok(runs_of(&found)
        .into_iter()
        .filter(|r| wanted.keeps(r))
        .take(usize::try_from(limit).unwrap_or(50))
        .map(|r| crate::costs::with_cost(crate::run_views::shown(r, hidden), &prices))
        .collect())
}

/// The last `n` messages of `topic` (one partition) from `from` on, oldest first.
/// Where a topic's partition 0 ends: the offset its next record will have.
pub(crate) async fn end_of(client: &mut Routed, topic: &str) -> Result<i64, String> {
    client
        .list_offset(topic, 0, LATEST)
        .await
        .map_err(|e| e.to_string())
}

pub(crate) async fn tail(client: &mut Routed, topic: &str, n: i64, from: i64) -> Result<Vec<Record>, String> {
    let end = client
        .list_offset(topic, 0, LATEST)
        .await
        .map_err(|e| e.to_string())?;
    let mut next = (end - n).max(from).max(0);
    let mut out = Vec::new();
    while next < end {
        let fetched = client
            .fetch(topic, &[(0, next)], 0, 4 * 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let Some(answer) = fetched.into_iter().next() else {
            break;
        };
        if answer.error_code == 1 && next < answer.log_start {
            next = answer.log_start;
            continue;
        }
        let before = next;
        out.extend(records_from(answer.batches, &mut next));
        if next == before {
            break;
        }
    }
    Ok(out)
}

/// The records of `topic` (one partition) from offset `start` up to, not including, `end`, each with its offset.
pub(crate) async fn between(
    client: &mut Routed,
    topic: &str,
    start: i64,
    end: i64,
) -> Result<Vec<(i64, Record)>, String> {
    let mut next = start.max(0);
    let mut out = Vec::new();
    while next < end {
        let fetched = client
            .fetch(topic, &[(0, next)], 0, 4 * 1024 * 1024)
            .await
            .map_err(|e| e.to_string())?;
        let Some(answer) = fetched.into_iter().next() else {
            break;
        };
        if answer.error_code == 1 && next < answer.log_start {
            next = answer.log_start;
            continue;
        }
        let before = next;
        for record in records_from(answer.batches, &mut next) {
            if record.offset < end {
                out.push((record.offset, record));
            }
        }
        if next == before {
            break;
        }
    }
    Ok(out)
}

/// The records of a fetch's answer from offset `next` on, `next` moved past them.
pub(crate) fn records_from(mut batches: bytes::Bytes, next: &mut i64) -> Vec<Record> {
    let mut out = Vec::new();
    while !batches.is_empty() {
        let Ok(set) =
            RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
        else {
            break;
        };
        for record in set.records {
            if record.offset >= *next && !record.control {
                *next = record.offset + 1;
                out.push(record);
            }
        }
    }
    out
}

/// The last `n` messages of one of a workflow's topics, the topics made first if they are missing.
pub(crate) async fn last(
    state: &State,
    id: &str,
    topic: String,
    n: i64,
    from: i64,
) -> Result<Vec<Record>, String> {
    let id = id.to_owned();
    state
        .with_client(|client| {
            Box::pin(async move {
                runner::prepare(client, &id).await?;
                tail(client, &topic, n, from).await
            })
        })
        .await
}

pub(crate) fn runs_of(found: &[Record]) -> Vec<Value> {
    let mut runs: Vec<Value> = found
        .iter()
        .filter_map(|r| r.value.as_ref().and_then(|v| serde_json::from_slice(v).ok()))
        .collect();
    runs.reverse();
    // forms-and-resume: a run that waited is kept again each time it goes on: of its records, the one that got
    // furthest is the run (each part has the steps of those before it), wherever it is in the history.
    let furthest = |r: &Value| {
        (
            r["steps"].as_array().map_or(0, Vec::len),
            r["status"] != "waiting",
        )
    };
    let mut best: std::collections::HashMap<String, (usize, bool)> = std::collections::HashMap::new();
    for r in &runs {
        if let Some(id) = r["run"].as_str() {
            let here = furthest(r);
            best.entry(id.to_owned())
                .and_modify(|b| *b = (*b).max(here))
                .or_insert(here);
        }
    }
    let mut shown = std::collections::HashSet::new();
    runs.retain(|r| match r["run"].as_str() {
        Some(id) => best.get(id) == Some(&furthest(r)) && shown.insert(id.to_owned()),
        None => true,
    });
    runs
}

/// The newest runs of every workflow of the workspace, newest first, each with its workflow's id and name.
pub(crate) async fn all_runs(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let wanted = match crate::run_views::Wanted::from_query(&call.query) {
        Ok(w) => w,
        Err(e) => return problem(StatusCode::BAD_REQUEST, &e),
    };
    let _ = state.model.workflows.refresh().await;
    let mine: Vec<_> = state
        .model
        .workflows
        .all()
        .await
        .into_iter()
        .map(|(_, w)| w)
        .filter(|w| w.workspace == access.workspace.id && w.deleted.is_none())
        .collect();
    let mut all: Vec<Value> = Vec::new();
    for w in &mine {
        // A workflow that never ran has no history yet: nothing to show, not a failure.
        let found = wanted_runs(state, w, &wanted, SHOWN_RUNS)
            .await
            .unwrap_or_default();
        for mut run in found {
            if let Some(fields) = run.as_object_mut() {
                fields.insert("workflow".to_owned(), json!({ "id": w.id, "name": w.name }));
            }
            all.push(run);
        }
    }
    all.sort_by_key(|r| std::cmp::Reverse(r["at"].as_i64().unwrap_or(0)));
    all.truncate(SHOWN_ALL);
    json(StatusCode::OK, &json!({ "runs": all }))
}

pub(crate) async fn runs(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let w = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let wanted = match crate::run_views::Wanted::from_query(&call.query) {
        Ok(w) => w,
        Err(e) => return problem(StatusCode::BAD_REQUEST, &e),
    };
    // `?limit=`: more of them, as many as metrics are worked out from, at most.
    let limit = crate::hooks::form(&call.query)
        .get("limit")
        .and_then(Value::as_str)
        .and_then(|l| l.parse::<i64>().ok())
        .map_or(SHOWN_RUNS, |l| l.clamp(1, MEASURED_RUNS));
    match wanted_runs(state, &w, &wanted, limit).await {
        Ok(found) => json(StatusCode::OK, &json!({ "runs": found })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// The run `run` of a workflow as its history keeps it, looked for among its last [`SEARCHED`] runs.
pub(crate) async fn kept_run(state: &State, id: &str, run: &str) -> Result<Option<Value>, String> {
    let found = last(state, id, Topics::of(id).runs, SEARCHED, 0).await?;
    Ok(runs_of(&found)
        .into_iter()
        .find(|r| r.get("run").and_then(Value::as_str) == Some(run)))
}

/// The value at `share` (0 to 1) of sorted `values`.
fn at(values: &[u64], share: f64) -> u64 {
    if values.is_empty() {
        return 0;
    }
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )] // an index
    let i = ((values.len() - 1) as f64 * share).round() as usize;
    values.get(i).copied().unwrap_or(0)
}

/// What the last runs say: how many, how they ended, how long they took, the tokens AI steps used, and each step's
/// time and failures.
pub(crate) fn measure(runs: &[Value]) -> Value {
    let mut by_status: BTreeMap<String, u64> = BTreeMap::new();
    let mut durations: Vec<u64> = Vec::new();
    let (mut prompt, mut completion) = (0u64, 0u64);
    let mut steps: BTreeMap<String, (u64, u64, u64, u64)> = BTreeMap::new();
    for run in runs {
        let status = run
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_owned();
        *by_status.entry(status).or_default() += 1;
        durations.push(run.get("ms").and_then(Value::as_u64).unwrap_or(0));
        for step in run.get("steps").and_then(Value::as_array).into_iter().flatten() {
            let name = step
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let entry = steps.entry(name).or_default();
            entry.0 += 1;
            entry.1 += step.get("ms").and_then(Value::as_u64).unwrap_or(0);
            if step.get("error").is_some_and(|e| !e.is_null()) {
                entry.2 += 1;
            }
            if let Some(usage) = step.pointer("/result/usage") {
                let p = usage.get("prompt_tokens").and_then(Value::as_u64).unwrap_or(0);
                let c = usage
                    .get("completion_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                prompt += p;
                completion += c;
                entry.3 += p + c;
            }
        }
    }
    durations.sort_unstable();
    let goal = crate::goals::measure(runs);
    // installation: a scheduled time not run while runs were held is shown, and is no run.
    let total = runs.len() as u64 - by_status.get("held").copied().unwrap_or(0);
    let done = by_status.get("done").copied().unwrap_or(0) + by_status.get("skipped").copied().unwrap_or(0);
    #[allow(clippy::cast_precision_loss)] // run counts
    let success = if total == 0 {
        Value::Null
    } else {
        json!((done as f64 / total as f64 * 1000.0).round() / 10.0)
    };
    let per_step: Vec<Value> = steps
        .into_iter()
        .map(|(name, (count, ms, failures, tokens))| {
            json!({ "name": name, "runs": count, "average_ms": ms.checked_div(count).unwrap_or(0), "failures": failures, "tokens": tokens })
        })
        .collect();
    json!({
        "runs": total,
        "by_status": by_status,
        "success_percent": success,
        "duration_ms": { "median": at(&durations, 0.5), "p95": at(&durations, 0.95), "max": durations.last().copied().unwrap_or(0) },
        "tokens": { "prompt_tokens": prompt, "completion_tokens": completion, "total_tokens": prompt + completion },
        "steps": per_step,
        "goal": goal,
    })
}

/// The event and details of a workflow's most recent run, for a preview on real data.
pub(crate) async fn last_event(state: &State, id: &str, name: Option<&str>) -> Option<(Value, Value)> {
    // Of several triggers, the last of the one called `name`, among the latest runs.
    let looked = if name.is_some() { 500 } else { 1 };
    let found = last(state, id, Topics::of(id).runs, looked, 0).await.ok()?;
    let run: Value = found
        .iter()
        .rev()
        .filter_map(|r| serde_json::from_slice::<Value>(r.value.as_ref()?).ok())
        .find(|run| {
            name.is_none_or(|name| {
                run.get("trigger")
                    .and_then(|t| t.get("name"))
                    .and_then(Value::as_str)
                    == Some(name)
            })
        })?;
    Some((
        run.get("event").cloned().unwrap_or(Value::Null),
        run.get("trigger").cloned().unwrap_or(Value::Null),
    ))
}

pub(crate) async fn metrics(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(answer) = workflow_in(state, &access, id).await {
        return answer;
    }
    match last(state, id, Topics::of(id).runs, MEASURED_RUNS, 0).await {
        Ok(found) => {
            let runs = runs_of(&found);
            let mut metrics = measure(&runs);
            // What its runs used and cost, in all and by day, by the installation's prices.
            let cost = crate::costs::measure(&runs, &crate::costs::list(state).await);
            if let Some(fields) = metrics.as_object_mut() {
                fields.insert("cost".to_owned(), cost);
            }
            json(StatusCode::OK, &json!({ "metrics": metrics }))
        }
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// The headers a record run again from its failed step carries: the first run's id (`run`, from the record set
/// aside), and the steps its run had ended, as `kept` (the runs as the history kept them) has them
/// (openduct_flow::catcherr::again).
pub(crate) fn again_headers(
    run: Option<bytes::Bytes>,
    kept: &std::collections::HashMap<String, Value>,
) -> Vec<(String, bytes::Bytes)> {
    let found = run
        .as_ref()
        .and_then(|r| kept.get(String::from_utf8_lossy(r).as_ref()));
    openduct_flow::catcherr::again::again_headers(run, found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_count_runs_time_them_and_add_up_tokens() {
        let runs = vec![
            json!({ "status": "done", "ms": 100, "steps": [
                { "name": "ask", "ms": 90, "error": null, "result": { "usage": { "prompt_tokens": 10, "completion_tokens": 5 } } },
            ] }),
            json!({ "status": "failed", "ms": 300, "steps": [ { "name": "ask", "ms": 280, "error": "answered 500" } ] }),
            json!({ "status": "skipped", "ms": 10, "steps": [] }),
        ];
        let m = measure(&runs);
        assert_eq!(m["runs"], 3);
        assert_eq!(m["by_status"]["failed"], 1);
        assert_eq!(m["success_percent"], 66.7);
        assert_eq!(m["duration_ms"]["median"], 100);
        assert_eq!(m["duration_ms"]["max"], 300);
        assert_eq!(m["tokens"]["total_tokens"], 15);
        assert_eq!(
            m["steps"][0],
            json!({ "name": "ask", "runs": 2, "average_ms": 185, "failures": 1, "tokens": 15 })
        );
        assert_eq!(measure(&[])["success_percent"], Value::Null);
    }

    #[test]
    fn a_run_again_from_its_failed_step_takes_the_steps_that_had_ended() {
        use openduct_flow::journal::AGAIN;
        let run = json!({ "run": "0-7", "status": "failed", "steps": [
            { "name": "fetch", "kind": "http", "result": { "status": 200 }, "error": null, "print": "aa" },
            { "name": "tidy", "kind": "http", "result": { "error": "x" }, "error": "x" },
            { "name": "pay", "kind": "http", "result": { "error": "declined" }, "error": "declined" },
        ] });
        let ended = openduct_flow::catcherr::again::ended_steps(&run).unwrap();
        assert_eq!(
            ended.len(),
            2,
            "up to the step it failed at; a step that went on despite its error ended"
        );
        let kept = [("0-7".to_owned(), run.clone())].into();
        let headers = again_headers(Some(bytes::Bytes::from_static(b"0-7")), &kept);
        assert_eq!(headers[0], (AGAIN.to_owned(), bytes::Bytes::from_static(b"0-7")));
        let steps: Value = serde_json::from_slice(&headers[1].1).unwrap();
        assert_eq!(steps[0]["name"], "fetch");
        // Its values not kept (keep_runs: steps): from its first step, with the same keys.
        let outline = [(
            "0-7".to_owned(),
            json!({ "run": "0-7", "kept": "steps", "steps": [] }),
        )]
        .into();
        assert_eq!(
            again_headers(Some(bytes::Bytes::from_static(b"0-7")), &outline).len(),
            1
        );
        // Undoing had begun: from its first step.
        let undone = json!({ "steps": [
            { "name": "pay", "error": "declined" },
            { "name": "refund", "error": null, "undo_of": "charge" },
        ] });
        assert!(openduct_flow::catcherr::again::ended_steps(&undone).is_none());
        assert!(again_headers(None, &kept).is_empty());
    }
}
