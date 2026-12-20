// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's handover sheet from the studio ([`openduct_flow::sheet`]): the page made from its newest version,
//! with what only the studio knows - which version it is, how its measured runs went against its goal, and who
//! administers the workspace. Its kept cases are listed, not tried: a read starts no runs (`cases/run` tries them).

use hyper::StatusCode;
use openduct_flow::runner::Topics;
use openduct_flow::sheet::{Known, Runs, markdown};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;
use crate::workflows::{definition_of, workflow_in};

/// How many of its newest runs are counted.
const COUNTED: i64 = 500;

/// What `runs` (newest first) say, as counts and the goal's own sentence: never a value of a record.
fn counted(runs: &[Value]) -> Runs {
    let goal = crate::goals::measure(runs);
    Runs {
        count: runs.len() as u64,
        goal_latest: goal.get("latest").and_then(Value::as_str).map(str::to_owned),
        met: goal.get("met").and_then(Value::as_u64).unwrap_or(0),
        missed: goal.get("missed").and_then(Value::as_u64).unwrap_or(0),
    }
}

/// `GET /api/workflows/<id>/sheet`: `{ markdown, version }` - the sheet of the newest version kept.
pub(crate) async fn sheet(state: &State, call: &Call, id: &str) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let record = match workflow_in(state, &access, id).await {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let definition = definition_of(state, &record).await;
    let workflow = match crate::custom_apps::workflow(&record.workspace, &definition, Some(id)) {
        Ok(w) => w,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    };
    // Runs that cannot be read are said to be unread, not taken for none.
    let runs = crate::history::last(state, id, Topics::of(id).runs, COUNTED, 0)
        .await
        .ok()
        .map(|found| counted(&crate::history::runs_of(&found)));
    let users = state.model.users.all().await;
    let mut owners: Vec<String> = state
        .model
        .members
        .all()
        .await
        .into_iter()
        .filter(|(_, m)| m.workspace == record.workspace && m.deleted.is_none() && m.role == Role::Admin)
        .filter_map(|(_, m)| {
            users
                .iter()
                .find(|(_, u)| u.id == m.user && u.deleted.is_none())
                .map(|(_, u)| u.name.clone())
        })
        .collect();
    owners.sort();
    // The record's time is in seconds; a day is all a reader needs of it.
    let saved = i64::try_from(record.updated.saturating_mul(1000))
        .map(openduct_flow::runner::iso)
        .unwrap_or_default();
    let known = Known {
        version: Some(format!(
            "version {}, saved {}",
            record.version,
            saved.get(..10).unwrap_or_default()
        )),
        runs,
        owners,
        ..Known::default()
    };
    json(
        StatusCode::OK,
        &json!({ "markdown": markdown(&workflow, &definition, &known), "version": record.version }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_counted_with_the_goals_own_sentence() {
        let run = |status: &str, says: &str| {
            json!({ "status": "done", "at": 1_796_000_000_000_i64,
            "goal": { "status": status, "value": 1, "says": says } })
        };
        let runs = vec![
            run("met", "41 of 44 - target at least 90%: met"),
            run("missed", "x"),
            json!({ "status": "failed" }),
        ];
        let counted = counted(&runs);
        assert_eq!((counted.count, counted.met, counted.missed), (3, 1, 1));
        assert_eq!(
            counted.goal_latest.as_deref(),
            Some("41 of 44 - target at least 90%: met")
        );
        assert_eq!(super::counted(&[]).count, 0);
    }
}
