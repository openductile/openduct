// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The building server's tools. Reading ones read the program's own lists, the apps and the templates; checking and
//! testing run this program as `openduct workflow check` and `openduct workflow test` do, in a process of their own
//! (standard output is the server's); pushing sends drafts only.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use openduct_flow::mcp::wire;
use serde_json::{Map, Value, json};

use super::McpArgs;
use crate::studio_client::{Client, StudioArgs};
use crate::workflow_remote::{self, Asked};

/// How long a check or a test run may take.
const RUN_LIMIT: Duration = Duration::from_secs(300);
/// The most of a check's or a test run's output given back.
const MAX_OUTPUT: usize = 200 * 1024;
/// The most apps list_apps gives at once.
const MAX_LISTED: usize = 200;

#[derive(Debug)]
pub(super) struct Server {
    root: PathBuf,
    studio: Option<StudioArgs>,
    apps_dir: Option<PathBuf>,
    exe: PathBuf,
}

/// The tools, as `tools/list` gives them.
pub(super) fn listed() -> Vec<Value> {
    let read = json!({ "readOnlyHint": true, "destructiveHint": false, "openWorldHint": false });
    let text = |said: &str| json!({ "type": "string", "description": said });
    let flag = |said: &str| json!({ "type": "boolean", "description": said });
    let schema = |properties: Value, required: &[&str]| json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false });
    vec![
        json!({
            "name": "list_apps",
            "description": "The apps a workflow's steps and triggers may use: id, name, category and what each does.",
            "inputSchema": schema(json!({ "query": text("Only apps whose id, name, category or description holds this") }), &[]),
            "annotations": read,
        }),
        json!({
            "name": "show_app",
            "description": "One app: its actions with their inputs (kind, needed or not) and what they give, its \
                            credentials, its triggers, and a step to start from.",
            "inputSchema": schema(json!({ "app": text("The app's id"), "json": flag("JSON instead of text") }), &["app"]),
            "annotations": read,
        }),
        json!({
            "name": "reference",
            "description": "What a workflow file may say. No topic: its settings, how formulas are written, the \
                            triggers and the kinds of step. A topic: steps, triggers, apps, one kind of step or \
                            trigger (for_each, schedule) with its settings and a real example, or an app's id.",
            "inputSchema": schema(json!({ "topic": text("steps, triggers, apps, a kind, or an app's id"), "json": flag("JSON instead of text") }), &[]),
            "annotations": read,
        }),
        json!({
            "name": "get_schema",
            "description": "The JSON Schema of a workflow file. No app: every setting, trigger and kind of step, \
                            without the apps'. An app: its step's and its trigger's. write_to: the whole schema, \
                            written to a .json file for the editor.",
            "inputSchema": schema(json!({
                "app": text("An app's id"),
                "write_to": text("A new .json file, under the server's folder, to write the whole schema to"),
            }), &[]),
            "annotations": json!({ "readOnlyHint": false, "destructiveHint": false, "openWorldHint": false }),
        }),
        json!({
            "name": "check_workflow",
            "description": "openduct workflow check: the file's trigger, every step and every formula checked, \
                            without running it, and what to look at before it goes live.",
            "inputSchema": schema(json!({ "file": text("The workflow file, under the server's folder") }), &["file"]),
            "annotations": read,
        }),
        json!({
            "name": "test_workflow",
            "description": "openduct workflow test: the file run on its sample (or on input), sending nothing - \
                            each run step by step - or, with cases, on its kept cases.",
            "inputSchema": schema(json!({
                "file": text("The workflow file, under the server's folder"),
                "input": { "description": "A record to run it on, or a list of them, in place of its sample" },
                "cases": flag("Run its kept cases instead, each compared with what it expects"),
            }), &["file"]),
            "annotations": read,
        }),
        json!({
            "name": "push_draft",
            "description": "Save workflows in the studio as drafts, switched off: a new one is made off, one that \
                            is off gets a new version, and one that is live is refused (its new version would run \
                            at once). Nothing is turned on and nothing is deleted; a person turns a draft on in the \
                            studio. Needs the server started with a studio and an API token.",
            "inputSchema": schema(json!({
                "path": text("A workflow file, or a folder of them, under the server's folder (by default workflows)"),
                "dry_run": flag("Say what would change, and change nothing"),
            }), &[]),
            "annotations": json!({ "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": true }),
        }),
    ]
}

