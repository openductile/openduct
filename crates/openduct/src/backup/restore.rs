// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A backup put back: checked whole first - its files, its release (release.rs) and its key - then written beside the
//! place it goes and moved there in one step, so a restore that fails part way leaves nothing behind but what was
//! there. A test copy's marker is written with it, in the same step.

use std::fs::File;
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::make::{self, Checked, MANIFEST, README};
use crate::workspace::Layout;

/// What a restore is given.
#[derive(Debug)]
pub(crate) struct Asked<'a> {
    pub archive: &'a Path,
    pub layout: &'a Layout,
    /// The key that opens the credentials, when the backup says it was in the keys folder.
    pub key_file: Option<&'a Path>,
    /// The key that signs sessions; none: a new one, and everyone signs in again.
    pub session_key_file: Option<&'a Path>,
    /// Restore without the key: the credentials stay sealed until the key is put in place.
    pub without_key: bool,
    /// Move what is in the place aside first.
    pub replace: bool,
    /// Put back as a test copy (test_copy.rs): paused, and reaching nothing outside, until it goes live.
    pub test_copy: Option<super::test_copy::Marker>,
}

/// What a restore did.
#[derive(Debug)]
pub(crate) struct Restored {
    pub checked: Checked,
    pub moved_aside: Option<PathBuf>,
    pub key_written: bool,
    pub key_kept: String,
    /// The release that made it, as it stands to this one.
    pub release: super::release::Judged,
}

/// Whether a folder has anything in it.
fn has_files(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_some())
}

/// The key's checks: the one given is the one the backup was made with.
fn key_checked(asked: &Asked<'_>, manifest: &Value) -> Result<Option<[u8; 32]>, String> {
    let key = manifest.get("key").cloned().unwrap_or_default();
    let kept = key.get("kept").and_then(Value::as_str).unwrap_or("none found");
    let fingerprint = key.get("fingerprint").and_then(Value::as_str);
    let Some(file) = asked.key_file else {
        if asked.without_key || kept == "none found" {
            return Ok(None);
        }
        return Err(match kept {
            "key file" => "the backup's credentials are sealed with the key file OpenDuct was started with \
                (--studio-key-file): give it with --key-file, so it is checked before anything is written; or \
                --without-key, and start with that key file"
                .to_owned(),
            _ => "the backup's credentials are sealed with the installation's key (keys/credentials.key), which no \
                backup holds: give a copy of it with --key-file; or --without-key, and the credentials stay sealed \
                until it is put in place"
                .to_owned(),
        });
    };
    let given = make::read_key(file)?;
    if let Some(expected) = fingerprint
        && make::fingerprint(&given) != expected
    {
        return Err(format!(
            "{} is not the key this backup's credentials are sealed with: nothing was changed",
            file.display()
        ));
    }
    Ok(Some(given))
}

/// Where a file of the backup goes in the new place; `None`: left out.
fn target_of(layout: &Layout, staged: &Path, path: &str) -> Option<PathBuf> {
    let top = layout.top();
    let into = |p: &Path| staged.join(p.strip_prefix(top).unwrap_or(p));
    if let Some(rest) = path.strip_prefix("data/") {
        return Some(into(&layout.data).join(rest));
    }
    layout.workspace.as_ref()?;
    for part in ["workflows/", "pipelines/", "files/"] {
        if path.starts_with(part) {
            return Some(staged.join(path));
        }
    }
    (path == ".openduct/copies.json").then(|| into(&layout.notes()).join("copies.json"))
}

