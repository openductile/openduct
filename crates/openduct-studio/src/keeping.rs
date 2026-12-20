// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the installation keeps of its runs' values - "Keep nothing" (`none`) or "Keep run data and tables" (`all`) -
//! and the switch its admin turns while it runs: `GET /api/installation/keeping` (anyone signed in: every page shows
//! the mode), `PUT` with `{mode}` (the installation's admin, or an Admin token its admin made). Turning keeping off
//! deletes, for good, what was kept - every run's history, set-aside failures, data tables and workflows' state,
//! agents' memories and the files runs made - so it asks for `delete_kept: true`. The choice is kept in the studio's
//! own records and wins over `--keep-values` at the next start; every node of a cluster takes it up within seconds.
//! The request, like every change, is in the audit log.

use std::sync::Arc;
use std::time::Duration;

use hyper::{Method, StatusCode};
use openduct_flow::keep_values::{self, KeepValues};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::State;
use crate::api::{changing, signed_in};
use crate::http::{Answer, Call, json, problem};
use crate::model::{Role, Table, User, now};

mod deleted; // what was kept, deleted when keeping is turned off

/// The topic the choice is kept in.
pub(crate) const KEEPING: &str = "__openduct.model.keeping";
const KEY: &str = "installation";

/// The admin's choice: the mode, who chose it and when.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Keeping {
    pub mode: String,
    pub by: String,
    pub at: u64,
}

/// What every page says of the mode.
pub(crate) fn shown() -> Value {
    let mode = keep_values::mode();
    let words = match mode {
        KeepValues::None => "This workspace keeps no record values",
        KeepValues::All => "This workspace keeps run data and tables",
    };
    json!({ "mode": mode.word(), "words": words })
}

/// At start: the mode an admin chose through the API, else the one the program was started with.
pub(crate) async fn chosen(table: &Table<Keeping>, given: KeepValues) -> KeepValues {
    match table.get(KEY).await.and_then(|k| KeepValues::parse(&k.mode).ok()) {
        Some(mode) => {
            if mode != given {
                tracing::warn!(
                    chosen = mode.word(),
                    given = given.word(),
                    "the admin's choice of what to keep wins over --keep-values"
                );
            }
            mode
        }
        None => given,
    }
}

/// A change made on another node, taken up here (with the workflows, every few seconds).
pub(crate) async fn sync(state: &State) {
    let Some(mode) = state
        .model
        .keeping
        .get(KEY)
        .await
        .and_then(|k| KeepValues::parse(&k.mode).ok())
    else {
        return;
    };
    if mode != keep_values::mode() {
        tracing::info!(
            mode = mode.word(),
            "what the installation keeps changed on another node"
        );
        applied(state, mode).await;
    }
}

/// `mode` from now on, on this node: turned off, what this node holds in memory is forgotten at once.
async fn applied(state: &State, mode: KeepValues) {
    let was = keep_values::mode();
    keep_values::set(mode);
    if was == KeepValues::All && mode == KeepValues::None {
        keep_values::held::forget_all();
        state.chat.forget_all().await;
        state.tables.forget_all().await;
        state.memory.forget_all().await;
        state.hook_repeats.keys.forget_all(); // a webhook's repeats taken as one
    }
}

/// Keeping nothing, what runs are done with is taken from the disk every `every`, until `stop` says so.
pub(crate) async fn keep_trimming(state: Arc<State>, every: Duration, mut stop: watch::Receiver<bool>) {
    loop {
        if !keep_values::keeps() {
            let readers = readers(&state).await;
            if let Err(e) =
                keep_values::trim::sweep(&state.shared, crate::workflows::now_ms(), &readers).await
            {
                tracing::warn!(error = e, "records could not be taken away");
            }
        }
        tokio::select! {
            () = tokio::time::sleep(every) => {}
            _ = stop.changed() => return,
        }
        if *stop.borrow() {
            return;
        }
    }
}

