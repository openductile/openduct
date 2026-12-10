// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading an `agent` step (see [`crate::agent`]): its model, instructions and input; its tools, each a step of the
//! workflow's own kinds with a name, a description and the schema of the arguments the model fills; which tools may
//! run; its memory, its output and its limits - every one bounded, and every mistake said with where it is.

use std::collections::HashSet;
use std::time::Duration;

use serde_json::{Map, Value as Json, json};

use super::{KINDS, Kind, MAX_STEPS, Reader, Step, duration, text};
use crate::agent::{
    Agent, Limits, MAX_AGENT_DEPTH, MAX_TOOLS, MemoryDef, Output, ToolDef, ToolKind, ToolSpec, check_schema,
};

const SETTINGS: &[&str] = &[
    "credential",
    "model",
    "instructions",
    "input",
    "tools",
    "allow",
    "approve",
    "memory",
    "output",
    "max_turns",
    "max_tool_calls",
    "max_tokens",
    "max_total_tokens",
    "max_cost",
    "timeout",
    "temperature",
    "thinking",
    "cache",
    "files",
    "fallback",
    "guard",
    "sample",
    "plan",
];
/// The steps that shape a run, which are not tools: a tool works something out or reaches out, and answers.
const NOT_TOOLS: &[&str] = &["where", "if", "for_each", "switch", "respond", "wait", "stop"];
/// The longest description of a tool, in characters.
const MAX_DESCRIPTION: usize = 1024;
const MAX_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const MAX_WINDOW: u64 = 50;
/// The most older turns a memory looked through by meaning gives back, and the most it keeps to look through.
const MAX_FOUND: u64 = 20;
const MAX_KEPT_TURNS: u64 = 1_000;
const MAX_FORGET: Duration = Duration::from_secs(365 * 86_400);

fn settings<'a>(body: &'a Json, at: &str) -> Result<&'a Map<String, Json>, String> {
    body.as_object().ok_or_else(|| format!("{at}: a set of settings"))
}

/// How deep agents are inside this one's tools, this one counted.
fn depth(body: &Json) -> usize {
    let inner = body
        .get("tools")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.get("agent"))
        .map(depth)
        .max()
        .unwrap_or(0);
    inner + 1
}

/// A whole number setting in `range`, or its default.
fn count(
    s: &Map<String, Json>,
    name: &str,
    at: &str,
    default: u64,
    range: (u64, u64),
) -> Result<u64, String> {
    match s.get(name) {
        None | Some(Json::Null) => Ok(default),
        Some(v) => v
            .as_u64()
            .filter(|n| (range.0..=range.1).contains(n))
            .ok_or_else(|| format!("{at}.{name}: a whole number, {} to {}", range.0, range.1)),
    }
}

/// The JSON-schema type of an app's input kind.
fn json_type(kind: &str) -> &'static str {
    match kind {
        "number" => "number",
        "boolean" => "boolean",
        "list" => "array",
        "record" => "object",
        _ => "string",
    }
}

