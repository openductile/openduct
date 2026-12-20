// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A backup made, and a backup checked.
//!
//! The log is caught at one moment without stopping anything: the store held still for as long as it takes to make a
//! hard link to each of its files ([`FileStore::checkpoint`]), then each link read up to the length it had - appends
//! after that moment land past it. The workspace folder's copies (`workflows/`, `pipelines/`, `files/`, with what
//! OpenDuct last wrote in them) are added as they are, and `BACKUP.json` last: every file's size and SHA-256, which
//! key opens the credentials, and what the log holds, counted (`inventory`: what a restore drill checks).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read};
use std::path::{Path, PathBuf};

use openduct_storage::{FileStore, checked_path};
use serde_json::{Value, json};

use super::archive::{self, Entry, Writer};
use crate::workspace::Layout;

pub(crate) const MANIFEST: &str = "BACKUP.json";
pub(crate) const README: &str = "README.txt";
pub(crate) const FORMAT: &str = "openduct backup";

/// What a backup says of the key that opens its credentials.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct KeyNote {
    /// `keys` (the workspace's or data directory's keys folder), `key file` (--studio-key-file), `none found`.
    pub kept: &'static str,
    /// Where it was.
    pub path: Option<PathBuf>,
    /// The first 16 hex digits of a SHA-256 of it: what a key given to restore is checked against.
    pub fingerprint: Option<String>,
}

/// A key's fingerprint: never the key, and no use without it.
pub(crate) fn fingerprint(key: &[u8; 32]) -> String {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    ctx.update(b"openduct credentials key fingerprint\0");
    ctx.update(key);
    archive::hex(ctx.finish().as_ref()).chars().take(16).collect()
}

/// A key file read as the studio reads one: 32 bytes as they are, or written as Base64 or hex.
pub(crate) fn read_key(path: &Path) -> Result<[u8; 32], String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Ok(raw) = <[u8; 32]>::try_from(bytes.as_slice()) {
        return Ok(raw);
    }
    let text = String::from_utf8_lossy(&bytes).trim().to_owned();
    let decoded = if text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        (0..32)
            .map(|i| u8::from_str_radix(text.get(i * 2..i * 2 + 2).unwrap_or("zz"), 16).ok())
            .collect::<Option<Vec<u8>>>()
    } else {
        base64(&text)
    };
    decoded
        .and_then(|d| <[u8; 32]>::try_from(d.as_slice()).ok())
        .ok_or_else(|| {
            format!(
                "{}: not a key (32 bytes, as they are or in Base64 or hex)",
                path.display()
            )
        })
}

fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0;
    for c in text.bytes().filter(|c| *c != b'=') {
        acc = (acc << 6) | u32::from(value(c)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xff).ok()?);
        }
    }
    Some(out)
}

/// The key this installation's credentials are sealed with, as far as can be seen from here.
pub(crate) fn key_note(layout: &Layout, key_file: Option<&Path>) -> KeyNote {
    if let Some(file) = key_file {
        return KeyNote {
            kept: "key file",
            path: Some(file.to_path_buf()),
            fingerprint: read_key(file).ok().map(|k| fingerprint(&k)),
        };
    }
    let path = layout.credentials_key();
    match read_key(&path) {
        Ok(key) => KeyNote {
            kept: "keys",
            path: Some(path),
            fingerprint: Some(fingerprint(&key)),
        },
        Err(_) => KeyNote {
            kept: "none found",
            path: None,
            fingerprint: None,
        },
    }
}

/// A backup's time in its name: `20261213-213501Z`.
pub(crate) fn stamp(ms: i64) -> String {
    let iso = super::iso(ms);
    // 2026-12-13T21:35:01Z
    format!(
        "{}{}{}-{}{}{}Z",
        iso.get(0..4).unwrap_or_default(),
        iso.get(5..7).unwrap_or_default(),
        iso.get(8..10).unwrap_or_default(),
        iso.get(11..13).unwrap_or_default(),
        iso.get(14..16).unwrap_or_default(),
        iso.get(17..19).unwrap_or_default()
    )
}

/// Whether a name is a backup's: `openduct-backup-<time>[-n].tar.gz`.
pub(crate) fn is_backup_name(name: &str) -> bool {
    name.starts_with("openduct-backup-") && name.ends_with(".tar.gz") && !name.contains('/')
}

