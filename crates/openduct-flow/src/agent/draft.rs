// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run of an agent made into a workflow of fixed steps: a draft that makes the calls the agent made in that one run,
//! and asks no model.
//!
//! Each call that ended well becomes a step of its tool's own kind - the tool's step as the workflow writes it, with
//! the arguments the model gave in the place of `args`. An argument that was a value of the run's trigger becomes a
//! formula that reads it from the trigger (`{{ value.order }}`), so the draft takes the next trigger's value; any other
//! argument is the value it was, masked when it has the shape of personal data or a secret, as a request to a model
//! is. Calls that failed or that a person refused are left out, and so are the agent's notes to itself. A call to a
//! tool a person approved each call of is asked of a person again: an approval before its step, which goes on only
//! when they approve.
//!
//! A tool that asks a model or keeps a browser open, or whose step reads its arguments in a way one value cannot be put
//! in surely - a script's code, a formula that does more than read one, another step of the workflow - makes no draft:
//! what is wrong is said, and nothing is made. The draft is a workflow's definition; the studio keeps it switched off.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value as Json, json};

use super::{Agent, ToolKind};
use crate::model::{Kind, Step, Workflow};
use crate::template::Format;

/// The kinds of step that ask a model: a tool of these makes no draft, which asks none.
const ASKS_A_MODEL: &[&str] = &[
    "agent",
    "ai",
    "classify",
    "extract",
    "summarise",
    "sentiment",
    "ask_documents",
    "vector_store",
    "computer",
    "guard",
    "embed",
    "transcribe",
    "make_image",
    "speak",
];

/// The workflow's settings a draft does not take: its cases and goal are of its own steps, a budget holds what models
/// cost, and the rest says where the workflow is shown or what it is used as.
const NOT_TAKEN: &[&str] = &[
    "id",
    "cases",
    "goal",
    "time_saved",
    "budget",
    "looked_at",
    "notes",
    "groups",
    "tool",
    "expect_run_every",
];

/// The most values of a trigger compared with a call's arguments.
const MOST_VALUES: usize = 2_000;
/// The longest name a call's step is given, so the steps beside it fit.
const NAME: usize = 48;

/// What is between `{{` and `}}` when it reads one of the tool's arguments and nothing more: `args`, `args.order`.
static ARGS_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^args(\.[A-Za-z_][A-Za-z0-9_]*)*$").unwrap_or_else(|_| unreachable!()));
/// A name a draft has no value for, read between `{{` and `}}`.
static READS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^A-Za-z0-9_.])(args|steps|item|index)(?:[^A-Za-z0-9_]|$)")
        .unwrap_or_else(|_| unreachable!())
});
/// The same, in a field with no `{{ }}`: an expression, read only when it goes on into the name (`steps.lookup`).
static READS_BARE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^A-Za-z0-9_.])(args|steps|item)\s*[.\[]").unwrap_or_else(|_| unreachable!())
});
/// A record's key a path reads with a dot.
static KEY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z_][A-Za-z0-9_]*$").unwrap_or_else(|_| unreachable!()));
/// Words an expression reserves: never a key read with a dot.
const RESERVED: &[&str] = &[
    "true",
    "false",
    "null",
    "in",
    "as",
    "break",
    "const",
    "continue",
    "else",
    "for",
    "function",
    "if",
    "import",
    "let",
    "loop",
    "package",
    "namespace",
    "return",
    "var",
    "void",
    "while",
];

/// A workflow made from a run of an agent.
#[derive(Debug, Clone)]
pub struct Draft {
    /// The workflow's definition.
    pub definition: Json,
    /// How many of the agent's calls became steps.
    pub calls: usize,
    /// The calls left out, and why: one line each.
    pub left_out: Vec<String>,
    /// The arguments that read the trigger's value: one line each.
    pub from_trigger: Vec<String>,
    /// How many values of each kind were masked in what the draft holds: counts only, never a value.
    pub masked: BTreeMap<&'static str, u64>,
}

impl Draft {
    /// What a person reads of it beside the workflow made.
    pub fn to_json(&self) -> Json {
        json!({
            "calls": self.calls,
            "left_out": self.left_out,
            "from_trigger": self.from_trigger,
            "masked": self.masked,
        })
    }
}

