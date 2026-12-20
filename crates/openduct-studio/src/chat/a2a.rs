// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow served to other agents over A2A (the Agent2Agent protocol, version 1.0, its JSON-RPC binding): one whose
//! chat trigger says `a2a: true` (or `{description, examples}`), reached with a workspace API token as any request of
//! the public API is - the token's workspace, role, scopes and requests a minute holding.
//!
//! - `GET /api/workflows/<id>/a2a/.well-known/agent-card.json`: its agent card - its name, what it does, its address
//!   and how to sign in. Given only with a token: nothing of a workspace is shown to anyone without one.
//! - `POST /api/workflows/<id>/a2a`: `SendMessage` - the message's text and data parts are the chat's message, its
//!   `contextId` the conversation (one is made when it has none), run as a chat's message is, in order with the
//!   conversation's others and given its earlier turns; answered with a task: completed, its answer an artifact;
//!   `TASK_STATE_INPUT_REQUIRED` when the run asks the conversation a question (the next message, in the same
//!   `contextId`, is its answer); under way when the run takes longer than the chat waits. `GetTask` - a task's state,
//!   from the workflow's history. `CancelTask` is refused (a run is not stopped from here); the other methods are
//!   answered `UnsupportedOperation`.
//!
//! A task's id is its run's. A run started over A2A says so in its trigger (`via: a2a`, and the token's name), and
//! only such a run is a task here. Files are not taken: a message's file parts are refused. What a workspace that
//! keeps nothing does not keep, a task does not show: a finished task's answer is given once, when it is made.

use hyper::{Method, StatusCode};
use openduct_flow::Workflow;
use openduct_flow::chat::{self, Answer, Served};
use openduct_flow::runner::{self, Topics};
use serde_json::{Value, json};

use super::Found;
use crate::State;
use crate::api::{Access, access};
use crate::http::{Answer as Whole, Call, json as answer_json, problem};
use crate::model::{Role, new_id};
use crate::workflows::{definition_of, workflow_in};

/// The protocol's version served.
const VERSION: &str = "1.0";

pub(crate) async fn route(state: &State, call: &Call) -> Option<Whole> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::GET, ["api", "workflows", id, "a2a", ".well-known", "agent-card.json"]) => {
            card(state, call, id).await
        }
        (&Method::POST, ["api", "workflows", id, "a2a"]) => endpoint(state, call, id).await,
        _ => return None,
    })
}

/// The workflow, when it is the caller's workspace's and served over A2A: with what its card says.
async fn served(state: &State, access: &Access, id: &str) -> Result<(Found, Served, Value), Whole> {
    let record = workflow_in(state, access, id).await?;
    let definition = definition_of(state, &record).await;
    let not_served = || {
        problem(
            StatusCode::NOT_FOUND,
            "this workflow is not served over A2A: its chat trigger says a2a: true when it is",
        )
    };
    let workflow: Workflow = crate::custom_apps::workflow(&record.workspace, &definition, Some(&record.id))
        .map_err(|_| not_served())?;
    let chat = super::chat_of(&workflow).ok_or_else(not_served)?.0.clone();
    let served = chat.a2a.clone().ok_or_else(not_served)?;
    Ok((
        Found {
            record,
            workflow,
            chat,
        },
        served,
        definition,
    ))
}

/// The agent card.
async fn card(state: &State, call: &Call, id: &str) -> Whole {
    let access = match access(state, call, Role::Viewer).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let (found, served, definition) = match served(state, &access, id).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    let address = format!("{}/api/workflows/{}/a2a", state.waits.base(), found.record.id);
    answer_json(StatusCode::OK, &card_of(&found, &served, &definition, &address))
}

/// What the card says: the workflow's name, what it does, where and how it is reached.
fn card_of(found: &Found, served: &Served, definition: &Value, address: &str) -> Value {
    let description = [
        served.description.as_str(),
        definition
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    ]
    .into_iter()
    .map(str::trim)
    .find(|d| !d.is_empty())
    .unwrap_or("A workflow of OpenDuct: it answers each message as its chat does.")
    .to_owned();
    json!({
        "name": found.record.name,
        "description": description,
        "version": found.record.version.to_string(),
        "supportedInterfaces": [{ "url": address, "protocolBinding": "JSONRPC", "protocolVersion": VERSION }],
        "capabilities": { "streaming": false, "pushNotifications": false, "extendedAgentCard": false },
        "securitySchemes": { "workspace_token": { "httpAuthSecurityScheme": {
            "scheme": "Bearer", "description": "A workspace API token of OpenDuct (odapi_...), made by an admin in Settings.",
        } } },
        "securityRequirements": [{ "schemes": { "workspace_token": { "list": [] } } }],
        "defaultInputModes": ["text/plain", "application/json"],
        "defaultOutputModes": ["text/plain", "application/json"],
        "skills": [{
            "id": "chat", "name": found.record.name, "description": description, "tags": ["chat"],
            "examples": served.examples, "inputModes": ["text/plain", "application/json"],
            "outputModes": ["text/plain", "application/json"],
        }],
    })
}

