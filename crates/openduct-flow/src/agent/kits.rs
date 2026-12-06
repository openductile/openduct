// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The tools an agent has beside its steps:
//!
//! - `think`: a place to write its reasoning down before it acts or answers. It changes and fetches nothing; what
//!   the model writes stays in the step's transcript, as every tool call does.
//! - `mcp_server`: every tool an MCP server offers - or those `include` names, or all but those `exclude` names -
//!   listed when the run starts, each called on one session with the server for the step's turns.
//!
//! ```yaml
//! tools:
//!   - think
//!   - mcp_server: { url: https://tools.example.com/mcp, credential: tools-token, exclude: [delete_item] }
//! ```

use std::time::Duration;

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use super::{Pending, Tool, ToolDef, ToolKind, ToolSpec};
use crate::apps::Credential;
use crate::mcp::{Reached, Server, Session};
use crate::run::Effects;
use crate::template::Template;

/// The think tool's name, unless the agent names it otherwise.
pub const THINK: &str = "think";
const THINK_DESCRIPTION: &str = "Think before you act or answer: write down what you know, what the rules ask, what \
     the tools have told you so far, and what to do next. It changes nothing and fetches nothing. Use it when a step \
     needs care - checking a request against the rules, weighing what tools gave back, planning several calls.";
/// The longest thought the model may write at once.
const MAX_THOUGHT: u64 = 20_000;
/// The most names an `include` or `exclude` lists.
const MAX_NAMES: usize = 200;
/// The most tools an agent has in all, its servers' included.
pub(crate) const MAX_ALL_TOOLS: usize = 128;
const MCP_TIME: Duration = Duration::from_secs(30);
const MAX_MCP_TIME: Duration = Duration::from_secs(300);

/// An MCP server whose tools an agent has.
#[derive(Debug, Clone)]
pub struct McpServerDef {
    pub url: Template,
    /// The credential it signs in with (bearer, header or basic), by name.
    pub credential: Option<String>,
    /// Only these of its tools, by the server's names; none: all.
    pub include: Vec<String>,
    /// All of its tools but these.
    pub exclude: Vec<String>,
    /// Its tools only read: a preview calls them all (otherwise only those the server marks as only reading).
    pub read_only: bool,
    pub timeout: Duration,
}