/// A tool's answer: text, and whether it failed.
fn said(text: impl Into<String>, failed: bool) -> Value {
    json!({ "content": [{ "type": "text", "text": text.into() }], "isError": failed })
}

impl Server {
    pub(super) fn new(args: McpArgs) -> Result<Self, String> {
        let root = args
            .root
            .canonicalize()
            .map_err(|e| format!("cannot open the folder {}: {e}", args.root.display()))?;
        let exe = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
        let studio = args.studio.map(|studio| StudioArgs {
            studio,
            token_file: args.token_file,
            allow_http: args.allow_http,
            json: false,
        });
        Ok(Self {
            root,
            studio,
            apps_dir: args.apps_dir,
            exe,
        })
    }

    pub(super) async fn call(&self, name: &str, arguments: &Value) -> Result<Value, (i64, String)> {
        let text = |key: &str| arguments.get(key).and_then(Value::as_str);
        let flag = |key: &str| arguments.get(key).and_then(Value::as_bool).unwrap_or(false);
        let done = match name {
            "list_apps" => Ok(apps_listed(text("query"))),
            "show_app" => match text("app") {
                Some(app) => crate::reference::app_text(app, flag("json")),
                None => Err("app: the app's id".to_owned()),
            },
            "reference" => crate::reference::text(text("topic"), flag("json")),
            "get_schema" => self.schema(text("app"), text("write_to")),
            "check_workflow" => match text("file") {
                Some(file) => self.checked(file).await,
                None => Err("file: the workflow file".to_owned()),
            },
            "test_workflow" => match text("file") {
                Some(file) => self.tested(file, arguments.get("input"), flag("cases")).await,
                None => Err("file: the workflow file".to_owned()),
            },
            "push_draft" => {
                self.pushed(text("path").unwrap_or("workflows"), flag("dry_run"))
                    .await
            }
            other => {
                let shown: String = other.chars().take(128).collect();
                return Err((wire::INVALID_PARAMS, format!("Unknown tool: {shown}")));
            }
        };
        Ok(match done {
            Ok(text) => said(text, false),
            Err(text) => said(text, true),
        })
    }

    /// A path the assistant gave, under the server's folder: refused when it is not there or leads outside.
    fn inside(&self, given: &str) -> Result<PathBuf, String> {
        let path = self.root.join(given);
        let found = path
            .canonicalize()
            .map_err(|e| format!("{given}: cannot open it: {e}"))?;
        if !found.starts_with(&self.root) {
            return Err(format!(
                "{given}: outside the folder this server works in ({})",
                self.root.display()
            ));
        }
        Ok(found)
    }

    fn schema(&self, app: Option<&str>, write_to: Option<&str>) -> Result<String, String> {
        let whole = openduct_flow::file_schema::workflow();
        if let Some(target) = write_to {
            return self.schema_written(&whole, target);
        }
        let shown = match app {
            Some(id) => of_app(&whole, id)?,
            None => without_apps(whole),
        };
        serde_json::to_string(&shown).map_err(|e| e.to_string())
    }

