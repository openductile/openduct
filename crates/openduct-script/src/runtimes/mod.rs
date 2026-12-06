// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! JavaScript and Python steps that run on this machine's own Node.js and Python (`runtime: node`,
//! `runtime: python`), with the packages the step names - any package, at an exact version - and the network.
//!
//! - **Packages** are installed once for each set a step names, into an environment of its own (a Python venv with
//!   pip, a Node.js folder with npm), when the workflow is saved - or with `openduct packages install` - and never
//!   during a run. What was installed is locked: every package at its version with its hash. Installing the same set
//!   again (another node, a damaged folder) installs from that lock, each file checked against its hash.
//! - **A run** is a process of its own, started through `openduct __runtime`: the record and the earlier steps' results
//!   go in as JSON, the answer comes back as JSON, what it prints is kept as the step's logs. It has a time, a memory
//!   limit and a clean environment (no variable of OpenDuct's: no key, no token). On Linux it reads only the system's
//!   files, the interpreter, its packages and its working folder, and writes only that folder (Landlock) - never
//!   OpenDuct's data folder, keys or certificates. On macOS it runs with the rights of the user OpenDuct runs as.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value as Json, json};

pub mod spec;
pub use spec::{Kind, Package};
mod confine;
mod environment;
mod install;
mod messages;
pub(crate) mod process;
mod run;
mod wrappers;

pub use environment::{Environment, Installed, Locked, State};
pub use run::Request;

/// Where a step's packages come from when the admin names no other.
pub const PYPI: &str = "https://pypi.org/simple/";
pub const NPM: &str = "https://registry.npmjs.org/";
/// How long a step runs unless it says otherwise, and the most it may say.
pub const TIME: Duration = Duration::from_secs(30);
pub const MOST_TIME: Duration = Duration::from_secs(600);
/// The memory a step may use (Linux), unless it says otherwise, and the most it may say.
pub const MEMORY: u64 = 1024 * 1024 * 1024;
pub const MOST_MEMORY: u64 = 16 * 1024 * 1024 * 1024;
/// The oldest interpreters a step runs on.
const OLDEST_PYTHON: (u32, u32) = (3, 9);
const OLDEST_NODE: (u32, u32) = (18, 0);

/// Which interpreter the admin wants: found on the PATH, a given one, or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Find,
    Off,
    At(PathBuf),
}

impl Choice {
    /// `off`, a path, or nothing (found on the PATH).
    #[must_use]
    pub fn parse(given: Option<&str>) -> Self {
        match given.map(str::trim) {
            None | Some("") => Self::Find,
            Some("off" | "none") => Self::Off,
            Some(path) => Self::At(PathBuf::from(path)),
        }
    }
}

/// What the admin set.
#[derive(Debug, Clone)]
pub struct Settings {
    pub python: Choice,
    pub node: Choice,
    /// npm: beside Node.js or on the PATH, unless given.
    pub npm: Option<PathBuf>,
    /// Where environments are kept: `<data dir>/packages`.
    pub root: PathBuf,
    pub python_index: Option<String>,
    pub npm_registry: Option<String>,
    /// What a step may never read: OpenDuct's data folder, keys, certificates, token files.
    pub private: Vec<PathBuf>,
    /// This program, which starts each interpreter (`<program> __runtime`).
    pub launcher: PathBuf,
    /// The admin's word (`--allow-unconfined-code-steps`): where this system cannot keep a step away from OpenDuct's
    /// files, run it anyway, with the rights of the user OpenDuct runs as. Changes nothing where it can.
    pub unconfined: bool,
}

/// What the start, the log and a step's editor say when steps run unconfined.
pub const UNCONFINED: &str = "steps on this machine's Python and Node.js run unconfined (--allow-unconfined-code-steps): \
                              this system cannot keep them away from OpenDuct's files, so a step can read OpenDuct's \
                              own data, keys and tokens, and whatever else the user OpenDuct runs as can read";

/// An interpreter of this machine, and its version.
#[derive(Debug, Clone)]
pub struct Interpreter {
    pub path: PathBuf,
    pub version: String,
}

/// Whether an interpreter is there for steps.
#[derive(Debug, Clone)]
pub enum Found {
    Ready(Interpreter),
    /// Not there, or too old: what to install, in plain words.
    Missing(String),
    /// Turned off by the admin.
    Off,
}

