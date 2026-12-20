// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps on this machine's Python and Node.js: the interpreters `openduct start` offers them (`--python-interpreter`,
//! `--node-interpreter`, `--npm`, `--python-index`, `--npm-registry`), what a step may never read (OpenDuct's data
//! folder and every key, certificate and token file it was given), and `openduct packages`: install a workflow file's
//! packages ahead of its runs, list what is installed, forget an environment so it is resolved anew.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use clap::{Args, Subcommand};
use openduct_script::runtimes::{Choice, Kind, Runtimes, Settings};

/// Which interpreters steps run on, and where their packages come from.
#[derive(Debug, Clone, Args)]
pub(crate) struct RuntimeArgs {
    /// The Python steps with `runtime: python` run on (3.9 or newer, with venv): a path, or `off`. Default: python3
    /// on the PATH, if there is one.
    #[arg(long, env = "OPENDUCT_PYTHON_INTERPRETER")]
    python_interpreter: Option<String>,
    /// The Node.js steps with `runtime: node` run on (18 or newer): a path, or `off`. Default: node on the PATH.
    #[arg(long, env = "OPENDUCT_NODE_INTERPRETER")]
    node_interpreter: Option<String>,
    /// npm, which installs those steps' packages. Default: beside Node.js, or on the PATH.
    #[arg(long, env = "OPENDUCT_NPM")]
    npm: Option<PathBuf>,
    /// The package index Python packages come from (a simple index, as pip's --index-url). Default: PyPI.
    #[arg(long, env = "OPENDUCT_PYTHON_INDEX")]
    python_index: Option<String>,
    /// The registry npm packages come from. Default: the npm registry.
    #[arg(long, env = "OPENDUCT_NPM_REGISTRY")]
    npm_registry: Option<String>,
    /// Run those steps even where this system cannot keep them away from OpenDuct's own files (macOS, Windows, Linux
    /// without Landlock): with the rights of the user OpenDuct runs as, so a step can read OpenDuct's data, keys and
    /// tokens. Off by default; refused when OpenDuct is started with --installation-token-file.
    #[arg(long, env = "OPENDUCT_ALLOW_UNCONFINED_CODE_STEPS")]
    allow_unconfined_code_steps: bool,
}

/// Whether this OpenDuct has the installation's own API open to a program: started with the installation's token
/// (`--installation-token-file`, or its variable). Read from the command line itself, so it holds whichever
/// command reads that setting.
fn managed() -> bool {
    std::env::var_os("OPENDUCT_INSTALLATION_TOKEN_FILE").is_some_and(|v| !v.is_empty())
        || std::env::args_os().skip(1).any(|a| {
            a.to_str().is_some_and(|a| {
                a == "--installation-token-file" || a.starts_with("--installation-token-file=")
            })
        })
}

/// Words in a setting's name that say it holds a file or folder a step must never read.
const PRIVATE_FLAGS: &[&str] = &["file", "key", "cert", "-ca", "dir", "root", "secret", "token"];
const PRIVATE_VARIABLES: &[&str] = &["_FILE", "_KEY", "_CERT", "_CA", "_DIR", "_DIRS", "_ROOTS"];

/// Each path a setting's value names (`a,b`, `name=path`), as it is on disk.
fn named_paths(value: &str, out: &mut Vec<PathBuf>) {
    for part in value.split(',') {
        let part = part.split_once('=').map_or(part, |(_, p)| p).trim();
        if part.is_empty() || part == "none" {
            continue;
        }
        if let Ok(path) = std::fs::canonicalize(part) {
            out.push(path);
        }
    }
}

