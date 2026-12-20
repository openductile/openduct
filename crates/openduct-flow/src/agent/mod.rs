// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `agent` step: a model that, each run, chooses tools to reach a goal over several turns.
//!
//! Each turn the model is sent the conversation so far - its instructions, what its memory kept, the run's input,
//! then every call it made and what came back - with the tools it may use, each a name, a description and a JSON
//! schema of the arguments it fills. It answers with text (it is done) or with tool calls, which run - each checked
//! against its schema first - and whose results go back to it for the next turn. The request is the `ai` step's
//! own, so any model the `ai` step reaches is reached here, in either API shape ([`wire`]).
//!
//! **Tools** are the [`Tool`] trait: a [`ToolSpec`] (what the model is told) and a call. Steps of the workflow's own
//! kinds - an HTTP request, a script, another workflow, an app's action, another agent - are tools
//! ([`ToolKind::Step`], run by the run itself so a preview shows a write and the private-network rule holds).
//! Another kind of tool (an MCP server's tools, say) is one more [`ToolKind`] whose tools implement [`Tool`].
//!
//! **Limits**, each with a default and a most: turns, tool calls, the step's time, the tokens of one answer and of
//! the whole step. `allow` names the tools that may run; the others are not offered.
//!
//! **Memory**, off unless asked: the conversation kept under a key the step names (a chat's id, a customer's), the
//! last turns of it given back next time, forgotten when a condition holds or after a while ([`LogMemory`]).
//!
//! **The record**: the step's result holds every turn (its time and tokens) and every tool call (the tool, its
//! arguments, its result cut short, its time, its error) beside the answer - as a run's history shows other steps.
//! An agent that fails keeps the same, up to where it failed, beside its error ([`partial`]).
//!
//! **A person's yes first**: a call of a tool `approve` names waits for one - in a workflow's own run, the run stops
//! to wait, for days if need be, and goes on from where the agent stood ([`park`]); elsewhere, it is asked in the
//! studio ([`crate::approval`]).

use std::time::{Duration, Instant};

use openduct_expr::{Compiled, Env, Value};
use serde_json::{Map, Value as Json, json};

use crate::model::Step;
use crate::run::Effects;
use crate::template::Template;

pub mod a2a; // another agent as a tool, over A2A
mod calls;
pub mod draft; // a run of an agent made into a workflow of fixed steps
pub mod exchange; // the whole exchange kept with the record, where run data is kept
pub mod kits; // the think tool, an MCP server's tools // a turn's tool calls: checked, approved, made
use calls::{Gate, Toolbox, make_calls};
mod meaning; // memory by meaning: each turn kept with its message's vector
pub use meaning::ByMeaning;
mod memory;
pub mod memory_step; // the memory step: a conversation read, added to or cleared on purpose
mod mongo_memory; // memory kept in a MongoDB collection
pub mod outside; // a tool's result read as data from outside: wrapped, read for instructions, checked
pub mod park; // an agent that waits for a person's yes: its run stops, and goes on from where it stood
pub(crate) mod partial; // what a failed agent did before it failed
pub mod recorded; // an agent run on recorded turns: no model asked
mod schema;
pub(crate) mod stores; // vector stores: memory kept in PostgreSQL, Redis or a data table
pub mod table_tool; // a data table the model reads and writes itself
mod turn; // a turn's request: files, streaming, fallback models
pub(crate) mod wire;

pub(crate) use memory::not_kept;
pub use memory::{LogMemory, MAX_CONVERSATIONS, MEMORY_TOPIC};
pub(crate) use schema::check as check_schema;
pub use stores::{MemoryStore, TABLE_COLUMNS}; // vector stores

/// The most tools an agent has.
pub const MAX_TOOLS: usize = 32;
/// How deep agents use other agents as tools.
pub const MAX_AGENT_DEPTH: usize = 3;
/// The largest arguments a model may give one call, in bytes.
const MAX_ARGUMENTS: usize = 64 * 1024;
/// How much of a tool's result the model reads, in characters.
const SHOWN_TO_MODEL: usize = 16 * 1024;
/// How much of a tool's result, or a turn's text, the run's record keeps, in characters.
const SHOWN_IN_RECORD: usize = 2_000;
/// The most characters of one message a memory keeps.
const REMEMBERED: usize = 8_000;
/// The largest input, in bytes.
const MAX_INPUT: usize = 256 * 1024;
/// The most tool calls one turn makes: those past it are let go, and the turn's record says how many.
const MAX_CALLS_A_TURN: usize = 32;
/// One answer's tokens when the model may think first and the step does not say: its thinking and its answer
/// together, which a `messages` service counts against the one limit.
pub const THINKING_MAX_TOKENS: u64 = 16_000;

/// A future a tool's call or a memory gives.
pub type Pending<'a> = std::pin::Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// An agent step, as read.
#[derive(Debug, Clone)]
pub struct Agent {
    /// The credential of the model's API (an `ai` one).
    pub credential: String,
    /// The model; none: the credential's.
    pub model: Option<Template>,
    /// How the agent behaves: its system message.
    pub instructions: Option<Template>,
    /// The goal of this run: the user's message.
    pub input: Template,
    pub tools: Vec<ToolDef>,
    /// The only tools that may run; none: every tool.
    pub allow: Option<Vec<String>>,
    /// The tools each of whose calls waits for a person's yes before it runs ([`park`]).
    pub approve: Vec<String>,
    /// How a run waits for that yes, where it can stop to wait; none: for 7 days, on a page naming the tool.
    pub approve_wait: Option<park::ApproveWait>,
    pub memory: Option<MemoryDef>,
    pub output: Output,
    pub limits: Limits,
    /// Limits given as formulas, worked out when the step runs - a run's own budget - and checked as fixed ones are;
    /// each takes the place of its fixed one.
    pub limits_from: Vec<(Limit, Template)>,
    pub temperature: Option<f64>,
    /// Whether the model may think before it answers, as an `ai` step's `thinking` says: none (the default) asks it
    /// not to; `true` leaves it to its service; another word names the way its service takes (`adaptive`).
    pub thinking: Option<String>,
    /// The run's files given to the model with the run's input (a file, or a list of them).
    pub files: Option<crate::model::Tree>,
    /// The models asked, in order, when the one before fails for its own reasons.
    pub fallback: Vec<crate::ai_fallback::Fallback>,
    /// Its input checked before the model reads it, and its answer before it is given.
    pub guard: Option<Box<crate::guard::GuardDef>>,
    /// What checks each tool's result before the model reads it (`guard.tool_results`): masked, or withheld when it
    /// is refused ([`outside`]).
    pub guard_tool_results: Option<Box<crate::guard::GuardDef>>,
    /// Whether each turn's request marks its start for the model's service to keep in its cache (`cache: auto`): only
    /// a `messages` service takes the marks; another keeps what it keeps on its own, and is sent the same.
    pub cache: bool,
    /// The most its model calls may cost in one run, in the price list's currency (`max_cost`): checked before each
    /// turn ([`crate::budget`]).
    pub max_cost: Option<crate::budget::Decimal>,
    /// The model's turns a test run plays in place of asking a model (`sample`): the loop, the tools and the limits
    /// run as they do for real ([`recorded`]).
    pub sample: Option<Vec<recorded::Turn>>,
    /// Whether it makes its whole plan first - every call, in order - whose calls are then made without it (`plan`).
    pub plan: Option<PlanDef>,
}