/// This machine's interpreters, and the environments of the steps' packages.
#[derive(Debug)]
pub struct Runtimes {
    settings: Settings,
    python: Found,
    node: Found,
    npm: Option<PathBuf>,
    /// What an interpreter may read besides its step's own folders.
    reads: Vec<PathBuf>,
    /// The installs running now or failed since this program started, by environment.
    installs: Mutex<HashMap<String, State>>,
    /// Whether steps run unconfined: allowed by the admin, where this system cannot confine them.
    unconfined: bool,
}

fn version_of(text: &str) -> Option<(u32, u32)> {
    let digits = text.split_whitespace().find(|w| {
        w.trim_start_matches('v')
            .starts_with(|c: char| c.is_ascii_digit())
    })?;
    let mut parts = digits.trim_start_matches('v').split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts
        .next()
        .and_then(|m| {
            m.chars()
                .take_while(char::is_ascii_digit)
                .collect::<String>()
                .parse()
                .ok()
        })
        .unwrap_or(0);
    Some((major, minor))
}

/// The first `name` on this program's PATH.
fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

async fn asked_version(program: &Path) -> Option<String> {
    let asked = tokio::process::Command::new(program)
        .arg("--version")
        .env_clear()
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(Duration::from_secs(10), asked)
        .await
        .ok()?
        .ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let words = text
        .trim()
        .trim_start_matches("Python")
        .trim()
        .trim_start_matches('v');
    (out.status.success() && !words.is_empty()).then(|| words.lines().next().unwrap_or("").trim().to_owned())
}

fn missing(kind: Kind) -> String {
    match kind {
        Kind::Python => {
            "this machine has no Python 3.9 or newer for steps: install it (python3, with python3-venv on \
                         Debian and Ubuntu), or the admin names it with --python-interpreter /path/to/python3"
                .to_owned()
        }
        Kind::Node => {
            "this machine has no Node.js 18 or newer for steps: install it (node, with npm), or the admin \
                       names it with --node-interpreter /path/to/node"
                .to_owned()
        }
    }
}

async fn find(kind: Kind, choice: &Choice) -> Found {
    let names: &[&str] = match kind {
        Kind::Python => &["python3", "python"],
        Kind::Node => &["node", "nodejs"],
    };
    let path = match choice {
        Choice::Off => return Found::Off,
        Choice::At(path) => Some(path.clone()),
        Choice::Find => names.iter().find_map(|n| on_path(n)),
    };
    let Some(path) = path else {
        return Found::Missing(missing(kind));
    };
    let Ok(path) = std::fs::canonicalize(&path) else {
        return Found::Missing(format!("{} is not there: {}", path.display(), missing(kind)));
    };
    let oldest = match kind {
        Kind::Python => OLDEST_PYTHON,
        Kind::Node => OLDEST_NODE,
    };
    match asked_version(&path).await {
        Some(version) if version_of(&version).is_some_and(|v| v >= oldest) => {
            Found::Ready(Interpreter { path, version })
        }
        Some(version) => Found::Missing(format!(
            "{} is {} {version}, older than steps need: {}",
            path.display(),
            kind.shown(),
            missing(kind)
        )),
        None => Found::Missing(format!(
            "{} does not answer as {} does: {}",
            path.display(),
            kind.shown(),
            missing(kind)
        )),
    }
}

/// What starting an interpreter as a step's is started gave.
enum Tried {
    Ran,
    /// Refused for want of confinement: why, in words.
    Refused(String),
    /// It could not start at all.
    Broken(String),
}

/// Starts `interpreter --version` as a step's interpreter is started: confined, or - with `unconfined` - as it may be.
async fn tried(interpreter: &Interpreter, settings: &Settings, reads: &[PathBuf], unconfined: bool) -> Tried {
    let launch = process::Launch {
        program: interpreter.path.clone(),
        args: vec!["--version".to_owned()],
        env: clean_env(Path::new("/"), &interpreter.path, None),
        dir: PathBuf::from("/"),
        read: reads.to_vec(),
        write: Vec::new(),
        devices: confine::DEVICES.iter().map(PathBuf::from).collect(),
        memory: MEMORY,
        cpu: Duration::from_secs(10),
        file_size: 1024 * 1024,
        unconfined,
    };
    match process::run(
        &settings.launcher,
        &launch,
        Vec::new(),
        Duration::from_secs(20),
        (4096, 4096),
    )
    .await
    {
        Ok(ended) if ended.code == Some(0) => Tried::Ran,
        Ok(ended) => match ended.refused {
            Some(why) => Tried::Refused(why),
            None => Tried::Broken(format!(
                "{} could not start as a step's interpreter does ({}): steps on it cannot run",
                interpreter.path.display(),
                ended
                    .stderr_text()
                    .lines()
                    .last()
                    .unwrap_or("it gave no reason")
                    .trim()
            )),
        },
        Err(e) => Tried::Broken(format!("steps on {} cannot run: {e}", interpreter.path.display())),
    }
}