impl Reader {
    pub(super) fn agent(&mut self, body: &Json, at: &str) -> Result<Kind, String> {
        let s = settings(body, at)?;
        if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}.{k}: not a setting of agent ({})",
                SETTINGS.join(", ")
            ));
        }
        if depth(body) > MAX_AGENT_DEPTH {
            return Err(format!(
                "{at}: agents use other agents as tools at most {MAX_AGENT_DEPTH} deep"
            ));
        }
        let credential = text(s.get("credential"))
            .filter(|c| !c.trim().is_empty())
            .ok_or_else(|| format!("{at}.credential: the model's credential (an ai one)"))?
            .to_owned();
        let optional = |name: &str| -> Result<Option<crate::template::Template>, String> {
            match s.get(name) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::String(t)) if t.trim().is_empty() => Ok(None),
                Some(v) => self.template(v, &format!("{at}.{name}")).map(Some),
            }
        };
        let model = optional("model")?;
        let instructions = optional("instructions")?;
        let input = optional("input")?
            .ok_or_else(|| format!("{at}.input: what the agent is to do in each run, as =value.message"))?;
        let tools = self.tools(s.get("tools"), at)?;
        let allow = tool_names(
            s.get("allow"),
            &tools,
            &format!("{at}.allow"),
            "the tools that may run",
        )?;
        let (approve, approve_wait) = approve(s.get("approve"), &tools, at, (&self.language, self.format))?;
        let temperature = match s.get("temperature") {
            None | Some(Json::Null) => None,
            Some(v) => Some(
                v.as_f64()
                    .filter(|t| (0.0..=2.0).contains(t))
                    .ok_or_else(|| format!("{at}.temperature: a number, 0 to 2"))?,
            ),
        };
        let thinking = thinking(s.get("thinking"), at)?;
        let defaults = Limits::default();
        // With thinking on, one answer's limit holds the model's thinking and its answer together: more room for it.
        let max_tokens_default = if thinking.is_some() {
            crate::agent::THINKING_MAX_TOKENS
        } else {
            defaults.max_tokens
        };
        let timeout = match text(s.get("timeout")) {
            None => defaults.timeout,
            Some(t) => duration(t)
                .filter(|d| *d >= Duration::from_secs(1) && *d <= MAX_TIMEOUT)
                .ok_or_else(|| format!("{at}.timeout: as 5m, at most 30m"))?,
        };
        // A limit may be a formula (a string), worked out when the step runs; the fixed one stays its default.
        let mut limits_from = Vec::new();
        for limit in crate::agent::Limit::ALL {
            if let Some(v @ Json::String(_)) = s.get(limit.name()) {
                limits_from.push((limit, self.template(v, &format!("{at}.{}", limit.name()))?));
            }
        }
        let fixed = |limit: crate::agent::Limit, default: u64| -> Result<u64, String> {
            if matches!(s.get(limit.name()), Some(Json::String(_))) {
                Ok(default)
            } else {
                count(s, limit.name(), at, default, limit.range())
            }
        };
        use crate::agent::Limit as L;
        let limits = Limits {
            max_turns: u32::try_from(fixed(L::Turns, u64::from(defaults.max_turns))?)
                .unwrap_or(defaults.max_turns),
            max_tool_calls: u32::try_from(fixed(L::ToolCalls, u64::from(defaults.max_tool_calls))?)
                .unwrap_or(defaults.max_tool_calls),
            timeout,
            max_tokens: count(s, "max_tokens", at, max_tokens_default, (1, 200_000))?,
            max_total_tokens: fixed(L::TotalTokens, defaults.max_total_tokens)?,
        };
        let mut tool_results = None;
        let guard = match s.get("guard") {
            None | Some(Json::Null) => None,
            // A guard of tool results alone: the input and the answer are not checked.
            Some(Json::Object(g)) if g.keys().all(|k| k == "tool_results") && !g.is_empty() => {
                tool_results =
                    self.tool_results_guard(g, &crate::guard::GuardDef::default(), &format!("{at}.guard"))?;
                None
            }
            Some(Json::Object(g)) => {
                let mut def = self.guard_def(g, &format!("{at}.guard"), &["refusal", "tool_results"])?;
                // Topics are judged by the agent's own model unless the guard names another.
                if def.credential.is_none() {
                    def.credential = Some(credential.clone());
                }
                tool_results = self.tool_results_guard(g, &def, &format!("{at}.guard"))?;
                Some(Box::new(def))
            }
            Some(_) => {
                return Err(format!(
                    "{at}.guard: {{mask: personal, refuse: {{...}}, refusal: ...}}"
                ));
            }
        };
        let plan = plan(s.get("plan"), at)?;
        if plan.is_some() && tools.is_empty() {
            return Err(format!("{at}.plan: the agent has no tools to make a plan of"));
        }
        Ok(Kind::Agent(Box::new(Agent {
            credential,
            model,
            instructions,
            input,
            tools,
            allow,
            approve,
            approve_wait,
            memory: self.memory(s.get("memory"), at)?,
            output: output(s.get("output"), at)?,
            limits,
            limits_from,
            temperature,
            thinking,
            files: s
                .get("files")
                .map(|f| self.tree(f, &format!("{at}.files")))
                .transpose()?,
            fallback: crate::ai_fallback::read(
                s.get("fallback").unwrap_or(&Json::Null),
                &format!("{at}.fallback"),
            )?,
            guard,
            guard_tool_results: tool_results,
            cache: cache(s.get("cache"), at)?,
            max_cost: crate::budget::cap(s.get("max_cost"), &format!("{at}.max_cost"))?,
            plan,
            // test runs: the model's turns a test run plays in place of asking a model.
            sample: s
                .get("sample")
                .filter(|v| !v.is_null())
                .map(|turns| crate::agent::recorded::read(turns, &format!("{at}.sample")))
                .transpose()?,
        })))
    }

    /// `guard.tool_results`: each tool's result checked before the model reads it - by the guard's own mask and refuse
    /// rules (`true`), or by rules of its own (`{mask, refuse}`). A result is checked with no model asked, so the
    /// topics a model judges, and the JSON shape an answer is held to, are not among them.
    fn tool_results_guard(
        &self,
        g: &Map<String, Json>,
        def: &crate::guard::GuardDef,
        at: &str,
    ) -> Result<Option<Box<crate::guard::GuardDef>>, String> {
        let at = format!("{at}.tool_results");
        let mut checked = match g.get("tool_results") {
            None | Some(Json::Null | Json::Bool(false)) => return Ok(None),
            Some(Json::Bool(true)) => def.clone(),
            Some(Json::Object(own)) => {
                let refuse = own.get("refuse").and_then(Json::as_object);
                if refuse.is_some_and(|r| r.contains_key("topics")) {
                    return Err(format!(
                        "{at}.refuse.topics: a tool's result is checked with no model asked - topics are judged on \
                         the input and the answer"
                    ));
                }
                if refuse.is_some_and(|r| r.contains_key("json")) {
                    return Err(format!(
                        "{at}.refuse.json: a tool's result is not held to a JSON shape - the answer is"
                    ));
                }
                self.guard_def(own, &at, &[])?
            }
            Some(_) => {
                return Err(format!(
                    "{at}: true (the guard's own mask and refuse rules), or {{mask, refuse}} of its own"
                ));
            }
        };
        checked.topics.clear();
        checked.json = None;
        checked.stop = false;
        if checked.mask.is_empty()
            && checked.refuse_found.is_empty()
            && checked.words.is_none()
            && checked.patterns.is_empty()
            && checked.links.is_none()
        {
            return Err(format!(
                "{at}: nothing to check a result with - a mask, or refuse rules other than topics and json"
            ));
        }
        Ok(Some(Box::new(checked)))
    }

    fn tools(&mut self, source: Option<&Json>, at: &str) -> Result<Vec<ToolDef>, String> {
        let list = match source {
            None | Some(Json::Null) => return Ok(Vec::new()),
            Some(Json::Array(list)) => list,
            Some(_) => {
                return Err(format!(
                    "{at}.tools: a list of tools, each a name, a description and the step it runs"
                ));
            }
        };
        if list.len() > MAX_TOOLS {
            return Err(format!("{at}.tools: at most {MAX_TOOLS}"));
        }
        let mut names = HashSet::new();
        let mut out = Vec::with_capacity(list.len());
        for (i, tool) in list.iter().enumerate() {
            let place = format!("{at}.tools[{i}]");
            // The think tool, an MCP server's tools: tools of their own, not steps.
            if let Some(kit) = crate::agent::kits::read(tool, &place, &|v, a| self.template(v, a))? {
                if !kit.spec.name.is_empty() && !names.insert(kit.spec.name.clone()) {
                    return Err(format!("{place}: another tool has the name {:?}", kit.spec.name));
                }
                out.push(kit);
                continue;
            }
            let t = settings(tool, &place)?;
            let name = text(t.get("name")).ok_or_else(|| format!("{place}.name: the tool's name"))?;
            if name.is_empty()
                || name.len() > 64
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(format!(
                    "{place}.name: letters, digits, '_' and '-', at most 64 (as order_status)"
                ));
            }
            if !names.insert(name.to_owned()) {
                return Err(format!("{place}: another tool has the name {name:?}"));
            }
            let place = format!("{place} ({name})");
            let description = text(t.get("description"))
                .map(str::trim)
                .filter(|d| !d.is_empty())
                .ok_or_else(|| {
                    format!("{place}.description: what the tool does, for the model to choose it by")
                })?;
            if description.chars().count() > MAX_DESCRIPTION {
                return Err(format!(
                    "{place}.description: at most {MAX_DESCRIPTION} characters"
                ));
            }
            out.push(self.tool(t, name, description, &place)?);
        }
        Ok(out)
    }

    /// One tool: its step, with the arguments it takes filled in where the step does not say.
    fn tool(
        &mut self,
        t: &Map<String, Json>,
        name: &str,
        description: &str,
        at: &str,
    ) -> Result<ToolDef, String> {
        let kinds: Vec<&String> = t
            .keys()
            .filter(|k| {
                !matches!(
                    k.as_str(),
                    "name" | "description" | "parameters" | "retry" | "handoff"
                )
            })
            .collect();
        let known = |k: &str| {
            KINDS.contains(&k) || crate::apps::app(k).is_some() || crate::app_files::find(k).is_some()
        };
        let [kind] = kinds[..] else {
            return Err(format!(
                "{at}: one step it runs - http, javascript, python, run_workflow, agent, an app's action - beside its \
                 name, description, parameters and retry"
            ));
        };
        // The conversation handed to another agent: its answer is the step's.
        let handoff = match t.get("handoff") {
            None | Some(Json::Null | Json::Bool(false)) => false,
            Some(Json::Bool(true)) if matches!(kind.as_str(), "agent" | "a2a_agent") => true,
            Some(Json::Bool(true)) => {
                return Err(format!(
                    "{at}.handoff: only an agent's tool (agent or a2a_agent) is handed the conversation"
                ));
            }
            Some(_) => {
                return Err(format!(
                    "{at}.handoff: true - its answer is the step's - or false"
                ));
            }
        };
        // Another agent over A2A: its own arguments, the message.
        if kind == "a2a_agent" {
            let def = crate::agent::a2a::parse(
                t.get("a2a_agent").unwrap_or(&Json::Null),
                &format!("{at}.a2a_agent"),
                &|v, a| self.template(v, a),
            )?;
            if t.contains_key("parameters") {
                return Err(format!(
                    "{at}.parameters: an A2A agent's are its own - the message"
                ));
            }
            if t.contains_key("retry") {
                return Err(format!(
                    "{at}.retry: a message to another agent is not sent again"
                ));
            }
            return Ok(ToolDef {
                spec: ToolSpec {
                    name: name.to_owned(),
                    description: description.to_owned(),
                    parameters: crate::agent::a2a::parameters(),
                },
                does: ToolKind::A2a(Box::new(def)),
                handoff,
            });
        }
        // browser: `browse` is a tool of its own kind - one browser session for the agent's turns.
        if kind == "browse" {
            let def = crate::browser::tool::parse(
                t.get("browse").unwrap_or(&Json::Null),
                &format!("{at}.browse"),
                &|v, a| self.template(v, a),
            )?;
            if t.contains_key("parameters") {
                return Err(format!("{at}.parameters: the browse tool has its own"));
            }
            if t.contains_key("retry") {
                return Err(format!("{at}.retry: a browse tool's actions are not tried again"));
            }
            return Ok(ToolDef {
                spec: ToolSpec {
                    name: name.to_owned(),
                    description: description.to_owned(),
                    parameters: crate::browser::tool::parameters(&def),
                },
                does: ToolKind::Browse(Box::new(def)),
                handoff,
            });
        }
        if NOT_TOOLS.contains(&kind.as_str()) || !known(kind) {
            return Err(format!(
                "{at}.{kind}: not a step a tool runs (http, javascript, python, run_workflow, agent, an app's action, \
                 and the other steps that answer)"
            ));
        }
        self.count += 1;
        if self.count > MAX_STEPS {
            return Err(format!("more than {MAX_STEPS} steps"));
        }
        let mut body = t.get(kind.as_str()).cloned().unwrap_or(Json::Null);
        let mut fills = Vec::new();
        let mut parameters = t.get("parameters").cloned();
        match kind.as_str() {
            // Handed the conversation: the person's message, unless it says what else, and no arguments of its own.
            "agent" if handoff => {
                if let Some(b) = body.as_object_mut()
                    && !b.contains_key("input")
                {
                    b.insert("input".to_owned(), json!("{{ handed.message }}"));
                }
                parameters.get_or_insert_with(|| json!({ "type": "object", "properties": {} }));
            }
            "agent" => {
                if let Some(b) = body.as_object_mut()
                    && !b.contains_key("input")
                {
                    b.insert("input".to_owned(), json!("{{ args.input }}"));
                    parameters.get_or_insert_with(|| {
                        json!({
                            "type": "object",
                            "properties": { "input": { "type": "string", "description": "What to do, in full" } },
                            "required": ["input"],
                        })
                    });
                }
            }
            "run_workflow" => {
                if let Some(b) = body.as_object_mut()
                    && !b.contains_key("input")
                {
                    b.insert("input".to_owned(), json!("args"));
                }
            }
            "web" => crate::web::tool_defaults(&mut body, &mut parameters), // web: the model gives the address
            "command" | "ssh" => crate::shell::tool_defaults(&mut body, &mut parameters), // command and SSH
            other => {
                if let (Some(def), Some(b)) = (crate::app_files::find(other), body.as_object_mut())
                    && let Some((_, action)) = def.action(b.get("action").and_then(Json::as_str))
                {
                    // The inputs the step does not give are the model's to fill.
                    let mut properties = Map::new();
                    let mut required = Vec::new();
                    for input in &action.inputs {
                        if b.contains_key(&input.name) {
                            continue;
                        }
                        fills.push(input.name.clone());
                        let said = if input.description.trim().is_empty() {
                            input.label.clone()
                        } else {
                            input.description.clone()
                        };
                        properties.insert(
                            input.name.clone(),
                            json!({ "type": json_type(&input.kind), "description": said }),
                        );
                        if input.required {
                            required.push(input.name.clone());
                            b.insert(
                                input.name.clone(),
                                json!(format!("{{{{ args.{} }}}}", input.name)),
                            );
                        }
                    }
                    parameters.get_or_insert_with(
                        || json!({ "type": "object", "properties": properties, "required": required }),
                    );
                }
            }
        }
        let parameters = parameters.unwrap_or_else(|| json!({ "type": "object", "properties": {} }));
        check_schema(&parameters, &format!("{at}.parameters"))?;
        if parameters.get("type").and_then(Json::as_str) != Some("object") {
            return Err(format!(
                "{at}.parameters: a schema of type object - the arguments are a record of names and values"
            ));
        }
        // A call that fails is tried again as `retry` says before the model is told: a service busy for a moment.
        let (attempts, retry_wait) = super::retry::read(t, at)?;
        let mut step_kind = self.kind(kind, name, &body, &format!("{at}.{kind}"))?;
        if let Kind::Shell(shell) = &mut step_kind {
            shell.as_tool(); // command and SSH: a person approves each call
        }
        Ok(ToolDef {
            spec: ToolSpec {
                name: name.to_owned(),
                description: description.to_owned(),
                parameters,
            },
            does: ToolKind::Step {
                step: Box::new(Step {
                    name: name.to_owned(),
                    kind: step_kind,
                    attempts,
                    retry_wait,
                    continue_on_error: false,
                    undo: Vec::new(),
                }),
                fills,
            },
            handoff,
        })
    }

    fn memory(&self, source: Option<&Json>, at: &str) -> Result<Option<MemoryDef>, String> {
        let at = format!("{at}.memory");
        let s = match source {
            None | Some(Json::Null | Json::Bool(false)) => return Ok(None),
            Some(Json::Object(s)) => s,
            Some(_) => {
                return Err(format!(
                    "{at}: off, or {{key: \"{{{{ value.chat_id }}}}\", window: 10}}"
                ));
            }
        };
        // vector stores: the store it is kept in (store, credential, table, create) beside its own settings.
        if let Some(k) = s.keys().find(|k| {
            !matches!(
                k.as_str(),
                "key" | "window" | "clear" | "forget_after" | "masked" | "by_meaning"
            ) && !crate::agent::stores::SETTINGS.contains(&k.as_str())
        }) {
            return Err(format!(
                "{at}.{k}: not a setting of memory (key, window, clear, forget_after, masked, by_meaning, store, \
                 credential, table, collection, create)"
            ));
        }
        let key = match s.get("key") {
            Some(Json::String(k)) if !k.trim().is_empty() => {
                self.template(&json!(k), &format!("{at}.key"))?
            }
            _ => {
                return Err(format!("{at}.key: whose conversation it is, as =value.chat_id"));
            }
        };
        let window = usize::try_from(count(s, "window", &at, 10, (1, MAX_WINDOW))?).unwrap_or(10);
        let forget_after = match text(s.get("forget_after")) {
            None => Duration::from_secs(30 * 86_400),
            Some(t) => duration(t)
                .filter(|d| *d >= Duration::from_secs(60) && *d <= MAX_FORGET)
                .ok_or_else(|| format!("{at}.forget_after: as 30d, from 1m to 365d"))?,
        };
        let clear = s
            .get("clear")
            .map(|c| self.expression(c, &format!("{at}.clear")))
            .transpose()?;
        // What is kept holds no more than the model was shown, unless the step says to keep it as said.
        let masked = match s.get("masked") {
            None | Some(Json::Null | Json::Bool(true)) => true,
            Some(Json::Bool(false)) => false,
            Some(_) => {
                return Err(format!(
                    "{at}.masked: true (the default: kept as the model was shown it) or false (kept as said)"
                ));
            }
        };
        let by_meaning = match s.get("by_meaning") {
            None | Some(Json::Null | Json::Bool(false)) => None,
            Some(Json::Object(b)) => Some(self.by_meaning(b, &format!("{at}.by_meaning"), window)?),
            Some(_) => {
                return Err(format!(
                    "{at}.by_meaning: {{embed_with: <an AI credential>, top_k: 3, keep: 100}} - older turns found by \
                     meaning, beside the last ones"
                ));
            }
        };
        Ok(Some(MemoryDef {
            key,
            window,
            clear,
            forget_after,
            masked,
            store: crate::agent::stores::read(s, &at)?, // vector stores
            by_meaning,
        }))
    }

    /// A memory's `by_meaning`: the AI credential whose embedding model makes each message a vector, how many older
    /// turns nearest the message are given back, and how many turns are kept to look through.
    fn by_meaning(
        &self,
        b: &Map<String, Json>,
        at: &str,
        window: usize,
    ) -> Result<crate::agent::ByMeaning, String> {
        if let Some(k) = b
            .keys()
            .find(|k| !matches!(k.as_str(), "embed_with" | "embedding_model" | "top_k" | "keep"))
        {
            return Err(format!(
                "{at}.{k}: not a setting of by_meaning (embed_with, embedding_model, top_k, keep)"
            ));
        }
        let credential = match b.get("embed_with") {
            Some(Json::String(c)) if !c.trim().is_empty() => c.trim().to_owned(),
            _ => {
                return Err(format!(
                    "{at}.embed_with: the AI credential whose embedding model makes each message a vector"
                ));
            }
        };
        let model = b
            .get("embedding_model")
            .map(|m| self.template(m, &format!("{at}.embedding_model")))
            .transpose()?;
        let top_k = usize::try_from(count(b, "top_k", at, 3, (1, MAX_FOUND))?).unwrap_or(3);
        let keep = usize::try_from(count(b, "keep", at, 100, (2, MAX_KEPT_TURNS))?).unwrap_or(100);
        if keep <= window {
            return Err(format!(
                "{at}.keep: more turns than the window ({window}) - the older ones are what is looked through"
            ));
        }
        Ok(crate::agent::ByMeaning {
            embedder: crate::retrieval::Embedder { credential, model },
            top_k,
            keep,
        })
    }
}

