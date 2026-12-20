// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Each workspace's e-mail ledger and suppression list, kept in the broker beside its other records and the same on
//! every node: what an `email` step's `once` and the `suppression` step read and write ([`openduct_flow::sending`]).
//! Keys and addresses are kept as digests made with the workspace's id; an address is kept beside its digest only
//! where the installation keeps values. A record read and written again is changed in its turn, one node at a time,
//! so two runs on two nodes cannot both take the same key.
//!
//! And their pages: `GET /api/suppressions` (the list), `POST /api/suppressions` (an address added by hand, with why),
//! `DELETE /api/suppressions/<digest>` (taken off), `GET /api/sends?run=<id>` (what the ledger holds of a run's
//! sends), and `GET /api/email/domain?name=<domain>` (the sending domain's SPF, DKIM and DMARC, in plain words).

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use hyper::{Method, StatusCode};
use openduct_flow::sending::store::{Change, Write};
use openduct_flow::sending::{Entry, Pending, Reason, Suppressed};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{Model, Role};

/// Where the ledger's keys are kept: one record a key, `<workspace>/<digest>`.
pub(crate) const SENDS: &str = "__openduct.model.sends";
/// Where the suppression list is kept: one record an address, `<workspace>/<digest>`.
pub(crate) const SUPPRESSED: &str = "__openduct.model.suppressed";

/// Every how many writes the ledger's keys past their time are let go of.
const PRUNE_EVERY: usize = 500;
/// The most of a list a page shows.
const MOST_SHOWN: usize = 2_000;

static WRITES: AtomicUsize = AtomicUsize::new(0);

/// A workspace's ledger and list, as its runs see them: no other workspace's.
#[derive(Debug)]
pub(crate) struct WorkspaceSends {
    pub(crate) model: Arc<Model>,
    pub(crate) tables: Arc<crate::tables::Store>,
    pub(crate) workspace: String,
}

impl WorkspaceSends {
    fn id(&self, digest: &str) -> String {
        format!("{}/{digest}", self.workspace)
    }

    /// Lets go of the workspace's keys past their time, now and then.
    async fn prune(&self) {
        if WRITES.fetch_add(1, Ordering::Relaxed) % PRUNE_EVERY != PRUNE_EVERY - 1 {
            return;
        }
        let now = crate::workflows::now_ms();
        let prefix = format!("{}/", self.workspace);
        for (key, entry) in self.model.sends.all().await {
            if key.starts_with(&prefix) && entry.until < now {
                let _ = self.model.sends.remove(&key).await;
            }
        }
    }
}

impl openduct_flow::sending::Sends for WorkspaceSends {
    fn salt(&self) -> String {
        self.workspace.clone()
    }

    fn entry<'a>(&'a self, key: &'a str, change: Change<'a, Entry>) -> Pending<'a, Option<Entry>> {
        Box::pin(async move {
            let id = self.id(key);
            let before = self
                .tables
                .in_turn(&format!("send/{id}"), async {
                    self.model.sends.refresh().await?;
                    let before = self.model.sends.get(&id).await;
                    match change(before.as_ref()) {
                        Write::Leave => {}
                        Write::Put(entry) => self.model.sends.put(&id, &entry).await?,
                        Write::Remove => self.model.sends.remove(&id).await?,
                    }
                    Ok(before)
                })
                .await?;
            self.prune().await;
            Ok(before)
        })
    }

    fn listed<'a>(&'a self, digests: &'a [String]) -> Pending<'a, Vec<Suppressed>> {
        Box::pin(async move {
            self.model.suppressed.refresh().await?;
            let mut found = Vec::new();
            for digest in digests {
                if let Some(s) = self.model.suppressed.get(&self.id(digest)).await {
                    found.push(s);
                }
            }
            Ok(found)
        })
    }

    fn list<'a>(
        &'a self,
        digest: &'a str,
        change: Change<'a, Suppressed>,
    ) -> Pending<'a, Option<Suppressed>> {
        Box::pin(async move {
            let id = self.id(digest);
            self.tables
                .in_turn(&format!("send/listed/{id}"), async {
                    self.model.suppressed.refresh().await?;
                    let before = self.model.suppressed.get(&id).await;
                    Ok(match change(before.as_ref()) {
                        Write::Leave => before,
                        Write::Put(s) => {
                            self.model.suppressed.put(&id, &s).await?;
                            Some(s)
                        }
                        Write::Remove => {
                            self.model.suppressed.remove(&id).await?;
                            None
                        }
                    })
                })
                .await
        })
    }
}

