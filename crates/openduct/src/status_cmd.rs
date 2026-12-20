// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct status`: where this machine's installation keeps its work, what is in each folder and how big it is,
//! whether it is running, changes to its files that could not be taken in, its last backup and last restore drill -
//! and, first of all, whether it is a restore's test copy.

use std::path::Path;

use clap::Args;
use serde_json::{Value, json};

use crate::workspace::{Layout, Purpose, Where, bytes_said, resolve, size_of};

#[derive(Debug, Args)]
pub(crate) struct StatusArgs {
    #[command(flatten)]
    place: Where,
    /// Print it as one JSON document.
    #[arg(long)]
    json: bool,
}

/// A field of a JSON object, `null` when it has none.
fn at<'a>(value: &'a Value, name: &str) -> &'a Value {
    value.get(name).unwrap_or(&Value::Null)
}

/// Whether OpenDuct has the log open now: its lock is held.
pub(crate) fn running(data: &Path) -> bool {
    let Ok(lock) = std::fs::OpenOptions::new().write(true).open(data.join("LOCK")) else {
        return false;
    };
    lock.try_lock().is_err()
}

/// A JSON file of OpenDuct's notes, if there is one that reads.
pub(crate) fn note(layout: &Layout, name: &str) -> Option<Value> {
    let text = std::fs::read_to_string(layout.notes().join(name)).ok()?;
    serde_json::from_str(&text).ok()
}

/// The changes to the workspace's files that could not be taken in: (file, why).
fn not_taken(layout: &Layout) -> Vec<(String, String)> {
    let Some(copies) = note(layout, "copies.json") else {
        return Vec::new();
    };
    let mut out: Vec<(String, String)> = at(&copies, "files")
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(file, entry)| {
            at(entry, "problem")
                .as_str()
                .map(|why| (file.clone(), why.to_owned()))
        })
        .collect();
    out.sort();
    out
}

pub(crate) fn run(args: &StatusArgs) -> Result<(), String> {
    let layout = resolve(&args.place, Purpose::Look)?;
    let is_running = running(&layout.data);
    let cluster = layout.data.join("broker.json").is_file();
    let folders: Vec<Value> = layout
        .parts()
        .iter()
        .map(|p| {
            let (files, bytes) = size_of(&p.path);
            json!({
                "name": p.name, "path": p.path.display().to_string(), "files": files, "bytes": bytes,
                "what": p.what, "there": p.path.is_dir(),
            })
        })
        .collect();
    let problems = not_taken(&layout);
    let last = note(&layout, "backup.json");
    let drill = note(&layout, "drill.json");
    let test_copy = crate::backup::test_copy::read(&layout.data);
    let key_kept = layout.credentials_key().is_file();
    if args.json {
        let shown = json!({
            "version": env!("CARGO_PKG_VERSION"),
            "workspace": layout.workspace.as_ref().map(|w| w.display().to_string()),
            "data": layout.data.display().to_string(),
            "said": layout.said(),
            "running": is_running,
            "cluster": cluster,
            "folders": folders,
            "not_taken": problems.iter().map(|(f, w)| json!({"file": f, "problem": w})).collect::<Vec<_>>(),
            "last_backup": last,
            "last_drill": drill,
            "test_copy": test_copy.as_ref().map(|m| json!({
                "backup": m.backup, "made": m.made, "restored": m.restored,
                "go_live": crate::backup::test_copy::go_live_command(&layout),
            })),
            "credentials_key": key_kept.then(|| layout.credentials_key().display().to_string()),
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&shown).map_err(|e| e.to_string())?
        );
        return Ok(());
    }
    println!("OpenDuct {}: {}", env!("CARGO_PKG_VERSION"), layout.said());
    if let Some(marker) = &test_copy {
        println!(
            "TEST COPY of the backup {} (made {}), put back {}: every trigger is paused and its steps reach nothing \
             outside. To make it live: stop it, then {}",
            marker.backup,
            marker.made,
            marker.restored,
            crate::backup::test_copy::go_live_command(&layout)
        );
    }
    println!(
        "Running: {}",
        match (is_running, cluster) {
            (true, true) => "yes, as a broker of a cluster",
            (true, false) => "yes (its log is in use)",
            (false, true) => "no (a broker of a cluster)",
            (false, false) => "no",
        }
    );
    println!();
    let width = folders
        .iter()
        .map(|f| at(f, "path").as_str().map_or(0, str::len))
        .max()
        .unwrap_or(0);
    for f in &folders {
        let path = at(f, "path").as_str().unwrap_or_default();
        if at(f, "there") == false {
            println!("  {path:<width$}  (not made yet)");
            continue;
        }
        let files = at(f, "files").as_u64().unwrap_or(0);
        let bytes = bytes_said(at(f, "bytes").as_u64().unwrap_or(0));
        println!(
            "  {path:<width$}  {files:>6} {:<5}  {bytes:>10}   {}",
            if files == 1 { "file" } else { "files" },
            at(f, "what").as_str().unwrap_or_default()
        );
    }
    if layout.workspace.is_none() {
        println!();
        println!(
            "  Workflows, pipelines and lookup files are kept in the log. With a workspace folder they are plain files \
             too: start with --workspace (docs/workspace.md); `openduct workflow pull` writes a studio workspace's \
             workflows as files."
        );
    }
    if !problems.is_empty() {
        println!();
        println!("Changes not taken in (each file is left as it is until it is put right):");
        for (file, why) in &problems {
            println!("  {file}: {why}");
        }
    }
    let had_last = last.is_some();
    if let Some(last) = last {
        println!();
        match at(&last, "ok").as_bool() {
            Some(true) => println!(
                "Last backup: {} at {}, {}",
                at(&last, "archive").as_str().unwrap_or("?"),
                at(&last, "at").as_str().unwrap_or("?"),
                bytes_said(at(&last, "bytes").as_u64().unwrap_or(0))
            ),
            _ => println!(
                "Last backup FAILED at {}: {}",
                at(&last, "at").as_str().unwrap_or("?"),
                at(&last, "error").as_str().unwrap_or("?")
            ),
        }
    }
    if let Some(drill) = drill {
        if !had_last {
            println!();
        }
        match at(&drill, "ok").as_bool() {
            Some(true) => println!(
                "Last restore drill: passed at {}, {} put back and checked{}",
                at(&drill, "at").as_str().unwrap_or("?"),
                at(&drill, "backup").as_str().unwrap_or("?"),
                at(&drill, "report")
                    .as_str()
                    .map(|r| format!(" (report: {r})"))
                    .unwrap_or_default()
            ),
            _ => println!(
                "Last restore drill FAILED at {}: {}{}",
                at(&drill, "at").as_str().unwrap_or("?"),
                at(&drill, "failed").as_str().unwrap_or("?"),
                at(&drill, "report")
                    .as_str()
                    .map(|r| format!(" (report: {r})"))
                    .unwrap_or_default()
            ),
        }
    }
    if key_kept {
        println!();
        println!(
            "The key that opens credentials is {}. Backups leave it out: keep a copy somewhere safe, apart from them.",
            layout.credentials_key().display()
        );
    }
    Ok(())
}