/// An agent that plans first: in one answer it calls every tool its plan needs, in the order they are to run; the
/// calls are made in that order without the model, the ones after a call that fails are not made, and the model then
/// answers from what they gave, with no more calls - or, after a failure, makes a new plan for what is left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanDef {
    /// The most calls one plan holds.
    pub max_steps: usize,
    /// How many new plans a failure may make; past them, a failure fails the step.
    pub replans: usize,
}

/// A limit an agent may be given as a formula.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Turns,
    ToolCalls,
    TotalTokens,
}

impl Limit {
    pub const ALL: [Self; 3] = [Self::Turns, Self::ToolCalls, Self::TotalTokens];

    pub fn name(self) -> &'static str {
        match self {
            Self::Turns => "max_turns",
            Self::ToolCalls => "max_tool_calls",
            Self::TotalTokens => "max_total_tokens",
        }
    }

    /// The whole numbers it may be.
    pub fn range(self) -> (u64, u64) {
        match self {
            Self::Turns => (1, 50),
            Self::ToolCalls => (0, 100),
            Self::TotalTokens => (1, 10_000_000),
        }
    }
}

/// The agent with its formula limits worked out for this run.
fn with_limits(agent: &Agent, env: &Env<'_>) -> Result<Agent, String> {
    let mut resolved = agent.clone();
    resolved.limits_from.clear();
    for (limit, formula) in &agent.limits_from {
        let (low, high) = limit.range();
        let shown = formula
            .render(env)
            .map_err(|e| format!("{}: {e}", limit.name()))?;
        let n = shown
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|n| n.fract() == 0.0 && *n >= low as f64 && *n <= high as f64)
            .ok_or_else(|| {
                format!(
                    "{}: {shown:?} in this run - a whole number, {low} to {high}",
                    limit.name()
                )
            })? as u64;
        match limit {
            Limit::Turns => resolved.limits.max_turns = u32::try_from(n).unwrap_or(u32::MAX),
            Limit::ToolCalls => resolved.limits.max_tool_calls = u32::try_from(n).unwrap_or(u32::MAX),
            Limit::TotalTokens => resolved.limits.max_total_tokens = n,
        }
    }
    Ok(resolved)
}

/// One tool of an agent: what the model is told about it, and what it does.
#[derive(Debug, Clone)]
pub struct ToolDef {
    pub spec: ToolSpec,
    pub does: ToolKind,
    /// The conversation is handed to it (`handoff: true`, an agent's or an A2A agent's tool): its answer is the
    /// step's, and the agent asks its model no more.
    pub handoff: bool,
}

/// What the model is told about a tool: its name, what it does, and the JSON schema of the arguments it fills.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub parameters: Json,
}

/// What a tool does.
#[derive(Debug, Clone)]
pub enum ToolKind {
    /// A step of the workflow's own kinds, run with the model's arguments as `args`. For an app's action, the inputs
    /// in `fills` are the model's arguments of the same names, as they are.
    Step { step: Box<Step>, fills: Vec<String> },
    /// A browser the model reads and acts in, one session for the step's turns (see [`crate::browser::tool`]).
    Browse(Box<crate::browser::tool::BrowseDef>), // browser
    /// A notepad for the model, which changes and fetches nothing ([`kits`]).
    Think,
    /// Every tool of an MCP server (or those named), listed when the run starts ([`kits`]).
    McpServer(Box<kits::McpServerDef>),
    /// Devices on Device Connect: a tool listing them, and one calling their functions ([`kits::devices`]).
    Devices(Box<kits::devices::DevicesDef>),
    /// Another agent, reached over A2A ([`a2a`]).
    A2a(Box<a2a::A2aDef>),
    /// A data table, each action the model may use a tool of its own, made from its columns when the run starts.
    Table(Box<table_tool::TableToolDef>),
}