fn readme(made: &str, key: &KeyNote) -> String {
    let key_words = match key.kept {
        "keys" => {
            "The key that opens the credentials is NOT in this backup: it was keys/credentials.key. A restore \
                   needs it: openduct restore <this file> --key-file <a copy of credentials.key>."
        }
        "key file" => {
            "The key that opens the credentials is NOT in this backup: OpenDuct was started with \
                       --studio-key-file. Start the restored installation with the same key file."
        }
        _ => {
            "No key was found where OpenDuct keeps one: the credentials in this backup open only with the key the \
              installation was using."
        }
    };
    format!(
        "An OpenDuct backup, made {made}.\n\n\
         data/        the log: accounts, workspaces, credentials (sealed), every version of every workflow and\n\
                      pipeline, runs and their history, CatchErr, data tables, lookup files.\n\
         workflows/   pipelines/   files/   the workspace folder's plain copies, for reading.\n\
         BACKUP.json  every file's size and SHA-256, and which key opens the credentials.\n\n\
         {key_words}\n\n\
         Put it back with `openduct restore`: it checks every file first. docs/backup.md in OpenDuct's repository\n\
         says more.\n"
    )
}

/// The files of the workspace folder's copies, as paths inside it: `workflows/...`, `pipelines/...`, `files/...`,
/// and OpenDuct's notes on them. Links are left out; so are files being written.
fn copies(layout: &Layout) -> Vec<(String, PathBuf)> {
    let Some(top) = &layout.workspace else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for part in ["workflows", "pipelines", "files"] {
        let mut stack = vec![(part.to_owned(), top.join(part))];
        while let Some((rel, dir)) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.ends_with(".openduct-new") {
                    continue;
                }
                let Ok(kind) = entry.file_type() else { continue };
                let path = format!("{rel}/{name}");
                if kind.is_dir() {
                    stack.push((path, entry.path()));
                } else if kind.is_file() && archive::path_ok(&path) {
                    out.push((path, entry.path()));
                }
            }
        }
    }
    let notes = layout.notes().join("copies.json");
    if notes.is_file() {
        out.push((".openduct/copies.json".to_owned(), notes));
    }
    out.sort();
    out
}

/// What the caught log holds, counted (counts.rs): noted in BACKUP.json for a restore drill to check. A backup whose
/// counts cannot be taken is still made - without them, as a backup of an earlier release is.
fn inventory_of(caught: &Path, files: &[openduct_storage::ManifestFile]) -> Value {
    #[cfg(feature = "studio")]
    match super::counts::of_checkpoint(caught, files) {
        Ok(counts) => serde_json::to_value(counts).unwrap_or(Value::Null),
        Err(e) => {
            tracing::warn!(error = %e, "the backup's counts could not be taken: it is made without them");
            Value::Null
        }
    }
    #[cfg(not(feature = "studio"))]
    {
        let _ = (caught, files);
        Value::Null
    }
}

/// What a backup made holds.
#[derive(Debug, Clone)]
pub(crate) struct Made {
    pub bytes: u64,
    pub made: String,
}