impl State {
    /// The ledger and list of `workspace`'s runs.
    pub(crate) fn sends_for(&self, workspace: &str) -> Arc<dyn openduct_flow::sending::Sends> {
        Arc::new(WorkspaceSends {
            model: Arc::clone(&self.model),
            tables: Arc::clone(&self.tables),
            workspace: workspace.to_owned(),
        })
    }
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let path = call.path.as_str();
    Some(match (&call.method, path) {
        (&Method::GET, "/api/suppressions") => listed(state, call).await,
        (&Method::POST, "/api/suppressions") => add(state, call).await,
        (&Method::DELETE, _) if path.starts_with("/api/suppressions/") => {
            remove(state, call, path.trim_start_matches("/api/suppressions/")).await
        }
        (&Method::GET, "/api/sends") => sends_of_run(state, call).await,
        (&Method::GET, "/api/email/domain") => domain(state, call).await,
        _ => return None,
    })
}

/// A value of the request's query, decoded.
fn query(call: &Call, name: &str) -> Option<String> {
    crate::hooks::form(&call.query)
        .get(name)
        .and_then(Value::as_str)
        .map(|v| v.trim().to_owned())
}

/// The workspace's suppression list, newest first: each address (or its digest, where no values are kept), why,
/// what put it there and when; and addresses only counted for soft bounces apart.
async fn listed(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if let Err(e) = state.model.suppressed.refresh().await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let prefix = format!("{}/", access.workspace.id);
    let mut all: Vec<Suppressed> = state
        .model
        .suppressed
        .all()
        .await
        .into_iter()
        .filter(|(k, _)| k.starts_with(&prefix))
        .map(|(_, s)| s)
        .collect();
    all.sort_by_key(|s| std::cmp::Reverse(s.at));
    let (listed, counted): (Vec<_>, Vec<_>) = all.into_iter().partition(Suppressed::blocks);
    json(
        StatusCode::OK,
        &json!({
            "listed": listed.iter().take(MOST_SHOWN).map(Suppressed::to_json).collect::<Vec<_>>(),
            "total": listed.len(),
            "soft_bounces_counted": counted.len(),
            "addresses_kept": openduct_flow::keep_values::keeps(),
            "change": access.role != Role::Viewer,
        }),
    )
}

/// An address put on the list by a person: `{"address": "...", "reason": "manual"}`.
async fn add(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(address) = call.body.get("address").and_then(Value::as_str).map(str::trim) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "address: the e-mail address to stop sending to",
        );
    };
    let reason = match call.body.get("reason").and_then(Value::as_str) {
        None => Reason::Manual,
        Some(word) => match Reason::of_word(word) {
            Some(r) => r,
            None => {
                return problem(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "reason: hard_bounce, complaint, unsubscribe or manual",
                );
            }
        },
    };
    let sends = state.sends_for(&access.workspace.id);
    match openduct_flow::sending::events::add(sends.as_ref(), address, reason, "manual").await {
        Ok(listed) => json(StatusCode::OK, &listed.to_json()),
        Err(e) => problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}

/// An address taken off the list, by its digest (as the list shows it): sent to again.
async fn remove(state: &State, call: &Call, digest: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    if digest.is_empty() || digest.len() > 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
        return problem(StatusCode::NOT_FOUND, "no such address on the list");
    }
    let sends = state.sends_for(&access.workspace.id);
    let gone = openduct_flow::sending::Sends::list(sends.as_ref(), digest, Box::new(|_| Write::Remove)).await;
    match gone {
        Ok(_) => json(StatusCode::OK, &json!({ "removed": true })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// What the ledger holds of a run's sends under `once`: each key's step, state, provider, message id and when.
async fn sends_of_run(state: &State, call: &Call) -> Answer {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let Some(run) = query(call, "run").filter(|r| !r.is_empty()) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "run: the run's id");
    };
    if let Err(e) = state.model.sends.refresh().await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let prefix = format!("{}/", access.workspace.id);
    let entries: Vec<Value> = state
        .model
        .sends
        .all()
        .await
        .into_iter()
        .filter(|(k, e)| k.starts_with(&prefix) && e.run == run)
        .map(|(_, e)| e.to_json())
        .take(MOST_SHOWN)
        .collect();
    json(StatusCode::OK, &json!({ "sends": entries }))
}

/// The sending domain's SPF, DKIM and DMARC, looked up in DNS and said in plain words.
async fn domain(state: &State, call: &Call) -> Answer {
    if let Err(answer) = access(state, call, Role::Viewer).await {
        return answer;
    }
    let Some(name) = query(call, "name") else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "name: the domain mail is sent from",
        );
    };
    let selector = query(call, "selector");
    match openduct_flow::sending::domain::check(&name, selector.as_deref()).await {
        Ok(said) => json(StatusCode::OK, &said),
        Err(e) => problem(StatusCode::UNPROCESSABLE_ENTITY, &e),
    }
}
