// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A step's packages as an environment: named by what makes it (the interpreter and its version, the index, the
//! packages), so every step that names the same set on the same interpreter uses one. It is installed in a folder of
//! its own under `<data dir>/packages/<python|node>/<id>`, read-only to the steps that use it; its lock - each package
//! at its version with its file's hash - is kept beside, under `locks/`, and outlives the folder.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::{Kind, Package, Runtimes, spec};

/// A set of packages for one interpreter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Environment {
    pub kind: Kind,
    pub packages: Vec<Package>,
    /// What names it: a hash of what makes it.
    pub id: String,
}

impl Environment {
    /// Its packages as a step writes them.
    #[must_use]
    pub fn written(&self) -> Vec<String> {
        self.packages.iter().map(|p| p.written(self.kind)).collect()
    }
}

/// One package as installed: its version, and its file's hash (`sha256:...` or `sha512-...`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locked {
    pub name: String,
    pub version: String,
    pub hash: String,
}

/// An environment installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub locked: Vec<Locked>,
    /// Its folder's size, in bytes.
    pub size: u64,
    /// The interpreter's version it was installed for.
    pub interpreter: String,
    /// When, in seconds since 1970.
    pub at: u64,
}

impl Installed {
    pub(crate) fn to_json(&self, env: &Environment, index: &str) -> Json {
        json!({
            "runtime": env.kind.name(),
            "packages": env.written(),
            "index": index,
            "interpreter": self.interpreter,
            "installed_at": self.at,
            "size": self.size,
            "locked": self.locked.iter().map(|l| json!({ "name": l.name, "version": l.version, "hash": l.hash })).collect::<Vec<_>>(),
        })
    }

    fn from_json(json: &Json) -> Option<Self> {
        let locked = json
            .get("locked")?
            .as_array()?
            .iter()
            .filter_map(|l| {
                Some(Locked {
                    name: l.get("name")?.as_str()?.to_owned(),
                    version: l.get("version")?.as_str()?.to_owned(),
                    hash: l.get("hash").and_then(Json::as_str).unwrap_or("").to_owned(),
                })
            })
            .collect();
        Some(Self {
            locked,
            size: json.get("size").and_then(Json::as_u64).unwrap_or(0),
            interpreter: json
                .get("interpreter")
                .and_then(Json::as_str)
                .unwrap_or("")
                .to_owned(),
            at: json.get("installed_at").and_then(Json::as_u64).unwrap_or(0),
        })
    }
}

/// Where an environment stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    NotInstalled,
    Installing,
    Ready(Installed),
    /// Why it could not be installed, in plain words.
    Failed(String),
}

impl State {
    /// As the studio shows it.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::NotInstalled => json!({ "state": "not_installed" }),
            Self::Installing => json!({ "state": "installing" }),
            Self::Failed(why) => json!({ "state": "failed", "message": why }),
            Self::Ready(i) => json!({
                "state": "ready",
                "size": i.size,
                "installed_at": i.at,
                "interpreter": i.interpreter,
                "locked": i.locked.iter().map(|l| json!({ "name": l.name, "version": l.version, "hash": l.hash })).collect::<Vec<_>>(),
            }),
        }
    }
}

pub(crate) const INSTALLED: &str = "installed.json";

impl Runtimes {
    /// The environment for `packages` on this machine's `kind`, each package checked.
    pub fn environment(&self, kind: Kind, packages: &[String]) -> Result<Environment, String> {
        let packages = spec::check(kind, packages)?;
        let interpreter = self.interpreter(kind)?;
        let made = json!({
            "runtime": kind.name(),
            "interpreter": interpreter.path.to_string_lossy(),
            "version": interpreter.version,
            "index": self.source(kind),
            "packages": packages.iter().map(|p| p.written(kind)).collect::<Vec<_>>(),
        });
        let digest = ring::digest::digest(&ring::digest::SHA256, made.to_string().as_bytes());
        let id: String = digest
            .as_ref()
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect();
        Ok(Environment { kind, packages, id })
    }

    /// The folder `env` is installed in.
    #[must_use]
    pub fn folder(&self, env: &Environment) -> PathBuf {
        self.settings().root.join(env.kind.name()).join(&env.id)
    }

    pub(crate) fn lock_file(&self, env: &Environment) -> PathBuf {
        self.settings()
            .root
            .join("locks")
            .join(format!("{}.json", env.id))
    }

    /// What is installed in `env`'s folder, read from it.
    #[must_use]
    pub fn installed(&self, env: &Environment) -> Option<Installed> {
        let text = std::fs::read_to_string(self.folder(env).join(INSTALLED)).ok()?;
        Installed::from_json(&serde_json::from_str(&text).ok()?)
    }

    /// Where `env` stands on this machine.
    #[must_use]
    pub fn state(&self, env: &Environment) -> State {
        let held = self.installs.lock().ok().and_then(|m| m.get(&env.id).cloned());
        match held {
            Some(state) => state,
            None => self.installed(env).map_or(State::NotInstalled, State::Ready),
        }
    }

    /// Installs `env` in the background unless it is installed, installing, or failed - or, `again`, whatever it is
    /// (unless installing). Answers where it stands now.
    pub fn ensure(self: &Arc<Self>, env: &Environment, again: bool) -> State {
        let Ok(mut installs) = self.installs.lock() else {
            return State::NotInstalled;
        };
        match installs.get(&env.id) {
            Some(State::Installing) => return State::Installing,
            Some(failed @ State::Failed(_)) if !again => return failed.clone(),
            _ => {}
        }
        if !again && let Some(done) = self.installed(env) {
            return State::Ready(done);
        }
        installs.insert(env.id.clone(), State::Installing);
        drop(installs);
        let runtimes = Arc::clone(self);
        let env = env.clone();
        tokio::spawn(async move {
            let outcome = runtimes.install(&env).await;
            if let Ok(mut installs) = runtimes.installs.lock() {
                match outcome {
                    Ok(_) => {
                        installs.remove(&env.id);
                    }
                    Err(why) => {
                        installs.insert(env.id.clone(), State::Failed(why));
                    }
                }
            }
        });
        State::Installing
    }

    /// Every environment installed on this machine, as the command line lists them.
    #[must_use]
    pub fn all_installed(&self) -> Vec<Json> {
        let mut out = Vec::new();
        for kind in [Kind::Python, Kind::Node] {
            let Ok(entries) = std::fs::read_dir(self.settings().root.join(kind.name())) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let read = std::fs::read_to_string(entry.path().join(INSTALLED))
                    .ok()
                    .and_then(|t| serde_json::from_str::<Json>(&t).ok());
                if let Some(mut json) = read {
                    if let Some(fields) = json.as_object_mut() {
                        fields.insert("id".to_owned(), json!(name));
                    }
                    out.push(json);
                }
            }
        }
        out
    }
}