fn write_key(path: &Path, key: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    file.write_all(key)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Restores `asked.archive` into `asked.layout`.
pub(crate) fn restore(asked: &Asked<'_>) -> Result<Restored, String> {
    let layout = asked.layout;
    if layout.workspace.is_some() && !layout.data.starts_with(layout.top()) {
        return Err(
            "restore into one place: --workspace (the log goes in its data folder), or --data-dir alone"
                .to_owned(),
        );
    }
    // Everything checked before anything is changed.
    let checked = make::check_file(asked.archive)?;
    let release = super::release::judge(
        checked.manifest.get("openduct").and_then(Value::as_str),
        checked.log_format,
    )?;
    let key = key_checked(asked, &checked.manifest)?;
    let kept = checked
        .manifest
        .pointer("/key/kept")
        .and_then(Value::as_str)
        .unwrap_or("none found")
        .to_owned();
    let session_key = asked.session_key_file.map(make::read_key).transpose()?;
    let top = layout.top().to_path_buf();
    if crate::status_cmd::running(&layout.data) {
        return Err(format!("OpenDuct is running on {}: stop it first", top.display()));
    }
    let occupied = has_files(&top);
    if occupied && !asked.replace {
        return Err(format!(
            "{} is not empty: restore into a new place, or give --replace to move what is there aside first (it is \
             kept, never deleted)",
            top.display()
        ));
    }
    let parent = top
        .parent()
        .ok_or_else(|| format!("{}: a restore needs a folder to put it in", top.display()))?;
    std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    let name = top
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stamp = make::stamp(super::now_ms());
    let staged = parent.join(format!(".{name}.restoring-{stamp}"));
    let _ = std::fs::remove_dir_all(&staged);
    let written = (|| -> Result<(), String> {
        let file = File::open(asked.archive).map_err(|e| format!("{}: {e}", asked.archive.display()))?;
        super::archive::read(BufReader::new(file), |path, _size, bytes| {
            if path == MANIFEST || path == README {
                return Ok(());
            }
            let Some(to) = target_of(layout, &staged, path) else {
                return Ok(());
            };
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            let mut out = File::create_new(&to).map_err(|e| format!("{}: {e}", to.display()))?;
            std::io::copy(bytes, &mut out).map_err(|e| format!("{}: {e}", to.display()))?;
            out.sync_all().map_err(|e| format!("{}: {e}", to.display()))
        })?;
        let in_staged = |p: &Path| staged.join(p.strip_prefix(&top).unwrap_or(p));
        if let Some(key) = &key
            && kept != "key file"
        {
            write_key(&in_staged(&layout.credentials_key()), key)?;
        }
        if let Some(session) = &session_key {
            write_key(&in_staged(&layout.keys.join("session.key")), session)?;
        }
        // The log opens: a restore that would not start is found now, not at the first start.
        let data = in_staged(&layout.data);
        if let Some(marker) = &asked.test_copy {
            let mut marker = marker.clone();
            if marker.made.is_empty() {
                checked
                    .manifest
                    .get("made")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .clone_into(&mut marker.made);
            }
            super::test_copy::write(&data, &marker)?;
        }
        let opened = openduct_storage::FileStore::open(&data, openduct_storage::FileStoreConfig::default())
            .map_err(|e| format!("the restored log does not open: {e}"))?;
        drop(opened);
        Ok(())
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&staged);
        return Err(e);
    }
    let moved_aside = if occupied {
        let aside = parent.join(format!("{name}.before-restore-{stamp}"));
        std::fs::rename(&top, &aside).map_err(|e| {
            let _ = std::fs::remove_dir_all(&staged);
            format!("{} could not be moved aside: {e}", top.display())
        })?;
        Some(aside)
    } else {
        if top.is_dir() {
            let _ = std::fs::remove_dir(&top);
        }
        None
    };
    std::fs::rename(&staged, &top).map_err(|e| format!("{}: {e}", top.display()))?;
    if layout.workspace.is_some() {
        layout.prepare()?;
    }
    let mut checked = checked;
    if let Some(files) = checked.manifest.get_mut("files") {
        *files = Value::Null;
    }
    Ok(Restored {
        checked,
        moved_aside,
        key_written: key.is_some() && kept != "key file",
        key_kept: kept,
        release,
    })
}