/// The draft of a workflow made from the run `kept` of `workflow` (its `definition` as written): the calls of its
/// agent step `step`, or of the one agent that called tools in the run.
pub fn draft(
    workflow: &Workflow,
    definition: &Json,
    kept: &Json,
    step: Option<&str>,
) -> Result<Draft, String> {
    crate::cases::replay::kept_whole(kept)?;
    let status = kept.get("status").and_then(Json::as_str).unwrap_or_default();
    if status != "done" {
        return Err(format!(
            "this run is {status}: a workflow is made from a run that ended well"
        ));
    }
    let (name, agent) = chosen(workflow, kept, step)?;
    let records: Vec<&Json> = steps_of(kept).filter(|s| named(s) == name).collect();
    let record = match records.as_slice() {
        [one] => *one,
        [] => return Err(format!("the agent step {name} did not run in this run")),
        more => {
            return Err(format!(
                "the agent step {name} ran {} times in this run, in a loop: a workflow is made from an agent that ran once",
                more.len()
            ));
        }
    };
    if let Some(error) = record.get("error").and_then(Json::as_str) {
        return Err(format!(
            "the agent step {name} failed in this run ({}): a workflow is made from an agent that ended well",
            super::cut(error, 200)
        ));
    }
    let calls = record
        .pointer("/result/calls")
        .and_then(Json::as_array)
        .filter(|c| !c.is_empty())
        .ok_or_else(|| {
            format!(
                "the agent step {name} called no tool in this run: there is nothing to make a workflow of"
            )
        })?;
    let written = written_step(definition.get("steps"), name)
        .ok_or_else(|| format!("the workflow's definition has no agent step {name}"))?;
    let tools_written: &[Json] = written
        .pointer("/agent/tools")
        .and_then(Json::as_array)
        .map_or(&[], Vec::as_slice);
    let language = definition
        .get("language")
        .and_then(Json::as_str)
        .unwrap_or(openduct_expr::DEFAULT);
    let mut maker = Maker {
        formulas: Format::read(definition.get("format"))? == Format::Formulas,
        cel: language == openduct_expr::DEFAULT,
        trigger: trigger_values(kept.get("event")),
        masker: crate::masking::Masker::new(),
        names: HashSet::new(),
        steps: Vec::new(),
        from_trigger: Vec::new(),
        approve: approve_settings(written.pointer("/agent/approve")),
    };
    let mut left_out = Vec::new();
    let mut made = 0;
    for call in calls {
        let tool = call.get("tool").and_then(Json::as_str).unwrap_or_default();
        let turn = call.get("turn").and_then(Json::as_u64).unwrap_or(0);
        if let Some(error) = call.get("error").and_then(Json::as_str) {
            let why = if call.pointer("/approval/approved") == Some(&Json::Bool(false)) {
                "a person did not approve it".to_owned()
            } else {
                format!("it failed ({})", super::cut(error, 160))
            };
            left_out.push(format!("{tool}, turn {turn}: {why}"));
            continue;
        }
        let args = match call.get("arguments") {
            Some(Json::Object(a)) => a.clone(),
            None | Some(Json::Null) => Map::new(),
            Some(_) => {
                return Err(format!(
                    "the call to {tool} in turn {turn} had arguments longer than a run's record keeps, so they cannot \
                     be given again: write this workflow by hand"
                ));
            }
        };
        let found = agent
            .tools
            .iter()
            .enumerate()
            .find(|(_, t)| t.spec.name == tool)
            .map(|(i, t)| (i, &t.does));
        match found {
            Some((_, ToolKind::Think)) => {
                left_out.push(format!(
                    "{tool}, turn {turn}: a note the agent made to itself, which does nothing outside"
                ));
                continue;
            }
            Some((_, ToolKind::A2a(_))) => {
                return Err(format!(
                    "the agent asked another agent ({tool}), whose answer comes from a model: write this workflow \
                     by hand"
                ));
            }
            Some((_, ToolKind::Browse(_))) => {
                return Err(format!(
                    "the agent used its browser ({tool}): the actions of one browser session are not made into \
                     steps - write this workflow by hand"
                ));
            }
            Some((i, ToolKind::Step { step, fills })) => {
                let entry = tools_written
                    .get(i)
                    .and_then(Json::as_object)
                    .ok_or_else(|| format!("the workflow's definition has no tool {tool}"))?;
                maker.step_tool(tool, entry, step, fills, &args, agent)?;
            }
            Some((_, ToolKind::McpServer(_))) | None => {
                let entry = mcp_server(agent, tools_written, tool)?;
                maker.mcp_tool(tool, entry, &args)?;
            }
        }
        made += 1;
    }
    if made == 0 {
        return Err(format!(
            "none of the agent's calls in this run is made into a step - {}: there is nothing to make a workflow of",
            left_out.join("; ")
        ));
    }
    let run = kept.get("run").and_then(Json::as_str).unwrap_or("this run");
    let mut out = definition.as_object().cloned().unwrap_or_default();
    for key in NOT_TAKEN {
        out.remove(*key);
    }
    let named: String = format!("{} - one run, fixed", workflow.name)
        .chars()
        .take(100)
        .collect();
    out.insert("name".to_owned(), json!(named));
    out.insert(
        "description".to_owned(),
        json!(format!(
            "Made from run {run} of {}: the calls its agent {name} made in that run and that ended well, in the same \
             order, each with the arguments the model gave - or the trigger's value where an argument was one. It \
             asks no model. It repeats that one run, not what the agent would have done with other input: a person \
             checks each step before it is switched on.",
            workflow.name
        )),
    );
    out.insert("steps".to_owned(), Json::Array(maker.steps));
    let definition = Json::Object(out);
    Workflow::from_json(&definition, None)
        .map_err(|e| format!("the workflow made from this run does not read ({e}): write it by hand"))?;
    Ok(Draft {
        definition,
        calls: made,
        left_out,
        from_trigger: maker.from_trigger,
        masked: maker.masker.counts(),
    })
}

