// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct mcp`: an MCP server on standard input and output for an AI coding assistant that writes workflows as
//! files. It lists the apps, shows an app, the reference and the schema, checks a file, tests it on its sample, and
//! pushes workflows to a studio as drafts - switched off, never live, never deleted.
//!
//! It is not the workspace's MCP server (`/mcp/<workspace>` of the studio, whose tools are a workspace's workflows):
//! this one runs beside the files, on the machine they are written on. Its own module, so it can be left out of a
//! build. One JSON-RPC message a line each way; standard output carries nothing else.

mod tools;

use std::path::PathBuf;

use clap::Args;
use openduct_flow::mcp::wire::{self, LEGACY, MODERN};
use serde_json::{Map, Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[derive(Debug, Args)]
pub(crate) struct McpArgs {
    /// The folder the files it checks, tests and pushes are in (by default the one it starts in): a file outside it
    /// is refused.
    #[arg(long, default_value = ".")]
    pub root: PathBuf,
    /// The studio push_draft pushes to, as https://flows.example.com. Without it, or without an API token, the
    /// tool is refused.
    #[arg(long, env = "OPENDUCT_STUDIO", value_name = "URL")]
    pub studio: Option<String>,
    /// A file whose first line is the API token (only its owner may read it); otherwise OPENDUCT_TOKEN.
    #[arg(long, env = "OPENDUCT_TOKEN_FILE", value_name = "FILE")]
    pub token_file: Option<PathBuf>,
    /// Send the token over plain HTTP to a studio beyond this machine (inside a private network).
    #[arg(long)]
    pub allow_http: bool,
    /// A folder of apps of your own (`<dir>/<id>/app.yaml`), beside those OpenDuct comes with.
    #[arg(long, env = "OPENDUCT_APPS_DIR")]
    pub apps_dir: Option<PathBuf>,
}

/// What the server tells an assistant when it starts.
const INSTRUCTIONS: &str = "Tools for writing OpenDuct workflows as files. Read reference (and show_app for an \
app) before writing a file; then check_workflow, then test_workflow, and fix what they say until both pass. \
push_draft saves workflows in the studio as drafts, switched off: a person turns them on. Formulas are written only \
between {{ and }}.";

/// The largest message read: a request names a file, it does not carry one.
const MAX_LINE: usize = 1024 * 1024;

pub(crate) async fn run(args: McpArgs) -> Result<(), String> {
    if let Some(dir) = &args.apps_dir {
        openduct_flow::app_files::add_dir(dir)?;
    }
    let server = tools::Server::new(args)?;
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut out = tokio::io::stdout();
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|e| format!("cannot read standard input: {e}"))?
    {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = answer(&server, &line).await {
            let mut text = answer.to_string();
            text.push('\n');
            out.write_all(text.as_bytes())
                .await
                .map_err(|e| format!("cannot write standard output: {e}"))?;
            out.flush()
                .await
                .map_err(|e| format!("cannot write standard output: {e}"))?;
        }
    }
    Ok(())
}

/// The answer to one line: none for a notification or a response.
async fn answer(server: &tools::Server, line: &str) -> Option<Value> {
    if line.len() > MAX_LINE {
        return Some(wire::error(
            &Value::Null,
            wire::INVALID_REQUEST,
            "a message of at most 1 MiB",
            None,
        ));
    }
    let message: Value = match serde_json::from_str(line) {
        Ok(m) => m,
        Err(e) => {
            return Some(wire::error(
                &Value::Null,
                wire::PARSE_ERROR,
                &format!("Parse error: {e}"),
                None,
            ));
        }
    };
    let Some(fields) = message.as_object() else {
        return Some(wire::error(
            &Value::Null,
            wire::INVALID_REQUEST,
            "one JSON-RPC message a line",
            None,
        ));
    };
    // A response to a request this server never sends, or a notification (initialized, cancelled): nothing to say.
    let method = fields.get("method").and_then(Value::as_str)?;
    let id = fields.get("id")?;
    if !(id.is_string() || id.is_i64() || id.is_u64()) {
        return Some(wire::error(
            &Value::Null,
            wire::INVALID_REQUEST,
            "a request's id is a string or an integer",
            None,
        ));
    }
    let params = fields.get("params").cloned().unwrap_or_else(|| json!({}));
    if !params.is_object() {
        return Some(wire::error(id, wire::INVALID_PARAMS, "params: a record", None));
    }
    if method == "initialize" {
        return Some(wire::result(id, initialized(&params)));
    }
    let modern = match params.get("_meta").and_then(|m| m.get(wire::META_VERSION)) {
        None => false,
        Some(v) if v.as_str() == Some(MODERN) => true,
        Some(v) => {
            return Some(wire::error(
                id,
                wire::UNSUPPORTED_VERSION,
                "Unsupported protocol version",
                Some(json!({ "supported": wire::versions(), "requested": v })),
            ));
        }
    };
    let done = match method {
        "server/discover" if modern => Ok(json!({
            "supportedVersions": wire::versions(),
            "capabilities": capabilities(),
            "instructions": INSTRUCTIONS,
        })),
        _ => answered(server, method, &params).await,
    };
    Some(match done {
        Ok(mut result) => {
            if modern && let Some(fields) = result.as_object_mut() {
                fields.insert("resultType".to_owned(), json!("complete"));
                let mut meta = Map::new();
                meta.insert(wire::META_SERVER.to_owned(), wire::implementation());
                fields.insert("_meta".to_owned(), Value::Object(meta));
            }
            wire::result(id, result)
        }
        Err((code, message)) => wire::error(id, code, &message, None),
    })
}

fn capabilities() -> Value {
    json!({ "tools": { "listChanged": false } })
}

/// The earlier protocol's handshake: the version asked for if this server speaks it, else the newest it does.
fn initialized(params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = if LEGACY.contains(&asked) {
        asked
    } else {
        LEGACY.first().copied().unwrap_or(wire::UNNAMED)
    };
    json!({
        "protocolVersion": version,
        "capabilities": capabilities(),
        "serverInfo": wire::implementation(),
        "instructions": INSTRUCTIONS,
    })
}

async fn answered(server: &tools::Server, method: &str, params: &Value) -> Result<Value, (i64, String)> {
    match method {
        "ping" => Ok(json!({})),
        "tools/list" => {
            if params.get("cursor").is_some_and(|c| !c.is_null()) {
                return Err((
                    wire::INVALID_PARAMS,
                    "no such cursor: every tool is on the first page".to_owned(),
                ));
            }
            Ok(json!({ "tools": tools::listed() }))
        }
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return Err((wire::INVALID_PARAMS, "params.name: the tool to call".to_owned()));
            };
            let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            let arguments = match arguments {
                Value::Null => json!({}),
                Value::Object(_) => arguments,
                _ => return Err((wire::INVALID_PARAMS, "params.arguments: a record".to_owned())),
            };
            server.call(name, &arguments).await
        }
        other => {
            let shown: String = other.chars().take(64).collect();
            Err((wire::METHOD_NOT_FOUND, format!("Method not found: {shown}")))
        }
    }
}