/// One of the agent's `tools` read, when it is a think tool or an MCP server; `None` when it is a step's tool.
pub(crate) fn read(
    entry: &Json,
    at: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<Option<ToolDef>, String> {
    let t = match entry {
        Json::String(name) if name == THINK => return Ok(Some(think(THINK, THINK_DESCRIPTION))),
        Json::String(other) => {
            return Err(format!(
                "{at}: {other:?} is not a tool written as a word (think is); a tool is a name, a description and the \
                 step it runs"
            ));
        }
        Json::Object(t) => t,
        _ => return Ok(None),
    };
    if t.contains_key("think") {
        if let Some(k) = t
            .keys()
            .find(|k| !matches!(k.as_str(), "think" | "name" | "description"))
        {
            return Err(format!(
                "{at}.{k}: not a setting of the think tool (name, description)"
            ));
        }
        if !matches!(
            t.get("think"),
            Some(Json::Bool(true) | Json::Null) | Some(Json::Object(_))
        ) {
            return Err(format!("{at}.think: true"));
        }
        let name = t.get("name").and_then(Json::as_str).unwrap_or(THINK);
        let description = t
            .get("description")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .unwrap_or(THINK_DESCRIPTION);
        return Ok(Some(think(name, description)));
    }
    let Some(server) = t.get("mcp_server") else {
        return Ok(None);
    };
    if let Some(k) = t.keys().find(|k| *k != "mcp_server") {
        return Err(format!(
            "{at}.{k}: an MCP server's tools have their own names and descriptions - mcp_server stands alone"
        ));
    }
    let at = format!("{at}.mcp_server");
    let s = server
        .as_object()
        .ok_or_else(|| format!("{at}: url, credential, include or exclude, read_only, timeout"))?;
    Ok(Some(ToolDef {
        spec: ToolSpec {
            name: String::new(),
            description: String::new(),
            parameters: json!({}),
        },
        does: ToolKind::McpServer(Box::new(server_def(s, &at, template)?)),
    }))
}

fn think(name: &str, description: &str) -> ToolDef {
    ToolDef {
        spec: ToolSpec {
            name: name.to_owned(),
            description: description.to_owned(),
            parameters: json!({
                "type": "object",
                "properties": { "thought": {
                    "type": "string", "maxLength": MAX_THOUGHT, "description": "Your reasoning, in plain words.",
                } },
                "required": ["thought"],
                "additionalProperties": false,
            }),
        },
        does: ToolKind::Think,
    }
}

fn server_def(
    s: &Map<String, Json>,
    at: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<McpServerDef, String> {
    if let Some(k) = s.keys().find(|k| {
        !matches!(
            k.as_str(),
            "url" | "credential" | "include" | "exclude" | "read_only" | "timeout"
        )
    }) {
        return Err(format!(
            "{at}.{k}: not a setting of an MCP server's tools (url, credential, include, exclude, read_only, timeout)"
        ));
    }
    let url = template(
        s.get("url")
            .ok_or_else(|| format!("{at}.url: the server's MCP address"))?,
        &format!("{at}.url"),
    )?;
    let names = |key: &str| -> Result<Vec<String>, String> {
        match s.get(key) {
            None | Some(Json::Null) => Ok(Vec::new()),
            Some(Json::Array(list)) if list.len() <= MAX_NAMES => list
                .iter()
                .map(|n| {
                    n.as_str()
                        .filter(|n| !n.trim().is_empty() && n.len() <= 128)
                        .map(str::to_owned)
                        .ok_or_else(|| format!("{at}.{key}: the server's names for its tools"))
                })
                .collect(),
            Some(_) => Err(format!(
                "{at}.{key}: a list of at most {MAX_NAMES} of the server's names for its tools"
            )),
        }
    };
    let include = names("include")?;
    let exclude = names("exclude")?;
    if !include.is_empty() && !exclude.is_empty() {
        return Err(format!(
            "{at}: include or exclude - the tools it may use, or those it may not - not both"
        ));
    }
    let timeout = match s.get("timeout") {
        None | Some(Json::Null) => MCP_TIME,
        Some(Json::String(t)) => crate::model::duration(t)
            .filter(|d| !d.is_zero() && *d <= MAX_MCP_TIME)
            .ok_or_else(|| format!("{at}.timeout: a time of at most 5m, as 30s"))?,
        Some(_) => return Err(format!("{at}.timeout: a time of at most 5m, as 30s")),
    };
    Ok(McpServerDef {
        url,
        credential: s
            .get("credential")
            .and_then(Json::as_str)
            .filter(|c| !c.trim().is_empty())
            .map(str::to_owned),
        include,
        exclude,
        read_only: match s.get("read_only") {
            None | Some(Json::Null) => false,
            Some(Json::Bool(b)) => *b,
            Some(_) => return Err(format!("{at}.read_only: true or false")),
        },
        timeout,
    })
}

/// The think tool in a run: what the model wrote is kept in the transcript; it is told so.
pub(crate) struct ThinkTool<'a> {
    pub(crate) spec: &'a ToolSpec,
}

impl Tool for ThinkTool<'_> {
    fn spec(&self) -> &ToolSpec {
        self.spec
    }

    fn call<'b>(&'b self, _args: Value) -> Pending<'b> {
        Box::pin(async { Ok(Value::from_json(&json!({ "noted": true }))) })
    }
}

/// An MCP server's tools in a run: one session for the step's turns, and the tools it listed.
pub(crate) struct McpServerTools<'e> {
    session: tokio::sync::Mutex<Session<'e>>,
    /// What the model is told of each, its name on the server, and whether a preview may call it.
    tools: Vec<(ToolSpec, String, bool)>,
}