/// A tool as an agent's turns call it: the interface every kind of tool implements.
///
/// To add a kind of tool (an MCP server's tools, say): a [`ToolKind`] variant, read where an agent's tools are read
/// (`model/agent.rs`); one arm where a run makes its agent's tools (`run/agent.rs`), making one `Tool` for each tool
/// it has - which may be several, found when the run starts. A call's result and its failure both go back to the
/// model; the arguments are checked against [`ToolSpec::parameters`] before `call`, and the call is cut off when the
/// agent's time runs out.
pub trait Tool: Send + Sync {
    /// What the model is told about it.
    fn spec(&self) -> &ToolSpec;
    /// Runs it with the arguments the model gave (a record, checked against the tool's schema already): its
    /// result, which the model reads as JSON, or why it failed, which the model reads too.
    fn call<'a>(&'a self, args: Value) -> Pending<'a>;
    /// The kind of step it runs, as a person asked to approve a call reads it (`http`, an app's name, `mcp`).
    fn kind(&self) -> &str {
        "tool"
    }
    /// Where a call acts, as a person asked to approve it reads it: `the web`, an app's name, an MCP server.
    fn place(&self) -> String {
        "this workflow".to_owned()
    }
    /// Whether the conversation is handed to it: its answer is the step's.
    fn hands_off(&self) -> bool {
        false
    }
    /// Runs it as the conversation is handed to it: `handed` holds the person's message and the turns remembered
    /// before it (`{message, conversation}`), for an agent of this workflow to go on with.
    fn call_handed<'a>(&'a self, args: Value, handed: &Json) -> Pending<'a> {
        let _ = handed;
        self.call(args)
    }
    /// Whether the same call, with the same arguments, made twice in one turn means two things - a browser's
    /// scroll or key press. Otherwise the second is not made ([`calls`]): a model that asks for one action twice in
    /// one turn asks for it once (2026-12-08: two identical recommendations made by one turn, both run).
    fn repeats(&self) -> bool {
        false
    }
}

/// An agent's memory: the conversation kept under a key, between runs.
#[derive(Debug, Clone)]
pub struct MemoryDef {
    /// Whose conversation: a chat's id, a customer's.
    pub key: Template,
    /// How many of its last turns (a message and its answer) are given back.
    pub window: usize,
    /// When this is true, what was kept is forgotten and the run starts afresh.
    pub clear: Option<Compiled>,
    /// How long a conversation is kept after its last turn.
    pub forget_after: Duration,
    /// Where it is kept: the broker unless the step names another store.
    pub store: MemoryStore,
    /// Kept masked, as the model was shown it (unless the installation sends its model calls unmasked); false: kept
    /// as said.
    pub masked: bool,
    /// Older turns found by meaning, beside the last `window`: their messages' vectors kept with them.
    pub by_meaning: Option<ByMeaning>,
}

impl MemoryDef {
    /// How many turns are kept: the window, or - looked through by meaning - more, to look through.
    pub fn kept_turns(&self) -> usize {
        self.by_meaning.as_ref().map_or(self.window, |b| b.keep)
    }
}

/// What an agent answers with.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    Text,
    /// One JSON value; matching the schema, when one is given.
    Json(Option<Json>),
}

/// How far an agent goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_turns: u32,
    pub max_tool_calls: u32,
    /// The step's time, every turn and call in it.
    pub timeout: Duration,
    /// The tokens of one answer.
    pub max_tokens: u64,
    /// The tokens of the whole step: every turn's, asked and answered.
    pub max_total_tokens: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_turns: 10,
            max_tool_calls: 20,
            timeout: Duration::from_secs(300),
            max_tokens: 1024,
            max_total_tokens: 200_000,
        }
    }
}

/// Text cut to `most` characters, saying so.
fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_owned();
    }
    let kept: String = text.chars().take(most).collect();
    format!(
        "{kept}... (cut short: {} characters in all)",
        text.chars().count()
    )
}

fn as_json(value: &Value) -> Json {
    serde_json::from_str(&value.to_json()).unwrap_or(Json::Null)
}

/// A result as the record keeps it: whole when small, else its JSON cut short.
fn shown(result: &Json) -> Json {
    let text = result.to_string();
    if text.chars().count() <= SHOWN_IN_RECORD {
        result.clone()
    } else {
        Json::String(cut(&text, SHOWN_IN_RECORD))
    }
}

/// A tool's result as the model reads it: text as it is, anything else as JSON.
fn for_model(result: &Json) -> String {
    let text = result.as_str().map_or_else(|| result.to_string(), str::to_owned);
    cut(&text, SHOWN_TO_MODEL)
}

/// A refusal, with its likely cause when the instructions name the agent's notepad. A service that keeps a model's
/// own reasoning to itself refused the first request of every run whose instructions told the model to work on it
/// ("go through the clauses one by one on the notepad"); offered and not mentioned, it was not (2026-12-08).
fn refusal_explained(e: String, conversation: &[Json], agent: &Agent) -> String {
    if !e.ends_with("(it stopped: content_filter)") {
        return e;
    }
    let Some(instructions) = conversation
        .first()
        .filter(|m| m.get("role").and_then(Json::as_str) == Some("system"))
        .and_then(|m| m.get("content"))
        .and_then(Json::as_str)
    else {
        return e;
    };
    let words: Vec<String> = instructions
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map(str::to_lowercase)
        .collect();
    let named = agent
        .tools
        .iter()
        .filter(|t| matches!(t.does, ToolKind::Think))
        .map(|t| t.spec.name.as_str())
        .find(|name| words.iter().any(|w| *w == name.to_lowercase()));
    match named {
        Some(name) => format!(
            "{e}: the model's service refused the request. The instructions mention the agent's {name}, and a service \
             that keeps a model's own reasoning to itself refuses instructions that tell it how to use such a tool - \
             offer the {name} without mentioning it in the instructions"
        ),
        None => e,
    }
}

/// What the run's record keeps of the agent's work.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Kept {
    turns: Vec<Json>,
    calls: Vec<Json>,
    transcript: Vec<Json>,
    prompt_tokens: u64,
    completion_tokens: u64,
    calls_made: u32,
    /// Of the tokens in, what the model's service read from its cache and what it wrote to it.
    #[serde(default)]
    cache_read_tokens: u64,
    #[serde(default)]
    cache_write_tokens: u64,
    /// What its model calls cost, by the price list, when its run is held to a cap ([`crate::budget`]).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    cost: String,
}

impl Kept {
    /// What its model calls cost so far.
    fn spent(&self) -> crate::budget::Decimal {
        self.cost.parse().unwrap_or_default()
    }

