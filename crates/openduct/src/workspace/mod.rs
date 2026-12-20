// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The workspace: one folder holding everything an installation keeps, laid out so a person can find it.
//!
//! ```text
//! <workspace>/
//!   README.txt     what each folder holds
//!   workflows/     one file a workflow, in a folder for each workspace of the studio (copies; see below)
//!   pipelines/     one file a pipeline, the same way
//!   files/         each studio workspace's lookup files, as plain files
//!   data/          the log: every topic, and what the studio keeps in it
//!   keys/          the key credentials are sealed with, and the one sessions are signed with
//!   logs/          OpenDuct's own log, a file a day, with traces and lineage
//!   backups/       what `openduct backup` writes unless told otherwise
//!   .openduct/     OpenDuct's own notes on this folder
//! ```
//!
//! Where it is: `--workspace` (`OPENDUCT_WORKSPACE`), else the default for the system ([`place`]).
//!
//! **A data directory, as before.** `--data-dir <dir>` alone works exactly as it always has: the log, `studio/`
//! (keys), `logs/` and `packages/` in that one folder, and nothing new written there. Given with `--workspace`, the log
//! stays in the data directory - with its keys and logs, when it held an installation already - and the rest is in
//! the workspace. Nothing is ever moved: an installation moves into a workspace by a backup restored there.
//!
//! **Found where it was.** With neither setting, an installation of an earlier release is used where it is: in
//! `openduct-data` of the folder OpenDuct is started in (the command line's old default), or in `/data` on Linux (the
//! container image's).

pub(crate) mod place;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use clap::Args;

use place::{Chosen, Machine, System};

/// Where an installation keeps its work: the settings every command that reaches it shares.
#[derive(Debug, Clone, Default, Args)]
pub(crate) struct Where {
    /// The workspace: one folder holding everything this installation keeps - its workflows, pipelines and files as
    /// plain files, the log, the keys, OpenDuct's own log and its backups. Default: /opt/openduct/workspace (Windows:
    /// C:\OpenDuct\workspace) when this account may use it, else OpenDuct/workspace in the home folder.
    #[arg(long, env = "OPENDUCT_WORKSPACE", value_name = "FOLDER")]
    pub(crate) workspace: Option<PathBuf>,
    /// A data directory for the log, as before workspaces. Alone, it holds everything as it always has (the log,
    /// studio/ with the keys, logs/, packages/) and no workspace folder is made; with --workspace, the log stays in
    /// it and the rest is in the workspace. Created if missing; only one OpenDuct may use it at a time.
    #[arg(long, env = "OPENDUCT_DATA_DIR", value_name = "DIR")]
    pub(crate) data_dir: Option<PathBuf>,
}

/// One folder of an installation: its name, where it is, and what it holds.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub(crate) name: &'static str,
    pub(crate) path: PathBuf,
    pub(crate) what: &'static str,
}

/// How the place was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    /// `--workspace` (or its variable).
    Given,
    /// The system's default.
    Default(Chosen),
    /// `--data-dir` alone: the data directory as before, no workspace folder.
    DataDir,
    /// Neither given, and an installation of an earlier release found where it used to be kept.
    Earlier,
    /// `--workspace` and `--data-dir`: the log in the data directory, the rest in the workspace.
    Both,
}

/// Where each part of an installation is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    /// The workspace folder; `None` for a data directory alone.
    pub(crate) workspace: Option<PathBuf>,
    /// The log (the store).
    pub(crate) data: PathBuf,
    /// The studio's keys (`credentials.key`, `session.key`), unless a key file or a cluster holds them.
    pub(crate) keys: PathBuf,
    /// OpenDuct's own log files, unless `--log-dir` says otherwise.
    pub(crate) logs: PathBuf,
    pub(crate) how: How,
}

/// What a command means to do with the place it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// Use it, making it if need be: `start`, `serve`, `restore`.
    Use,
    /// Look at the one there: `status`, `backup`.
    Look,
}