/// A tool of an MCP server, as the agent's turns call it.
pub(crate) struct McpTool<'s, 'e> {
    server: &'s McpServerTools<'e>,
    at: usize,
}

impl<'e> McpServerTools<'e> {
    /// The server's tools, listed now; `None` in a test run, which sends nothing and so lists nothing.
    pub(crate) async fn open(
        effects: &'e dyn Effects,
        def: &McpServerDef,
        env: &Env<'_>,
    ) -> Result<Option<Self>, String> {
        let url = def.url.render(env).map_err(|e| format!("mcp_server.url: {e}"))?;
        let credential: Option<Credential> = match &def.credential {
            None => None,
            Some(name) => {
                let c = effects.credential(name)?;
                if !matches!(c.kind.as_str(), "bearer" | "header" | "basic" | "test") {
                    return Err(format!(
                        "{name} is a {} credential: an MCP server takes a bearer, header or basic one",
                        c.kind
                    ));
                }
                Some(c)
            }
        };
        let mut session = Session::new(
            effects,
            Server {
                url: url.clone(),
                credential,
                timeout: def.timeout,
            },
        );
        let listed = match session
            .tools()
            .await
            .map_err(|e| format!("the MCP server at {url}: {e}"))?
        {
            Reached::NotSent(_) => return Ok(None),
            Reached::Answered(listed) => listed,
        };
        for name in def.include.iter().chain(&def.exclude) {
            if !listed.iter().any(|t| &t.name == name) {
                return Err(format!("the MCP server at {url} offers no tool {name:?}"));
            }
        }
        let tools = listed
            .into_iter()
            .filter(|t| def.include.is_empty() || def.include.contains(&t.name))
            .filter(|t| !def.exclude.contains(&t.name))
            .map(|t| {
                let description = match (t.description.trim(), &t.title) {
                    ("", Some(title)) => title.clone(),
                    ("", None) => format!("The tool {} of an MCP server.", t.name),
                    (d, _) => d.to_owned(),
                };
                let reads = def.read_only
                    || t.annotations
                        .get("readOnlyHint")
                        .and_then(Json::as_bool)
                        .unwrap_or(false);
                let parameters = match t.input_schema {
                    Json::Object(_) => t.input_schema,
                    _ => json!({ "type": "object", "properties": {} }),
                };
                let spec = ToolSpec {
                    name: model_name(&t.name),
                    description: description.chars().take(4_000).collect(),
                    parameters,
                };
                (spec, t.name, reads)
            })
            .collect();
        Ok(Some(Self {
            session: tokio::sync::Mutex::new(session),
            tools,
        }))
    }

    /// Its tools, as the agent's turns call them.
    pub(crate) fn tools(&self) -> Vec<McpTool<'_, 'e>> {
        (0..self.tools.len())
            .map(|at| McpTool { server: self, at })
            .collect()
    }

    /// Ends the session, so the server may forget it.
    pub(crate) async fn close(self) {
        self.session.into_inner().close().await;
    }
}

/// A tool's name as a model takes it: letters, digits, `_` and `-`, at most 64.
fn model_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect()
}

impl Tool for McpTool<'_, '_> {
    fn spec(&self) -> &ToolSpec {
        self.server
            .tools
            .get(self.at)
            .map_or(&NO_SPEC, |(spec, _, _)| spec)
    }

    fn call<'b>(&'b self, args: Value) -> Pending<'b> {
        Box::pin(async move {
            let (_, name, reads) = self.server.tools.get(self.at).ok_or("no such tool")?;
            let arguments = match serde_json::from_str::<Json>(&args.to_json()).unwrap_or(Json::Null) {
                Json::Null => json!({}),
                record => record,
            };
            let answer = self
                .server
                .session
                .lock()
                .await
                .call(name, &arguments, *reads)
                .await?;
            match answer {
                Reached::NotSent(shown) => Ok(shown),
                Reached::Answered(a) if a.is_error => {
                    let said: String = a.text.chars().take(2_000).collect();
                    Err(if said.trim().is_empty() {
                        format!("the tool {name} failed, saying nothing more")
                    } else {
                        format!("the tool {name} failed: {said}")
                    })
                }
                Reached::Answered(a) => Ok(Value::from_json(&a.value())),
            }
        })
    }
}