    /// The record of the agent's work so far: what its step's result holds whether it ended well or failed.
    fn record(&self, started: Instant, asker: &turn::Asker<'_>) -> Json {
        let total = self.prompt_tokens + self.completion_tokens;
        let credential = &asker.model().credential;
        let mut record = json!({
            "usage": crate::ai::with_cache(
                json!({ "prompt_tokens": self.prompt_tokens, "completion_tokens": self.completion_tokens, "total_tokens": total }),
                (self.cache_read_tokens, self.cache_write_tokens),
            ),
            "turns": self.turns,
            "calls": self.calls,
            "transcript": self.transcript,
            "metrics": {
                "latency_ms": millis(started.elapsed()),
                "turns": self.turns.len(),
                "tool_calls": self.calls_made,
                "api": if wire::messages_api(credential) { "messages" } else { "chat_completions" },
            },
        });
        // The settings its model refused, left out or said its way: as an AI step's record says them.
        if let (false, Some(metrics)) = (asker.ignored.is_empty(), record.get_mut("metrics")) {
            crate::apps::put(metrics, "ignored_settings", json!(asker.ignored));
        }
        record
    }
}

/// How an agent's turns ended: a test run's stand-in, or its answer (and the value a check of it gave).
enum Ended {
    Test(Value),
    Answer(String, Option<Json>),
    /// A call waits for a person: where the agent stood.
    Parked(Box<park::Parked>),
}

// agent hooks
/// What a caller of the loop may add to it: a word after each turn and each tool call (the record's own entry), and a
/// check of a final answer - its value, or what is wrong with it, said to the model, which answers again in the next
/// turn (counted as every turn is) until it passes or the turns run out.
#[derive(Default)]
pub(crate) struct Hooks<'h> {
    pub progress: Option<&'h (dyn Fn(&Json) + Send + Sync)>,
    pub answer: Option<&'h AnswerCheck<'h>>,
    /// The run's files, given to the model with the run's input.
    pub files: &'h [crate::ai_media::Given],
    /// The chat reply each turn is streamed to, as the model writes it.
    pub stream: Option<&'h str>,
    /// The input as worked out already (by the agent's guard): in the place of its own.
    pub input: Option<&'h str>,
    /// What the agent's guard found of its input, as its record says it: kept with where the agent stands when its
    /// run waits, so the input is not checked again when the run goes on.
    pub guard: Option<&'h Json>,
    /// The turns before the input, for an agent the conversation is handed to: in the place of its memory's.
    pub history: Option<&'h [Json]>,
}

/// A check of a final answer: its value, or what is wrong with it.
pub(crate) type AnswerCheck<'a> = dyn Fn(&str) -> Result<Json, String> + Send + Sync + 'a;

/// How an agent's turns ended: its answer, or - a call that waits for a person - where they stood ([`park`]).
pub(crate) enum Turned {
    Answer(Value),
    Parked(Box<park::Parked>),
}