/// A JSON-RPC answer: its result, or its error.
fn answered(id: &Value, outcome: Result<Value, (i64, String)>) -> Whole {
    let body = match outcome {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
        }
    };
    answer_json(StatusCode::OK, &body)
}

fn wrong(why: &str) -> (i64, String) {
    (-32602, why.to_owned())
}

/// A JSON-RPC request to the workflow.
async fn endpoint(state: &State, call: &Call, id: &str) -> Whole {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let (found, _, _) = match served(state, &access, id).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    let request = &call.body;
    let rid = request.get("id").cloned().unwrap_or(Value::Null);
    if !request.is_object() {
        return answered(&Value::Null, Err((-32700, "the request is not JSON".to_owned())));
    }
    if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return answered(
            &rid,
            Err((
                -32600,
                r#"a JSON-RPC 2.0 request: {"jsonrpc": "2.0", "id", "method", "params"}"#.to_owned(),
            )),
        );
    }
    let version = call
        .headers
        .iter()
        .find(|(k, _)| k == "a2a-version")
        .map(|(_, v)| v.trim());
    if let Some(v) = version
        && !v.is_empty()
        && v.split('.').next() != VERSION.split('.').next()
    {
        return answered(
            &rid,
            Err((-32009, format!("A2A {v} is not served here: {VERSION} is"))),
        );
    }
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let outcome = match request.get("method").and_then(Value::as_str).unwrap_or_default() {
        "SendMessage" => send(state, &found, &access, &params).await,
        "GetTask" => task(state, &found, &params).await,
        "CancelTask" => Err((
            -32002,
            "a task here is not canceled: its run goes on to its end".to_owned(),
        )),
        "GetExtendedAgentCard" => Err((-32007, "this agent has no extended card".to_owned())),
        "SendStreamingMessage"
        | "SubscribeToTask"
        | "ListTasks"
        | "CreateTaskPushNotificationConfig"
        | "GetTaskPushNotificationConfig"
        | "ListTaskPushNotificationConfigs"
        | "DeleteTaskPushNotificationConfig" => Err((
            -32004,
            "not served here: SendMessage, then GetTask while a task is under way".to_owned(),
        )),
        other => Err((-32601, format!("no method {other:?}"))),
    };
    match outcome {
        Ok(result) => answered(&rid, Ok(result)),
        Err((0, why)) => problem(StatusCode::SERVICE_UNAVAILABLE, &why),
        Err((429, why)) => problem(StatusCode::TOO_MANY_REQUESTS, &why),
        Err(error) => answered(&rid, Err(error)),
    }
}

/// A message's text: its text parts, and its data parts as JSON. Files are refused.
fn text_of(message: &Value) -> Result<String, (i64, String)> {
    let parts = message
        .get("parts")
        .and_then(Value::as_array)
        .ok_or_else(|| wrong("params.message.parts: the message's parts, as [{\"text\": \"...\"}]"))?;
    let mut said = Vec::new();
    for part in parts {
        if let Some(text) = part.get("text").and_then(Value::as_str) {
            said.push(text.to_owned());
        } else if let Some(data) = part.get("data") {
            said.push(data.to_string());
        } else {
            return Err((
                -32005,
                "only text and data parts are taken here: no files".to_owned(),
            ));
        }
    }
    Ok(said.join("\n"))
}

