// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `GET /api/installation/activity`: whether the installation is busy - so whoever upgrades or stops it can wait for
//! a quiet moment (hold first, wait until nothing is going, then restart):
//!
//! - `runs_going` and `polls_going`: runs, and polls (and renewals of app webhooks), going on this node now;
//! - `last_run_began`, `last_run_ended`: the last run's times on this node since it started;
//! - `kept`: what is kept to run - webhook deliveries, form answers, chat messages, the Run button's runs - not yet
//!   taken up by the workflows that are on, counted on the broker (so every node's);
//! - `held`: whether new runs are held.

use std::collections::HashMap;

use hyper::StatusCode;
use openduct_broker::client::{EARLIEST, LATEST, Routed};
use openduct_flow::runner::{Topics, iso};
use serde_json::json;

use crate::State;
use crate::http::{Answer, json};

/// What one workflow has kept that its runner has not taken up yet.
async fn kept_of(client: &mut Routed, id: &str) -> Result<u64, String> {
    let topics = Topics::of(id);
    let partitions = match client.partition_count(&topics.input).await {
        Ok(n) => n,
        // A workflow that was never started has nothing kept.
        Err(_) => return Ok(0),
    };
    let all: Vec<i32> = (0..partitions).collect();
    let committed: HashMap<i32, i64> = client
        .committed(&topics.group, &topics.input, &all)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .collect();
    let mut kept = 0u64;
    for p in all {
        let end = client
            .list_offset(&topics.input, p, LATEST)
            .await
            .map_err(|e| e.to_string())?;
        let from = match committed.get(&p) {
            Some(at) if *at >= 0 => *at,
            _ => client
                .list_offset(&topics.input, p, EARLIEST)
                .await
                .map_err(|e| e.to_string())?,
        };
        kept += u64::try_from(end - from).unwrap_or(0);
    }
    Ok(kept)
}

pub(super) async fn answer(state: &State) -> Answer {
    let now = openduct_flow::usage::activity();
    let _ = state.model.workflows.refresh().await;
    let on: Vec<String> = state
        .model
        .workflows
        .all()
        .await
        .into_iter()
        .filter(|(_, w)| w.active && w.deleted.is_none())
        .map(|(id, _)| id)
        .collect();
    let kept = state
        .with_client(|client| {
            Box::pin(async move {
                let mut kept = 0u64;
                for id in &on {
                    kept += kept_of(client, id).await?;
                }
                Ok(kept)
            })
        })
        .await;
    let (kept, trouble) = match kept {
        Ok(n) => (Some(n), None),
        Err(e) => (None, Some(format!("what is kept could not be counted: {e}"))),
    };
    json(
        StatusCode::OK,
        &json!({
            "held": state.installation.is_held(),
            "busy": now.runs_going + now.polls_going > 0,
            "runs_going": now.runs_going,
            "polls_going": now.polls_going,
            "last_run_began": now.last_run_began.map(iso),
            "last_run_ended": now.last_run_ended.map(iso),
            "kept": kept,
            "trouble": trouble,
        }),
    )
}
