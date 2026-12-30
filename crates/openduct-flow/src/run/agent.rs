// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent step's run (see [`crate::agent`]). Its tools are steps of the workflow's own kinds, run by the run itself,
//! through its effects: a test run sends nothing, a preview shows a write and does not send it, and the rule against
//! this machine's own network holds. A tool reads the model's arguments as `args`, beside `value`, `steps` and
//! `trigger`. A tool's call is not a step of the run's history: the agent's record holds it.
//!
//! Another kind of tool is one more arm in [`Run::agent`]: its tools made there, each a [`Tool`].

use openduct_expr::{Env, Value};
use serde_json::Value as Json;

use super::pause::Mode;
use super::tables::agent_tool::{OpenTable, TableActionTool};
use super::{Done, Run};
use crate::agent::a2a::A2aTool;
use crate::agent::kits::devices::{DeviceTool, DeviceTools};
use crate::agent::kits::{McpServerTools, McpTool, ThinkTool};
use crate::agent::park::{self, Approvals, Resumed};
use crate::agent::{Agent, Pending, Tool, ToolKind, ToolSpec, Turned};
use crate::model::{Kind, Step, Tree};

/// A step the model may call.
struct StepTool<'r, 'a> {
    run: &'r Run<'a>,
    spec: &'r ToolSpec,
    step: &'r Step,
    /// An app's action's inputs the model fills.
    fills: &'r [String],
    scope: &'r [(String, Value)],
    /// The conversation is handed to it.
    handoff: bool,
}

/// The name a tool the conversation is handed to reads it by: `{message, conversation}`.
const HANDED: &str = "handed";

impl StepTool<'_, '_> {
    async fn run_with(&self, args: Value, handed: Option<&Json>) -> Result<Value, String> {
        let filled;
        let step: &Step = if self.fills.is_empty() {
            self.step
        } else {
            filled = with_args(self.step, self.fills, &args);
            &filled
        };
        let mut scope = self.scope.to_vec();
        scope.push(("args".to_owned(), args));
        if let Some(handed) = handed {
            scope.push((HANDED.to_owned(), Value::from_json(handed)));
        }
        // Tried again, as its `retry` says, before the model is told it failed - and then told how often. Not a call
        // whose request changes something and may have arrived, unless a repeat of it is safe: the model is told it
        // may have arrived. What its requests came to is the agent step's too.
        let mut wait = step.retry_wait;
        let mut attempt = 1;
        let protected = self.run.repeat_safe(step);
        let done = loop {
            let watch = crate::delivery::Watch::default();
            let tried = crate::delivery::watched(&watch, self.run.once(step, &scope)).await;
            let tried = tried.map_err(crate::unsaid::said);
            let sent = watch.outcome();
            if let Some(sent) = sent {
                crate::delivery::note(sent);
            }
            match tried {
                Ok(done) => break done,
                Err(error) if attempt < step.attempts && crate::delivery::again(&error, sent, protected) => {
                    tracing::debug!(
                        tool = step.name,
                        attempt,
                        error,
                        "a tool's call failed: trying again"
                    );
                    tokio::time::sleep(wait).await;
                    wait = wait.saturating_mul(2).min(MAX_RETRY_WAIT);
                    attempt += 1;
                }
                Err(error) => {
                    let held_back = attempt < step.attempts && super::worth_again(&error);
                    let error = crate::delivery::said(sent, error, held_back);
                    return Err(if attempt > 1 {
                        format!("{error} (tried {attempt} times)")
                    } else {
                        error
                    });
                }
            }
        };
        match done {
            Done::Value(v) | Done::Logged(v, _) | Done::Noted(v, _) => Ok(match step.kind {
                Kind::Http(_) => answer_for_model(v),
                _ => v,
            }), // test runs: Noted
            Done::Skip | Done::End(_) => Ok(Value::Null),
            // An agent run as a tool asks in the studio: its turns cannot wait with the one calling it.
            Done::Pause(_) => Err("this call cannot wait for a person's answer".to_owned()),
        }
    }
}

impl Tool for StepTool<'_, '_> {
    fn spec(&self) -> &ToolSpec {
        self.spec
    }