static NO_SPEC: std::sync::LazyLock<ToolSpec> = std::sync::LazyLock::new(|| ToolSpec {
    name: String::new(),
    description: String::new(),
    parameters: json!({}),
});

/// Every tool's name once: two of one name (a step's and a server's, or two servers') are an error that says how to
/// part them.
pub(crate) fn check_names(names: &[&str]) -> Result<(), String> {
    if names.len() > MAX_ALL_TOOLS {
        return Err(format!(
            "the agent has {} tools with its MCP servers', and it takes at most {MAX_ALL_TOOLS}: name the ones it may \
             use with include, or leave some out with exclude",
            names.len()
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for name in names {
        if !seen.insert(*name) {
            return Err(format!(
                "two of the agent's tools are named {name:?}: leave one out with an MCP server's exclude"
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn read_it(entry: &Json) -> Result<Option<ToolDef>, String> {
        read(entry, "steps[0].agent.tools[0]", &|v, a| {
            Template::compile(v.as_str().ok_or_else(|| format!("{a}: text"))?, "cel")
                .map_err(|e| format!("{a}: {e}"))
        })
    }

    #[test]
    fn think_is_a_word_or_a_tool_named_otherwise_and_mcp_server_stands_alone() {
        let t = read_it(&json!("think")).unwrap().unwrap();
        assert_eq!(t.spec.name, "think");
        assert!(matches!(t.does, ToolKind::Think));
        assert_eq!(t.spec.parameters["required"], json!(["thought"]));
        let named = read_it(&json!({ "think": true, "name": "plan", "description": "Plan first." }))
            .unwrap()
            .unwrap();
        assert_eq!(
            (named.spec.name.as_str(), named.spec.description.as_str()),
            ("plan", "Plan first.")
        );
        assert!(
            read_it(&json!("thinking"))
                .unwrap_err()
                .contains("not a tool written as a word")
        );
        assert!(read_it(&json!({ "think": true, "http": {} })).is_err());
        assert!(
            read_it(&json!({ "name": "x", "description": "y", "http": {} }))
                .unwrap()
                .is_none()
        );

        let server = read_it(
            &json!({ "mcp_server": { "url": "https://tools.example.com/mcp", "exclude": ["drop"] } }),
        )
        .unwrap()
        .unwrap();
        let ToolKind::McpServer(def) = server.does else {
            panic!("not a server")
        };
        assert_eq!(def.exclude, vec!["drop".to_owned()]);
        assert_eq!(def.timeout, MCP_TIME);
        for (wrong, said) in [
            (
                json!({ "mcp_server": { "url": "u" }, "name": "x" }),
                "mcp_server stands alone",
            ),
            (json!({ "mcp_server": {} }), "url: the server's MCP address"),
            (
                json!({ "mcp_server": { "url": "u", "include": ["a"], "exclude": ["b"] } }),
                "not both",
            ),
            (
                json!({ "mcp_server": { "url": "u", "timeout": "1h" } }),
                "at most 5m",
            ),
            (
                json!({ "mcp_server": { "url": "u", "tool": "a" } }),
                "tool: not a setting",
            ),
        ] {
            let e = read_it(&wrong).unwrap_err();
            assert!(e.contains(said), "{wrong}: {e}");
        }
    }

    #[test]
    fn a_tool_s_name_is_made_one_a_model_takes_and_names_are_kept_apart() {
        assert_eq!(model_name("files.read/all"), "files_read_all");
        assert_eq!(model_name(&"a".repeat(80)).len(), 64);
        assert!(check_names(&["a", "b"]).is_ok());
        assert!(check_names(&["a", "a"]).unwrap_err().contains("named \"a\""));
        let many: Vec<String> = (0..=MAX_ALL_TOOLS).map(|i| format!("t{i}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(check_names(&many).unwrap_err().contains("at most 128"));
    }
}
