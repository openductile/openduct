// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's calls that wait for a person (see [`openduct_flow::approval`]): listed for the workspace's members
//! (`GET /api/approvals`), and answered by an editor (`POST /api/approvals/<id>` with `{"approve": true}` or false).
//!
//! A call that waits is held by the node its run is on, in memory, for at most
//! [`openduct_flow::approval::APPROVAL_TIME`]: a restart ends it unanswered, and the agent is told so. In a cluster
//! the list shows the calls of the node that answers the request.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use hyper::{Method, StatusCode};
use openduct_expr::Value;
use openduct_flow::approval::{Approver, Ask};
use serde_json::json;
use tokio::sync::oneshot;

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::Role;
use crate::workflows::now_ms;

/// The most calls waiting at once in one workspace: one more is refused, and the agent told so.
const MAX_WAITING: usize = 50;

#[derive(Debug)]
struct Waiting {
    workspace: String,
    ask: Ask,
    since: i64,
    answer: oneshot::Sender<bool>,
}

/// The calls that wait for a person, on this node.
#[derive(Debug, Default)]
pub(crate) struct Approvals {
    next: Mutex<(u64, BTreeMap<u64, Waiting>)>,
}

impl Approvals {
    fn hold(&self, workspace: &str, ask: Ask) -> Result<(u64, oneshot::Receiver<bool>), String> {
        let mut held = self
            .next
            .lock()
            .map_err(|_| "approvals cannot be kept".to_owned())?;
        if held.1.values().filter(|w| w.workspace == workspace).count() >= MAX_WAITING {
            return Err(format!(
                "{MAX_WAITING} calls wait for a person already: answer those first"
            ));
        }
        held.0 += 1;
        let id = held.0;
        let (answer, answered) = oneshot::channel();
        held.1.insert(
            id,
            Waiting {
                workspace: workspace.to_owned(),
                ask,
                since: now_ms(),
                answer,
            },
        );
        Ok((id, answered))
    }

    fn let_go(&self, id: u64) {
        if let Ok(mut held) = self.next.lock() {
            held.1.remove(&id);
        }
    }

    fn list(&self, workspace: &str) -> Vec<serde_json::Value> {
        let Ok(held) = self.next.lock() else {
            return Vec::new();
        };
        held.1
            .iter()
            .filter(|(_, w)| w.workspace == workspace)
            .map(|(id, w)| {
                json!({
                    "id": id.to_string(), "workflow": w.ask.workflow, "tool": w.ask.tool, "kind": w.ask.kind,
                    "what": w.ask.what, "place": w.ask.place, "since": openduct_flow::runner::iso(w.since),
                })
            })
            .collect()
    }

    /// Answers the call `id` of `workspace`; false when no such call waits (answered already, or gone).
    fn answer(&self, workspace: &str, id: u64, approve: bool) -> bool {
        let Ok(mut held) = self.next.lock() else {
            return false;
        };
        if held.1.get(&id).is_none_or(|w| w.workspace != workspace) {
            return false;
        }
        held.1.remove(&id).is_some_and(|w| w.answer.send(approve).is_ok())
    }
}

/// A call no longer waited for (its agent's time ran out, its run ended) leaves the list.
struct Held<'a>(&'a Approvals, u64);

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.let_go(self.1);
    }
}

/// The people of one workspace, asked through its studio.
#[derive(Debug)]
pub(crate) struct People {
    pub approvals: Arc<Approvals>,
    pub workspace: String,
}

impl Approver for People {
    fn ask<'a>(&'a self, ask: Ask) -> openduct_flow::agent::Pending<'a> {
        Box::pin(async move {
            tracing::info!(
                target: "openduct::audit",
                workspace = self.workspace.as_str(), workflow = ask.workflow.as_str(), tool = ask.tool.as_str(),
                kind = ask.kind.as_str(), "an agent's call waits for a person"
            );
            let (id, answered) = self.approvals.hold(&self.workspace, ask)?;
            let _held = Held(&self.approvals, id);
            match answered.await {
                Ok(approved) => Ok(Value::Bool(approved)),
                Err(_) => Err("the call was let go unanswered".to_owned()),
            }
        })
    }
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let answer = match (&call.method, call.path.as_str()) {
        (&Method::GET, "/api/approvals") => match access(state, call, Role::Viewer).await {
            Ok(a) => json(
                StatusCode::OK,
                &json!({ "approvals": state.approvals.list(&a.workspace.id) }),
            ),
            Err(answer) => answer,
        },
        (&Method::POST, path) if path.starts_with("/api/approvals/") => {
            let a = match access(state, call, Role::Editor).await {
                Ok(a) => a,
                Err(answer) => return Some(answer),
            };
            let id = path.trim_start_matches("/api/approvals/").parse::<u64>().ok();
            let (Some(id), Some(approve)) =
                (id, call.body.get("approve").and_then(serde_json::Value::as_bool))
            else {
                return Some(problem(
                    StatusCode::BAD_REQUEST,
                    "approve: true to let the call run, false to refuse it",
                ));
            };
            if state.approvals.answer(&a.workspace.id, id, approve) {
                tracing::info!(
                    target: "openduct::audit",
                    workspace = a.workspace.id.as_str(), by = a.user.email.as_str(), approve,
                    "an agent's call was answered"
                );
                json(StatusCode::OK, &json!({ "answered": true, "approve": approve }))
            } else {
                problem(
                    StatusCode::NOT_FOUND,
                    "no such call waits: it was answered already, or its agent stopped waiting",
                )
            }
        }
        _ => return None,
    };
    Some(answer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(tool: &str) -> Ask {
        Ask {
            workflow: "notes".to_owned(),
            tool: tool.to_owned(),
            kind: "command".to_owned(),
            what: "echo hi".to_owned(),
            place: "this machine".to_owned(),
        }
    }

    #[tokio::test]
    async fn a_call_waits_for_its_own_workspaces_answer_and_leaves_the_list_when_let_go() {
        let approvals = Arc::new(Approvals::default());
        let people = People {
            approvals: Arc::clone(&approvals),
            workspace: "a".to_owned(),
        };
        let waiting = tokio::spawn({
            let people = People {
                approvals: Arc::clone(&approvals),
                workspace: "a".to_owned(),
            };
            async move { people.ask(ask("note")).await }
        });
        while approvals.list("a").is_empty() {
            tokio::task::yield_now().await;
        }
        let listed = approvals.list("a");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["what"], "echo hi");
        assert!(approvals.list("b").is_empty(), "another workspace sees nothing");
        let id: u64 = listed[0]["id"].as_str().and_then(|i| i.parse().ok()).unwrap_or(0);
        assert!(!approvals.answer("b", id, true), "and answers nothing");
        assert!(approvals.answer("a", id, false));
        assert!(!approvals.answer("a", id, true), "one answer");
        assert!(matches!(waiting.await, Ok(Ok(Value::Bool(false)))));
        // A call whose agent stopped waiting leaves the list.
        let gone = tokio::spawn(async move { people.ask(ask("other")).await });
        while approvals.list("a").is_empty() {
            tokio::task::yield_now().await;
        }
        gone.abort();
        let _ = gone.await;
        assert!(approvals.list("a").is_empty());
        // The list is bounded: one more than its most is refused.
        let mut kept = Vec::new();
        for _ in 0..MAX_WAITING {
            kept.push(approvals.hold("a", ask("n")).map(|(_, r)| r));
        }
        assert!(approvals.hold("a", ask("n")).is_err());
        assert!(approvals.hold("b", ask("n")).is_ok());
    }
}