impl Reader {
    /// A `memory` step: the agent it names, whose conversation, and one of read, add or clear (see
    /// [`crate::agent::memory_step`]). The agent's memory is found once every step is read.
    pub(super) fn memory_step(&self, body: &Json, at: &str) -> Result<Kind, String> {
        use crate::agent::memory_step::{MemoryAction, MemoryStep, how_many};
        let at = format!("{at}.memory");
        let s = body
            .as_object()
            .ok_or_else(|| format!("{at}: {{agent: <an agent step>, read: true}} - or add, or clear"))?;
        if let Some(k) = s
            .keys()
            .find(|k| !matches!(k.as_str(), "agent" | "key" | "read" | "add" | "clear"))
        {
            return Err(format!(
                "{at}.{k}: not a setting of memory (agent, key, read, add, clear)"
            ));
        }
        let agent = text(s.get("agent"))
            .ok_or_else(|| format!("{at}.agent: the agent step whose memory it is"))?
            .trim()
            .to_owned();
        let key = match s.get("key") {
            None | Some(Json::Null) => None,
            Some(Json::String(k)) if !k.trim().is_empty() => {
                Some(self.template(&json!(k), &format!("{at}.key"))?)
            }
            Some(_) => {
                return Err(format!(
                    "{at}.key: whose conversation, as {{{{ value.chat_id }}}}"
                ));
            }
        };
        let mut actions = ["read", "add", "clear"]
            .into_iter()
            .filter(|a| s.contains_key(*a));
        let (Some(action), None) = (actions.next(), actions.next()) else {
            return Err(format!("{at}: one of read, add or clear"));
        };
        let value = s.get(action).unwrap_or(&Json::Null);
        let action = match action {
            "read" => MemoryAction::Read(how_many(value, &format!("{at}.read"))?),
            "clear" => MemoryAction::Clear(how_many(value, &format!("{at}.clear"))?),
            _ => {
                let a = value
                    .as_object()
                    .ok_or_else(|| format!("{at}.add: {{message: ..., answer: ...}}"))?;
                if let Some(k) = a.keys().find(|k| !matches!(k.as_str(), "message" | "answer")) {
                    return Err(format!("{at}.add.{k}: not a setting of add (message, answer)"));
                }
                let part = |name: &str| match a.get(name) {
                    Some(v @ Json::String(t)) if !t.trim().is_empty() => {
                        self.template(v, &format!("{at}.add.{name}"))
                    }
                    _ => Err(format!(
                        "{at}.add.{name}: the turn's {name}, as text or a formula in {{{{ }}}}"
                    )),
                };
                MemoryAction::Add {
                    message: part("message")?,
                    answer: part("answer")?,
                }
            }
        };
        Ok(Kind::Memory(Box::new(MemoryStep {
            agent,
            key,
            action,
            memory: None,
        })))
    }
}