/// What a step may never read: the workspace and the data folder (`kept`), and every file or folder this program was
/// given by a setting that names one (TLS keys and certificates, token, password and credentials files, the cluster
/// secret, the log folder, the folders storage steps reach) - on the command line or as an OPENDUCT_* variable.
pub(crate) fn private_paths(kept: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    // The folders even before they are made.
    for path in kept {
        out.extend(
            std::fs::canonicalize(path)
                .or_else(|_| std::path::absolute(path))
                .ok(),
        );
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    for (i, arg) in args.iter().enumerate() {
        let Some(flag) = arg.strip_prefix("--") else {
            continue;
        };
        let (name, value) = match flag.split_once('=') {
            Some((n, v)) => (n, Some(v.to_owned())),
            None => (flag, args.get(i + 1).cloned()),
        };
        if PRIVATE_FLAGS
            .iter()
            .any(|w| name.contains(w.trim_start_matches('-')))
            && let Some(value) = value
        {
            named_paths(&value, &mut out);
        }
    }
    for (name, value) in std::env::vars() {
        if name.starts_with("OPENDUCT_") && PRIVATE_VARIABLES.iter().any(|end| name.ends_with(end)) {
            named_paths(&value, &mut out);
        }
    }
    out.sort();
    out.dedup();
    out
}

impl RuntimeArgs {
    /// Refuses unconfined steps where OpenDuct is started with the installation's token: there a step must never
    /// reach that token or what the installation keeps.
    pub(crate) fn check(&self) -> Result<(), String> {
        if self.allow_unconfined_code_steps && managed() {
            return Err("--allow-unconfined-code-steps is refused when OpenDuct is started with \
                        --installation-token-file: there a step must never reach the installation's token or its \
                        data"
                .to_owned());
        }
        Ok(())
    }

    /// The settings, environments kept under `data_dir/packages` (or a temporary folder, with --memory).
    pub(crate) fn settings(
        &self,
        data_dir: Option<&Path>,
        private: Vec<PathBuf>,
    ) -> Result<Settings, String> {
        let launcher = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
        let root = data_dir.map_or_else(
            || std::env::temp_dir().join("openduct-packages"),
            |d| d.join("packages"),
        );
        Ok(Settings {
            python: Choice::parse(self.python_interpreter.as_deref()),
            node: Choice::parse(self.node_interpreter.as_deref()),
            npm: self.npm.clone(),
            root,
            python_index: self.python_index.clone(),
            npm_registry: self.npm_registry.clone(),
            private,
            launcher,
            unconfined: self.allow_unconfined_code_steps,
        })
    }
}

/// Finds the interpreters, and says what steps may run on.
pub(crate) async fn discover(settings: Settings) -> Arc<Runtimes> {
    let runtimes = Runtimes::discover(settings).await;
    for kind in [Kind::Python, Kind::Node] {
        match runtimes.interpreter(kind) {
            Ok(i) => tracing::info!(
                interpreter = %i.path.display(), version = i.version.as_str(),
                "steps with runtime: {} run on this machine's {}, with the packages they name", kind.name(), kind.shown()
            ),
            Err(why) => tracing::info!(why = why.as_str(), "no steps on this machine's {}", kind.shown()),
        }
    }
    if runtimes.unconfined() {
        tracing::warn!("{}", openduct_script::runtimes::UNCONFINED);
    }
    Arc::new(runtimes)
}

#[derive(Debug, Subcommand)]
pub(crate) enum PackagesCommand {
    /// Install the packages the steps of workflow files name, as saving them in the studio does: ahead of their runs.
    Install {
        /// The workflow files.
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Install again, from each lock, what is installed already.
        #[arg(long)]
        again: bool,
        #[command(flatten)]
        place: Place,
    },
    /// List the environments installed on this machine: each one's packages, as locked.
    List {
        #[command(flatten)]
        place: Place,
    },
    /// Forget an environment (its id, from `list`): its folder and its lock go, so the next install resolves its
    /// packages anew - after a package was published again on purpose.
    Forget {
        id: String,
        #[command(flatten)]
        place: Place,
    },
}

#[derive(Debug, Clone, Args)]
pub(crate) struct Place {
    /// The installation: environments are kept in its log's `packages` folder.
    #[command(flatten)]
    place: crate::workspace::Where,
    #[command(flatten)]
    runtimes: RuntimeArgs,
}

impl Place {
    fn layout(&self) -> Result<crate::workspace::Layout, String> {
        crate::workspace::resolve(&self.place, crate::workspace::Purpose::Use)
    }

    async fn runtimes(&self) -> Result<Arc<Runtimes>, String> {
        self.runtimes.check()?;
        let layout = self.layout()?;
        let settings = self
            .runtimes
            .settings(Some(&layout.data), private_paths(&layout.private()))?;
        Ok(Arc::new(Runtimes::discover(settings).await))
    }

    fn root(&self) -> Result<PathBuf, String> {
        Ok(self.layout()?.packages())
    }
}

async fn install(files: &[PathBuf], again: bool, place: &Place) -> Result<(), String> {
    let runtimes = place.runtimes().await?;
    let mut failed = 0;
    for file in files {
        let text =
            std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let read = openduct_studio::workflow_files::read(&file.display().to_string(), &text)?;
        let sets = openduct_flow::script_runtime::packages_of(&read.definition);
        if sets.is_empty() {
            println!("{}: no step names packages", file.display());
        }
        for (runtime, packages) in sets {
            let kind = Kind::parse(runtime).ok_or_else(|| format!("{runtime} is not a runtime"))?;
            let env = runtimes
                .environment(kind, &packages)
                .map_err(|e| format!("{}: {e}", file.display()))?;
            if !again && let Some(done) = runtimes.installed(&env) {
                println!(
                    "{} {}: installed already ({} packages)",
                    kind.shown(),
                    packages.join(" "),
                    done.locked.len()
                );
                continue;
            }
            println!("{} {}: installing ...", kind.shown(), packages.join(" "));
            match runtimes.install(&env).await {
                Ok(done) => {
                    let locked: Vec<String> = done
                        .locked
                        .iter()
                        .map(|l| format!("{} {}", l.name, l.version))
                        .collect();
                    println!("  installed: {}", locked.join(", "));
                }
                Err(why) => {
                    failed += 1;
                    eprintln!("  not installed: {why}");
                }
            }
        }
    }
    if failed > 0 {
        return Err(format!("{failed} set(s) of packages could not be installed"));
    }
    Ok(())
}

pub(crate) async fn command(command: PackagesCommand) -> Result<(), String> {
    match command {
        PackagesCommand::Install { files, again, place } => install(&files, again, &place).await,
        PackagesCommand::List { place } => {
            let runtimes = place.runtimes().await?;
            let all = runtimes.all_installed();
            if all.is_empty() {
                println!("no packages are installed in {}", place.root()?.display());
            }
            for env in all {
                let text = |k: &str| {
                    env.get(k)
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .to_owned()
                };
                let locked: Vec<String> = env
                    .get("locked")
                    .and_then(serde_json::Value::as_array)
                    .map(|l| {
                        l.iter()
                            .map(|p| {
                                format!(
                                    "{} {}",
                                    p["name"].as_str().unwrap_or(""),
                                    p["version"].as_str().unwrap_or("")
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let size = env.get("size").and_then(serde_json::Value::as_u64).unwrap_or(0) / (1024 * 1024);
                println!(
                    "{}  {} {}  ({size} MiB)\n  locked: {}",
                    text("id"),
                    text("runtime"),
                    text("interpreter"),
                    locked.join(", ")
                );
            }
            Ok(())
        }
        PackagesCommand::Forget { id, place } => {
            if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err("an environment's id, as `openduct packages list` shows it".to_owned());
            }
            let root = place.root()?;
            let mut gone = false;
            for path in [root.join("python").join(&id), root.join("node").join(&id)] {
                gone |= std::fs::remove_dir_all(&path).is_ok();
            }
            gone |= std::fs::remove_file(root.join("locks").join(format!("{id}.json"))).is_ok();
            if gone {
                println!("forgotten: {id}; the next install resolves its packages anew");
                Ok(())
            } else {
                Err(format!("no environment {id} in {}", root.display()))
            }
        }
    }
}