/// Runs an agent: its turns, its tools' calls, its memory, with the caller's [`Hooks`]. `scope` names its memory apart
/// from every other step's (`<workflow>/<step>`). The calls of the tools `approve` names are asked as `approvals` says:
/// in the studio, or in a run that stops to wait for each and goes on - from where the agent stood - with the person's
/// answer.
pub(crate) async fn converse(
    effects: &dyn Effects,
    agent: &Agent,
    env: &Env<'_>,
    tools: &[&dyn Tool],
    scope: &str,
    hooks: &Hooks<'_>,
    approvals: park::Approvals,
) -> Result<Turned, String> {
    let (gate, resumed) = match approvals {
        park::Approvals::Ask => (Gate::Ask, None),
        park::Approvals::Park(resumed) => (Gate::Park, resumed),
    };
    let resolved;
    let agent = if agent.limits_from.is_empty() {
        agent
    } else {
        resolved = with_limits(agent, env)?;
        &resolved
    };
    // Going on from a wait: the time the agent had run counts, the wait does not.
    let ran = resumed
        .as_ref()
        .map_or(Duration::ZERO, |r| Duration::from_millis(r.held.ms));
    let started = Instant::now().checked_sub(ran).unwrap_or_else(Instant::now);
    // Moved on by the time a person takes to approve a call: theirs is not the agent's time.
    let mut deadline = started + agent.limits.timeout;
    let model = match &agent.model {
        Some(m) => m.render(env).map_err(|e| format!("model: {e}"))?,
        None => String::new(),
    };
    let mut asker = turn::Asker::new(
        models(effects, agent, &model)?,
        agent.temperature,
        agent.limits.max_tokens,
        matches!(agent.output, Output::Json(_)),
    )
    .thinking(agent.thinking.clone())
    .cache(agent.cache);
    asker.given = hooks.files;
    asker.stream = hooks.stream;
    // An agent held to a most it may cost: its model has a price, or it is not asked. A test run asks no model.
    let max_cost = agent.max_cost.filter(|_| !effects.samples());
    // The model asked: the step's, or else its credential's.
    let asked_model = {
        let m = asker.model();
        if m.model.trim().is_empty() {
            m.credential.fields.get("model").cloned().unwrap_or_default()
        } else {
            m.model.clone()
        }
    };
    if max_cost.is_some() {
        crate::budget::price_needed(&asked_model)?;
    }
    let input = match (&resumed, hooks.input) {
        (Some(r), _) => r.held.input.clone(),
        (None, Some(given)) => given.to_owned(),
        (None, None) => agent.input.render(env).map_err(|e| format!("input: {e}"))?,
    };
    if input.trim().is_empty() {
        return Err("input: the agent's goal is empty in this run".to_owned());
    }
    if input.len() > MAX_INPUT {
        return Err(format!("input: at most {} KiB", MAX_INPUT / 1024));
    }
    let mut system = match &agent.instructions {
        Some(t) => t.render(env).map_err(|e| format!("instructions: {e}"))?,
        None => String::new(),
    };
    let allowed = |name: &str| agent.allow.as_ref().is_none_or(|a| a.iter().any(|n| n == name));
    // An agent with tools is told, in one fixed line, that what a tool gives back is data.
    let has_tools = tools.iter().any(|t| allowed(&t.spec().name));
    if let Output::Json(schema) = &agent.output {
        let asked = match schema {
            Some(s) => format!(
                "When you have the answer, give it as one JSON value and nothing else, matching this JSON schema: {s}"
            ),
            None => "When you have the answer, give it as one JSON value and nothing else.".to_owned(),
        };
        system = if system.trim().is_empty() {
            asked
        } else {
            format!("{system}\n\n{asked}")
        };
    }
    if has_tools {
        system = if system.trim().is_empty() {
            outside::RULE.to_owned()
        } else {
            format!("{system}\n\n{}", outside::RULE)
        };
        if let Some(plan) = agent.plan {
            system = format!("{system}\n\n{}", plan_rule(plan));
        }
    }
    let memory = memory::recall(effects, agent, env, scope, &input).await?;
    let (mut turn, mut last, mut pending) = (0, None, None);
    let (mut conversation, mut kept, said_from) = match resumed {
        // Going on from a wait: the calls its turn had not made yet are made first, the one that waited answered.
        Some(resumed) => {
            let stood = resumed.held.stood()?;
            // What its calls cost before the wait is the run's again; the day's spend holds it already.
            crate::budget::earlier(stood.kept.spent());
            (turn, last) = (stood.turn, stood.last);
            pending = Some((stood.calls, Some(resumed.decision)));
            (stood.conversation, stood.kept, stood.said_from)
        }
        None => opening(
            &system,
            hooks.history.unwrap_or(&memory.history),
            &input,
            hooks.files,
        ),
    };
    // A tool `approve` names that the agent does not have would run unasked: the step stops instead.
    if let Some(name) = agent
        .approve
        .iter()
        .find(|n| !tools.iter().any(|t| &t.spec().name == *n))
    {
        return Err(format!("approve: {name:?} is not one of its tools"));
    }
    let offered: Vec<&dyn Tool> = tools
        .iter()
        .copied()
        .filter(|t| allowed(&t.spec().name))
        .collect();
    let specs: Vec<ToolSpec> = offered.iter().map(|t| t.spec().clone()).collect();
    // Recorded turns, in place of asking a model: a kept case's for this step, or - in a test run - the step's own.
    let step_name = scope.rsplit('/').next().unwrap_or(scope);
    let recorded: Option<std::sync::Arc<Vec<recorded::Turn>>> =
        effects.recorded_turns(step_name).or_else(|| {
            agent
                .sample
                .as_ref()
                .filter(|_| effects.samples())
                .map(|turns| std::sync::Arc::new(turns.clone()))
        });
    let mut repairing = false;
    // plan, then run it: whether the plan's calls have been made, and the model is to answer from what they gave.
    let planning = agent.plan.filter(|_| has_tools);
    let mut answer_after_plan = false;
    // A tool's calls are of the workflow the scope names (`<workflow>/<step>`).
    // What a tool the conversation is handed to goes on with: the message, and the turns remembered before it.
    let handed = json!({ "message": input, "conversation": hooks.history.unwrap_or(&memory.history) });
    let toolbox = Toolbox {
        effects,
        offered: &offered,
        agent,
        workflow: scope.rsplit_once('/').map_or(scope, |(w, _)| w),
        gate,
        progress: hooks.progress,
        handed: &handed,
        handed_to: std::sync::Mutex::new(None),
        planning: planning.is_some(),
        plan_failed: std::sync::Mutex::new(None),
    };
    let mut handed_to = None;
    let ended: Result<Ended, String> = async {
      loop {
        // The calls of the last turn - or, going on from a wait, those it had not made yet - before the next turn.
        if let Some((calls, decided)) = pending.take() {
            if let Some((left, asked)) =
                make_calls(&toolbox, calls, decided, &mut conversation, &mut kept, turn, &mut deadline).await
            {
                let stood = park::Stood {
                    conversation: std::mem::take(&mut conversation),
                    kept: std::mem::take(&mut kept),
                    said_from,
                    turn,
                    calls: left,
                    last: last.take(),
                };
                let held = park::Held::of(
                    stood,
                    &input,
                    millis(started.elapsed()),
                    effects.model_calls_masked(),
                    hooks.guard.cloned(),
                )?;
                return Ok(Ended::Parked(Box::new(park::Parked { held, asked })));
            }
            // A plan's calls stop at the first that fails.
            if let Some(plan) = planning {
                match toolbox.plan_failed() {
                    // Its calls made: the model answers from what they gave.
                    None => answer_after_plan = true,
                    Some(which) => replan(
                        plan,
                        &format!("{which} failed, so the calls after it were not made."),
                        &format!("{which} failed"),
                        &mut conversation,
                        &mut kept,
                    )?,
                }
            }
        }
        // Handed on: the answer of the tool it was handed to is the step's, and no model is asked again.
        if let Some((name, answer)) = toolbox.handed_to() {
            handed_to = Some(name.clone());
            kept.transcript.push(json!({ "role": "assistant", "content": cut(&answer, SHOWN_IN_RECORD) }));
            return match &agent.output {
                Output::Text => Ok(Ended::Answer(answer, None)),
                Output::Json(schema) => json_answer(&answer, schema.as_ref())
                    .map(|v| Ended::Answer(answer.clone(), Some(v)))
                    .map_err(|problem| format!("{name}, handed the conversation, did not answer the JSON asked for: {problem}")),
            };
        }
        turn += 1;
        if turn > agent.limits.max_turns && !repairing {
            return Err(format!(
                "the agent did not finish in {} turns (max_turns)",
                agent.limits.max_turns
            ));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!(
                "the agent took longer than its {}s (timeout)",
                agent.limits.timeout.as_secs()
            ));
        }
        let used = kept.prompt_tokens + kept.completion_tokens;
        if used >= agent.limits.max_total_tokens {
            return Err(format!(
                "the agent used {used} tokens, its most is {} (max_total_tokens)",
                agent.limits.max_total_tokens
            ));
        }
        if let Some(most) = max_cost
            && kept.spent() >= most
        {
            return Err(format!(
                "the agent's model calls came to {}, its most is {} (max_cost)",
                crate::budget::shown(kept.spent()),
                crate::budget::shown_cap(most)
            ));
        }
        let answer_now = repairing || answer_after_plan || kept.calls_made >= agent.limits.max_tool_calls;
        let asked = Instant::now();
        let mut reply = match &recorded {
            // No model is asked: the turn is the recording's, and the recording running out is said.
            Some(turns) => recorded::turn(turns, step_name, turn)?,
            None => {
                let answer = asker
                    .ask(effects, &conversation, &specs, answer_now, left)
                    .await?;
                // A test run sends nothing: it shows the first request, and answers as a real run would, saying so.
                if answer.get("test").is_some() {
                    return Ok(Ended::Test(stand_in(answer, agent, &specs)));
                }
                let reply = wire::reply(&asker.model().credential, &answer)
                    .map_err(|e| refusal_explained(e, &conversation, agent))?;
                crate::meters::ai_call(reply.prompt_tokens, reply.completion_tokens);
                reply
            }
        };
        let ms = millis(asked.elapsed());
        kept.prompt_tokens += reply.prompt_tokens.unwrap_or(0);
        kept.completion_tokens += reply.completion_tokens.unwrap_or(0);
        kept.cache_read_tokens += reply.cache_read;
        kept.cache_write_tokens += reply.cache_write;
        // What the turn cost, when its run is held to a cap: by the model that answered, or else the one asked.
        let turn_used = crate::prices::Used {
            model: None,
            tokens_in: reply.prompt_tokens.unwrap_or(0),
            tokens_out: reply.completion_tokens.unwrap_or(0),
            cache_read: reply.cache_read,
            cache_write: reply.cache_write,
        };
        let answered = reply.model.clone().unwrap_or_else(|| asked_model.clone());
        if let Some(priced) = crate::budget::priced(&answered, &turn_used) {
            let amount = priced
                .or_else(|| crate::budget::priced(&asked_model, &turn_used).flatten())
                .unwrap_or_default();
            kept.cost = (kept.spent() + amount).normalize().to_string();
        }
        // Its plan's calls made, the model answers: a call it makes anyway is not made.
        if answer_after_plan {
            reply.calls.clear();
        }
        let let_go = reply.calls.len().saturating_sub(MAX_CALLS_A_TURN);
        reply.calls.truncate(MAX_CALLS_A_TURN);
        let names: Vec<&str> = reply.calls.iter().map(|c| c.name.as_str()).collect();
        let mut this_turn = json!({
            "turn": turn, "ms": ms,
            "prompt_tokens": reply.prompt_tokens, "completion_tokens": reply.completion_tokens,
            "said": cut(&reply.text, SHOWN_IN_RECORD), "tool_calls": names, "finish_reason": reply.finish,
        });
        if let_go > 0 {
            crate::apps::put(&mut this_turn, "calls_let_go", json!(let_go));
        }
        if reply.cache_read > 0 {
            crate::apps::put(&mut this_turn, "cache_read_tokens", json!(reply.cache_read));
        }
        if reply.cache_write > 0 {
            crate::apps::put(&mut this_turn, "cache_write_tokens", json!(reply.cache_write));
        }
        // A plan: the calls of a turn that makes one, in the order they are made.
        let plan_too_long = match planning {
            Some(plan) if !reply.calls.is_empty() => {
                crate::apps::put(&mut this_turn, "plan", json!(names));
                reply.calls.len() > plan.max_steps
            }
            _ => false,
        };
        if let Some(progress) = hooks.progress {
            progress(&this_turn); // agent hooks
        }
        kept.turns.push(this_turn);
        if !reply.text.is_empty() {
            kept.transcript
                .push(json!({ "role": "assistant", "content": cut(&reply.text, SHOWN_IN_RECORD) }));
        }
        // agent hooks: a final answer the caller checks, put right turn by turn.
        if let Some(check) = hooks.answer
            && reply.calls.is_empty()
        {
            match check(&reply.text) {
                Ok(value) => return Ok(Ended::Answer(reply.text.clone(), Some(value))),
                Err(problem) => {
                    conversation.push(wire::assistant(&reply));
                    kept.transcript
                        .push(json!({ "role": "user", "content": cut(&problem, SHOWN_IN_RECORD) }));
                    conversation.push(json!({ "role": "user", "content": problem }));
                    last = Some(reply);
                    continue;
                }
            }
        }
        if reply.calls.is_empty() || repairing {
            match &agent.output {
                Output::Text => return Ok(Ended::Answer(reply.text.clone(), None)),
                Output::Json(schema) => match json_answer(&reply.text, schema.as_ref()) {
                    Ok(v) => return Ok(Ended::Answer(reply.text.clone(), Some(v))),
                    Err(problem) if !repairing => {
                        // One more turn, to put it right.
                        repairing = true;
                        conversation.push(wire::assistant(&wire::Reply {
                            calls: Vec::new(),
                            ..reply.clone()
                        }));
                        let again = format!(
                            "That answer is not what was asked: {problem}. Answer again with one JSON value and \
                             nothing else{}.",
                            if schema.is_some() {
                                ", matching the JSON schema given"
                            } else {
                                ""
                            }
                        );
                        kept.transcript.push(json!({ "role": "user", "content": again }));
                        conversation.push(json!({ "role": "user", "content": again }));
                        last = Some(reply);
                        continue;
                    }
                    Err(problem) => {
                        return Err(format!("the agent's answer is not the JSON asked for: {problem}"));
                    }
                },
            }
        }
        conversation.push(wire::assistant(&reply));
        // A plan of more calls than it may hold: none is made, and the model may make a shorter one.
        if let (true, Some(plan)) = (plan_too_long, planning) {
            for call in &reply.calls {
                conversation.push(json!({
                    "role": "tool", "tool_call_id": call.id,
                    "content": format!(
                        "not made: the plan holds {} calls, and a plan holds at most {}",
                        reply.calls.len(),
                        plan.max_steps
                    ),
                }));
            }
            let (made, most) = (reply.calls.len(), plan.max_steps);
            replan(
                plan,
                &format!("The plan holds {made} calls, and a plan holds at most {most}, so none was made."),
                &format!("its plan held {made} calls, more than plan.max_steps ({most})"),
                &mut conversation,
                &mut kept,
            )?;
            last = Some(reply);
            continue;
        }
        pending = Some((std::mem::take(&mut reply.calls), None));
        last = Some(reply);
      }
    }
    .await;
    let (text, parsed) = match ended {
        Ok(Ended::Test(shown)) => return Ok(Turned::Answer(shown)),
        Ok(Ended::Parked(parked)) => {
            partial::keep(None);
            return Ok(Turned::Parked(parked));
        }
        Ok(Ended::Answer(text, parsed)) => (text, parsed),
        // What it did before it failed is kept for its step's record.
        Err(error) => {
            partial::keep(Some(kept.record(started, &asker)));
            return Err(error);
        }
    };
    partial::keep(None);
    let finish = last.as_ref().map_or("stop", |r| r.finish.as_str()).to_owned();
    let model_used = last
        .as_ref()
        .and_then(|r| r.model.clone())
        .unwrap_or_else(|| asker.model().model.clone());
    let said = conversation.get(said_from..).unwrap_or_default();
    let remembered = memory.keep(effects, agent, &input, said, &text).await;
    let mut result = kept.record(started, &asker);
    crate::apps::put(&mut result, "text", json!(text));
    crate::apps::put(&mut result, "finish_reason", json!(finish));
    crate::apps::put(&mut result, "model", json!(model_used));
    if !asker.fell_back.is_empty() {
        crate::apps::put(&mut result, "fallback", Json::Array(asker.fell_back));
    }
    if let Some(parsed) = parsed {
        crate::apps::put(&mut result, "json", parsed);
    }
    if let Some(remembered) = remembered {
        crate::apps::put(&mut result, "memory", remembered);
    }
    if let Some(name) = handed_to {
        crate::apps::put(&mut result, "handed_to", json!(name));
    }
    if recorded.is_some() {
        crate::apps::put(&mut result, "test", json!(recorded::SAID));
    }
    // The whole exchange, where the installation keeps its runs' values: masked as the requests were.
    if crate::keep_values::keeps() {
        let masked = effects.model_calls_masked();
        // With the answer the loop ended on, which no later request carried.
        conversation.push(json!({ "role": "assistant", "content": text }));
        crate::apps::put(&mut result, "exchange", exchange::kept(&conversation, masked));
    }
    Ok(Turned::Answer(Value::from_json(&result)))
}