    fn call<'b>(&'b self, args: Value) -> Pending<'b> {
        Box::pin(self.run_with(args, None))
    }

    fn hands_off(&self) -> bool {
        self.handoff
    }

    fn call_handed<'b>(&'b self, args: Value, handed: &Json) -> Pending<'b> {
        let handed = handed.clone();
        Box::pin(async move { self.run_with(args, Some(&handed)).await })
    }

    fn kind(&self) -> &str {
        super::kind_name::kind_name(&self.step.kind)
    }

    fn place(&self) -> String {
        match &self.step.kind {
            Kind::Http(_) => "the web".to_owned(),
            Kind::Agent(_) => "another agent".to_owned(),
            other => super::kind_name::kind_name(other).to_owned(),
        }
    }
}

/// An A2A agent as a tool, the conversation handed to it when its tool says so.
struct HandedA2a<'e> {
    tool: A2aTool<'e>,
    handoff: bool,
}

impl Tool for HandedA2a<'_> {
    fn spec(&self) -> &ToolSpec {
        self.tool.spec()
    }

    fn call<'b>(&'b self, args: Value) -> Pending<'b> {
        self.tool.call(args)
    }

    fn kind(&self) -> &str {
        self.tool.kind()
    }

    fn place(&self) -> String {
        self.tool.place()
    }

    fn hands_off(&self) -> bool {
        self.handoff
    }
}

/// The headers of an HTTP tool's answer the model is given: where to go next, and when to try again.
const HEADERS_FOR_MODEL: [&str; 3] = ["location", "link", "retry-after"];

/// An HTTP tool's answer as the model is given it: its status and body, and of its headers only
/// [`HEADERS_FOR_MODEL`]. The rest - the date, the server, cookies, caching - cost every later turn tokens, and a
/// response's date told a model the time, which it used to judge a slot "today" already passed (2026-12-08).
fn answer_for_model(v: Value) -> Value {
    let Ok(Json::Object(mut answer)) = serde_json::from_str::<Json>(&v.to_json()) else {
        return v;
    };
    let Some(Json::Object(headers)) = answer.remove("headers") else {
        return v;
    };
    let kept: serde_json::Map<String, Json> = headers
        .into_iter()
        .filter(|(name, _)| HEADERS_FOR_MODEL.contains(&name.to_ascii_lowercase().as_str()))
        .collect();
    if !kept.is_empty() {
        answer.insert("headers".to_owned(), Json::Object(kept));
    }
    Value::from_json(&Json::Object(answer))
}

/// The longest wait between a tool's tries, as between a step's.
const MAX_RETRY_WAIT: std::time::Duration = std::time::Duration::from_secs(300);

/// An app's action, the inputs the model fills taken from its arguments as they are.
fn with_args(step: &Step, fills: &[String], args: &Value) -> Step {
    let mut step = step.clone();
    if let Kind::Defined(d) = &mut step.kind
        && let Value::Record(given) = args
    {
        for name in fills {
            let Some(value) = given.get(name) else { continue };
            let literal = Tree::Literal(serde_json::from_str::<Json>(&value.to_json()).unwrap_or(Json::Null));
            match d.inputs.iter_mut().find(|(n, _)| n == name) {
                Some((_, tree)) => *tree = literal,
                None => d.inputs.push((name.clone(), literal)),
            }
        }
    }
    step
}