/// An interpreter as found - confined, or unconfined by the admin's word (the `bool`) - or why steps cannot use it.
async fn confined(found: Found, settings: &Settings, reads: &[PathBuf]) -> (Found, bool) {
    let Found::Ready(interpreter) = found else {
        return (found, false);
    };
    match tried(&interpreter, settings, reads, false).await {
        Tried::Ran => (Found::Ready(interpreter), false),
        Tried::Broken(why) => (Found::Missing(why), false),
        Tried::Refused(why) if !settings.unconfined => (Found::Missing(why), false),
        Tried::Refused(_) => match tried(&interpreter, settings, reads, true).await {
            Tried::Ran => (Found::Ready(interpreter), true),
            Tried::Refused(why) | Tried::Broken(why) => (Found::Missing(why), false),
        },
    }
}

/// npm: as given, beside Node.js, or on the PATH.
fn find_npm(given: Option<&PathBuf>, node: &Found) -> Option<PathBuf> {
    let beside = match node {
        Found::Ready(n) => n.path.parent().map(|d| d.join("npm")).filter(|p| p.is_file()),
        _ => None,
    };
    given
        .cloned()
        .or(beside)
        .or_else(|| on_path("npm"))
        .and_then(|p| std::fs::canonicalize(p).ok())
}

impl Runtimes {
    /// Finds the interpreters the admin chose, and asks each its version.
    pub async fn discover(settings: Settings) -> Self {
        let python = find(Kind::Python, &settings.python).await;
        let node = find(Kind::Node, &settings.node).await;
        let npm = find_npm(settings.npm.as_ref(), &node);
        let mut own: Vec<PathBuf> = Vec::new();
        for found in [&python, &node] {
            if let Found::Ready(i) = found {
                own.extend(confine::prefix(&i.path));
            }
        }
        // npm is a package of Node.js's, wherever its folder is.
        if let Some(npm) = &npm {
            own.extend(
                npm.ancestors()
                    .find(|a| a.file_name().is_some_and(|n| n == "npm"))
                    .map(Path::to_path_buf),
            );
        }
        let mut private = settings.private.clone();
        private.push(settings.root.clone());
        let reads = confine::reads(&own, &private);
        // Each interpreter is started once as a step's would be, so a system that cannot confine it - or a
        // confinement it cannot start in - is said here, in the editor and at the start, not at a step's run.
        let (python, python_open) = confined(python, &settings, &reads).await;
        let (node, node_open) = confined(node, &settings, &reads).await;
        let runtimes = Self {
            settings,
            python,
            node,
            npm,
            reads,
            installs: Mutex::new(HashMap::new()),
            unconfined: python_open || node_open,
        };
        runtimes.clear_old_runs();
        runtimes
    }

    /// No interpreter: what a program without them has (tests, a build without steps of these kinds).
    #[must_use]
    pub fn none(launcher: PathBuf) -> Self {
        Self {
            settings: Settings {
                python: Choice::Off,
                node: Choice::Off,
                npm: None,
                root: std::env::temp_dir().join("openduct-packages"),
                python_index: None,
                npm_registry: None,
                private: Vec::new(),
                launcher,
                unconfined: false,
            },
            python: Found::Off,
            node: Found::Off,
            npm: None,
            reads: Vec::new(),
            installs: Mutex::new(HashMap::new()),
            unconfined: false,
        }
    }

    /// Whether steps run unconfined here, with the rights of the user OpenDuct runs as (see [`UNCONFINED`]).
    pub fn unconfined(&self) -> bool {
        self.unconfined
    }

    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    pub(crate) fn reads(&self) -> &[PathBuf] {
        &self.reads
    }

    pub(crate) fn npm(&self) -> Option<&PathBuf> {
        self.npm.as_ref()
    }

    /// Whether `kind` is there.
    #[must_use]
    pub fn found(&self, kind: Kind) -> &Found {
        match kind {
            Kind::Python => &self.python,
            Kind::Node => &self.node,
        }
    }