/// What a planning agent is told, after the instructions: how its plan is made and carried out.
fn plan_rule(plan: PlanDef) -> String {
    format!(
        "You work by plan. In your first answer, make the whole plan: call every tool it needs, in the order they are \
         to run, all in that one answer, with the arguments each needs - at most {} calls. They are then made in that \
         order without you; if one fails, the ones after it are not made, you are told, and you may make a new plan \
         for what is left ({} times at most). Once they are made, you are given what each gave, and you answer from \
         it, with no more calls. If the request needs no tool, answer it at once.",
        plan.max_steps, plan.replans
    )
}

/// After a plan went wrong (`said` to the model, `error` in the step's): a new plan asked for, if the agent may
/// make one more; else the step fails.
fn replan(
    plan: PlanDef,
    said: &str,
    error: &str,
    conversation: &mut Vec<Json>,
    kept: &mut Kept,
) -> Result<(), String> {
    let made = kept.turns.iter().filter(|t| t.get("plan").is_some()).count();
    if made > plan.replans {
        return Err(format!(
            "{error}, and the agent may make no new plan: it made {made} (plan.replans: {})",
            plan.replans
        ));
    }
    let again = format!(
        "{said} Make a new plan for what is left - call every tool it needs, in order, all in one answer - or answer \
         now if nothing is left to do."
    );
    kept.transcript
        .push(json!({ "role": "user", "content": cut(&again, SHOWN_IN_RECORD) }));
    conversation.push(json!({ "role": "user", "content": again }));
    Ok(())
}

