// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Commands: a program run on the machine OpenDuct runs on (`command`), and a command run on another server over SSH
//! (`ssh`).
//!
//! **Off unless the installation's admin turns it on.** A `command` step runs nothing unless OpenDuct was started
//! with `--allow-commands`, and then only the programs the admin named (`--command df=/bin/df`): a step names a
//! program by the admin's name for it, never by a path. A `script` runs only through a shell the admin named
//! (`--script-shell sh=/bin/sh`). An `ssh` step reaches only a server whose host key its credential holds, unless the
//! admin lets a key seen the first time be kept (`--ssh-trust-first-use`).
//!
//! **Values never become a command line.** A local program is started directly with its arguments as a list: no
//! shell reads them, so a value holding `; rm -rf /` is one argument and nothing more. A script's text takes no
//! `{{ }}`: values reach it as arguments (`$1`, `$2`) or named variables. Over SSH, where the server's shell reads
//! one line, the command is a plain word and every argument is quoted whole for that shell.
//!
//! **Bounded.** Each run has a time, a size its output is kept to, and - a local one, on Linux - a memory limit. A
//! local program starts with a clean environment: nothing of OpenDuct's own, only the variables the step names, a
//! credential's field among them when the step says which.
//!
//! **Runs that only look.** A test run and a preview run nothing: the step says what it would run, or gives the
//! `sample` it was written with. As an agent's tool, each call waits for a person to approve it first, unless the
//! admin turned that off (`--agent-commands-unapproved`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use openduct_expr::{Compiled, Env, Value};
use serde_json::{Value as Json, json};

use crate::approval::{APPROVAL_TIME, Ask};
use crate::run::Effects;
use crate::template::Template;

mod local;
mod remote;
pub(crate) mod settings;

/// How long a command runs, by default and at most.
pub(crate) const TIME: Duration = Duration::from_secs(30);
pub(crate) const MOST_TIME: Duration = Duration::from_secs(600);
/// How much of each of a command's outputs is kept, by default and at most, in bytes.
pub(crate) const OUTPUT: usize = 1024 * 1024;
pub(crate) const MOST_OUTPUT: usize = 8 * 1024 * 1024;
/// The memory a local command may use, by default and at most, in bytes (Linux).
pub(crate) const MEMORY: u64 = 1024 * 1024 * 1024;
pub(crate) const MOST_MEMORY: u64 = 64 * 1024 * 1024 * 1024;
/// The most arguments, the longest one, and the most of them all together, in bytes.
pub(crate) const MAX_ARGS: usize = 100;
pub(crate) const MAX_ARG: usize = 32 * 1024;
pub(crate) const MAX_ARGS_BYTES: usize = 128 * 1024;
/// The largest input a command reads, and the longest script, in bytes.
pub(crate) const MAX_INPUT: usize = 512 * 1024;
pub(crate) const MAX_SCRIPT: usize = 64 * 1024;
/// The most variables a command is given, and the longest value of one, in bytes.
pub(crate) const MAX_VARIABLES: usize = 50;
pub(crate) const MAX_VARIABLE: usize = 32 * 1024;

/// What the installation's admin allows of commands.
#[derive(Debug, Clone, Default)]
pub struct Commands {
    /// Whether `command` steps run at all.
    enabled: bool,
    /// The programs a step may name, each by the admin's name for it.
    programs: Vec<(String, PathBuf)>,
    /// The shells a `script` may run through, each by its name (`sh`, `bash`, `powershell`).
    shells: Vec<(String, PathBuf)>,
    /// Whether an `ssh` step keeps a host key it sees the first time (otherwise the credential must hold it).
    pub ssh_trust_first_use: bool,
    /// Whether an agent's calls of these steps run without a person's approval.
    pub tools_unapproved: bool,
}

/// The names of the shells a script is written for.
pub(crate) const SHELLS: &[&str] = &["sh", "bash", "powershell"];

fn named(given: &[String], flag: &str, example: &str) -> Result<Vec<(String, PathBuf)>, String> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for one in given.iter().map(|g| g.trim()).filter(|g| !g.is_empty()) {
        let (name, path) = one
            .split_once('=')
            .ok_or_else(|| format!("{flag} {one:?}: name=path, as {example}"))?;
        let name = name.trim();
        if name.is_empty()
            || name.len() > 64
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!(
                "{flag} {one:?}: a name of letters, digits, - and _, at most 64"
            ));
        }
        if out.iter().any(|(n, _)| n == name) {
            return Err(format!("{flag}: {name} is given twice"));
        }
        let path = std::path::Path::new(path.trim());
        if !path.is_absolute() {
            return Err(format!(
                "{flag} {one:?}: the program from the top of the disk, as {example}"
            ));
        }
        let path =
            std::fs::canonicalize(path).map_err(|e| format!("{flag} {one:?}: cannot be found ({e})"))?;
        if !path.is_file() {
            return Err(format!("{flag} {one:?}: not a program"));
        }
        out.push((name.to_owned(), path));
    }
    Ok(out)
}

