// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Another agent as a tool, over A2A (the Agent2Agent protocol, version 1.0): the model's message sent to it with
//! `SendMessage`, its task followed with `GetTask` until it ends or asks for more, and its answer - the task's
//! artifacts, or its reply - given back as text.
//!
//! ```yaml
//! tools:
//!   - name: billing_agent
//!     description: Answers questions about invoices and refunds.
//!     a2a_agent:
//!       url: https://agents.example.com/a2a/billing   # its JSON-RPC address, or its agent card's
//!       credential: billing-agent-token              # bearer, header or basic
//!       timeout: 2m
//! ```
//!
//! A2A 1.0's JSON-RPC binding is spoken: the `A2A-Version: 1.0` header, the methods `SendMessage` and `GetTask`,
//! messages of `parts` (`text`, `data`, `url`, `raw`), roles and task states as `ROLE_USER` and
//! `TASK_STATE_COMPLETED`. An address ending in `/.well-known/agent-card.json` is read first - a read, which a
//! preview makes too - and its `JSONRPC` interface's address is called. A message is a write: a test run sends
//! nothing and shows the request; a preview shows it and does not send it. One step's calls go on with one
//! conversation (its `contextId`), and a task that asked for more (`TASK_STATE_INPUT_REQUIRED`) is given the next
//! message. As every tool, it is offered only as `allow` says, a person approves its calls first when `approve`
//! names it, and what it answers is read as data from outside. A file it answers with is named, not read.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::{Pending, Tool, ToolSpec};
use crate::apps::Credential;
use crate::run::{Effects, HttpRequest};
use crate::template::Template;

/// The protocol's version this speaks.
pub const VERSION: &str = "1.0";
/// How long a call may take when the tool does not say, and the most it may say.
const TIME: Duration = Duration::from_secs(120);
const MAX_TIME: Duration = Duration::from_secs(600);
/// The most characters of the model's message.
const MAX_MESSAGE: u64 = 32_000;
/// The longest wait between two looks at a task that is under way.
const MAX_POLL: Duration = Duration::from_secs(5);
/// The path of an agent's card.
const CARD: &str = "/.well-known/agent-card.json";

/// An `a2a_agent` tool's settings.
#[derive(Debug, Clone)]
pub struct A2aDef {
    /// Its JSON-RPC address, or its agent card's.
    pub url: Template,
    /// The credential it signs in with (bearer, header or basic), by name.
    pub credential: Option<String>,
    pub timeout: Duration,
}

/// An `a2a_agent` tool's settings, read.
pub(crate) fn parse(
    source: &Json,
    at: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<A2aDef, String> {
    let s = source
        .as_object()
        .ok_or_else(|| format!("{at}: url (the agent's A2A address), credential, timeout"))?;
    if let Some(k) = s
        .keys()
        .find(|k| !matches!(k.as_str(), "url" | "credential" | "timeout"))
    {
        return Err(format!(
            "{at}.{k}: not a setting of an A2A agent (url, credential, timeout)"
        ));
    }
    let url = template(
        s.get("url")
            .ok_or_else(|| format!("{at}.url: the agent's A2A address, or its agent card's"))?,
        &format!("{at}.url"),
    )?;
    let timeout = match s.get("timeout") {
        None | Some(Json::Null) => TIME,
        Some(Json::String(t)) => crate::model::duration(t)
            .filter(|d| !d.is_zero() && *d <= MAX_TIME)
            .ok_or_else(|| format!("{at}.timeout: a time of at most 10m, as 2m"))?,
        Some(_) => return Err(format!("{at}.timeout: a time of at most 10m, as 2m")),
    };
    let credential = match s.get("credential") {
        None | Some(Json::Null) => None,
        Some(Json::String(c)) if !c.trim().is_empty() => Some(c.trim().to_owned()),
        Some(_) => {
            return Err(format!(
                "{at}.credential: the name of a bearer, header or basic credential"
            ));
        }
    };
    Ok(A2aDef {
        url,
        credential,
        timeout,
    })
}

/// The arguments the model gives: the message.
pub(crate) fn parameters() -> Json {
    json!({
        "type": "object",
        "properties": { "message": {
            "type": "string", "maxLength": MAX_MESSAGE,
            "description": "The message to the agent, in full: it knows nothing of this conversation but what it is told.",
        } },
        "required": ["message"],
        "additionalProperties": false,
    })
}

/// Where one step's calls stand with the agent.
#[derive(Default)]
struct Talk {
    /// The JSON-RPC address, once its card is read.
    endpoint: Option<String>,
    context: Option<String>,
    /// A task that asked for more, which the next message goes to.
    task: Option<String>,
}

/// An agent reached over A2A, for one step's turns.
pub(crate) struct A2aTool<'e> {
    effects: &'e dyn Effects,
    spec: &'e ToolSpec,
    def: &'e A2aDef,
    url: String,
    talk: Mutex<Talk>,
    asked: AtomicU64,
}