/// The agent step a draft is made from, by its name.
fn chosen<'w>(
    workflow: &'w Workflow,
    kept: &Json,
    step: Option<&str>,
) -> Result<(&'w str, &'w Agent), String> {
    let mut names = Vec::new();
    crate::tables::wanted::walk(&workflow.steps, 0, &mut |s| {
        if matches!(s.kind, Kind::Agent(_)) {
            names.push(s.name.clone());
        }
    });
    if names.is_empty() {
        return Err("the workflow has no agent step: a workflow is made from an agent's calls".to_owned());
    }
    let name = match step.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if names.iter().any(|n| n == s) => s.to_owned(),
        Some(s) => {
            return Err(format!(
                "step: {s:?} is not an agent step of this workflow (its agent steps: {})",
                names.join(", ")
            ));
        }
        None => {
            let called: Vec<&String> = names
                .iter()
                .filter(|n| {
                    steps_of(kept).any(|s| {
                        named(s) == n.as_str()
                            && s.pointer("/result/calls")
                                .and_then(Json::as_array)
                                .is_some_and(|c| !c.is_empty())
                    })
                })
                .collect();
            match called.as_slice() {
                [one] => (*one).clone(),
                [] => {
                    return Err(
                        "no agent called a tool in this run: there is nothing to make a workflow of"
                            .to_owned(),
                    );
                }
                many => {
                    let many: Vec<&str> = many.iter().map(|n| n.as_str()).collect();
                    return Err(format!(
                        "step: more than one agent called tools in this run ({}) - say which",
                        many.join(", ")
                    ));
                }
            }
        }
    };
    match crate::chat::find(&workflow.steps, &name) {
        Some(Step {
            name,
            kind: Kind::Agent(agent),
            ..
        }) => Ok((name.as_str(), &**agent)),
        _ => Err(format!(
            "the agent step {name} is not one a workflow is made from: it is inside another AI step"
        )),
    }
}

fn steps_of(kept: &Json) -> impl Iterator<Item = &Json> {
    kept.get("steps").and_then(Json::as_array).into_iter().flatten()
}

fn named(step: &Json) -> &str {
    step.get("name").and_then(Json::as_str).unwrap_or_default()
}

/// The step called `name` as the definition writes it, in a branch, a loop or a case too.
fn written_step<'d>(steps: Option<&'d Json>, name: &str) -> Option<&'d Json> {
    match steps? {
        Json::Array(list) => list.iter().find_map(|s| {
            if s.get("name").and_then(Json::as_str) == Some(name) && s.get("agent").is_some() {
                return Some(s);
            }
            s.as_object()?.values().find_map(|body| written_in(body, name))
        }),
        _ => None,
    }
}

/// A step called `name` anywhere in a step's settings: its `then`, `else`, `steps`, `cases` and `default`.
fn written_in<'d>(body: &'d Json, name: &str) -> Option<&'d Json> {
    match body {
        Json::Array(_) => written_step(Some(body), name),
        Json::Object(fields) => fields.values().find_map(|v| written_in(v, name)),
        _ => None,
    }
}

/// The MCP server whose tool `tool` is: the one the agent's tools say has it.
fn mcp_server<'d>(agent: &Agent, written: &'d [Json], tool: &str) -> Result<&'d Map<String, Json>, String> {
    let has: Vec<usize> = agent
        .tools
        .iter()
        .enumerate()
        .filter_map(|(i, t)| match &t.does {
            ToolKind::McpServer(server)
                if (server.include.is_empty() && !server.exclude.iter().any(|n| n == tool))
                    || server.include.iter().any(|n| n == tool) =>
            {
                Some(i)
            }
            _ => None,
        })
        .collect();
    match has.as_slice() {
        [i] => written
            .get(*i)
            .and_then(|t| t.get("mcp_server"))
            .and_then(Json::as_object)
            .ok_or_else(|| format!("the workflow's definition has no MCP server for {tool}")),
        [] => Err(format!(
            "the agent called {tool}, which is none of its tools now: the workflow has changed since this run"
        )),
        _ => Err(format!(
            "{tool} may be a tool of more than one of the agent's MCP servers: write this workflow by hand"
        )),
    }
}

/// What a draft's approvals take from the agent's `approve`: who answers, and how long it waits.
fn approve_settings(approve: Option<&Json>) -> Map<String, Json> {
    let mut out = Map::new();
    if let Some(Json::Object(s)) = approve {
        for key in ["approvers", "timeout"] {
            if let Some(v) = s.get(key) {
                out.insert(key.to_owned(), v.clone());
            }
        }
    }
    out
}