impl Commands {
    /// What the admin gave: whether commands run (`--allow-commands`), the programs (`--command name=path`) and the
    /// shells scripts run through (`--script-shell sh=/bin/sh`). Programs or shells given without the switch are a
    /// mistake said at once, not a list that silently does nothing.
    pub fn parse(enabled: bool, programs: &[String], shells: &[String]) -> Result<Self, String> {
        let programs = named(programs, "--command", "df=/bin/df")?;
        let shells = named(shells, "--script-shell", "sh=/bin/sh")?;
        if let Some((name, _)) = shells.iter().find(|(n, _)| !SHELLS.contains(&n.as_str())) {
            return Err(format!(
                "--script-shell {name}: a shell is one of {}",
                SHELLS.join(", ")
            ));
        }
        if !enabled && (!programs.is_empty() || !shells.is_empty()) {
            return Err(
                "--command and --script-shell allow nothing without --allow-commands: give it too, or neither"
                    .to_owned(),
            );
        }
        Ok(Self {
            enabled,
            programs,
            shells,
            ssh_trust_first_use: false,
            tools_unapproved: false,
        })
    }

    /// Whether `command` steps run here.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The programs' names.
    pub fn programs(&self) -> Vec<&str> {
        self.programs.iter().map(|(n, _)| n.as_str()).collect()
    }

    /// The shells' names.
    pub fn shells(&self) -> Vec<&str> {
        self.shells.iter().map(|(n, _)| n.as_str()).collect()
    }

    fn refused(&self) -> Option<String> {
        (!self.enabled).then(|| {
            "commands are off on this installation: its admin starts OpenDuct with --allow-commands and names each \
             program (--command name=/path/to/program)"
                .to_owned()
        })
    }

    pub(crate) fn program(&self, name: &str) -> Result<&PathBuf, String> {
        if let Some(off) = self.refused() {
            return Err(off);
        }
        self.programs
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p)
            .ok_or_else(|| {
                if self.programs.is_empty() {
                    format!(
                        "{name:?} is not a program this installation allows: it allows none (its admin adds \
                         --command {name}=/path/to/program)"
                    )
                } else {
                    format!(
                        "{name:?} is not a program this installation allows: it allows {}",
                        self.programs().join(", ")
                    )
                }
            })
    }

    pub(crate) fn shell(&self, name: &str) -> Result<&PathBuf, String> {
        if let Some(off) = self.refused() {
            return Err(off);
        }
        self.shells
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p)
            .ok_or_else(|| {
                format!(
                    "scripts in {name} are not allowed on this installation: its admin adds --script-shell \
                     {name}=/path/to/{name}"
                )
            })
    }
}

/// What a real run's commands may use: the admin's list, the folders a command may work in, and whether an `ssh` step
/// may reach this machine's own network.
#[derive(Debug, Clone, Default)]
pub struct Local {
    pub commands: Arc<Commands>,
    pub roots: Arc<crate::storage::Roots>,
    pub allow_private: bool,
}

/// What a run's `command` and `ssh` steps may do.
#[derive(Debug, Clone, Copy)]
pub enum Reach<'a> {
    /// A test run or a preview: nothing runs; each step says what it would run.
    Shown,
    /// A real run.
    Live(&'a Local),
}

/// The arguments of a command: each a template, or one expression that gives the list.
#[derive(Debug, Clone)]
pub enum Args {
    Each(Vec<Template>),
    List(Compiled),
}

/// What runs: a program with arguments, or a script through a shell.
#[derive(Debug, Clone)]
pub enum What {
    /// A local program by the admin's name for it; over SSH, the command as a plain word.
    Program(String),
    Script {
        shell: &'static str,
        text: String,
    },
}

/// What every command has.
#[derive(Debug, Clone)]
pub struct Common {
    pub what: What,
    pub args: Args,
    /// What the command reads on its standard input.
    pub input: Option<Template>,
    pub timeout: Duration,
    pub max_output: usize,
    /// An exit code other than 0 fails the step (unless false: the result holds it either way).
    pub fail_on_exit: bool,
    /// What a test run gives instead of running it.
    pub sample: Option<Json>,
    /// Called by an agent: a person approves each call first.
    pub tool: bool,
}