    /// The interpreter a step of `kind` runs on, or what to install, in plain words.
    pub fn interpreter(&self, kind: Kind) -> Result<&Interpreter, String> {
        match self.found(kind) {
            Found::Ready(i) => Ok(i),
            Found::Missing(why) => Err(why.clone()),
            Found::Off => Err(format!(
                "steps on this machine's {} are off on this installation (its admin started OpenDuct with \
                 --{}-interpreter off)",
                kind.shown(),
                kind.name()
            )),
        }
    }

    /// Where packages come from.
    #[must_use]
    pub fn source(&self, kind: Kind) -> &str {
        match kind {
            Kind::Python => self.settings.python_index.as_deref().unwrap_or(PYPI),
            Kind::Node => self.settings.npm_registry.as_deref().unwrap_or(NPM),
        }
    }

    /// What the studio shows: each interpreter, its version, or what to install.
    #[must_use]
    pub fn shown(&self) -> Json {
        let one = |kind: Kind| match self.found(kind) {
            Found::Ready(i) => {
                let mut ready = json!({
                    "state": "ready", "version": i.version, "path": i.path.to_string_lossy(), "index": self.source(kind),
                    "confined": !self.unconfined,
                });
                if self.unconfined
                    && let Some(fields) = ready.as_object_mut()
                {
                    fields.insert("warning".to_owned(), json!(UNCONFINED));
                }
                ready
            }
            Found::Missing(why) => json!({ "state": "missing", "message": why }),
            Found::Off => json!({ "state": "off", "message": self.interpreter(kind).err() }),
        };
        let mut node = one(Kind::Node);
        if let Some(fields) = node.as_object_mut()
            && matches!(self.node, Found::Ready(_))
        {
            fields.insert("npm".to_owned(), json!(self.npm.is_some()));
        }
        json!({ "python": one(Kind::Python), "node": node })
    }
}

/// Starts the launcher's settings for `program`: the clean environment every interpreter gets.
pub(crate) fn clean_env(home: &Path, interpreter: &Path, extra_bin: Option<&Path>) -> Vec<(String, String)> {
    let mut path: Vec<String> = Vec::new();
    if let Some(bin) = extra_bin {
        path.push(bin.to_string_lossy().into_owned());
    }
    if let Some(dir) = interpreter.parent() {
        path.push(dir.to_string_lossy().into_owned());
    }
    path.extend(["/usr/local/bin", "/usr/bin", "/bin"].map(str::to_owned));
    let home = home.to_string_lossy().into_owned();
    let mut env = vec![
        ("PATH".to_owned(), path.join(":")),
        ("HOME".to_owned(), home.clone()),
        ("TMPDIR".to_owned(), home),
        ("LANG".to_owned(), "C.UTF-8".to_owned()),
    ];
    // A proxy the machine reaches the internet through: the packages' calls need it too.
    for name in [
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "https_proxy",
        "http_proxy",
        "no_proxy",
    ] {
        if let Ok(value) = std::env::var(name) {
            env.push((name.to_owned(), value));
        }
    }
    env
}

impl Runtimes {
    /// Where each run's working folder is made (and removed): `<root>/runs`, only this user's.
    pub(crate) fn runs_folder(&self) -> Result<PathBuf, String> {
        let runs = self.settings.root.join("runs");
        if !runs.is_dir() {
            let mut builder = std::fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
            builder
                .create(&runs)
                .map_err(|e| format!("cannot make the folder steps run in ({}): {e}", runs.display()))?;
        }
        Ok(runs)
    }

    /// Working folders a run left behind when OpenDuct stopped under it: any a day old.
    fn clear_old_runs(&self) {
        let Ok(entries) = std::fs::read_dir(self.settings.root.join("runs")) else {
            return;
        };
        let day = std::time::Duration::from_secs(24 * 60 * 60);
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| at.elapsed().ok())
                .is_some_and(|age| age > day);
            if old {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
}

/// A folder of the process's own, removed when it is done with.
pub(crate) struct Scratch(pub PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn random_name() -> Result<String, String> {
    let mut random = [0u8; 12];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random)
        .map_err(|_| "no randomness for a working folder".to_owned())?;
    Ok(random.iter().map(|b| format!("{b:02x}")).collect())
}

/// An empty folder only this user reads, in `parent`.
pub(crate) fn private_dir(parent: &Path, prefix: &str) -> Result<Scratch, String> {
    let path = parent.join(format!("{prefix}{}", random_name()?));
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&path)
        .map_err(|e| format!("cannot make a working folder: {e}"))?;
    Ok(Scratch(std::fs::canonicalize(&path).unwrap_or(path)))
}

/// A shared handle, as the studio and the command line keep it.
pub type Shared = Arc<Runtimes>;
