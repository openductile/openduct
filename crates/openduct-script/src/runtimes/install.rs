// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Installing an environment: a Python venv and pip, or a Node.js folder and npm, run through the launcher with
//! the same confinement as a step (on Linux they write only the folder being made), from the admin's index or
//! registry. The first install of a set resolves it and keeps a lock; any later one installs from that lock, each
//! file checked against its hash, so a package changed on the index since is refused, not installed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value as Json, json};

use super::confine::DEVICES;
use super::environment::INSTALLED;
use super::process::{self, Ended, Launch};
use super::{Environment, Installed, Interpreter, Kind, Locked, Runtimes, clean_env, messages, private_dir};

/// The longest an install takes.
const INSTALL_TIME: Duration = Duration::from_secs(600);
/// What an install may hold in memory and write in one file.
const INSTALL_MEMORY: u64 = 4 * 1024 * 1024 * 1024;
const INSTALL_FILE: u64 = 2 * 1024 * 1024 * 1024;
/// How much of an installer's output is kept, to say why it failed.
const OUTPUT: usize = 256 * 1024;

/// A lock as kept: the packages as installed, and the installer's own lock file.
struct Lock {
    locked: Vec<Locked>,
    native: String,
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn size_of(path: &Path) -> u64 {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|e| size_of(&e.path())).sum())
        .unwrap_or(0)
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn read_lock(path: &Path) -> Option<Lock> {
    let json: Json = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let locked = json
        .get("locked")?
        .as_array()?
        .iter()
        .filter_map(|l| {
            Some(Locked {
                name: l.get("name")?.as_str()?.to_owned(),
                version: l.get("version")?.as_str()?.to_owned(),
                hash: l.get("hash")?.as_str()?.to_owned(),
            })
        })
        .collect();
    Some(Lock {
        locked,
        native: json.get("native")?.as_str()?.to_owned(),
    })
}

impl Runtimes {
    fn installer(
        &self,
        folder: &Path,
        program: PathBuf,
        args: Vec<String>,
        interpreter: &Interpreter,
        bin: Option<&Path>,
    ) -> Launch {
        let mut read = self.reads().to_vec();
        read.push(folder.to_path_buf());
        Launch {
            program,
            args,
            env: clean_env(folder, &interpreter.path, bin),
            dir: folder.to_path_buf(),
            read,
            write: vec![folder.to_path_buf()],
            devices: DEVICES.iter().map(PathBuf::from).collect(),
            memory: INSTALL_MEMORY,
            cpu: INSTALL_TIME,
            file_size: INSTALL_FILE,
            unconfined: self.unconfined,
        }
    }

    async fn launch(&self, launch: &Launch) -> Result<Ended, String> {
        let ended = process::run(
            &self.settings().launcher,
            launch,
            Vec::new(),
            INSTALL_TIME,
            (OUTPUT, OUTPUT),
        )
        .await?;
        if let Some(why) = &ended.refused {
            return Err(why.clone());
        }
        if ended.timed_out {
            return Err(format!(
                "installing took longer than {} minutes: it was stopped",
                INSTALL_TIME.as_secs() / 60
            ));
        }
        Ok(ended)
    }