/// A `command` step, as read.
#[derive(Debug, Clone)]
pub struct CommandStep {
    pub common: Common,
    /// The folder it works in: one of the admin's, and a path inside it. None: an empty folder made for the run.
    pub root: Option<String>,
    pub folder: Option<Template>,
    pub env: Vec<(String, Template)>,
    /// Variables that hold a credential's field: the variable, the credential, the field.
    pub secrets: Vec<(String, String, String)>,
    pub memory: u64,
}

/// An `ssh` step, as read.
#[derive(Debug, Clone)]
pub struct SshStep {
    pub common: Common,
    pub credential: String,
}

#[derive(Debug, Clone)]
pub enum ShellStep {
    Command(Box<CommandStep>),
    Ssh(Box<SshStep>),
}

impl ShellStep {
    pub(crate) fn kind_name(&self) -> &'static str {
        match self {
            Self::Command(_) => "command",
            Self::Ssh(_) => "ssh",
        }
    }

    fn common(&self) -> &Common {
        match self {
            Self::Command(c) => &c.common,
            Self::Ssh(s) => &s.common,
        }
    }

    /// The same step as an agent's tool: each call approved by a person first.
    pub(crate) fn as_tool(&mut self) {
        match self {
            Self::Command(c) => c.common.tool = true,
            Self::Ssh(s) => s.common.tool = true,
        }
    }
}

/// What a command gave.
#[derive(Debug, Default)]
pub(crate) struct Ran {
    pub exit: Option<i64>,
    /// The signal that ended it, when one did.
    pub signal: Option<String>,
    pub stdout: Kept,
    pub stderr: Kept,
    pub ms: u64,
}

/// One output of a command, kept up to its size.
#[derive(Debug, Default)]
pub(crate) struct Kept {
    pub bytes: Vec<u8>,
    /// Whether there was more than was kept.
    pub cut: bool,
}

