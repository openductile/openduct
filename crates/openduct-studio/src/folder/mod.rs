// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The workspace folder's copies: each workflow, pipeline and lookup file of the studio written as a plain file.
//!
//! **One source of truth.** What runs read is the log: it holds every version, it is what the nodes of a cluster
//! share, and what a backup keeps. The files are faithful copies of it, written again a moment after every change,
//! wherever it is made (the studio, `openduct workflow push`, Git, a promotion, another node):
//!
//! ```text
//! workflows/<studio workspace>/<workflow>.yaml   as `openduct workflow pull` writes it, `on:` saying on or off
//! pipelines/<studio workspace>/<pipeline>.yaml   the pipeline file, as written
//! files/<studio workspace>/<path>                each lookup file's bytes
//! ```
//!
//! **A file changed by hand** is taken in as the studio takes an edit: checked first, then kept as a new version
//! (its history says it came from the file), and written back in OpenDuct's own form - comments and layout are not
//! kept. A change that cannot be taken (a mistake in it, a workspace that takes changes only by push or promotion)
//! is left on disk as it is, and the reason is kept in `.openduct/copies.json` for `openduct status` and the studio
//! to show, until the file is put right. A new file is taken in as a new workflow, pipeline or lookup file (off),
//! and then kept under its own name. A removed file removes nothing: it is written again.
//!
//! **Never an edit lost.** Should the studio change the same workflow before the hand edit is taken in, the person's
//! text is moved beside it as `<file>.mine-<time>` and the studio's written; the same for a file found where a copy
//! goes that OpenDuct did not write, and for an edited copy of something deleted in the studio.
//!
//! Each node of a cluster writes its own folder's copies, and takes in the changes made in it.

mod take;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ring::digest;
use serde::{Deserialize, Serialize};

use crate::State;
use crate::model::Workspace;

/// How often the copies are brought up to date.
const EVERY: Duration = Duration::from_secs(2);

/// The installation's folders, as the studio shows them and keeps its copies in.
#[derive(Debug, Clone, Default)]
pub struct Folder {
    /// The workspace folder; `None`: none (a data directory alone, or in memory), and no copies are written.
    pub workspace: Option<PathBuf>,
    /// Every folder of the installation, for the studio to show: its name, where it is, and what it holds.
    pub parts: Vec<Part>,
    /// How backups are made, in words (`every day, the newest 7 kept in ...`); `None`: by hand only.
    pub backups: Option<String>,
}

/// One folder of the installation.
#[derive(Debug, Clone)]
pub struct Part {
    pub name: String,
    pub path: PathBuf,
    pub what: String,
}

/// What OpenDuct last wrote in the folder, and what it could not take in: `.openduct/copies.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Notes {
    #[serde(default)]
    pub files: BTreeMap<String, Entry>,
}

/// One file of the copies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// `workflow`, `pipeline` or `file`.
    pub kind: String,
    /// The studio workspace's id.
    pub workspace: String,
    /// The workflow's or pipeline's id, or the lookup file's path.
    pub item: String,
    /// What OpenDuct last wrote, or last took in: SHA-256, in hex.
    pub sha256: String,
    /// The file as last seen: its length and when it was changed (nanoseconds), and its SHA-256 then.
    #[serde(default)]
    pub seen: Option<(u64, u128, String)>,
    /// Why the file as it is now could not be taken in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// The SHA-256 of the file the problem is about: it is tried again once the file changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_sha256: Option<String>,
}

/// What a copy should hold now.
#[derive(Debug, Clone)]
pub(crate) struct Want {
    pub kind: &'static str,
    pub workspace: String,
    pub item: String,
    pub sha256: String,
    /// The text to write; `None` for a lookup file, read from the log only when it is written.
    pub text: Option<String>,
}

/// What to do with one copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// It holds what it should.
    Same,
    /// Write it: missing, or changed in the studio and not by hand.
    Write,
    /// Changed by hand: take it in.
    Take,
    /// Changed by hand and in the studio, or a file OpenDuct did not write: move it aside, then write.
    Aside,
    /// Changed by hand, and could not be taken in as it is: left until it changes.
    Stuck,
}