impl<'e> A2aTool<'e> {
    pub(crate) fn new(effects: &'e dyn Effects, spec: &'e ToolSpec, def: &'e A2aDef, url: String) -> Self {
        Self {
            effects,
            spec,
            def,
            url,
            talk: Mutex::new(Talk::default()),
            asked: AtomicU64::new(0),
        }
    }

    fn credential(&self) -> Result<Option<Credential>, String> {
        let Some(name) = &self.def.credential else {
            return Ok(None);
        };
        let c = self.effects.credential(name)?;
        if !matches!(c.kind.as_str(), "bearer" | "header" | "basic" | "test") {
            return Err(format!(
                "{name} is a {} credential: an A2A agent takes a bearer, header or basic one",
                c.kind
            ));
        }
        Ok(Some(c))
    }

    fn request(
        &self,
        read: bool,
        method: &str,
        url: &str,
        body: Option<&Json>,
    ) -> Result<HttpRequest, String> {
        let mut request = HttpRequest {
            read,
            method: method.to_owned(),
            url: url.to_owned(),
            headers: vec![
                ("accept".to_owned(), "application/json".to_owned()),
                ("a2a-version".to_owned(), VERSION.to_owned()),
            ],
            query: Vec::new(),
            body: body.map(|b| ("application/json".to_owned(), b.to_string().into_bytes())),
            timeout: self.def.timeout,
        };
        if let Some(credential) = self.credential()? {
            crate::apps::authorize(&mut request, &credential)?;
        }
        Ok(request)
    }

    /// The JSON-RPC address: the tool's own, or - for an agent card's - the card's `JSONRPC` interface's.
    async fn endpoint(&self) -> Result<Answered, String> {
        if let Some(known) = self
            .talk
            .lock()
            .map_err(|_| "the tool is broken")?
            .endpoint
            .clone()
        {
            return Ok(Answered::Body(Json::String(known)));
        }
        if !self.url.trim_end_matches('/').ends_with(CARD) {
            return Ok(Answered::Body(Json::String(self.url.clone())));
        }
        let card = match self.send(self.request(true, "GET", &self.url, None)?).await? {
            Answered::Body(card) => card,
            shown => return Ok(shown),
        };
        let endpoint = interface(&card).ok_or_else(|| {
            format!(
                "the agent card at {} names no JSON-RPC interface of A2A {VERSION}",
                self.url
            )
        })?;
        if let Ok(mut talk) = self.talk.lock() {
            talk.endpoint = Some(endpoint.clone());
        }
        Ok(Answered::Body(Json::String(endpoint)))
    }

    /// A request sent: its body, or - in a test run, or a preview's write - what was shown in its place.
    async fn send(&self, request: HttpRequest) -> Result<Answered, String> {
        let url = request.url.clone();
        let answer = self.effects.http(request).await?;
        if matches!(&answer, Value::Record(r) if r.get("test").is_some() || r.get("preview").is_some()) {
            return Ok(Answered::Shown(answer));
        }
        let answer: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
        let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
        let body = match answer.get("body") {
            Some(Json::String(text)) => serde_json::from_str(text).unwrap_or(Json::String(text.clone())),
            Some(other) => other.clone(),
            None => Json::Null,
        };
        if status >= 400 {
            let said = body
                .pointer("/error/message")
                .and_then(Json::as_str)
                .map_or_else(|| super::cut(&body.to_string(), 300), str::to_owned);
            return Err(format!("the agent at {} answered {status}: {said}", host(&url)));
        }
        Ok(Answered::Body(body))
    }