    fn schema_written(&self, whole: &Value, target: &str) -> Result<String, String> {
        let path = Path::new(target);
        let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
            return Err(format!("write_to: {target} is not a file's path"));
        };
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            return Err("write_to: a .json file".to_owned());
        }
        let folder = self.inside(if parent.as_os_str().is_empty() {
            "."
        } else {
            parent.to_str().unwrap_or(".")
        })?;
        let file = folder.join(name);
        if file.exists() {
            // A link there leads where it leads: it must stay under the folder too.
            let name = name.to_str().unwrap_or_default();
            self.inside(&folder.join(name).display().to_string())?;
        }
        let ours = std::fs::read_to_string(&file)
            .map(|t| t.contains("\"title\":\"OpenDuct workflow file"))
            .unwrap_or(true);
        if file.exists() && !ours {
            return Err(format!(
                "write_to: {target} is there already, and is not a schema this program wrote: nothing written"
            ));
        }
        let text = serde_json::to_string(whole).map_err(|e| e.to_string())?;
        std::fs::write(&file, format!("{text}\n"))
            .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        Ok(format!(
            "wrote {} ({} bytes). A YAML file names it on its first line: # yaml-language-server: $schema=<its \
             path from the file>",
            file.display(),
            text.len() + 1
        ))
    }

    async fn checked(&self, file: &str) -> Result<String, String> {
        let path = self.inside(file)?;
        let args = vec!["workflow".into(), "check".into(), path.display().to_string()];
        self.openduct(args).await
    }

    async fn tested(&self, file: &str, input: Option<&Value>, cases: bool) -> Result<String, String> {
        let path = self.inside(file)?;
        let mut args = vec!["workflow".into(), "test".into(), path.display().to_string()];
        if cases {
            args.push("--cases".into());
        }
        let Some(input) = input.filter(|v| !v.is_null()) else {
            return self.openduct(args).await;
        };
        let records = match input {
            Value::Array(list) => list.clone(),
            one => vec![one.clone()],
        };
        let lines: Vec<String> = records.iter().map(Value::to_string).collect();
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let held = std::env::temp_dir().join(format!(
            "openduct-mcp-input-{}-{}.jsonl",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&held, lines.join("\n")).map_err(|e| format!("cannot keep the input: {e}"))?;
        args.extend(["--input".into(), held.display().to_string()]);
        let done = self.openduct(args).await;
        let _ = std::fs::remove_file(&held);
        done
    }

    /// This program run with `args` in the server's folder: what it wrote, and whether it passed.
    async fn openduct(&self, args: Vec<String>) -> Result<String, String> {
        let mut command = std::process::Command::new(&self.exe);
        command
            .args(&args)
            .current_dir(&self.root)
            .env_remove("OPENDUCT_TOKEN")
            .env_remove("OPENDUCT_TOKEN_FILE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = &self.apps_dir {
            command.env("OPENDUCT_APPS_DIR", dir);
        }
        tokio::task::spawn_blocking(move || ran(command))
            .await
            .map_err(|e| format!("the run stopped: {e}"))?
    }

    async fn pushed(&self, given: &str, dry_run: bool) -> Result<String, String> {
        let Some(studio) = &self.studio else {
            return Err(
                "push_draft needs a studio: start openduct mcp with --studio <address> (or \
                        OPENDUCT_STUDIO) and an API token in OPENDUCT_TOKEN or --token-file"
                    .to_owned(),
            );
        };
        let path = self.inside(given)?;
        let files = if path.is_dir() {
            workflow_remote::read_folder(&path)?
        } else {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_owned();
            vec![workflow_remote::read_file(&path, &name)?]
        };
        let client = Client::new(studio)?;
        let asked = Asked {
            draft: true,
            dry_run,
            ..Asked::default()
        };
        match workflow_remote::push_files(&client, &files, asked).await {
            Ok(body) => Ok(workflow_remote::plan_said(&body).join("\n")),
            Err(failure) => Err(workflow_remote::refusal_said(&failure)),
        }
    }
}

/// A process run to its end, or stopped after [`RUN_LIMIT`]: its output, standard error after standard output.
fn ran(mut command: std::process::Command) -> Result<String, String> {
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot start openduct: {e}"))?;
    let drain = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let out = drain(child.stdout.take().map(|p| Box::new(p) as _));
    let err = drain(child.stderr.take().map(|p| Box::new(p) as _));
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > RUN_LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "stopped after {}s: the run took too long",
                    RUN_LIMIT.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(format!("cannot wait for openduct: {e}")),
        }
    };
    let mut text = out.join().unwrap_or_default();
    text.push_str(&err.join().unwrap_or_default());
    if text.len() > MAX_OUTPUT {
        let mut end = MAX_OUTPUT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n(the rest left out)");
    }
    if status.success() { Ok(text) } else { Err(text) }
}