/// What to do with a copy, from what it should hold, what is on disk, and what was last written.
pub(crate) fn decide(want: &str, disk: Option<&str>, kept: Option<&Entry>) -> Step {
    let Some(disk) = disk else {
        return Step::Write;
    };
    if disk == want {
        return Step::Same;
    }
    let Some(kept) = kept else {
        return Step::Aside;
    };
    if disk == kept.sha256 {
        return Step::Write;
    }
    if want != kept.sha256 {
        return Step::Aside;
    }
    if kept.problem_sha256.as_deref() == Some(disk) {
        return Step::Stuck;
    }
    Step::Take
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    digest::digest(&digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// A name for each studio workspace's folder: its name in small letters and dashes, unique.
pub(crate) fn folder_names(workspaces: &[Workspace]) -> Vec<(Workspace, String)> {
    let mut sorted: Vec<&Workspace> = workspaces.iter().filter(|w| w.deleted.is_none()).collect();
    sorted.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    let mut taken = HashSet::new();
    sorted
        .into_iter()
        .map(|w| {
            let mut stem = openduct_flow::slug(&w.name);
            if stem.is_empty() {
                stem = "workspace".to_owned();
            }
            let mut name = stem.clone();
            let mut n = 2;
            while !taken.insert(name.clone()) {
                name = format!("{stem}-{n}");
                n += 1;
            }
            (w.clone(), name)
        })
        .collect()
}

/// A path of the folder, from its parts joined with `/`: never above it.
pub(crate) fn under(top: &Path, relative: &str) -> Option<PathBuf> {
    let mut out = top.to_path_buf();
    for part in relative.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') {
            return None;
        }
        out.push(part);
    }
    Some(out)
}

/// The file as it is now: its SHA-256, read again only when its length or time changed since it was last seen.
fn on_disk(path: &Path, kept: Option<&Entry>) -> Option<(String, (u64, u128))> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let changed = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let stamp = (meta.len(), changed);
    if let Some((len, at, sha)) = kept.and_then(|k| k.seen.as_ref())
        && (*len, *at) == stamp
    {
        return Some((sha.clone(), stamp));
    }
    let bytes = std::fs::read(path).ok()?;
    Some((sha256_hex(&bytes), stamp))
}

/// Writes a file whole, or not at all: a new file beside it, then renamed over it.
pub(crate) fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("no folder")?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let new = parent.join(format!(".{name}.openduct-new"));
    std::fs::write(&new, bytes).map_err(|e| format!("{}: {e}", new.display()))?;
    std::fs::rename(&new, path).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        format!("{}: {e}", path.display())
    })
}

/// Moves a person's file beside where it was, as `<name>.mine-<time>`: what it is moved to.
fn set_aside(path: &Path) -> Option<PathBuf> {
    let stamp = openduct_flow::runner::iso(crate::workflows::now_ms())
        .replace([':', '-'], "")
        .replace('.', "");
    let name = path.file_name()?.to_string_lossy().into_owned();
    let aside = path.with_file_name(format!("{name}.mine-{stamp}"));
    std::fs::rename(path, &aside).ok().map(|()| aside)
}

impl Notes {
    fn path(top: &Path) -> PathBuf {
        top.join(".openduct").join("copies.json")
    }

    pub(crate) fn read(top: &Path) -> Self {
        std::fs::read(Self::path(top))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn write(&self, top: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self)
            && let Err(e) = write_whole(&Self::path(top), &bytes)
        {
            tracing::warn!(error = %e, "the workspace folder's notes could not be written");
        }
    }
}