async fn send(state: &State, found: &Found, access: &Access, params: &Value) -> Result<Value, (i64, String)> {
    if !found.record.active {
        return Err((0, "this workflow is a draft for now".to_owned()));
    }
    let message = params
        .get("message")
        .filter(|m| m.is_object())
        .ok_or_else(|| wrong("params.message: the message"))?;
    let chat = &found.chat;
    let id = &found.record.id;
    let text = chat::message_of(Some(&json!(text_of(message)?)), chat.max_message).map_err(|e| wrong(&e))?;
    let session = match message.get("contextId").and_then(Value::as_str) {
        Some(c) if chat::session_ok(c) => c.to_owned(),
        Some(_) => {
            return Err(wrong(
                "contextId: 16 to 128 letters, digits, '-', '_', '.' or ':'",
            ));
        }
        None => new_id(),
    };
    let limits = &state.chat;
    if !limits.rates.allow(&format!("{id}|s|{session}"), chat.per_session) {
        return Err((
            429,
            "too many messages in this conversation: wait a minute".to_owned(),
        ));
    }
    let follower = limits
        .conversations
        .follower(&state.shared, id)
        .await
        .map_err(|e| (0, e))?;
    // A run that asked this conversation a question takes the message as its answer.
    let asked = super::during::question(state, id, &session)
        .await
        .map_err(|e| (0, e))?;
    let reply = asked.as_ref().map_or_else(new_id, |(_, reply, _)| reply.clone());
    let Some(mut waiting) = follower.wait(&reply) else {
        return Err((0, "the chat is busy: try again in a moment".to_owned()));
    };
    let run = if let Some((token, _, run)) = &asked {
        match super::during::answer(state, token, &text, &[]).await {
            Ok(true) => run.clone(),
            Ok(false) => {
                return Err(wrong(
                    "the question had its answer, or its time ran out: send the message again",
                ));
            }
            Err(e) => return Err((0, e)),
        }
    } else {
        let history = follower.history(&session, chat.history);
        let value = chat::event_value_with_files(&text, &session, &history, &Value::Null, &json!([]));
        let mut details = found.named(chat::event_details(
            &session,
            &reply,
            None,
            &runner::iso(now_ms()),
        ));
        if let Some(fields) = details.as_object_mut() {
            fields.insert("via".to_owned(), json!("a2a"));
            // A token's name; never a person's, when one signed in to the studio sends it.
            if crate::api_tokens::by_token(access) {
                fields.insert("caller".to_owned(), json!(access.user.name));
            }
        }
        super::message::queue(state, id, &session, &value, &details)
            .await
            .map_err(|e| (0, e))?
    };
    // Runs on hold: the message is kept, and answered when they resume.
    if state.installation.is_held() {
        return Ok(json!({ "task": task_of(&run, &session, None, &chat.texts.error, true) }));
    }
    let finished = tokio::time::timeout(chat.wait, &mut waiting.answer)
        .await
        .ok()
        .and_then(Result::ok);
    Ok(json!({ "task": task_of(&run, &session, finished.as_ref(), &chat.texts.error, false) }))
}

/// A task's state, from the workflow's history: a run started over A2A.
async fn task(state: &State, found: &Found, params: &Value) -> Result<Value, (i64, String)> {
    let run = params
        .get("id")
        .and_then(Value::as_str)
        .filter(|r| {
            r.split_once('-')
                .is_some_and(|(p, o)| p.parse::<i32>().is_ok() && o.parse::<i64>().is_ok())
        })
        .ok_or_else(|| wrong("params.id: the task's id, as SendMessage gave it"))?;
    let not_found = || (-32001, format!("no task {run} here"));
    let id = &found.record.id;
    match crate::history::kept_run(state, id, run)
        .await
        .map_err(|e| (0, e))?
    {
        Some(kept) => {
            let trigger = kept.get("trigger").cloned().unwrap_or(Value::Null);
            if trigger.get("via").and_then(Value::as_str) != Some("a2a") {
                return Err(not_found());
            }
            let session = trigger
                .get("session")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            Ok(task_of(
                run,
                &session,
                Some(&kept),
                &found.chat.texts.error,
                false,
            ))
        }
        // Not ended yet - or never sent: a run's id is the place of its message on the workflow's topic.
        None => {
            let (partition, offset) = run.split_once('-').unwrap_or_default();
            let (partition, offset) = (
                partition.parse::<i32>().unwrap_or(-1),
                offset.parse::<i64>().unwrap_or(-1),
            );
            let topic = Topics::of(id).input;
            let end = state
                .with_client(|client| {
                    Box::pin(async move {
                        client
                            .list_offset(&topic, partition, openduct_broker::client::LATEST)
                            .await
                            .map_err(|e| e.to_string())
                    })
                })
                .await
                .unwrap_or(-1);
            if offset < 0 || offset >= end {
                return Err(not_found());
            }
            Ok(task_of(run, "", None, &found.chat.texts.error, false))
        }
    }
}