    /// One JSON-RPC call: its result, or why it failed.
    async fn rpc(&self, endpoint: &str, method: &str, params: Json, read: bool) -> Result<Answered, String> {
        let id = self.asked.fetch_add(1, Ordering::Relaxed) + 1;
        let body = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let answer = match self
            .send(self.request(read, "POST", endpoint, Some(&body))?)
            .await?
        {
            Answered::Body(answer) => answer,
            shown => return Ok(shown),
        };
        if let Some(error) = answer.get("error") {
            let code = error.get("code").and_then(Json::as_i64).unwrap_or(0);
            let message = error
                .get("message")
                .and_then(Json::as_str)
                .unwrap_or("no reason given");
            return Err(format!(
                "the agent at {} refused {method} ({code}): {}",
                host(endpoint),
                super::cut(message, 500)
            ));
        }
        answer
            .get("result")
            .cloned()
            .map(Answered::Body)
            .ok_or_else(|| format!("the agent at {} answered {method} with no result", host(endpoint)))
    }
}

/// What a request came to.
enum Answered {
    Body(Json),
    /// What a test run, or a preview, showed in place of sending it.
    Shown(Value),
}

impl Tool for A2aTool<'_> {
    fn spec(&self) -> &ToolSpec {
        self.spec
    }

    fn kind(&self) -> &str {
        "a2a_agent"
    }

    fn place(&self) -> String {
        format!("the agent at {}", host(&self.url))
    }

    fn call<'b>(&'b self, args: Value) -> Pending<'b> {
        Box::pin(async move {
            let args: Json = serde_json::from_str(&args.to_json()).unwrap_or(Json::Null);
            let text = args.get("message").and_then(Json::as_str).unwrap_or_default();
            if text.trim().is_empty() {
                return Err("message: what to say to the agent".to_owned());
            }
            match tokio::time::timeout(self.def.timeout, self.talk_to(text)).await {
                Ok(done) => done,
                Err(_) => Err(format!(
                    "the agent at {} did not answer within {}s (timeout)",
                    host(&self.url),
                    self.def.timeout.as_secs()
                )),
            }
        })
    }
}

impl A2aTool<'_> {
    async fn talk_to(&self, text: &str) -> Result<Value, String> {
        let endpoint = match self.endpoint().await? {
            Answered::Body(Json::String(e)) => e,
            Answered::Body(_) => return Err("the agent's address is not known".to_owned()),
            Answered::Shown(shown) => return Ok(shown),
        };
        let (context, task) = {
            let talk = self.talk.lock().map_err(|_| "the tool is broken")?;
            (talk.context.clone(), talk.task.clone())
        };
        let mut message = json!({
            "messageId": message_id(), "role": "ROLE_USER", "parts": [{ "text": text }],
        });
        if let Some(fields) = message.as_object_mut() {
            if let Some(context) = context {
                fields.insert("contextId".to_owned(), json!(context));
            }
            if let Some(task) = task {
                fields.insert("taskId".to_owned(), json!(task));
            }
        }
        let params = json!({
            "message": message,
            "configuration": { "acceptedOutputModes": ["text/plain", "application/json"] },
        });
        let mut result = match self.rpc(&endpoint, "SendMessage", params, false).await? {
            Answered::Body(result) => result,
            Answered::Shown(shown) => return Ok(shown),
        };
        let mut wait = Duration::from_millis(500);
        let started = Instant::now();
        loop {
            if let Some(message) = result.get("message") {
                self.remember(message.get("contextId"), None);
                return Ok(Value::from_json(
                    &json!({ "state": "answered", "text": said(message) }),
                ));
            }
            let Some(task) = result.get("task") else {
                return Err(format!(
                    "the agent at {} answered with neither a task nor a message",
                    host(&endpoint)
                ));
            };
            let id = task
                .get("id")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned();
            let state = task
                .pointer("/status/state")
                .and_then(Json::as_str)
                .unwrap_or_default();
            let short = state
                .strip_prefix("TASK_STATE_")
                .unwrap_or(state)
                .to_ascii_lowercase();
            let status_said = task.pointer("/status/message").map(said).unwrap_or_default();
            match state {
                "TASK_STATE_COMPLETED" => {
                    self.remember(task.get("contextId"), None);
                    let artifacts: Vec<String> = task
                        .get("artifacts")
                        .and_then(Json::as_array)
                        .map(|list| list.iter().map(said).filter(|t| !t.is_empty()).collect())
                        .unwrap_or_default();
                    let text = if artifacts.is_empty() {
                        status_said
                    } else {
                        artifacts.join("\n\n")
                    };
                    return Ok(Value::from_json(
                        &json!({ "state": short, "text": text, "task": id }),
                    ));
                }
                "TASK_STATE_INPUT_REQUIRED" | "TASK_STATE_AUTH_REQUIRED" => {
                    // The next message goes to this task.
                    self.remember(task.get("contextId"), Some(id.clone()));
                    return Ok(Value::from_json(
                        &json!({ "state": short, "text": status_said, "task": id }),
                    ));
                }
                "TASK_STATE_SUBMITTED" | "TASK_STATE_WORKING" if !id.is_empty() => {
                    self.remember(task.get("contextId"), None);
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(MAX_POLL);
                    let looked = json!({ "id": id, "historyLength": 0 });
                    result = match self.rpc(&endpoint, "GetTask", looked, true).await? {
                        Answered::Body(task) => json!({ "task": task }),
                        Answered::Shown(shown) => return Ok(shown),
                    };
                    tracing::debug!(
                        task = id,
                        waited_ms = started.elapsed().as_millis(),
                        "an A2A task under way"
                    );
                }
                _ => {
                    self.remember(task.get("contextId"), None);
                    let why = if status_said.is_empty() {
                        "no reason given".to_owned()
                    } else {
                        status_said
                    };
                    return Err(format!(
                        "the agent's task ended {short}: {}",
                        super::cut(&why, 1000)
                    ));
                }
            }
        }
    }

    fn remember(&self, context: Option<&Json>, task: Option<String>) {
        if let Ok(mut talk) = self.talk.lock() {
            if let Some(context) = context.and_then(Json::as_str).filter(|c| !c.is_empty()) {
                talk.context = Some(context.to_owned());
            }
            talk.task = task;
        }
    }
}