/// A conversation's start: the instructions, what memory gave back, the run's input (its files with it); the record
/// of it; and where this run's own part of it starts.
fn opening(
    system: &str,
    remembered: &[Json],
    input: &str,
    files: &[crate::ai_media::Given],
) -> (Vec<Json>, Kept, usize) {
    let mut conversation = Vec::new();
    let mut kept = Kept::default();
    if !system.trim().is_empty() {
        conversation.push(json!({ "role": "system", "content": system }));
        kept.transcript
            .push(json!({ "role": "system", "content": cut(system, SHOWN_IN_RECORD) }));
    }
    for m in remembered {
        conversation.push(m.clone());
        let mut shown = m.clone();
        crate::apps::put(&mut shown, "remembered", Json::Bool(true));
        kept.transcript.push(shown);
    }
    let mut said = json!({ "role": "user", "content": input });
    let mut shown_said = json!({ "role": "user", "content": cut(input, SHOWN_IN_RECORD) });
    if !files.is_empty() {
        // The run's files go with its input, in each turn's request (turn.rs).
        crate::apps::put(&mut said, crate::ai_media::MARK, Json::Bool(true));
        crate::apps::put(&mut shown_said, "files", crate::ai_media::described(files));
    }
    conversation.push(said);
    // What this run adds after its input: the calls among it are kept with the turn (memory.rs).
    let said_from = conversation.len();
    kept.transcript.push(shown_said);
    (conversation, kept, said_from)
}

/// The models an agent asks: its own, then its fallbacks, each credential checked to be one a model is asked with.
fn models(effects: &dyn Effects, agent: &Agent, model: &str) -> Result<Vec<turn::Model>, String> {
    let credential = effects.credential(&agent.credential)?;
    if credential.kind != "test" && credential.kind != "ai" {
        return Err(format!(
            "{} is a {} credential: an agent takes an ai one",
            agent.credential, credential.kind
        ));
    }
    let mut models = vec![turn::Model {
        name: agent.credential.clone(),
        credential,
        model: model.to_owned(),
    }];
    for fallback in &agent.fallback {
        models.push(turn::Model {
            name: fallback.credential.clone(),
            credential: crate::ai_fallback::credential(effects, fallback)?,
            model: fallback.model.clone().unwrap_or_default(),
        });
    }
    Ok(models)
}