/// What every copy should hold now, by its path in the folder.
async fn wanted(state: &State) -> BTreeMap<String, Want> {
    let _ = state.model.workspaces.refresh().await;
    let _ = state.model.pipelines.refresh().await;
    let _ = state.model.files.refresh().await;
    let workspaces: Vec<Workspace> = state
        .model
        .workspaces
        .all()
        .await
        .into_iter()
        .map(|(_, w)| w)
        .collect();
    let mut pipelines: Vec<_> = state
        .model
        .pipelines
        .all()
        .await
        .into_iter()
        .map(|(_, p)| p)
        .collect();
    pipelines.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    let files: Vec<_> = state
        .model
        .files
        .all()
        .await
        .into_iter()
        .map(|(_, f)| f)
        .collect();
    let mut out = BTreeMap::new();
    for (ws, name) in folder_names(&workspaces) {
        let all = crate::cicd::apply::current(state, &ws.id).await;
        let mut taken = HashSet::new();
        for (record, c) in &all {
            let file = crate::workflow_files::file_name(&record.name, &mut taken);
            let definition = crate::cicd::apply::portable(&c.definition, &all);
            let text = crate::workflow_files::write(&definition, record.active);
            out.insert(
                format!("workflows/{name}/{file}"),
                Want {
                    kind: "workflow",
                    workspace: ws.id.clone(),
                    item: record.id.clone(),
                    sha256: sha256_hex(text.as_bytes()),
                    text: Some(text),
                },
            );
        }
        let mut taken = HashSet::new();
        for p in pipelines
            .iter()
            .filter(|p| p.workspace == ws.id && p.deleted.is_none())
        {
            let file = crate::workflow_files::file_name(&p.name, &mut taken);
            out.insert(
                format!("pipelines/{name}/{file}"),
                Want {
                    kind: "pipeline",
                    workspace: ws.id.clone(),
                    item: p.id.clone(),
                    sha256: sha256_hex(p.source.as_bytes()),
                    text: Some(p.source.clone()),
                },
            );
        }
        for f in files
            .iter()
            .filter(|f| f.workspace == ws.id && f.deleted.is_none())
        {
            out.insert(
                format!("files/{name}{}", f.path),
                Want {
                    kind: "file",
                    workspace: ws.id.clone(),
                    item: f.path.clone(),
                    sha256: f.sha256.clone(),
                    text: None,
                },
            );
        }
    }
    out
}

/// The bytes a copy is written with.
async fn bytes_of(state: &State, want: &Want) -> Result<Vec<u8>, String> {
    match &want.text {
        Some(text) => Ok(text.clone().into_bytes()),
        None => crate::files::bytes_at(state, &want.workspace, &want.item).await,
    }
}

/// Brings the copies up to date once: what the loop does every [`EVERY`].
pub(crate) async fn pass(state: &State, top: &Path) {
    let mut notes = Notes::read(top);
    let before = notes.clone();
    let wants = wanted(state).await;
    for (relative, want) in &wants {
        let Some(path) = under(top, relative) else {
            continue;
        };
        let kept = notes.files.get(relative);
        let disk = on_disk(&path, kept);
        let step = decide(&want.sha256, disk.as_ref().map(|(s, _)| s.as_str()), kept);
        match step {
            Step::Same => {
                let entry = notes.files.entry(relative.clone()).or_default();
                fill(entry, want);
                entry.sha256.clone_from(&want.sha256);
                entry.seen = disk.map(|(sha, (len, at))| (len, at, sha));
                entry.problem = None;
                entry.problem_sha256 = None;
            }
            Step::Stuck => {}
            Step::Take => {
                let Some((sha, _)) = disk else { continue };
                let taken = match std::fs::read(&path) {
                    Ok(bytes) => {
                        take::take(
                            state,
                            want.kind,
                            &want.workspace,
                            Some(&want.item),
                            relative,
                            &bytes,
                        )
                        .await
                    }
                    Err(e) => Err(format!("cannot be read: {e}")),
                };
                let entry = notes.files.entry(relative.clone()).or_default();
                match taken {
                    Ok(()) => {
                        tracing::info!(file = %relative, "a change to the workspace folder taken in");
                        entry.sha256 = sha;
                        entry.problem = None;
                        entry.problem_sha256 = None;
                    }
                    Err(why) => {
                        tracing::warn!(file = %relative, problem = %why, "a change to the workspace folder not taken in");
                        entry.problem = Some(why);
                        entry.problem_sha256 = Some(sha);
                    }
                }
            }
            Step::Write | Step::Aside => {
                let aside = (step == Step::Aside).then(|| set_aside(&path)).flatten();
                if let Some(aside) = &aside {
                    tracing::warn!(file = %relative, kept = %aside.display(),
                        "a file in the workspace folder moved aside: the studio's copy is written in its place");
                }
                let written = match bytes_of(state, want).await {
                    Ok(bytes) => write_whole(&path, &bytes),
                    Err(e) => Err(e),
                };
                let entry = notes.files.entry(relative.clone()).or_default();
                fill(entry, want);
                match written {
                    Ok(()) => {
                        entry.sha256.clone_from(&want.sha256);
                        entry.seen = on_disk(&path, None).map(|(sha, (len, at))| (len, at, sha));
                        entry.problem = aside.map(|a| {
                            format!(
                                "changed here and in the studio: the studio's is written, the one changed here kept as {}",
                                a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                            )
                        });
                        entry.problem_sha256 = None;
                    }
                    Err(e) => {
                        tracing::warn!(file = %relative, error = %e, "a copy in the workspace folder not written")
                    }
                }
            }
        }
    }
    gone(top, &wants, &mut notes);
    new_files(state, top, &wants, &mut notes).await;
    if notes != before {
        notes.write(top);
    }
}