/// `thinking`, as an `ai` step takes it ([`crate::ai`]): none asked for (`false`, the default - the model is asked not
/// to think), the service's own default (`true`), or the name of a way its service takes (`adaptive`).
/// `cache`: `auto` (the default) marks each turn's request for the model's service to keep its start in its cache;
/// `off` sends it unmarked.
/// `plan`: true, or `{max_steps, replans}` - the most calls one plan holds (1 to 20, 8 unless it says), and how many
/// new plans a failure may make (0 to 3, 1 unless it says).
fn plan(source: Option<&Json>, at: &str) -> Result<Option<crate::agent::PlanDef>, String> {
    let at = format!("{at}.plan");
    let empty = Map::new();
    let given = match source {
        None | Some(Json::Null | Json::Bool(false)) => return Ok(None),
        Some(Json::Bool(true)) => &empty,
        Some(Json::Object(p)) => p,
        Some(_) => {
            return Err(format!(
                "{at}: true, or {{max_steps, replans}} - the most calls one plan holds, and how many new plans a \
                 failure may make"
            ));
        }
    };
    if let Some(other) = given
        .keys()
        .find(|k| !["max_steps", "replans"].contains(&k.as_str()))
    {
        return Err(format!(
            "{at}.{other}: not a setting of a plan - max_steps and replans are"
        ));
    }
    Ok(Some(crate::agent::PlanDef {
        max_steps: usize::try_from(count(given, "max_steps", &at, 8, (1, 20))?).unwrap_or(8),
        replans: usize::try_from(count(given, "replans", &at, 1, (0, 3))?).unwrap_or(1),
    }))
}