/// Every value of a trigger a call's argument may be, with the path that reads it: `value.order.id`. Text that is
/// empty, `true` and `false`, and nothing are never compared.
fn trigger_values(event: Option<&Json>) -> Vec<(Json, String)> {
    fn walk(value: &Json, path: &str, out: &mut Vec<(Json, String)>) {
        if out.len() >= MOST_VALUES {
            return;
        }
        match value {
            Json::Object(fields) => {
                if !fields.is_empty() && path != "value" {
                    out.push((value.clone(), path.to_owned()));
                }
                for (key, v) in fields {
                    if KEY.is_match(key) && !RESERVED.contains(&key.as_str()) {
                        walk(v, &format!("{path}.{key}"), out);
                    }
                }
            }
            Json::Array(items) => {
                if !items.is_empty() && path != "value" {
                    out.push((value.clone(), path.to_owned()));
                }
                for (i, v) in items.iter().enumerate() {
                    walk(v, &format!("{path}[{i}]"), out);
                }
            }
            Json::String(s) if !s.is_empty() => out.push((value.clone(), path.to_owned())),
            Json::Number(_) => out.push((value.clone(), path.to_owned())),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(event) = event {
        walk(event, "value", &mut out);
    }
    out
}

/// An argument as the draft gives it.
enum Fixed {
    /// The trigger's value at this path.
    Trigger(String),
    /// The value it was, masked.
    Literal(Json),
    Record(Vec<(String, Fixed)>),
    List(Vec<Fixed>),
}

/// The draft being made.
struct Maker {
    /// Whether what is between the file's `{{ }}` is a formula.
    formulas: bool,
    /// Whether the file's expressions are CEL, as an expression the draft writes is.
    cel: bool,
    trigger: Vec<(Json, String)>,
    masker: crate::masking::Masker,
    names: HashSet<String>,
    steps: Vec<Json>,
    from_trigger: Vec<String>,
    /// The agent's `approve`: who answers, and how long it waits.
    approve: Map<String, Json>,
}

impl Maker {
    /// A step's name for a call to `tool`: its name as a step's is written, numbered when it is called again.
    fn name(&mut self, tool: &str) -> String {
        let mut base: String = tool
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .take(NAME)
            .collect();
        if !base.starts_with(|c: char| c.is_ascii_alphabetic()) {
            base = format!("call_{base}").chars().take(NAME).collect();
        }
        let mut name = base.clone();
        let mut n = 2;
        while self.names.contains(&name) {
            name = format!("{base}_{n}");
            n += 1;
        }
        self.names.insert(name.clone());
        name
    }

    /// A call to a tool that runs a step: the step as the workflow writes it, its arguments given.
    fn step_tool(
        &mut self,
        tool: &str,
        entry: &Map<String, Json>,
        step: &Step,
        fills: &[String],
        args: &Map<String, Json>,
        agent: &Agent,
    ) -> Result<(), String> {
        let kind = entry
            .keys()
            .find(|k| !matches!(k.as_str(), "name" | "description" | "parameters" | "retry"))
            .cloned()
            .ok_or_else(|| format!("the workflow's definition has no step for the tool {tool}"))?;
        if ASKS_A_MODEL.contains(&kind.as_str()) {
            return Err(format!(
                "the tool {tool} is a {kind} step, which asks a model: a workflow made from this run asks none - \
                 write it by hand"
            ));
        }
        let mut body = entry.get(&kind).cloned().unwrap_or(Json::Null);
        let mut parameters = entry.get("parameters").cloned();
        // The arguments it takes where the step does not say, as the agent's tool reads them.
        match kind.as_str() {
            "run_workflow" => {
                if let Some(b) = body.as_object_mut()
                    && !b.contains_key("input")
                {
                    b.insert("input".to_owned(), json!("args"));
                }
            }
            "web" => crate::web::tool_defaults(&mut body, &mut parameters),
            "command" | "ssh" => crate::shell::tool_defaults(&mut body, &mut parameters),
            _ => {}
        }
        let name = self.name(tool);
        let mut body = self.fixed(&body, args, &format!("{tool}.{kind}"), &name)?;
        // An app's action: the inputs the model fills, as it gave them.
        if let Some(b) = body.as_object_mut() {
            for input in fills {
                if let Some(given) = args.get(input) {
                    let fixed = self.fix(given, &format!("{name}.{input}"));
                    b.insert(input.clone(), self.tree(&fixed, &format!("{tool}.{input}"))?);
                }
            }
        }
        // A call a person approved first - or a command, which a person approves as a tool - is asked again.
        if agent.approve.iter().any(|n| n == tool) || matches!(step.kind, Kind::Shell(_)) {
            self.approval(tool, &name);
        }
        let mut made = Map::new();
        made.insert("name".to_owned(), json!(name));
        made.insert(kind, body);
        if let Some(retry) = entry.get("retry") {
            made.insert("retry".to_owned(), retry.clone());
        }
        self.steps.push(Json::Object(made));
        Ok(())
    }

    /// A call to one of an MCP server's tools: an mcp step, with the server's address and sign-in.
    fn mcp_tool(
        &mut self,
        tool: &str,
        server: &Map<String, Json>,
        args: &Map<String, Json>,
    ) -> Result<(), String> {
        let name = self.name(tool);
        let mut body = Map::new();
        for key in ["url", "credential", "timeout"] {
            if let Some(v) = server.get(key) {
                body.insert(
                    key.to_owned(),
                    self.fixed(v, &Map::new(), &format!("{tool}.{key}"), &name)?,
                );
            }
        }
        body.insert("tool".to_owned(), json!(tool));
        let fixed = self.fix(&Json::Object(args.clone()), &name);
        body.insert(
            "arguments".to_owned(),
            self.tree(&fixed, &format!("{tool}.arguments"))?,
        );
        self.steps.push(json!({ "name": name, "mcp": body }));
        Ok(())
    }

    /// A person asked before the call `name` makes, as the agent asked them before each call to `tool`: the run goes
    /// on only when they approve.
    fn approval(&mut self, tool: &str, name: &str) {
        let asked = format!("approve_{name}");
        let mut approval = Map::new();
        approval.insert("title".to_owned(), json!(format!("Make the call to {tool}?")));
        approval.insert(
            "description".to_owned(),
            json!(format!(
                "A person approved each call to {tool} before the agent made it. The step after this makes the call \
                 the agent made in one run, with the same arguments."
            )),
        );
        approval.extend(self.approve.clone());
        self.names.insert(asked.clone());
        self.names.insert(format!("approved_{name}"));
        self.steps.push(json!({ "name": asked, "approval": approval }));
        self.steps
            .push(json!({ "name": format!("approved_{name}"), "where": format!("steps.{asked}.approved") }));
    }

    /// An argument as the draft gives it: the trigger's value where it was one, otherwise the value it was, masked.
    fn fix(&mut self, value: &Json, at: &str) -> Fixed {
        let blank = matches!(value, Json::Null | Json::Bool(_))
            || value.as_str().is_some_and(str::is_empty)
            || value.as_object().is_some_and(Map::is_empty)
            || value.as_array().is_some_and(Vec::is_empty);
        if !blank && let Some((_, path)) = self.trigger.iter().find(|(v, _)| v == value) {
            self.from_trigger.push(format!("{at} is the trigger's {path}"));
            return Fixed::Trigger(path.clone());
        }
        match value {
            Json::Object(fields) => Fixed::Record(
                fields
                    .iter()
                    .map(|(k, v)| (k.clone(), self.fix(v, &format!("{at}.{k}"))))
                    .collect(),
            ),
            Json::Array(items) => Fixed::List(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| self.fix(v, &format!("{at}[{i}]")))
                    .collect(),
            ),
            Json::String(s) => Fixed::Literal(Json::String(self.masker.mask_text(s))),
            other => Fixed::Literal(other.clone()),
        }
    }

    /// An argument as a field holds it: a value, or a formula that reads the trigger.
    fn tree(&self, fixed: &Fixed, at: &str) -> Result<Json, String> {
        Ok(match fixed {
            Fixed::Trigger(path) => json!(format!("{{{{ {path} }}}}")),
            Fixed::Literal(Json::String(s)) => {
                if s.contains("{{") {
                    return Err(braces(at));
                }
                json!(s)
            }
            Fixed::Literal(other) => other.clone(),
            Fixed::Record(fields) => Json::Object(
                fields
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), self.tree(v, at)?)))
                    .collect::<Result<_, String>>()?,
            ),
            Fixed::List(items) => Json::Array(
                items
                    .iter()
                    .map(|v| self.tree(v, at))
                    .collect::<Result<_, String>>()?,
            ),
        })
    }

    /// An argument put into text.
    fn inline(fixed: &Fixed, at: &str) -> Result<String, String> {
        match fixed {
            Fixed::Trigger(path) => Ok(format!("{{{{ {path} }}}}")),
            Fixed::Literal(Json::String(s)) if s.contains("{{") => Err(braces(at)),
            Fixed::Literal(Json::String(s)) => Ok(s.clone()),
            Fixed::Literal(v @ (Json::Number(_) | Json::Bool(_))) => Ok(v.to_string()),
            _ => Err(format!(
                "{at}: puts one of the tool's arguments that is a record, a list or nothing into text, which a draft \
                 does not fix to one value: write that step by hand"
            )),
        }
    }

    /// An argument as an expression: CEL.
    fn expression(fixed: &Fixed) -> String {
        match fixed {
            Fixed::Trigger(path) => path.clone(),
            Fixed::Literal(v) => v.to_string(),
            Fixed::Record(fields) => {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("{}: {}", Json::String(k.clone()), Self::expression(v)))
                    .collect();
                format!("{{{}}}", fields.join(", "))
            }
            Fixed::List(items) => {
                let items: Vec<String> = items.iter().map(Self::expression).collect();
                format!("[{}]", items.join(", "))
            }
        }
    }

    /// A tool's step's settings with its arguments given: each `{{ args.… }}` the value, or the formula, the draft
    /// gives in its place.
    fn fixed(&mut self, body: &Json, args: &Map<String, Json>, at: &str, name: &str) -> Result<Json, String> {
        Ok(match body {
            Json::String(text) => self.text(text, args, at, name)?,
            Json::Array(items) => Json::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| self.fixed(v, args, &format!("{at}[{i}]"), name))
                    .collect::<Result<_, String>>()?,
            ),
            Json::Object(fields) => Json::Object(
                fields
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), self.fixed(v, args, &format!("{at}.{k}"), name)?)))
                    .collect::<Result<_, String>>()?,
            ),
            other => other.clone(),
        })
    }

    /// One field of a tool's step, its arguments given.
    fn text(&mut self, text: &str, args: &Map<String, Json>, at: &str, name: &str) -> Result<Json, String> {
        let argument = |path: &str| -> Json {
            let mut value = Json::Object(args.clone());
            for key in path.split('.').skip(1) {
                value = value.get(key).cloned().unwrap_or(Json::Null);
            }
            value
        };
        let Some(parts) = self.parts(text) else {
            return Err(format!("{at}: a {{{{ with no }}}} after it"));
        };
        if !parts.iter().any(|(_, inner)| inner.is_some()) {
            // No {{ }}: text, or an expression that reads the arguments whole.
            let bare = text.trim();
            if ARGS_PATH.is_match(bare) {
                if !self.cel {
                    return Err(format!(
                        "{at}: an expression of the file's language that reads the tool's arguments, which a draft \
                         does not write: write that step by hand"
                    ));
                }
                let fixed = self.fix(
                    &argument(bare),
                    &format!("{name}{}", bare.trim_start_matches("args")),
                );
                if let Some(at) = literal_braces(&fixed) {
                    return Err(braces(&at));
                }
                return Ok(json!(Self::expression(&fixed)));
            }
            if let Some(found) = READS_BARE.captures(text).and_then(|c| c.get(1)) {
                return Err(unread(at, found.as_str(), text));
            }
            return Ok(json!(text));
        }
        // One {{ }} and nothing else gives its value as it is: a record, a number.
        if let [(_, Some(inner))] = parts.as_slice()
            && ARGS_PATH.is_match(inner.trim())
        {
            let path = inner.trim();
            let fixed = self.fix(
                &argument(path),
                &format!("{name}{}", path.trim_start_matches("args")),
            );
            return self.tree(&fixed, at);
        }
        let mut out = String::new();
        for (written, inner) in &parts {
            match inner {
                None => out.push_str(written),
                Some(inner) if ARGS_PATH.is_match(inner.trim()) => {
                    let path = inner.trim();
                    let fixed = self.fix(
                        &argument(path),
                        &format!("{name}{}", path.trim_start_matches("args")),
                    );
                    out.push_str(&Self::inline(&fixed, at)?);
                }
                Some(inner) => {
                    if let Some(found) = READS.captures(inner).and_then(|c| c.get(1)) {
                        return Err(unread(at, found.as_str(), written));
                    }
                    out.push_str(written);
                }
            }
        }
        Ok(json!(out))
    }

    /// A field's parts: text as written, and each `{{ }}` as written with what is between its braces.
    fn parts(&self, text: &str) -> Option<Vec<(String, Option<String>)>> {
        let mut parts = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find("{{") {
            if open > 0 {
                parts.push((rest.get(..open)?.to_owned(), None));
            }
            let after = rest.get(open + 2..)?;
            let close = if self.formulas {
                openduct_expr::formula::braces::end(after)?
            } else {
                after.find("}}")?
            };
            let inner = after.get(..close)?;
            parts.push((format!("{{{{{inner}}}}}"), Some(inner.to_owned())));
            rest = after.get(close + 2..)?;
        }
        if !rest.is_empty() {
            parts.push((rest.to_owned(), None));
        }
        Some(parts)
    }
}