/// The workflows that are on and started by a topic, by the topic's name on the broker: their groups. Of a workflow's
/// several triggers, each topic's is read in a group of its own (`<group>.<name>`).
pub(crate) async fn readers(state: &State) -> keep_values::trim::Readers {
    let mut out = keep_values::trim::Readers::new();
    for (_, trigger) in state.model.triggers.all().await {
        if !trigger.active {
            continue;
        }
        let group = openduct_flow::runner::Topics::of(&trigger.workflow).group;
        let read: Vec<(&String, String)> = if trigger.several.is_empty() {
            trigger.topic.iter().map(|t| (t, group.clone())).collect()
        } else {
            trigger
                .several
                .iter()
                .filter_map(|n| Some((n.topic.as_ref()?, format!("{group}.{}", n.name))))
                .collect()
        };
        for (topic, group) in read {
            out.entry(openduct_flow::workspace_topic(&trigger.workspace, topic))
                .or_default()
                .push(group);
        }
    }
    out
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    if call.path != "/api/installation/keeping" {
        return None;
    }
    Some(match call.method {
        Method::GET => match person(state, call, false).await {
            Ok(_) => json(StatusCode::OK, &chosen_now(state).await),
            Err(answer) => answer,
        },
        Method::PUT => change(state, call).await,
        _ => problem(StatusCode::METHOD_NOT_ALLOWED, "GET or PUT"),
    })
}

/// The mode, and who chose it when.
async fn chosen_now(state: &State) -> Value {
    let mut shown = shown();
    if let (Some(fields), Some(k)) = (shown.as_object_mut(), state.model.keeping.get(KEY).await) {
        fields.insert("by".to_owned(), json!(k.by));
        fields.insert("at".to_owned(), json!(k.at));
    }
    shown
}

/// Who asks: anyone signed in (or with a token) to read; the installation's admin to change.
async fn person(state: &State, call: &Call, admin: bool) -> Result<User, Answer> {
    let need = if admin { Role::Admin } else { Role::Viewer };
    let user = if let Some(by_token) = crate::api_tokens::access(state, call, need).await {
        let access = by_token?;
        crate::api_tokens::person_of(state, &access)
            .await
            .ok_or_else(|| problem(StatusCode::FORBIDDEN, "the token's maker is no longer here"))?
    } else if admin {
        changing(state, call).await?.0
    } else {
        signed_in(state, call).await?.0
    };
    if admin && !user.admin {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "only the installation's admin changes what it keeps",
        ));
    }
    Ok(user)
}

async fn change(state: &State, call: &Call) -> Answer {
    let user = match person(state, call, true).await {
        Ok(u) => u,
        Err(answer) => return answer,
    };
    let word = call.body.get("mode").and_then(Value::as_str).unwrap_or_default();
    let mode = match KeepValues::parse(word) {
        Ok(m) => m,
        Err(e) => return problem(StatusCode::UNPROCESSABLE_ENTITY, &format!("mode: {e}")),
    };
    let turning_off = keep_values::mode() == KeepValues::All && mode == KeepValues::None;
    let delete_kept = call.body.get("delete_kept").and_then(Value::as_bool) == Some(true);
    if turning_off && !delete_kept {
        return problem(
            StatusCode::CONFLICT,
            "turning keeping off deletes, for good, every run's history, set-aside failures, data tables and \
             workflows' state, agents' memories and the files runs made: send delete_kept: true to go on",
        );
    }
    let record = Keeping {
        mode: mode.word().to_owned(),
        by: user.email.clone(),
        at: now(),
    };
    if let Err(e) = state.model.keeping.put(KEY, &record).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    applied(state, mode).await;
    tracing::info!(mode = mode.word(), by = %user.email, "what the installation keeps changed");
    let mut answer = chosen_now(state).await;
    // Asked again while off, it deletes again: what a node that had not yet taken up the change wrote meanwhile.
    if mode == KeepValues::None && delete_kept {
        let deleted = match deleted::delete_kept(state).await {
            Ok(n) => n,
            Err(e) => {
                return problem(
                    StatusCode::SERVICE_UNAVAILABLE,
                    &format!(
                        "keeping is off, but not all that was kept is deleted yet - turn it off again: {e}"
                    ),
                );
            }
        };
        if let Some(fields) = answer.as_object_mut() {
            fields.insert("deleted".to_owned(), json!(deleted));
        }
    }
    json(StatusCode::OK, &answer)
}