fn cache(source: Option<&Json>, at: &str) -> Result<bool, String> {
    match source {
        None | Some(Json::Null | Json::Bool(true)) => Ok(true),
        Some(Json::Bool(false)) => Ok(false),
        Some(Json::String(said)) if said.trim() == "auto" => Ok(true),
        Some(Json::String(said)) if said.trim() == "off" => Ok(false),
        Some(_) => Err(format!(
            "{at}.cache: auto (the default: each turn's request is marked for the model's service to keep its start \
             in its cache, where the service takes such marks) or off"
        )),
    }
}

fn thinking(source: Option<&Json>, at: &str) -> Result<Option<String>, String> {
    let wrong = || {
        format!(
            "{at}.thinking: false (the default), true (as the model's service does by default), or the way its \
             service takes it, as adaptive"
        )
    };
    match source {
        None | Some(Json::Null | Json::Bool(false)) => Ok(None),
        Some(Json::Bool(true)) => Ok(Some("true".to_owned())),
        Some(Json::String(said)) => match said.trim() {
            "" | "false" | "off" => Ok(None),
            "true" | "on" | "default" => Ok(Some("true".to_owned())),
            mode if mode.len() <= 32 && mode.chars().all(|c| c.is_ascii_lowercase() || c == '_') => {
                Ok(Some(mode.to_owned()))
            }
            _ => Err(wrong()),
        },
        Some(_) => Err(wrong()),
    }
}