/// The first line of README.txt: a README that begins with it is OpenDuct's, and is written again when it changes.
const README_FIRST: &str = "This folder is an OpenDuct workspace: everything this installation keeps.";

/// The words of README.txt.
fn readme() -> String {
    format!(
        "{README_FIRST}

workflows/   One file a workflow (YAML, as `openduct workflow pull` writes it), in a folder for each
             workspace of the studio.
pipelines/   One file a pipeline, the same way.
files/       Each studio workspace's lookup files, as plain files.
data/        The log: every topic, and what the studio keeps in it - accounts, credentials (sealed),
             every version of every workflow and pipeline, runs and their history, CatchErr, data tables.
             Never change it by hand.
keys/        credentials.key opens the credentials; session.key signs people's sessions. Backups leave
             this folder out: keep a copy of credentials.key somewhere safe, apart from the backups.
logs/        OpenDuct's own log, a file a day, with traces and lineage.
backups/     What `openduct backup` writes, unless told to write elsewhere.
.openduct/   OpenDuct's own notes on this folder: what it last wrote in it.

The files in workflows/, pipelines/ and files/ are copies: OpenDuct writes each again after every
change, wherever it is made. One changed here is taken in as a new version once it is checked; one
that cannot be taken is left as it is, and `openduct status` says why. A file removed here removes
nothing: it is written again. Delete in the studio, or with `openduct workflow`.

`openduct status` says where everything is and how big it is. docs/workspace.md, in OpenDuct's
repository, says more.
"
    )
}

impl Layout {
    /// A layout in the workspace `top`, the log in it.
    pub(crate) fn of_workspace(top: &Path, how: How) -> Self {
        Self {
            workspace: Some(top.to_path_buf()),
            data: top.join("data"),
            keys: top.join("keys"),
            logs: top.join("logs"),
            how,
        }
    }

    /// A data directory alone, as before workspaces.
    pub(crate) fn of_data_dir(dir: &Path, how: How) -> Self {
        Self {
            workspace: None,
            data: dir.to_path_buf(),
            keys: dir.join("studio"),
            logs: dir.join("logs"),
            how,
        }
    }

    /// The folder everything is under: the workspace, or the data directory.
    pub(crate) fn top(&self) -> &Path {
        self.workspace.as_deref().unwrap_or(&self.data)
    }

    fn part(&self, name: &str) -> Option<PathBuf> {
        self.workspace.as_ref().map(|w| w.join(name))
    }

    pub(crate) fn workflows(&self) -> Option<PathBuf> {
        self.part("workflows")
    }

    pub(crate) fn pipelines(&self) -> Option<PathBuf> {
        self.part("pipelines")
    }

    pub(crate) fn files(&self) -> Option<PathBuf> {
        self.part("files")
    }

    pub(crate) fn backups(&self) -> Option<PathBuf> {
        self.part("backups")
    }

    /// OpenDuct's own notes on the folder: what it last wrote, backup requests and outcomes.
    pub(crate) fn notes(&self) -> PathBuf {
        self.top().join(".openduct")
    }

    /// Where the packages of code steps are kept.
    #[cfg(feature = "studio")]
    pub(crate) fn packages(&self) -> PathBuf {
        self.data.join("packages")
    }

    /// The key credentials are sealed with, when the installation keeps it here.
    pub(crate) fn credentials_key(&self) -> PathBuf {
        self.keys.join("credentials.key")
    }

    /// What a code step may never read: the whole workspace, and the data directory with what is beside it.
    #[cfg(feature = "studio")]
    pub(crate) fn private(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = self.workspace.iter().cloned().collect();
        out.extend([self.data.clone(), self.keys.clone(), self.logs.clone()]);
        out
    }