    /// Installs `env` (again, if it was), from its lock when it has one. The folder in use is replaced only once the
    /// new one is whole.
    pub async fn install(&self, env: &Environment) -> Result<Installed, String> {
        let interpreter = self.interpreter(env.kind)?.clone();
        let parent = self.settings().root.join(env.kind.name());
        let locks = self.settings().root.join("locks");
        for dir in [&parent, &locks] {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        let made = private_dir(&parent, &format!(".partial-{}-", env.id))?;
        let lock_file = self.lock_file(env);
        let given = read_lock(&lock_file);
        let from_lock = given.is_some();
        let lock = match env.kind {
            Kind::Python => self.pip(env, &interpreter, &made.0, given).await?,
            Kind::Node => self.npm_install(env, &interpreter, &made.0, given).await?,
        };
        if !from_lock {
            let kept = json!({
                "runtime": env.kind.name(),
                "packages": env.written(),
                "locked": lock.locked.iter().map(|l| json!({ "name": l.name, "version": l.version, "hash": l.hash })).collect::<Vec<_>>(),
                "native": lock.native,
            });
            write(
                &lock_file,
                &serde_json::to_string_pretty(&kept).unwrap_or_default(),
            )?;
        }
        let installed = Installed {
            locked: lock.locked,
            size: size_of(&made.0),
            interpreter: interpreter.version.clone(),
            at: now(),
        };
        let shown = installed.to_json(env, self.source(env.kind));
        write(
            &made.0.join(INSTALLED),
            &serde_json::to_string_pretty(&shown).unwrap_or_default(),
        )?;
        let folder = self.folder(env);
        if folder.exists() {
            let old = parent.join(format!(".old-{}-{}", env.id, super::random_name()?));
            std::fs::rename(&folder, &old)
                .map_err(|e| format!("cannot replace {}: {e}", folder.display()))?;
            let _ = std::fs::remove_dir_all(&old);
        }
        std::fs::rename(&made.0, &folder).map_err(|e| format!("cannot keep {}: {e}", folder.display()))?;
        Ok(installed)
    }

    async fn pip(
        &self,
        env: &Environment,
        python: &Interpreter,
        folder: &Path,
        given: Option<Lock>,
    ) -> Result<Lock, String> {
        let venv = folder.join("venv");
        let made = self
            .launch(&self.installer(
                folder,
                python.path.clone(),
                vec![
                    "-I".into(),
                    "-m".into(),
                    "venv".into(),
                    venv.to_string_lossy().into_owned(),
                ],
                python,
                None,
            ))
            .await?;
        if made.code != Some(0) {
            return Err(messages::venv(&made.stderr_text(), &made.stdout));
        }
        let index = self.source(Kind::Python).to_owned();
        let mut args: Vec<String> = [
            "-I",
            "-m",
            "pip",
            "install",
            "--no-input",
            "--disable-pip-version-check",
            "--no-cache-dir",
            "--progress-bar",
            "off",
            "--index-url",
        ]
        .map(str::to_owned)
        .into();
        args.push(index.clone());
        let report = folder.join("report.json");
        match &given {
            Some(lock) => {
                let file = folder.join("requirements.lock");
                write(&file, &lock.native)?;
                args.extend(["--require-hashes".into(), "--no-deps".into(), "-r".into()]);
                args.push(file.to_string_lossy().into_owned());
            }
            None => {
                let file = folder.join("requirements.txt");
                write(&file, &(env.written().join("\n") + "\n"))?;
                args.extend([
                    "--report".into(),
                    report.to_string_lossy().into_owned(),
                    "-r".into(),
                ]);
                args.push(file.to_string_lossy().into_owned());
            }
        }
        let bin = venv.join("bin");
        let pip = self
            .launch(&self.installer(folder, bin.join("python"), args, python, Some(&bin)))
            .await?;
        if pip.code != Some(0) {
            return Err(messages::pip(&pip.stderr_text(), &index));
        }
        if let Some(lock) = given {
            return Ok(lock);
        }
        let report: Json = std::fs::read_to_string(&report)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .ok_or("pip said nothing of what it installed (pip 22.2 or newer is needed)")?;
        let _ = std::fs::remove_file(folder.join("report.json"));
        let mut locked: Vec<Locked> = report
            .get("install")
            .and_then(Json::as_array)
            .map(|items| items.iter().filter_map(pip_locked).collect())
            .unwrap_or_default();
        locked.sort_by(|a, b| a.name.cmp(&b.name));
        let native: String = locked
            .iter()
            .map(|l| match l.hash.strip_prefix("sha256:") {
                Some(hex) => format!("{}=={} --hash=sha256:{hex}\n", l.name, l.version),
                None => format!("{}=={}\n", l.name, l.version),
            })
            .collect();
        Ok(Lock { locked, native })
    }

    async fn npm_install(
        &self,
        env: &Environment,
        node: &Interpreter,
        folder: &Path,
        given: Option<Lock>,
    ) -> Result<Lock, String> {
        let npm = self.npm().cloned().ok_or(
            "this machine has Node.js but no npm to install packages with: install npm, or the admin names it with \
             --npm /path/to/npm",
        )?;
        let dependencies: serde_json::Map<String, Json> = env
            .packages
            .iter()
            .map(|p| (p.name.clone(), json!(p.version)))
            .collect();
        let manifest = json!({ "name": "openduct-step", "version": "1.0.0", "private": true, "dependencies": dependencies });
        write(&folder.join("package.json"), &manifest.to_string())?;
        if let Some(lock) = &given {
            write(&folder.join("package-lock.json"), &lock.native)?;
        }
        let registry = self.source(Kind::Node).to_owned();
        let cache = folder.join(".npm-cache");
        let mut args: Vec<String> = Vec::new();
        // npm is a Node.js program: run by the interpreter itself where it is one, else as it is.
        let program = if npm.extension().is_some_and(|e| e == "js" || e == "cjs") {
            args.push(npm.to_string_lossy().into_owned());
            node.path.clone()
        } else {
            npm.clone()
        };
        args.push(if given.is_some() { "ci" } else { "install" }.to_owned());
        for flag in [
            "--no-audit",
            "--no-fund",
            "--no-update-notifier",
            "--save-exact",
            "--no-progress",
        ] {
            args.push(flag.to_owned());
        }
        args.extend([
            "--loglevel".into(),
            "error".into(),
            "--registry".into(),
            registry.clone(),
        ]);
        // A failed fetch is tried twice more, seconds apart - not npm's minute: a file changed since the lock fails
        // in seconds.
        for (flag, value) in [
            ("--fetch-retries", "2"),
            ("--fetch-retry-mintimeout", "2000"),
            ("--fetch-retry-maxtimeout", "8000"),
        ] {
            args.extend([flag.to_owned(), value.to_owned()]);
        }
        args.extend(["--cache".into(), cache.to_string_lossy().into_owned()]);
        args.extend([
            "--userconfig".into(),
            folder.join(".npmrc").to_string_lossy().into_owned(),
        ]);
        let ran = self
            .launch(&self.installer(folder, program, args, node, None))
            .await?;
        let _ = std::fs::remove_dir_all(&cache);
        if ran.code != Some(0) {
            return Err(messages::npm(&ran.stderr_text(), &registry));
        }
        if let Some(lock) = given {
            return Ok(lock);
        }
        let native = std::fs::read_to_string(folder.join("package-lock.json"))
            .map_err(|_| "npm kept no package-lock.json of what it installed".to_owned())?;
        let lock: Json =
            serde_json::from_str(&native).map_err(|e| format!("npm's package-lock.json: {e}"))?;
        let mut locked: Vec<Locked> = lock
            .get("packages")
            .and_then(Json::as_object)
            .map(|all| {
                all.iter()
                    .filter(|(at, _)| !at.is_empty())
                    .filter_map(|(at, p)| {
                        let name = at.rsplit_once("node_modules/").map_or(at.as_str(), |(_, n)| n);
                        Some(Locked {
                            name: name.to_owned(),
                            version: p.get("version")?.as_str()?.to_owned(),
                            hash: p.get("integrity").and_then(Json::as_str).unwrap_or("").to_owned(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        locked.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
        Ok(Lock { locked, native })
    }
}

/// One package of pip's report: its name, version and file's hash.
fn pip_locked(item: &Json) -> Option<Locked> {
    let meta = item.get("metadata")?;
    let archive = item.get("download_info").and_then(|d| d.get("archive_info"));
    let hash = archive
        .and_then(|a| a.get("hashes"))
        .and_then(|h| h.get("sha256"))
        .and_then(Json::as_str)
        .map(|h| format!("sha256:{h}"))
        .or_else(|| {
            archive
                .and_then(|a| a.get("hash"))
                .and_then(Json::as_str)
                .and_then(|h| h.strip_prefix("sha256="))
                .map(|h| format!("sha256:{h}"))
        })
        .unwrap_or_default();
    Some(Locked {
        name: super::spec::parse(Kind::Python, &format!("{}==0", meta.get("name")?.as_str()?)).map_or_else(
            |_| meta.get("name").and_then(Json::as_str).unwrap_or("").to_owned(),
            |p| p.name,
        ),
        version: meta.get("version")?.as_str()?.to_owned(),
        hash,
    })
}