/// The JSON-RPC address an agent card names for this version, or for any.
fn interface(card: &Json) -> Option<String> {
    let interfaces = card.get("supportedInterfaces").and_then(Json::as_array)?;
    let json_rpc = |i: &&Json| i.get("protocolBinding").and_then(Json::as_str) == Some("JSONRPC");
    let ours = |i: &&Json| {
        i.get("protocolVersion")
            .and_then(Json::as_str)
            .is_some_and(|v| v.split('.').next() == VERSION.split('.').next())
    };
    interfaces
        .iter()
        .filter(json_rpc)
        .find(ours)
        .or_else(|| interfaces.iter().find(json_rpc))
        .and_then(|i| i.get("url").and_then(Json::as_str))
        .map(str::to_owned)
}

/// The text of a message or an artifact: its text parts, its data parts as JSON, and its files named.
fn said(holder: &Json) -> String {
    let Some(parts) = holder.get("parts").and_then(Json::as_array) else {
        return String::new();
    };
    parts
        .iter()
        .filter_map(|part| {
            let fields: &Map<String, Json> = part.as_object()?;
            if let Some(text) = fields.get("text").and_then(Json::as_str) {
                return Some(text.to_owned());
            }
            if let Some(data) = fields.get("data") {
                return Some(data.to_string());
            }
            let named = fields.get("filename").and_then(Json::as_str).unwrap_or("a file");
            if let Some(url) = fields.get("url").and_then(Json::as_str) {
                return Some(format!("[{named}: {url}]"));
            }
            fields.contains_key("raw").then(|| format!("[{named}, not read]"))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The host of an address, as a person reads where a call goes.
fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest).to_owned()
}

/// A message's id: random, as the protocol asks.
fn message_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_card_s_json_rpc_interface_of_this_version_is_called() {
        let card = json!({ "supportedInterfaces": [
            { "url": "https://a.example.com/grpc", "protocolBinding": "GRPC", "protocolVersion": "1.0" },
            { "url": "https://a.example.com/old", "protocolBinding": "JSONRPC", "protocolVersion": "0.3" },
            { "url": "https://a.example.com/rpc", "protocolBinding": "JSONRPC", "protocolVersion": "1.0" },
        ] });
        assert_eq!(interface(&card).as_deref(), Some("https://a.example.com/rpc"));
        assert_eq!(interface(&json!({ "supportedInterfaces": [] })), None);
    }

    #[test]
    fn an_answer_s_parts_are_read_as_text_its_data_as_json_and_its_files_only_named() {
        let message = json!({ "parts": [
            { "text": "The refund was sent." },
            { "data": { "order": "A-1" } },
            { "url": "https://files.example.com/r.pdf", "filename": "receipt.pdf" },
            { "raw": "aGVsbG8=", "filename": "note.txt" },
        ] });
        assert_eq!(
            said(&message),
            "The refund was sent.\n{\"order\":\"A-1\"}\n[receipt.pdf: https://files.example.com/r.pdf]\n[note.txt, not read]"
        );
        assert_eq!(
            host("https://agents.example.com:8443/a2a/x?y=1"),
            "agents.example.com:8443"
        );
    }
}