/// `text` (the default), `json`, or `{schema: ...}`.
fn output(source: Option<&Json>, at: &str) -> Result<Output, String> {
    let at = format!("{at}.output");
    match source {
        None | Some(Json::Null) => Ok(Output::Text),
        Some(Json::String(s)) if s == "text" => Ok(Output::Text),
        Some(Json::String(s)) if s == "json" => Ok(Output::Json(None)),
        Some(Json::Object(o)) => {
            if let Some(k) = o.keys().find(|k| k.as_str() != "schema") {
                return Err(format!("{at}.{k}: not a setting of output (schema)"));
            }
            let schema = o
                .get("schema")
                .ok_or_else(|| format!("{at}.schema: the JSON schema the answer matches"))?;
            check_schema(schema, &format!("{at}.schema"))?;
            Ok(Output::Json(Some(schema.clone())))
        }
        Some(_) => Err(format!("{at}: text, json, or {{schema: ...}}")),
    }
}

/// A list of an agent's tools by name (`allow`, `approve`): none when it is not given. The think tool is named by the
/// word it is written with as well as by the name a model is offered; an MCP server's tools are known only when the
/// run starts, so an agent with a server takes names it does not know yet.
fn tool_names(
    source: Option<&Json>,
    tools: &[ToolDef],
    at: &str,
    what: &str,
) -> Result<Option<Vec<String>>, String> {
    let list = match source {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Array(list)) => list,
        Some(_) => return Err(format!("{at}: a list of {what}")),
    };
    let served = tools.iter().any(|t| matches!(t.does, ToolKind::McpServer(_)));
    let mut names = Vec::with_capacity(list.len());
    for (i, name) in list.iter().enumerate() {
        let name = name.as_str().ok_or_else(|| format!("{at}[{i}]: a tool's name"))?;
        let name = match tools.iter().find(|t| matches!(t.does, ToolKind::Think)) {
            Some(think) if name == crate::agent::kits::THINK => think.spec.name.as_str(),
            _ => name,
        };
        if !served && !tools.iter().any(|t| t.spec.name == name) {
            return Err(format!("{at}[{i}]: {name:?} is not one of its tools"));
        }
        names.push(name.to_owned());
    }
    Ok(Some(names))
}

/// `approve`: the tools each of whose calls a person approves before it runs - a list of them, or the list as
/// `tools` beside how long a run waits for the answer (`timeout`: 7 days unless it says, at most 90), the approval
/// page's `title`, `description` and `approvers`, and `via`: a messenger or e-mail each call is asked in too
/// ([`crate::agent::park`], [`crate::messenger_wait`]).
fn approve(
    source: Option<&Json>,
    tools: &[ToolDef],
    at: &str,
    how: (&str, crate::template::Format),
) -> Result<(Vec<String>, Option<crate::agent::park::ApproveWait>), String> {
    const SETTINGS: &[&str] = &["tools", "timeout", "title", "description", "approvers", "via"];
    let at = format!("{at}.approve");
    let Some(Json::Object(s)) = source else {
        let names = approved(source, tools, &at)?;
        return Ok((
            names.clone(),
            (!names.is_empty())
                .then(|| approve_wait(&Map::new(), &at, how))
                .transpose()?,
        ));
    };
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of approve ({})",
            SETTINGS.join(", ")
        ));
    }
    let names = approved(s.get("tools"), tools, &format!("{at}.tools"))?;
    if names.is_empty() {
        return Err(format!(
            "{at}.tools: the tools whose calls a person approves first"
        ));
    }
    Ok((names, Some(approve_wait(s, &at, how)?)))
}

/// How a run waits for a person to approve an agent's call: `approve`'s timeout and its page.
fn approve_wait(
    s: &Map<String, Json>,
    at: &str,
    how: (&str, crate::template::Format),
) -> Result<crate::agent::park::ApproveWait, String> {
    let timeout = match text(s.get("timeout")) {
        None => crate::agent::park::WAIT,
        Some(t) => duration(t)
            .filter(|d| *d >= Duration::from_secs(1) && *d <= crate::forms::MAX_TIMEOUT)
            .ok_or_else(|| {
                format!("{at}.timeout: how long a run waits for the answer, as 2h or 3d, at most 90d")
            })?,
    };
    let mut page: Map<String, Json> = ["title", "description", "approvers"]
        .into_iter()
        .filter_map(|k| Some((k.to_owned(), s.get(k)?.clone())))
        .collect();
    let titled = page.contains_key("title");
    if !titled {
        page.insert("title".to_owned(), json!("Approve a call?")); // named after the tool when shown (park.rs)
    }
    let form = crate::forms::FormSpec::read(&page, at, how, crate::forms::Use::Approval)?;
    // send and wait in a messenger: each call asked there too.
    let via = s
        .get("via")
        .map(|v| crate::messenger_wait::read(v, &format!("{at}.via"), how))
        .transpose()?
        .map(Box::new);
    Ok(crate::agent::park::ApproveWait {
        timeout,
        form,
        titled,
        via,
    })
}