/// Where a value the draft would write holds `{{`, which a field reads as a formula.
fn literal_braces(fixed: &Fixed) -> Option<String> {
    match fixed {
        Fixed::Literal(Json::String(s)) if s.contains("{{") => Some(s.clone()),
        Fixed::Record(fields) => fields.iter().find_map(|(_, v)| literal_braces(v)),
        Fixed::List(items) => items.iter().find_map(literal_braces),
        _ => None,
    }
}

fn braces(at: &str) -> String {
    format!(
        "{at}: one of the tool's arguments holds {{{{, which a workflow's field reads as a formula: write that step by \
         hand"
    )
}

fn unread(at: &str, name: &str, written: &str) -> String {
    let what = match name {
        "args" => "uses the tool's arguments in more than one value's place",
        "steps" => "reads another step of the workflow, which the draft does not have",
        _ => "reads the item of a loop, which the draft does not have",
    };
    format!(
        "{at}: {} {what}, so a draft cannot give it one value: write that step by hand",
        super::cut(written.trim(), 120)
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// A run of `agents`' calls as its history keeps it whole, each agent's calls given.
    fn run_of(agents: &[(&str, Json)], event: Json) -> Json {
        let steps: Vec<Json> = agents
            .iter()
            .map(|(name, calls)| json!({ "name": name, "kind": "agent", "result": { "calls": calls }, "error": null }))
            .collect();
        json!({ "run": "r-9", "status": "done", "steps": steps, "event": event })
    }

    fn call(turn: u64, tool: &str, arguments: Json) -> Json {
        json!({ "turn": turn, "tool": tool, "arguments": arguments, "result": { "ok": true }, "ms": 3 })
    }

    fn with_tools(tools: Json, more: Json) -> Json {
        let mut agent = json!({ "credential": "model", "instructions": "Help.", "input": "{{ value.text }}", "tools": tools });
        if let (Some(a), Json::Object(more)) = (agent.as_object_mut(), more) {
            a.extend(more);
        }
        json!({ "name": "Desk", "steps": [{ "name": "desk", "agent": agent }] })
    }

    fn made(definition: &Json, kept: &Json, step: Option<&str>) -> Result<Draft, String> {
        let workflow = Workflow::from_json(definition, None).unwrap();
        draft(&workflow, definition, kept, step)
    }

    fn http_tool(name: &str, url: &str) -> Json {
        json!({ "name": name, "description": "Calls the shop.", "http": { "url": url } })
    }

    #[test]
    fn a_call_a_person_approved_first_is_asked_of_a_person_again_and_goes_on_only_when_approved() {
        let definition = with_tools(
            json!([http_tool(
                "refund",
                "https://shop.example.com/refund/{{ args.order }}"
            )]),
            json!({ "approve": { "tools": ["refund"], "approvers": ["lead@example.com"], "timeout": "2d" } }),
        );
        let kept = run_of(
            &[(
                "desk",
                json!([
                    {
                        "turn": 1, "tool": "refund", "arguments": { "order": "A-1" }, "result": { "ok": true },
                        "approval": { "approved": true, "by": "lead@example.com" },
                    },
                    {
                        "turn": 2, "tool": "refund", "arguments": { "order": "A-2" },
                        "result": { "error": "not approved" }, "error": "not approved",
                        "approval": { "approved": false },
                    },
                ]),
            )],
            json!({ "text": "Refund A-1", "order": "A-1" }),
        );
        let d = made(&definition, &kept, None).unwrap();
        let steps = d.definition["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 3, "{steps:?}");
        assert_eq!(steps[0]["name"], "approve_refund");
        assert_eq!(steps[0]["approval"]["approvers"], json!(["lead@example.com"]));
        assert_eq!(steps[0]["approval"]["timeout"], "2d");
        assert_eq!(
            steps[1],
            json!({ "name": "approved_refund", "where": "steps.approve_refund.approved" })
        );
        assert_eq!(
            steps[2]["http"]["url"],
            "https://shop.example.com/refund/{{ value.order }}"
        );
        assert_eq!(d.left_out, ["refund, turn 2: a person did not approve it"]);
    }

    #[test]
    fn a_command_is_asked_of_a_person_as_it_is_when_an_agent_runs_it() {
        let definition = with_tools(
            json!([
                { "name": "list", "description": "Lists a folder.", "command": { "program": "ls", "args": ["-l", "{{ args.folder }}"] } },
                { "name": "disk", "description": "Says how full the disks are.", "command": { "program": "df" } },
            ]),
            json!({}),
        );
        let kept = run_of(
            &[(
                "desk",
                json!([
                    call(1, "list", json!({ "folder": "out" })),
                    call(2, "disk", json!({ "arguments": ["-Pk", "/"] }))
                ]),
            )],
            json!({ "text": "x" }),
        );
        let d = made(&definition, &kept, None).unwrap();
        let steps = d.definition["steps"].as_array().unwrap();
        let names: Vec<&str> = steps.iter().map(|s| s["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "approve_list",
                "approved_list",
                "list",
                "approve_disk",
                "approved_disk",
                "disk"
            ]
        );
        assert_eq!(steps[2]["command"]["args"], json!(["-l", "out"]));
        // The arguments the model gave as a list, when the step does not say them: one expression.
        assert_eq!(steps[5]["command"]["args"], r#"["-Pk", "/"]"#);
    }

    #[test]
    fn a_call_to_an_mcp_server_s_tool_becomes_an_mcp_step_and_a_note_to_itself_is_left_out() {
        let definition = with_tools(
            json!(["think", { "mcp_server": { "url": "https://tools.example.com/mcp", "credential": "tools", "include": ["find"] } }]),
            json!({}),
        );
        let kept = run_of(
            &[(
                "desk",
                json!([
                    call(1, "notepad", json!({ "note": "First find it." })),
                    call(
                        1,
                        "find",
                        json!({ "query": "A-1", "limit": 3, "where": { "shop": "north" } })
                    ),
                ]),
            )],
            json!({ "text": "Find A-1", "order": "A-1", "place": { "shop": "north" } }),
        );
        let d = made(&definition, &kept, None).unwrap();
        assert_eq!(
            d.definition["steps"],
            json!([{
                "name": "find",
                "mcp": {
                    "url": "https://tools.example.com/mcp",
                    "credential": "tools",
                    "tool": "find",
                    "arguments": { "query": "{{ value.order }}", "limit": 3, "where": "{{ value.place }}" },
                },
            }])
        );
        assert_eq!(d.left_out.len(), 1);
        assert_eq!(d.from_trigger.len(), 2, "{:?}", d.from_trigger);
    }

    #[test]
    fn a_tool_that_reads_its_arguments_where_one_value_cannot_be_put_makes_no_draft() {
        let kept = run_of(
            &[("desk", json!([call(1, "t", json!({ "a": 2, "b": 3 }))]))],
            json!({ "text": "x" }),
        );
        for (tool, says) in [
            (
                json!({ "javascript": "return args.a + args.b" }),
                "uses the tool's arguments",
            ),
            (
                json!({ "http": { "url": "https://x.example.com/{{ args.a + 1 }}" } }),
                "uses the tool's arguments",
            ),
            (
                json!({ "http": { "url": "https://x.example.com/{{ steps.before.id }}" } }),
                "reads another step",
            ),
            (
                json!({ "http": { "url": "https://x.example.com/", "json": { "all": "args: {{ args }}" } } }),
                "a record",
            ),
        ] {
            let mut entry = json!({ "name": "t", "description": "A tool." });
            entry
                .as_object_mut()
                .unwrap()
                .extend(tool.as_object().unwrap().clone());
            let e = made(&with_tools(json!([entry]), json!({})), &kept, None).unwrap_err();
            assert!(e.contains(says), "{tool}: {e}");
            assert!(e.contains("by hand"), "{e}");
        }
        // A script that reads none of them is the step it was.
        let script = with_tools(
            json!([{ "name": "t", "description": "A tool.", "javascript": "return 1" }]),
            json!({}),
        );
        assert_eq!(
            made(&script, &kept, None).unwrap().definition["steps"][0]["javascript"],
            "return 1"
        );
    }

    #[test]
    fn what_the_record_cut_short_or_a_value_holding_braces_makes_no_draft() {
        let definition = with_tools(
            json!([http_tool("t", "https://x.example.com/{{ args.q }}")]),
            json!({}),
        );
        let cut = run_of(
            &[("desk", json!([call(1, "t", json!("{\"q\": \"a long tex…"))]))],
            json!({}),
        );
        let e = made(&definition, &cut, None).unwrap_err();
        assert!(e.contains("longer than a run's record keeps"), "{e}");
        let braces = run_of(
            &[("desk", json!([call(1, "t", json!({ "q": "{{ value.x }}" }))]))],
            json!({}),
        );
        let e = made(&definition, &braces, None).unwrap_err();
        assert!(e.contains("holds {{"), "{e}");
    }

    #[test]
    fn with_more_than_one_agent_the_one_to_make_it_from_is_said() {
        let mut definition = with_tools(
            json!([http_tool("t", "https://x.example.com/{{ args.q }}")]),
            json!({}),
        );
        let second = definition["steps"][0].clone();
        let mut second = second;
        second["name"] = json!("other");
        definition["steps"].as_array_mut().unwrap().push(second);
        let kept = run_of(
            &[
                ("desk", json!([call(1, "t", json!({ "q": "one" }))])),
                ("other", json!([call(1, "t", json!({ "q": "two" }))])),
            ],
            json!({}),
        );
        let e = made(&definition, &kept, None).unwrap_err();
        assert!(
            e.contains("more than one agent called tools in this run (desk, other)"),
            "{e}"
        );
        let d = made(&definition, &kept, Some("other")).unwrap();
        assert_eq!(
            d.definition["steps"][0]["http"]["url"],
            "https://x.example.com/two"
        );
        let e = made(&definition, &kept, Some("nope")).unwrap_err();
        assert!(e.contains("is not an agent step of this workflow"), "{e}");
    }

    #[test]
    fn a_file_of_formulas_keeps_its_format_and_a_draft_takes_none_of_the_settings_of_its_own_steps() {
        let mut definition = with_tools(
            json!([http_tool("t", "https://x.example.com/{{ args.q }}")]),
            json!({}),
        );
        let fields = definition.as_object_mut().unwrap();
        fields.insert("format".to_owned(), json!(2));
        fields.insert("hide_values".to_owned(), json!(true));
        fields.insert("budget".to_owned(), json!({ "per_run": 1 }));
        fields.insert("time_saved".to_owned(), json!("5m"));
        let kept = run_of(
            &[("desk", json!([call(1, "t", json!({ "q": "A-1" }))]))],
            json!({ "id": "A-1" }),
        );
        let d = made(&definition, &kept, None).unwrap();
        assert_eq!(d.definition["format"], 2);
        assert_eq!(
            d.definition["hide_values"], true,
            "it hides its runs' values as the workflow did"
        );
        assert!(d.definition.get("budget").is_none() && d.definition.get("time_saved").is_none());
        assert_eq!(
            d.definition["steps"][0]["http"]["url"],
            "https://x.example.com/{{ value.id }}"
        );
    }
}