    /// Every folder of the installation, by name, with what it holds: what `openduct status` and the studio show.
    pub(crate) fn parts(&self) -> Vec<Part> {
        let mut out = Vec::new();
        let mut add = |name: &'static str, path: Option<PathBuf>, what: &'static str| {
            if let Some(path) = path {
                out.push(Part { name, path, what });
            }
        };
        add(
            "workflows",
            self.workflows(),
            "one file a workflow, a folder for each workspace of the studio",
        );
        add("pipelines", self.pipelines(), "one file a pipeline");
        add("files", self.files(), "the lookup files of each studio workspace");
        add(
            "data",
            Some(self.data.clone()),
            "the log: accounts, credentials (sealed), every version, runs, CatchErr, data tables",
        );
        add(
            "keys",
            Some(self.keys.clone()),
            "credentials.key opens the credentials: keep a copy apart from the backups",
        );
        add(
            "logs",
            Some(self.logs.clone()),
            "OpenDuct's own log, a file a day",
        );
        add("backups", self.backups(), "what openduct backup writes here");
        out
    }

    /// The folders, as the studio is given them.
    #[cfg(feature = "studio")]
    pub(crate) fn shown(&self) -> openduct_studio::Folder {
        openduct_studio::Folder {
            workspace: self.workspace.clone(),
            parts: self
                .parts()
                .into_iter()
                .map(|p| openduct_studio::Part {
                    name: p.name.to_owned(),
                    path: p.path,
                    what: p.what.to_owned(),
                })
                .collect(),
            backups: None,
        }
    }

    /// Where it is, in words: the first line OpenDuct prints.
    pub(crate) fn said(&self) -> String {
        match (&self.workspace, self.how) {
            (Some(w), How::Both) => format!(
                "workspace {} (as given), its log in the data directory {}",
                w.display(),
                self.data.display()
            ),
            (Some(w), How::Default(chosen)) => format!("workspace {} ({})", w.display(), chosen.said()),
            (Some(w), _) => format!("workspace {} (as given)", w.display()),
            (None, How::Earlier) => format!(
                "data directory {} (an installation of an earlier release, used where it is: docs/workspace.md says \
                 how to move it into a workspace)",
                self.data.display()
            ),
            (None, _) => format!(
                "data directory {} (no workspace folder: `openduct status` says where everything is)",
                self.data.display()
            ),
        }
    }

    /// The folders of a workspace made, and its README written: before anything is kept in it. A data directory
    /// alone is left as it is; the store makes its own folder.
    pub(crate) fn prepare(&self) -> Result<(), String> {
        let Some(top) = &self.workspace else {
            return Ok(());
        };
        private_dir(top)?;
        for part in ["workflows", "pipelines", "files"] {
            std::fs::create_dir_all(top.join(part))
                .map_err(|e| format!("cannot make {}: {e}", top.join(part).display()))?;
        }
        // The backups hold the accounts' password hashes and the sealed credentials: this account's alone.
        for private in [&self.keys, &self.logs, &self.notes(), &top.join("backups")] {
            private_dir(private)?;
        }
        let file = top.join("README.txt");
        let words = readme();
        let ours = match std::fs::read_to_string(&file) {
            Ok(text) => text.starts_with(README_FIRST) && text != words,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => false,
        };
        if ours {
            std::fs::write(&file, words).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
        }
        Ok(())
    }
}

/// A folder made for this account alone (on Unix); one that is there is left as it is.
fn private_dir(path: &Path) -> Result<(), String> {
    if path.is_dir() {
        return Ok(());
    }
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(path)
        .map_err(|e| format!("cannot make {}: {e}", path.display()))
}

/// Whether this account may write in the folder `dir`: a file of its own made there, and taken away.
fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".openduct-probe-{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// This machine, as the defaults read it.
fn this_machine<'a>(
    exists: &'a dyn Fn(&Path) -> bool,
    writable: &'a dyn Fn(&Path) -> bool,
    make: &'a dyn Fn(&Path) -> bool,
) -> Machine<'a> {
    let system = System::this();
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let home = if system == System::Windows {
        var("USERPROFILE").or_else(|| var("HOME"))
    } else {
        var("HOME")
    };
    Machine {
        system,
        home: home.map(PathBuf::from),
        drive: var("SystemDrive").and_then(|d| d.into_string().ok()),
        exists,
        writable,
        make,
    }
}