fn fill(entry: &mut Entry, want: &Want) {
    want.kind.clone_into(&mut entry.kind);
    entry.workspace.clone_from(&want.workspace);
    entry.item.clone_from(&want.item);
}

/// Copies of what the studio no longer has (deleted, renamed, a workspace renamed): removed, unless changed by hand -
/// then moved aside.
fn gone(top: &Path, wants: &BTreeMap<String, Want>, notes: &mut Notes) {
    let old: Vec<String> = notes
        .files
        .keys()
        .filter(|k| !wants.contains_key(*k) && !k.starts_with("new:"))
        .cloned()
        .collect();
    for relative in old {
        let Some(entry) = notes.files.remove(&relative) else {
            continue;
        };
        let Some(path) = under(top, &relative) else {
            continue;
        };
        match on_disk(&path, Some(&entry)) {
            Some((sha, _)) if sha == entry.sha256 => {
                let _ = std::fs::remove_file(&path);
            }
            Some(_) => {
                if let Some(aside) = set_aside(&path) {
                    tracing::warn!(file = %relative, kept = %aside.display(),
                        "a copy changed by hand is gone from the studio: moved aside");
                }
            }
            None => {}
        }
    }
}

/// Files a person put in a studio workspace's folder that are no copy: taken in as new.
async fn new_files(state: &State, top: &Path, wants: &BTreeMap<String, Want>, notes: &mut Notes) {
    let _ = state.model.workspaces.refresh().await;
    let workspaces: Vec<Workspace> = state
        .model
        .workspaces
        .all()
        .await
        .into_iter()
        .map(|(_, w)| w)
        .collect();
    let mut seen = BTreeSet::new();
    for (ws, name) in folder_names(&workspaces) {
        for (kind, folder) in [
            ("workflow", "workflows"),
            ("pipeline", "pipelines"),
            ("file", "files"),
        ] {
            let base = format!("{folder}/{name}");
            for relative in listed(top, &base, kind == "file") {
                if wants.contains_key(&relative) {
                    continue;
                }
                let file_name = relative.rsplit('/').next().unwrap_or_default();
                if kind != "file" && !crate::workflow_files::is_workflow_file(file_name) {
                    continue;
                }
                let key = format!("new:{relative}");
                seen.insert(key.clone());
                let Some(path) = under(top, &relative) else {
                    continue;
                };
                let kept = notes.files.get(&key);
                let Some((sha, _)) = on_disk(&path, kept) else {
                    continue;
                };
                if kept.and_then(|k| k.problem_sha256.as_deref()) == Some(sha.as_str()) {
                    continue;
                }
                let taken = match std::fs::read(&path) {
                    Ok(bytes) => take::take(state, kind, &ws.id, None, &relative, &bytes).await,
                    Err(e) => Err(format!("cannot be read: {e}")),
                };
                match taken {
                    Ok(()) => {
                        tracing::info!(file = %relative, "a new file in the workspace folder taken in");
                        notes.files.remove(&key);
                        seen.remove(&key);
                        // Kept under its own name from now on: this one is the same, so it goes.
                        if kind != "file" {
                            let _ = std::fs::remove_file(&path);
                        }
                    }
                    Err(why) => {
                        tracing::warn!(file = %relative, problem = %why, "a new file in the workspace folder not taken in");
                        notes.files.insert(
                            key,
                            Entry {
                                kind: kind.to_owned(),
                                workspace: ws.id.clone(),
                                item: relative.clone(),
                                problem: Some(why),
                                problem_sha256: Some(sha),
                                ..Entry::default()
                            },
                        );
                    }
                }
            }
        }
    }
    notes
        .files
        .retain(|k, _| !k.starts_with("new:") || seen.contains(k));
}