fn apps_listed(query: Option<&str>) -> String {
    let wanted = query.map(str::to_lowercase).unwrap_or_default();
    let mut all = openduct_flow::app_files::all();
    all.sort_by(|a, b| a.id.cmp(&b.id));
    let found: Vec<String> = all
        .iter()
        .filter(|a| {
            wanted.is_empty()
                || [&a.id, &a.name, &a.category, &a.description]
                    .iter()
                    .any(|t| t.to_lowercase().contains(&wanted))
        })
        .map(|a| format!("{} - {} ({}): {}", a.id, a.name, a.category, a.description.trim()))
        .collect();
    if found.is_empty() {
        return "no app matches: try another word".to_owned();
    }
    let more = found.len().saturating_sub(MAX_LISTED);
    let mut lines: Vec<String> = found.into_iter().take(MAX_LISTED).collect();
    if more > 0 {
        lines.push(format!("and {more} more: give a query to narrow the list"));
    }
    lines.join("\n")
}

/// The schema without the apps' steps and triggers: what every workflow file shares.
fn without_apps(mut schema: Value) -> Value {
    let Some(defs) = schema.get_mut("definitions").and_then(Value::as_object_mut) else {
        return schema;
    };
    let apps: Vec<String> = defs
        .keys()
        .filter(|k| k.starts_with("app-") || k.starts_with("trigger-"))
        .cloned()
        .collect();
    for key in &apps {
        defs.remove(key);
    }
    let gone = |v: &Value| {
        v.get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix("#/definitions/"))
            .is_some_and(|d| apps.iter().any(|a| a == d))
    };
    for at in ["/step", "/trigger/else"] {
        let Some(part) = defs_at(defs, at) else {
            continue;
        };
        let removed: Vec<String> = part
            .get("properties")
            .and_then(Value::as_object)
            .map(|p| {
                p.iter()
                    .filter(|(_, v)| gone(v))
                    .map(|(k, _)| k.clone())
                    .collect()
            })
            .unwrap_or_default();
        if let Some(properties) = part.get_mut("properties").and_then(Value::as_object_mut) {
            properties.retain(|k, _| !removed.contains(k));
        }
        if let Some(one_of) = part.get_mut("oneOf").and_then(Value::as_array_mut) {
            one_of.retain(|choice| {
                !choice["required"].as_array().is_some_and(|r| {
                    r.iter()
                        .any(|k| k.as_str().is_some_and(|k| removed.iter().any(|g| g == k)))
                })
            });
        }
        let note = "An app's step or trigger is under the app's id: get_schema with app gives its schema.";
        if let Some(fields) = part.as_object_mut() {
            fields.insert("description".to_owned(), json!(note));
        }
    }
    schema
}

fn defs_at<'a>(defs: &'a mut Map<String, Value>, at: &str) -> Option<&'a mut Value> {
    let mut parts = at.trim_start_matches('/').split('/');
    let first = defs.get_mut(parts.next()?)?;
    parts.try_fold(first, |v, p| v.get_mut(p))
}

/// An app's step and trigger, as the schema holds them.
fn of_app(schema: &Value, id: &str) -> Result<Value, String> {
    let defs = &schema["definitions"];
    let step = defs.get(format!("app-{id}"));
    let trigger = defs.get(format!("trigger-{id}"));
    if step.is_none() && trigger.is_none() {
        let shown: String = id.chars().take(64).collect();
        return Err(format!(
            "{shown}: no app of that id has actions or triggers (list_apps)"
        ));
    }
    Ok(json!({ "app": id, "step": step, "trigger": trigger }))
}