/// The tools each of whose calls a person approves before it runs. Not the notepad, which changes nothing; not a
/// command or SSH tool, whose calls a person approves already.
fn approved(source: Option<&Json>, tools: &[ToolDef], at: &str) -> Result<Vec<String>, String> {
    let names =
        tool_names(source, tools, at, "the tools whose calls a person approves first")?.unwrap_or_default();
    for (i, name) in names.iter().enumerate() {
        match tools.iter().find(|t| &t.spec.name == name).map(|t| &t.does) {
            Some(ToolKind::Think) => {
                return Err(format!(
                    "{at}[{i}]: the notepad changes nothing - it needs nobody's approval"
                ));
            }
            Some(ToolKind::Step { step, .. }) if matches!(step.kind, Kind::Shell(_)) => {
                return Err(format!(
                    "{at}[{i}]: a person approves each call of {name:?} already"
                ));
            }
            _ => {}
        }
    }
    Ok(names)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use crate::model::{Kind, Workflow};

    fn agent_of(yaml: &str) -> crate::agent::Agent {
        let w = Workflow::parse(yaml).unwrap();
        match w.steps.into_iter().next().unwrap().kind {
            Kind::Agent(a) => *a,
            _ => panic!("not an agent"),
        }
    }

    fn wrong(yaml: &str) -> String {
        Workflow::parse(yaml).unwrap_err()
    }

    const BASE: &str = "name: a\nsteps:\n  - name: helper\n    agent:\n      credential: model\n      input: '{{ value.text }}'\n";

    #[test]
    fn an_agent_is_read_with_its_tools_memory_output_and_limits() {
        let a = agent_of(&format!(
            "{BASE}      tools:
        - name: order_status
          description: The status of an order.
          parameters: {{ type: object, properties: {{ id: {{ type: string }} }}, required: [id] }}
          http: {{ url: 'https://shop.example.com/orders/{{{{ args.id }}}}' }}
        - name: helper
          description: Another agent, for research.
          agent: {{ credential: model, instructions: You research. }}
        - name: total
          description: Adds two numbers.
          javascript: 'return args.a + args.b'
      allow: [order_status, total]
      memory: {{ key: '{{{{ value.chat }}}}', window: 4, clear: \"value.text == '/reset'\" }}
      output: {{ schema: {{ type: object, properties: {{ answer: {{ type: string }} }} }} }}
      max_turns: 6
      timeout: 2m
"
        ));
        assert_eq!(a.tools.len(), 3);
        assert_eq!(
            a.tools[1].spec.parameters["required"][0], "input",
            "another agent takes its task"
        );
        assert_eq!(
            a.allow.as_deref(),
            Some(&["order_status".to_owned(), "total".to_owned()][..])
        );
        let m = a.memory.unwrap();
        assert_eq!((m.window, m.forget_after.as_secs()), (4, 30 * 86_400));
        assert!(matches!(a.output, crate::agent::Output::Json(Some(_))));
        assert_eq!(
            (
                a.limits.max_turns,
                a.limits.timeout.as_secs(),
                a.limits.max_tool_calls
            ),
            (6, 120, 20)
        );
    }

    #[test]
    fn a_memory_looked_through_by_meaning_names_its_embedding_credential_and_keeps_more_than_its_window() {
        let memory = |by: &str| {
            Workflow::parse(&format!(
                "{BASE}      memory: {{ key: '{{{{ value.chat }}}}', window: 4, by_meaning: {by} }}\n"
            ))
        };
        let a = agent_of(&format!(
            "{BASE}      memory: {{ key: '{{{{ value.chat }}}}', window: 4, by_meaning: {{ embed_with: openai, \
             embedding_model: text-embedding-3-small }} }}\n"
        ));
        let m = a.memory.unwrap();
        let by = m.by_meaning.as_ref().unwrap();
        assert_eq!(
            (by.embedder.credential.as_str(), by.top_k, by.keep),
            ("openai", 3, 100)
        );
        assert_eq!((m.window, m.kept_turns()), (4, 100));
        for (by, said) in [
            ("{ top_k: 3 }", "by_meaning.embed_with: the AI credential"),
            (
                "{ embed_with: openai, keep: 4 }",
                "by_meaning.keep: more turns than the window (4)",
            ),
            (
                "{ embed_with: openai, top_k: 50 }",
                "by_meaning.top_k: a whole number, 1 to 20",
            ),
            (
                "{ embed_with: openai, store: qdrant }",
                "by_meaning.store: not a setting of by_meaning",
            ),
            ("yes", "by_meaning: {embed_with: <an AI credential>"),
        ] {
            let e = memory(by).unwrap_err();
            assert!(e.contains(said), "{by}: {e}");
        }
        assert!(memory("false").is_ok());
    }

    #[test]
    fn an_app_action_as_a_tool_leaves_the_inputs_not_given_to_the_model() {
        let a = agent_of(&format!(
            "{BASE}      tools:
        - name: add_row
          description: Adds a row to the orders sheet.
          google_sheets: {{ action: add_row, credential: sheets, spreadsheet_id: abc }}
"
        ));
        let crate::agent::ToolKind::Step { fills, .. } = &a.tools[0].does else {
            panic!("a step") // browser: another kind of tool is not one
        };
        assert!(!fills.contains(&"spreadsheet_id".to_owned()), "{fills:?}");
        let p = &a.tools[0].spec.parameters;
        assert!(p["properties"].get("spreadsheet_id").is_none());
        assert!(!p["required"].as_array().unwrap().is_empty(), "{p}");
    }

    #[test]
    fn a_mistake_in_an_agent_is_said_with_where_it_is() {
        assert!(wrong("name: a\nsteps:\n  - agent: { input: hi }\n").contains("agent.credential"));
        assert!(wrong("name: a\nsteps:\n  - agent: { credential: m }\n").contains("agent.input"));
        let tool = |t: &str| wrong(&format!("{BASE}      tools:\n        - {t}\n"));
        assert!(
            tool("{ name: 'a b', description: x, http: { url: 'https://x' } }").contains(".name: letters")
        );
        assert!(tool("{ name: a, http: { url: 'https://x' } }").contains(".description:"));
        assert!(tool("{ name: a, description: x, wait: 1s }").contains("not a step a tool runs"));
        assert!(tool("{ name: a, description: x }").contains("one step it runs"));
        assert!(
            tool("{ name: a, description: x, parameters: { type: string }, http: { url: 'https://x' } }")
                .contains("a schema of type object")
        );
        assert!(wrong(&format!("{BASE}      allow: [nope]\n")).contains("\"nope\" is not one of its tools"));
        assert!(
            wrong(&format!("{BASE}      max_turns: 99\n")).contains("max_turns: a whole number, 1 to 50")
        );
        assert!(wrong(&format!("{BASE}      memory: {{ window: 3 }}\n")).contains("memory.key"));
        assert!(wrong(&format!("{BASE}      output: xml\n")).contains("output: text, json"));
        assert!(wrong(&format!("{BASE}      timeout: 2h\n")).contains("at most 30m"));
        let deep = "{ name: d, description: x, agent: { credential: m, input: x, tools: [{ name: e, description: x, \
                    agent: { credential: m, input: x, tools: [{ name: f, description: x, agent: { credential: m, \
                    input: x } }] } }] } }";
        assert!(tool(deep).contains("at most 3 deep"), "{}", tool(deep));
    }

    #[test]
    fn thinking_is_off_unless_asked_and_on_it_gives_an_answer_more_room() {
        let off = agent_of(BASE);
        assert_eq!((off.thinking, off.limits.max_tokens), (None, 1024));
        let on = agent_of(&format!("{BASE}      thinking: true\n"));
        assert_eq!(
            (on.thinking.as_deref(), on.limits.max_tokens),
            (Some("true"), crate::agent::THINKING_MAX_TOKENS)
        );
        let named = agent_of(&format!(
            "{BASE}      thinking: adaptive\n      max_tokens: 4000\n"
        ));
        assert_eq!(
            (named.thinking.as_deref(), named.limits.max_tokens),
            (Some("adaptive"), 4000)
        );
        assert!(
            agent_of(&format!("{BASE}      thinking: 'off'\n"))
                .thinking
                .is_none()
        );
        assert!(
            wrong(&format!("{BASE}      thinking: Lots\n"))
                .contains("agent.thinking: false (the default), true")
        );
        assert!(wrong(&format!("{BASE}      thinking: 3\n")).contains("agent.thinking:"));
    }

    const TOOLS: &str = "      tools:
        - think
        - name: refund
          description: Refunds an order.
          retry: { attempts: 3, wait: 2s }
          http: { url: 'https://shop.example.com/refunds' }
        - name: restart
          description: Restarts a service.
          ssh: { credential: web-1, command: systemctl }
";

    #[test]
    fn approve_names_the_tools_a_person_says_yes_to_first_and_a_tool_may_be_tried_again() {
        let a = agent_of(&format!("{BASE}{TOOLS}      approve: [refund]\n"));
        assert_eq!(a.approve, ["refund"]);
        let crate::agent::ToolKind::Step { step, .. } = &a.tools[1].does else {
            panic!("a step")
        };
        assert_eq!((step.attempts, step.retry_wait.as_secs()), (3, 2));
        assert!(agent_of(&format!("{BASE}{TOOLS}")).approve.is_empty());
        let approve = |list: &str| wrong(&format!("{BASE}{TOOLS}      approve: {list}\n"));
        assert!(approve("[nope]").contains("approve[0]: \"nope\" is not one of its tools"));
        assert!(approve("[think]").contains("the notepad changes nothing"));
        assert!(approve("[restart]").contains("a person approves each call of \"restart\" already"));
        assert!(
            approve("refund").contains("approve: a list of the tools whose calls a person approves first")
        );
        // How long a run waits for the answer, and the approval page's words.
        let wait = a.approve_wait.unwrap();
        assert_eq!((wait.timeout, wait.titled), (crate::agent::park::WAIT, false));
        let a = agent_of(&format!(
            "{BASE}{TOOLS}      approve: {{ tools: [refund], timeout: 2d, title: 'Refund {{{{ value.text }}}}?', approvers: [ana@shop.example] }}\n"
        ));
        let wait = a.approve_wait.unwrap();
        assert_eq!(
            (a.approve.as_slice(), wait.timeout.as_secs(), wait.titled),
            (&["refund".to_owned()][..], 2 * 86_400, true)
        );
        assert!(
            approve("{ tools: [refund], timeout: 91d }").contains("approve.timeout: how long a run waits")
        );
        // Each call asked in a messenger too: read as an approval's `via` is.
        let a = agent_of(&format!(
            "{BASE}{TOOLS}      approve: {{ tools: [refund], via: {{ app: telegram, credential: bot, to: '42' }} }}\n"
        ));
        let via = a.approve_wait.unwrap().via.unwrap();
        assert_eq!(
            (via.messenger, via.credential.as_str()),
            (crate::messenger_wait::Messenger::Telegram, "bot")
        );
        assert!(
            approve("{ tools: [refund], via: slack }").contains("approve.via: where the question is sent")
        );
        assert!(
            approve("{ tools: [refund], via: { app: pager, credential: c } }").contains("approve.via.app")
        );
        assert!(
            approve("{ tools: [refund], via: { app: telegram, credential: bot } }")
                .contains("approve.via.to")
        );
        assert!(
            approve("{ tools: [refund], colour: red }").contains("approve.colour: not a setting of approve")
        );
        assert!(approve("{ tools: [] }").contains("approve.tools: the tools whose calls"));
        assert!(approve("{ tools: [nope] }").contains("approve.tools[0]: \"nope\" is not one of its tools"));
        let retry = wrong(&format!(
            "{BASE}      tools:\n        - {{ name: a, description: x, retry: {{ attempts: 0 }}, http: {{ url: 'https://x' }} }}\n"
        ));
        assert!(retry.contains(".retry.attempts: 1 to 10"), "{retry}");
    }
}