impl Kept {
    /// Keeps `more`, up to `most` bytes in all.
    pub(crate) fn take(&mut self, more: &[u8], most: usize) {
        let room = most.saturating_sub(self.bytes.len());
        let n = room.min(more.len());
        self.bytes.extend_from_slice(more.get(..n).unwrap_or_default());
        if n < more.len() {
            self.cut = true;
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// The arguments, worked out and checked.
fn arguments(args: &Args, env: &Env<'_>) -> Result<Vec<String>, String> {
    let list: Vec<String> = match args {
        Args::Each(each) => each
            .iter()
            .enumerate()
            .map(|(i, t)| t.render(env).map_err(|e| format!("args[{i}]: {e}")))
            .collect::<Result<_, _>>()?,
        Args::List(of) => match of.evaluate(env).map_err(|e| format!("args: {e}"))? {
            Value::List(items) => items.iter().map(crate::template::as_text).collect(),
            Value::Null => Vec::new(),
            _ => return Err("args: a list of texts".to_owned()),
        },
    };
    if list.len() > MAX_ARGS {
        return Err(format!("args: at most {MAX_ARGS}"));
    }
    if let Some(i) = list.iter().position(|a| a.len() > MAX_ARG || a.contains('\0')) {
        return Err(format!(
            "args[{i}]: at most {} KiB, and no NUL character",
            MAX_ARG / 1024
        ));
    }
    if list.iter().map(String::len).sum::<usize>() > MAX_ARGS_BYTES {
        return Err(format!("args: at most {} KiB together", MAX_ARGS_BYTES / 1024));
    }
    Ok(list)
}

fn input(common: &Common, env: &Env<'_>) -> Result<Vec<u8>, String> {
    let text = match &common.input {
        Some(t) => t.render(env).map_err(|e| format!("input: {e}"))?,
        None => String::new(),
    };
    if text.len() > MAX_INPUT {
        return Err(format!("input: at most {} KiB", MAX_INPUT / 1024));
    }
    Ok(text.into_bytes())
}

/// What would run, as a person or a record reads it.
fn shown(what: &What, args: &[String]) -> String {
    let mut out = match what {
        What::Program(p) => p.clone(),
        What::Script { shell, text } => format!("{shell} script:\n{text}\nwith arguments:"),
    };
    for a in args {
        out.push(' ');
        out.push_str(&remote::quoted(a));
    }
    out.chars().take(4_000).collect()
}

fn result(ran: &Ran, place: Option<&str>) -> Value {
    let mut out = json!({
        "exit_code": ran.exit,
        "stdout": ran.stdout.text(),
        "stderr": ran.stderr.text(),
        "stdout_truncated": ran.stdout.cut,
        "stderr_truncated": ran.stderr.cut,
        "ms": ran.ms,
    });
    if let Some(fields) = out.as_object_mut() {
        if let Some(signal) = &ran.signal {
            fields.insert("signal".to_owned(), json!(signal));
        }
        if let Some(host) = place {
            fields.insert("host".to_owned(), json!(host));
        }
    }
    Value::from_json(&out)
}

/// Runs a `command` or an `ssh` step of `workflow`'s, or says what it would run.
pub(crate) async fn run(
    effects: &dyn Effects,
    step: &ShellStep,
    workflow: &str,
    name: &str,
    env: &Env<'_>,
) -> Result<Value, String> {
    let common = step.common();
    let args = arguments(&common.args, env)?;
    let stdin = input(common, env)?;
    let kind = step.kind_name();
    let Reach::Live(local) = effects.shell() else {
        // A test run or a preview: the step is worked out as far as it goes without running, and shown.
        if let Some(sample) = &common.sample {
            return Ok(Value::from_json(sample));
        }
        let what = match &common.what {
            What::Program(p) => json!({ "program": p }),
            What::Script { shell, text } => json!({ "shell": shell, "script": text }),
        };
        return Ok(Value::from_json(&json!({
            "test": "not run", "kind": kind, "run": what, "args": args, "input_bytes": stdin.len(),
        })));
    };
    let place = match step {
        ShellStep::Command(_) => "this machine".to_owned(),
        ShellStep::Ssh(s) => remote::host(&effects.credential(&s.credential)?, &s.credential)?,
    };
    if common.tool && !local.commands.tools_unapproved {
        let ask = Ask {
            workflow: workflow.to_owned(),
            tool: name.to_owned(),
            kind: kind.to_owned(),
            what: shown(&common.what, &args),
            place: place.clone(),
        };
        match tokio::time::timeout(APPROVAL_TIME, effects.approve(ask)).await {
            Ok(Ok(Value::Bool(true))) => {}
            Ok(Ok(_)) => return Err("a person refused this call: it was not run".to_owned()),
            Ok(Err(e)) => return Err(format!("this call needs a person's approval first: {e}")),
            Err(_) => {
                return Err(format!(
                    "nobody approved this call within {} minutes: it was not run",
                    APPROVAL_TIME.as_secs() / 60
                ));
            }
        }
    }
    let started = std::time::Instant::now();
    let outcome = match step {
        ShellStep::Command(c) => local::run(effects, local, c, &args, stdin, env).await,
        ShellStep::Ssh(s) => remote::run(effects, local, s, &args, stdin).await,
    };
    // Every run of a command is said in the log, with who asked for it; its arguments' values are not.
    let ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    let program = match &common.what {
        What::Program(p) => p.as_str(),
        What::Script { shell, .. } => shell,
    };
    match &outcome {
        Ok(ran) => tracing::info!(
            target: "openduct::audit",
            workflow, step = name, kind, program, place = place.as_str(), arguments = args.len(),
            exit = ran.exit, ms, "a command ran"
        ),
        Err(why) => tracing::warn!(
            target: "openduct::audit",
            workflow, step = name, kind, program, place = place.as_str(), arguments = args.len(),
            ms, why = why.as_str(), "a command did not run to its end"
        ),
    }
    let mut ran = outcome?;
    ran.ms = ms;
    if common.fail_on_exit && ran.exit != Some(0) {
        let said: String = ran.stderr.text().trim().chars().take(500).collect();
        return Err(match (ran.exit, &ran.signal) {
            (Some(code), _) => format!("it ended with exit code {code}: {said}"),
            (None, Some(signal)) => format!("it was ended by signal {signal}: {said}"),
            (None, None) => format!("it ended without an exit code: {said}"),
        });
    }
    Ok(result(
        &ran,
        matches!(step, ShellStep::Ssh(_)).then_some(place.as_str()),
    ))
}

/// The settings an agent's tool has when the step does not give its arguments: the model gives them, as a list.
pub(crate) fn tool_defaults(body: &mut Json, parameters: &mut Option<Json>) {
    let Some(b) = body.as_object_mut() else { return };
    if b.contains_key("args") {
        return;
    }
    b.insert("args".to_owned(), json!("args.arguments"));
    parameters.get_or_insert_with(|| {
        json!({
            "type": "object",
            "properties": { "arguments": {
                "type": "array", "items": { "type": "string" },
                "description": "The command's arguments, each one item (never joined into one line)",
            } },
            "required": ["arguments"],
        })
    });
}