/// Makes a backup of `store` (the installation laid out as `layout`) into the new file `out`.
pub(crate) fn make(
    store: &FileStore,
    layout: &Layout,
    key: &KeyNote,
    out: &Path,
    running: bool,
) -> Result<Made, String> {
    let now = super::now_ms();
    let made = super::iso(now);
    // The moment caught: links, in the store's own folder (its trash is emptied on the next open, should this stop).
    let caught = layout
        .data
        .join("trash")
        .join(format!("backup-{now}-{}", std::process::id()));
    let manifest = store
        .checkpoint(&caught)
        .map_err(|e| format!("the log could not be caught at one moment: {e}"))?;
    let inventory = inventory_of(&caught, &manifest.files);
    let written = (|| -> Result<(), String> {
        // For this account alone: the archive holds the accounts' password hashes and the sealed credentials.
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let mut w = Writer::new(BufWriter::new(file));
        let fail = |e: std::io::Error| format!("{}: {e}", out.display());
        w.add_bytes(README, readme(&made, key).as_bytes()).map_err(fail)?;
        for f in &manifest.files {
            let path = checked_path(&f.path).map_err(|e| e.to_string())?;
            let mut from =
                BufReader::new(File::open(caught.join(&path)).map_err(|e| format!("{}: {e}", f.path))?);
            w.add(&format!("data/{}", f.path), f.len, &mut from)
                .map_err(fail)?;
        }
        for (rel, path) in copies(layout) {
            // A copy changes as people work: what it is when read is what is kept.
            let Ok(bytes) = std::fs::read(&path) else { continue };
            w.add_bytes(&rel, &bytes).map_err(fail)?;
        }
        let entries = w.entries.clone();
        let files: Vec<Value> = entries
            .iter()
            .map(|e| json!({ "path": e.path, "size": e.size, "sha256": e.sha256 }))
            .collect();
        let shown = json!({
            "format": FORMAT,
            "version": 1,
            "made": made,
            "openduct": env!("CARGO_PKG_VERSION"),
            "running": running,
            "from": {
                "workspace": layout.workspace.as_ref().map(|w| w.display().to_string()),
                "data": layout.data.display().to_string(),
            },
            "key": {
                "kept": key.kept,
                "path": key.path.as_ref().map(|p| p.display().to_string()),
                "fingerprint": key.fingerprint,
                "in_backup": false,
            },
            "data_bytes": manifest.bytes(),
            "inventory": inventory,
            "files": files,
        });
        let text = serde_json::to_vec_pretty(&shown).map_err(|e| e.to_string())?;
        w.add_bytes(MANIFEST, &text).map_err(fail)?;
        let mut buffered = w.finish().map_err(fail)?;
        std::io::Write::flush(&mut buffered).map_err(fail)?;
        let file = buffered
            .into_inner()
            .map_err(|e| format!("{}: {}", out.display(), e.error()))?;
        file.sync_all().map_err(fail)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&caught);
    if let Err(e) = written {
        let _ = std::fs::remove_file(out);
        return Err(e);
    }
    Ok(Made {
        bytes: std::fs::metadata(out).map_or(0, |m| m.len()),
        made,
    })
}

/// A backup read through and checked: what its `BACKUP.json` says.
#[derive(Debug, Clone)]
pub(crate) struct Checked {
    pub manifest: Value,
    pub files: usize,
    pub data_bytes: u64,
    /// The format of its log, as its `meta.json` says: what a restore checks this release opens.
    pub log_format: Option<u32>,
}

/// Reads a backup whole and checks it: every file there, of its size and SHA-256, nothing else in it, and a log.
pub(crate) fn check(from: impl Read) -> Result<Checked, String> {
    let mut manifest: Option<Vec<u8>> = None;
    let mut log_format = None;
    let entries = archive::read(from, |path, size, bytes| {
        if path == "data/meta.json" && size <= 64 * 1024 {
            let mut text = Vec::new();
            bytes.read_to_end(&mut text).map_err(|e| e.to_string())?;
            log_format = super::release::log_format(&text);
        }
        if path == MANIFEST {
            if size > 64 * 1024 * 1024 {
                return Err("BACKUP.json is too large to be one".to_owned());
            }
            let mut text = Vec::new();
            bytes.read_to_end(&mut text).map_err(|e| e.to_string())?;
            manifest = Some(text);
        }
        Ok(())
    })?;
    let manifest =
        manifest.ok_or("this is not an OpenDuct backup: it has no BACKUP.json (or it was cut short)")?;
    let manifest: Value =
        serde_json::from_slice(&manifest).map_err(|e| format!("BACKUP.json cannot be read: {e}"))?;
    if manifest.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err("this is not an OpenDuct backup: BACKUP.json says something else".to_owned());
    }
    if manifest.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(
            "this backup was made by a later OpenDuct: restore it with that release or a later one"
                .to_owned(),
        );
    }
    if entries.last().map(|e| e.path.as_str()) != Some(MANIFEST) {
        return Err("the archive is damaged: BACKUP.json is not its last file".to_owned());
    }
    let mut found: BTreeMap<&str, &Entry> = BTreeMap::new();
    for e in &entries {
        if found.insert(e.path.as_str(), e).is_some() {
            return Err(format!("the archive is damaged: {} is in it twice", e.path));
        }
    }
    let listed = manifest
        .get("files")
        .and_then(Value::as_array)
        .ok_or("BACKUP.json lists no files")?;
    let mut named = std::collections::BTreeSet::new();
    for f in listed {
        let path = f.get("path").and_then(Value::as_str).unwrap_or_default();
        let size = f.get("size").and_then(Value::as_u64);
        let sha = f.get("sha256").and_then(Value::as_str);
        let Some(e) = found.get(path) else {
            return Err(format!("{path} is missing from the backup"));
        };
        if Some(e.size) != size || Some(e.sha256.as_str()) != sha {
            return Err(format!("{path} is damaged: it is not what was written"));
        }
        named.insert(path);
    }
    if let Some(extra) = entries
        .iter()
        .find(|e| e.path != MANIFEST && !named.contains(e.path.as_str()))
    {
        return Err(format!(
            "{} is in the archive but not in its BACKUP.json",
            extra.path
        ));
    }
    if !named.contains("data/meta.json") {
        return Err("the backup holds no log (data/meta.json)".to_owned());
    }
    Ok(Checked {
        data_bytes: manifest.get("data_bytes").and_then(Value::as_u64).unwrap_or(0),
        files: entries.len(),
        manifest,
        log_format,
    })
}

/// Checks the backup in the file `path`.
pub(crate) fn check_file(path: &Path) -> Result<Checked, String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    check(BufReader::new(file))
}