/// A task as A2A says it: its run's id, its conversation, its state - and, once done, its answer.
fn task_of(run: &str, session: &str, finished: Option<&Value>, error: &str, held: bool) -> Value {
    let said = |text: &str| json!({ "messageId": new_id(), "role": "ROLE_AGENT", "parts": [{ "text": text }], "taskId": run, "contextId": session });
    let (state, message, artifacts) = match finished {
        None if held => ("TASK_STATE_SUBMITTED", None, Vec::new()),
        None => ("TASK_STATE_WORKING", None, Vec::new()),
        Some(kept) if kept.get("status").and_then(Value::as_str) == Some("waiting") => {
            match chat::during::question(kept) {
                Some(question) => ("TASK_STATE_INPUT_REQUIRED", Some(said(&question)), Vec::new()),
                None => ("TASK_STATE_WORKING", None, Vec::new()),
            }
        }
        Some(kept) => match chat::answer_of(kept) {
            // A run that asks the conversation a question waits for its next message.
            Answer::Said { text, .. } if chat::during::question(kept).is_some() => {
                ("TASK_STATE_INPUT_REQUIRED", Some(said(&text)), Vec::new())
            }
            Answer::Said { text, data } => {
                let mut parts = vec![json!({ "text": text })];
                if let Some(data) = data.filter(|d| d.is_object() || d.is_array()) {
                    parts.push(json!({ "data": data, "mediaType": "application/json" }));
                }
                let artifact =
                    json!({ "artifactId": format!("{run}-answer"), "name": "answer", "parts": parts });
                ("TASK_STATE_COMPLETED", None, vec![artifact])
            }
            Answer::Nothing => ("TASK_STATE_COMPLETED", None, Vec::new()),
            Answer::Failed => ("TASK_STATE_FAILED", Some(said(error)), Vec::new()),
        },
    };
    let mut status = json!({ "state": state, "timestamp": runner::iso(now_ms()) });
    if let (Some(message), Some(fields)) = (message, status.as_object_mut()) {
        fields.insert("message".to_owned(), message);
    }
    let mut task = json!({ "id": run, "contextId": session, "status": status });
    if let (false, Some(fields)) = (artifacts.is_empty(), task.as_object_mut()) {
        fields.insert("artifacts".to_owned(), Value::Array(artifacts));
    }
    task
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_finished_run_is_a_completed_task_its_answer_an_artifact_and_a_failed_one_says_the_chat_s_words() {
        let done = json!({ "status": "done", "steps": [{ "name": "answer", "kind": "set", "result": { "answer": "Shipped." }, "error": null }] });
        let task = task_of("1-4", "conversation-0001", Some(&done), "Sorry.", false);
        assert_eq!(task["status"]["state"], "TASK_STATE_COMPLETED");
        assert_eq!(task["artifacts"][0]["parts"][0]["text"], "Shipped.");
        assert_eq!(
            (task["id"].as_str(), task["contextId"].as_str()),
            (Some("1-4"), Some("conversation-0001"))
        );
        let failed = json!({ "status": "failed", "error": "a secret reason", "steps": [] });
        let task = task_of("1-5", "c", Some(&failed), "Sorry, something went wrong.", false);
        assert_eq!(task["status"]["state"], "TASK_STATE_FAILED");
        assert_eq!(
            task["status"]["message"]["parts"][0]["text"],
            "Sorry, something went wrong."
        );
        assert!(
            !task.to_string().contains("a secret reason"),
            "the run's own error is not told"
        );
        assert_eq!(
            task_of("1-6", "c", None, "", false)["status"]["state"],
            "TASK_STATE_WORKING"
        );
        assert_eq!(
            task_of("1-6", "c", None, "", true)["status"]["state"],
            "TASK_STATE_SUBMITTED"
        );
    }

    #[test]
    fn a_message_s_text_and_data_parts_are_taken_and_its_files_refused() {
        let message = json!({ "parts": [{ "text": "Where is" }, { "data": { "order": "A-1" } }] });
        assert_eq!(text_of(&message).unwrap(), "Where is\n{\"order\":\"A-1\"}");
        let file = json!({ "parts": [{ "url": "https://files.example.com/a.pdf" }] });
        assert_eq!(text_of(&file).unwrap_err().0, -32005);
        assert_eq!(text_of(&json!({})).unwrap_err().0, -32602);
    }
}