impl Run<'_> {
    /// The agent's turns, its tools run here; its memory kept under this workflow and step. A call a person approves
    /// first stops a workflow's own run to wait for their answer (the run goes on from here with it), but for an agent
    /// run as another's tool - whose turns could not wait with it - which asks in the studio.
    pub(super) async fn agent(
        &self,
        step: &Step,
        agent: &Agent,
        env: &Env<'_>,
        scope: &[(String, Value)],
    ) -> Result<Done, String> {
        let as_a_tool = scope.iter().any(|(name, _)| name == "args");
        // It waits where it has an address to wait at: not inside a repeat, whose tries do not wait.
        let parks = self.segment.mode() == Mode::Pause && self.segment.token(&step.name).is_some();
        let approvals = match &agent.approve_wait {
            Some(_) if parks && !as_a_tool => Approvals::Park(
                self.segment
                    .take_answer(&step.name)
                    .map(Resumed::of)
                    .transpose()?
                    .map(Box::new),
            ),
            _ => Approvals::Ask,
        };
        // Going on from a wait: the guard's verdict on the input, kept with where the agent stood, holds.
        let verdict = match &approvals {
            Approvals::Park(Some(resumed)) => resumed
                .held
                .guard
                .clone()
                .map(|record| (resumed.held.input.clone(), record)),
            _ => None,
        };
        // guards: the input checked first - a refused one is answered without the model.
        let guarded = match (&agent.guard, verdict) {
            (Some(_), Some(kept)) => Some(kept),
            (Some(guard), None) => {
                let input = agent.input.render(env).map_err(|e| format!("input: {e}"))?;
                match crate::guard::agent::input(self.effects, guard, &input).await? {
                    Ok(passed) => Some(passed),
                    Err(refused) => return Ok(Done::Value(refused)),
                }
            }
            (None, _) => None,
        };
        // A data table the model uses itself: read now, for the columns its actions' arguments are made from.
        let mut tables = Vec::new();
        for def in &agent.tools {
            if let ToolKind::Table(table) = &def.does {
                tables.push(OpenTable::open(self.effects, &def.spec, table, env).await?);
            }
        }
        let mut tools: Vec<Box<dyn Tool + '_>> = Vec::with_capacity(agent.tools.len());
        // browser: each browse tool's session lasts the step, and is closed when the step is over.
        let mut browsers = Vec::new();
        for def in &agent.tools {
            if let ToolKind::Browse(browse) = &def.does {
                let start = browse.start.as_ref().map(|s| s.render(env)).transpose()?;
                browsers.push(crate::browser::tool::BrowseTool::new(
                    self.effects,
                    &def.spec,
                    browse,
                    start,
                    self.workflow,
                ));
            }
        }
        // Devices on Device Connect: two tools each, the server reached at the first call.
        let mut device_kits = Vec::new();
        for def in &agent.tools {
            if let ToolKind::Devices(devices) = &def.does {
                device_kits.push(DeviceTools::open(self.effects, devices)?);
            }
        }
        // An MCP server's tools: listed now, each server one session for the step's turns.
        let mut servers = Vec::new();
        for def in &agent.tools {
            if let ToolKind::McpServer(server) = &def.does
                && let Some(opened) = McpServerTools::open(self.effects, server, env).await?
            {
                servers.push(opened);
            }
        }
        for def in &agent.tools {
            match &def.does {
                ToolKind::Step { step, fills } => tools.push(Box::new(StepTool {
                    run: self,
                    spec: &def.spec,
                    step,
                    fills,
                    scope,
                    handoff: def.handoff,
                })),
                ToolKind::Think => tools.push(Box::new(ThinkTool { spec: &def.spec })),
                // Another agent over A2A: its address worked out now, one conversation for the step's turns.
                ToolKind::A2a(a2a) => {
                    let url = a2a
                        .url
                        .render(env)
                        .map_err(|e| format!("{}.a2a_agent.url: {e}", def.spec.name))?;
                    tools.push(Box::new(HandedA2a {
                        tool: A2aTool::new(self.effects, &def.spec, a2a, url),
                        handoff: def.handoff,
                    }));
                }
                ToolKind::Browse(_) | ToolKind::McpServer(_) | ToolKind::Table(_) | ToolKind::Devices(_) => {} // made above
            }
        }
        let served: Vec<McpTool<'_, '_>> = servers.iter().flat_map(McpServerTools::tools).collect();
        let devices: Vec<DeviceTool<'_, '_>> = device_kits.iter().flat_map(DeviceTools::tools).collect();
        let tabled: Vec<TableActionTool<'_, '_>> = tables.iter().flat_map(OpenTable::tools).collect();
        let mut tools: Vec<&dyn Tool> = tools.iter().map(AsRef::as_ref).collect();
        tools.extend(tabled.iter().map(|t| t as &dyn Tool));
        tools.extend(browsers.iter().map(|b| b as &dyn Tool)); // browser
        tools.extend(served.iter().map(|t| t as &dyn Tool));
        tools.extend(devices.iter().map(|t| t as &dyn Tool));
        let names: Vec<&str> = tools.iter().map(|t| t.spec().name.as_str()).collect();
        crate::agent::kits::check_names(&names)?;
        let scope_key = format!("{}/{}", self.workflow, step.name);
        // The run's files the model is given with the input.
        let given = match &agent.files {
            Some(named) => {
                let named = super::tree(named, env).map_err(|e| format!("files: {e}"))?;
                crate::ai_media::read(self.effects, &self.files, &named).await?
            }
            None => Vec::new(),
        };
        // chat trigger: each turn streamed to the chat that shows this step as it is written.
        // A guarded agent is not streamed: its answer is shown once it is checked.
        let stream =
            crate::chat::streams(&self.event.details, &step.name, "agent").filter(|_| agent.guard.is_none());
        // Handed the conversation by another agent: the turns remembered before the message, in its memory's place.
        let handed: Option<Vec<Json>> = scope
            .iter()
            .find(|(name, _)| name == HANDED)
            .and_then(|(_, h)| serde_json::from_str::<Json>(&h.to_json()).ok())
            .and_then(|h| h.get("conversation").and_then(Json::as_array).cloned());
        let hooks = crate::agent::Hooks {
            files: &given,
            stream: stream.as_deref(),
            input: guarded.as_ref().map(|(text, _)| text.as_str()),
            guard: guarded.as_ref().map(|(_, record)| record),
            history: handed.as_deref(),
            ..crate::agent::Hooks::default()
        };
        let answer =
            crate::agent::converse(self.effects, agent, env, &tools, &scope_key, &hooks, approvals).await;
        drop(tools);
        drop(served);
        drop(tabled);
        for browser in &browsers {
            browser.close().await; // browser
        }
        for server in servers {
            server.close().await;
        }
        let answer = match answer? {
            Turned::Answer(answer) => answer,
            Turned::Parked(mut parked) => {
                let (Some(wait), Some(token)) = (&agent.approve_wait, self.segment.token(&step.name)) else {
                    return Err("this step has no address to wait at".to_owned());
                };
                let mut shown = park::shown(wait, env, &parked.asked)?;
                parked.held.shown = crate::messenger_wait::show::named(&wait.show);
                // send and wait in a messenger: the call asked there too - with its page's address, or answered in
                // the chat - before the run waits.
                let asked = match &wait.via {
                    Some(via) => Some(self.ask_in(&step.name, via, &mut shown, env).await?),
                    None => None,
                };
                return Ok(Done::Pause(Box::new(park::waiting(
                    &step.name,
                    token,
                    wait,
                    &shown.page,
                    asked.unzip(),
                    &parked,
                )?)));
            }
        };
        match (&agent.guard, guarded) {
            (Some(guard), Some((_, input))) => {
                crate::guard::agent::answer(self.effects, guard, answer, input)
                    .await
                    .map(Done::Value)
            }
            _ => Ok(Done::Value(answer)),
        }
    }

    /// An agent's call asked in a messenger (`approve.via`): what it answered, and how it was asked - whose message
    /// started the run, when it is answered in the chat the run came from.
    async fn ask_in(
        &self,
        step: &str,
        via: &crate::messenger_wait::Via,
        shown: &mut park::Shown,
        env: &openduct_expr::Env<'_>,
    ) -> Result<(Json, Box<crate::messenger_wait::Asked>), String> {
        let link = self
            .segment
            .links
            .get(step)
            .map(crate::template::as_text)
            .unwrap_or_default();
        // An agent's question carries no file: `via.files` is an approval step's.
        let asking = crate::messenger_wait::Asking {
            link: &link,
            workflow: self.workflow,
            step,
            until_ms: 0,
        };
        let (m, answer) =
            crate::messenger_wait::ask(self.effects, &self.files, via, &shown.notice, &asking, env).await?;
        let run = (
            &serde_json::from_str::<Json>(&self.event.value.to_json()).unwrap_or(Json::Null),
            &serde_json::from_str::<Json>(&self.event.details.to_json()).unwrap_or(Json::Null),
        );
        let requester =
            crate::messenger_wait::in_chat::requester(via, &m.to, run, shown.page.approval.as_mut());
        let zone = crate::working_hours::Hours::of(&self.vars).map_or(chrono_tz::Tz::UTC, |h| h.zone());
        let mut asked =
            crate::messenger_wait::remind::asked(Some(via), Some(&m), "approval", zone, Vec::new());
        asked.requester = requester;
        let sent = serde_json::from_str::<Json>(&answer.to_json()).unwrap_or(Json::Null);
        Ok((sent, Box::new(asked)))
    }
}