/// Where earlier releases kept an installation when not told: the command line's `openduct-data` in the folder it
/// started in, and on Linux the container image's `/data`.
fn earlier_places(system: System, current: &Path) -> Vec<PathBuf> {
    let mut out = vec![current.join("openduct-data")];
    if system == System::Linux {
        out.push(PathBuf::from("/data"));
    }
    out
}

/// Whether `dir` holds a log of OpenDuct's (its store's `meta.json` at the top).
fn holds_log(dir: &Path) -> bool {
    dir.join("meta.json").is_file()
}

/// The installation's layout, as `given` says and this machine has it.
pub(crate) fn resolve(given: &Where, purpose: Purpose) -> Result<Layout, String> {
    let current = std::env::current_dir().map_err(|e| format!("cannot read the current folder: {e}"))?;
    let exists = |p: &Path| p.is_dir();
    let make = |p: &Path| private_dir(p).is_ok();
    let machine = this_machine(&exists, &writable, &make);
    resolve_on(given, purpose, &machine, &current, &holds_log)
}

/// [`resolve`], on a machine described rather than read: what the tests run.
pub(crate) fn resolve_on(
    given: &Where,
    purpose: Purpose,
    machine: &Machine<'_>,
    current: &Path,
    holds_log: &dyn Fn(&Path) -> bool,
) -> Result<Layout, String> {
    let absolute = |p: &Path| {
        if p.is_absolute() || (machine.system == System::Windows && p.to_string_lossy().contains(':')) {
            p.to_path_buf()
        } else {
            current.join(p)
        }
    };
    let workspace = given
        .workspace
        .as_deref()
        .filter(|p| !p.as_os_str().is_empty())
        .map(absolute);
    let data = given
        .data_dir
        .as_deref()
        .filter(|p| !p.as_os_str().is_empty())
        .map(absolute);
    if let Some(w) = &workspace {
        if let Some(why) = place::refused(w) {
            return Err(why);
        }
        if holds_log(w) {
            return Err(format!(
                "{} is the data directory of an earlier OpenDuct (its log is at its top): give it as --data-dir {}, \
                 or move it into a workspace with a backup restored there (docs/workspace.md)",
                w.display(),
                w.display()
            ));
        }
    }
    match (workspace, data) {
        (Some(w), Some(d)) => {
            // An installation that ran from the data directory keeps its keys and its log files there.
            let earlier = holds_log(&d) || (machine.exists)(&d.join("studio"));
            let mut layout = Layout::of_workspace(&w, How::Both);
            if earlier {
                layout.keys = d.join("studio");
                layout.logs = d.join("logs");
            }
            layout.data = d;
            Ok(layout)
        }
        (Some(w), None) => Ok(Layout::of_workspace(&w, How::Given)),
        (None, Some(d)) => Ok(Layout::of_data_dir(&d, How::DataDir)),
        (None, None) => {
            if let Some(found) = earlier_places(machine.system, current)
                .into_iter()
                .find(|p| holds_log(p))
            {
                return Ok(Layout::of_data_dir(&found, How::Earlier));
            }
            let found = match purpose {
                Purpose::Use => place::to_use(machine)?,
                Purpose::Look => place::in_use(machine).ok_or_else(|| {
                    let looked: Vec<String> = place::looked_in(machine)
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect();
                    format!(
                        "there is no OpenDuct workspace on this machine yet (looked in {}): give --workspace, or \
                         --data-dir for a data directory",
                        looked.join(" and ")
                    )
                })?,
            };
            Ok(Layout::of_workspace(&found.0, How::Default(found.1)))
        }
    }
}

/// How many files a folder holds, and their bytes, every folder below counted; links are not followed.
pub(crate) fn size_of(path: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                stack.push(entry.path());
            } else if kind.is_file() {
                files += 1;
                bytes += entry.metadata().map_or(0, |m| m.len());
            }
        }
    }
    (files, bytes)
}

/// Bytes in words: `512 B`, `48.0 KiB`, `1.4 GiB`.
pub(crate) fn bytes_said(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS.get(unit).copied().unwrap_or("B"))
    }
}