/// The JSON a final answer holds, checked against the schema; or what is wrong with it.
fn json_answer(text: &str, schema: Option<&Json>) -> Result<Json, String> {
    // Models sometimes wrap JSON in a fenced block: what is inside it is the answer.
    let inner = text
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let fits = |value: &Json| -> Result<(), String> {
        let problems = schema.map(|s| schema::problems(value, s)).unwrap_or_default();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join("; "))
        }
    };
    if let Ok(parsed) = serde_json::from_str::<Json>(inner) {
        fits(&parsed)?;
        return Ok(parsed);
    }
    // A value among words - a fenced block amid them, a value with a sentence after it - is the answer when it is
    // the only one held that fits. A model asked for JSON and nothing else wrote the value, then "I grouped the ten
    // items into three themes...", and again when asked to put it right: the step failed with the answer in hand
    // (2026-12-08).
    let held = values_held(text, schema.is_some());
    let fitting: Vec<&Json> = held.iter().filter(|v| fits(v).is_ok()).collect();
    match (fitting.as_slice(), held.as_slice()) {
        ([one], _) => Ok((*one).clone()),
        ([], [only]) => fits(only).map(|()| only.clone()),
        _ => Err(format!(
            "it is not JSON ({})",
            text.chars().take(120).collect::<String>()
        )),
    }
}

/// The JSON values a text holds among its words: each fenced block's, and the one it starts with when words follow -
/// an object, or an array when a schema will check it (`[1] First, ...` is a footnote, not an answer).
fn values_held(text: &str, checked: bool) -> Vec<Json> {
    let mut held: Vec<Json> = Vec::new();
    let mut rest = text;
    while let Some((_, after)) = rest.split_once("```") {
        let Some((block, next)) = after.split_once("```") else {
            break;
        };
        let block = block.strip_prefix("json").unwrap_or(block);
        if let Ok(value) = serde_json::from_str::<Json>(block.trim())
            && !held.contains(&value)
        {
            held.push(value);
        }
        rest = next;
    }
    let start = text.trim_start();
    if (start.starts_with('{') || (checked && start.starts_with('[')))
        && let Some(Ok(value)) = serde_json::Deserializer::from_str(start)
            .into_iter::<Json>()
            .next()
        && !held.contains(&value)
    {
        held.push(value);
    }
    held
}

fn millis(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// A test run's answer: the first request as it would be sent, and the fields a real answer has, saying so.
fn stand_in(answer: Json, agent: &Agent, specs: &[ToolSpec]) -> Value {
    let mut shown = match answer {
        Json::Object(m) => m,
        _ => Map::new(),
    };
    shown.insert("text".to_owned(), json!("(the agent's answer, in a real run)"));
    if matches!(agent.output, Output::Json(_)) {
        shown.insert("json".to_owned(), json!({}));
    }
    let names: Vec<&str> = specs.iter().map(|t| t.name.as_str()).collect();
    shown.insert("tools".to_owned(), json!(names));
    shown.insert("turns".to_owned(), json!([]));
    shown.insert("calls".to_owned(), json!([]));
    Value::from_json(&Json::Object(shown))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_final_answer_is_read_as_json_inside_a_fence_and_checked() {
        let schema =
            json!({ "type": "object", "properties": { "n": { "type": "integer" } }, "required": ["n"] });
        assert_eq!(
            json_answer("```json\n{\"n\": 2}\n```", Some(&schema)).unwrap(),
            json!({ "n": 2 })
        );
        assert_eq!(
            json_answer("{\"m\": 2}", Some(&schema)).unwrap_err(),
            "n: missing"
        );
        assert!(
            json_answer("two", None)
                .unwrap_err()
                .starts_with("it is not JSON")
        );
    }

    #[test]
    fn a_value_among_words_is_the_answer_when_it_is_the_only_one_that_fits() {
        let schema =
            json!({ "type": "object", "properties": { "n": { "type": "integer" } }, "required": ["n"] });
        // A fenced block between the working and a sentence; a value with a sentence after it.
        let worked = "Counted: 1 + 1 = 2.\n\n```json\n{\"n\": 2}\n```\n\nI counted the two items.";
        assert_eq!(json_answer(worked, Some(&schema)).unwrap(), json!({ "n": 2 }));
        let said_after = "{\"n\": 2}\n\nI counted the two items.";
        assert_eq!(json_answer(said_after, Some(&schema)).unwrap(), json!({ "n": 2 }));
        assert_eq!(json_answer(said_after, None).unwrap(), json!({ "n": 2 }));
        // Only one of two fits the schema: it is the answer.
        let two = "Not this: ```{\"m\": 1}``` but this: ```json\n{\"n\": 3}\n```";
        assert_eq!(json_answer(two, Some(&schema)).unwrap(), json!({ "n": 3 }));
        // Two that fit, or none held: not JSON - the model is asked again.
        let both = "```{\"n\": 1}``` or ```{\"n\": 2}```";
        assert!(
            json_answer(both, Some(&schema))
                .unwrap_err()
                .starts_with("it is not JSON")
        );
        assert!(
            json_answer("It is {n: 2}.", Some(&schema))
                .unwrap_err()
                .starts_with("it is not JSON")
        );
        assert!(
            json_answer("[1] First, the items.", None)
                .unwrap_err()
                .starts_with("it is not JSON")
        );
        // The only value held does not fit: what is wrong with it is said.
        assert_eq!(
            json_answer("```{\"m\": 1}``` is it.", Some(&schema)).unwrap_err(),
            "n: missing"
        );
    }

    #[test]
    fn what_is_kept_is_cut_short_saying_so() {
        let long = "x".repeat(SHOWN_IN_RECORD + 5);
        assert!(
            cut(&long, SHOWN_IN_RECORD)
                .ends_with(&format!("(cut short: {} characters in all)", SHOWN_IN_RECORD + 5))
        );
        assert_eq!(shown(&json!({ "a": 1 })), json!({ "a": 1 }));
        assert!(shown(&json!(long)).as_str().unwrap().contains("cut short"));
        assert_eq!(for_model(&json!("plain")), "plain");
        assert_eq!(for_model(&json!({ "a": 1 })), "{\"a\":1}");
    }
}