/// The files of a folder of the copies, as paths from the top; hidden ones, those moved aside and links left out.
fn listed(top: &Path, base: &str, deep: bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![base.to_owned()];
    while let Some(relative) = stack.pop() {
        let Some(dir) = under(top, &relative) else {
            continue;
        };
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.contains(".mine-") {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = format!("{relative}/{name}");
            if kind.is_dir() && deep {
                stack.push(path);
            } else if kind.is_file() {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// How many files a folder holds, and their bytes; links are not followed.
fn size_of(path: &Path) -> (u64, u64) {
    let (mut files, mut bytes) = (0u64, 0u64);
    let mut stack = vec![path.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else { continue };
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

/// `GET /api/installation/folder`: where the installation keeps its work, each folder's size, the changes to its
/// files not taken in, and its backups, with how the last restore drill went - for the installation's admin. A
/// restore's test copy says so.
pub(crate) async fn shown(state: &State) -> serde_json::Value {
    let folder = state.folder.clone();
    let test_copy = state.installation.test_copy().cloned();
    tokio::task::spawn_blocking(move || {
        let parts: Vec<serde_json::Value> = folder
            .parts
            .iter()
            .map(|p| {
                let (files, bytes) = size_of(&p.path);
                serde_json::json!({
                    "name": p.name, "path": p.path.display().to_string(), "what": p.what,
                    "files": files, "bytes": bytes, "there": p.path.is_dir(),
                })
            })
            .collect();
        let (not_taken, last, drill) = match &folder.workspace {
            Some(top) => {
                let notes = Notes::read(top);
                let not_taken: Vec<serde_json::Value> = notes
                    .files
                    .iter()
                    .filter_map(|(file, e)| {
                        e.problem.as_ref().map(|p| {
                            serde_json::json!({ "file": file.strip_prefix("new:").unwrap_or(file), "problem": p })
                        })
                    })
                    .collect();
                let note = |name: &str| -> serde_json::Value {
                    std::fs::read(top.join(".openduct").join(name))
                        .ok()
                        .and_then(|b| serde_json::from_slice(&b).ok())
                        .unwrap_or_default()
                };
                (not_taken, note("backup.json"), note("drill.json"))
            }
            None => (Vec::new(), serde_json::Value::Null, serde_json::Value::Null),
        };
        serde_json::json!({
            "workspace": folder.workspace.as_ref().map(|w| w.display().to_string()),
            "parts": parts,
            "not_taken": not_taken,
            "backups": { "schedule": folder.backups, "last": last, "drill": drill },
            "test_copy": test_copy,
        })
    })
    .await
    .unwrap_or_default()
}

/// Keeps the copies up to date while the studio runs.
pub(crate) async fn keep_copying(state: Arc<State>) {
    let Some(top) = state.folder.workspace.clone() else {
        return;
    };
    loop {
        pass(&state, &top).await;
        tokio::time::sleep(EVERY).await;
    }
}
