// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Backups made by a running OpenDuct: asked for by `openduct backup` through `.openduct/requests`, and made on a
//! schedule (`--backup-every`) - and drilled on one (`--drill-every`, drill.rs).
//!
//! A request is a file `<id>.json` put in the folder (made by the account OpenDuct runs as, for it alone). OpenDuct
//! takes it (renamed `<id>.taken`), writes the archive as `<id>.tar.gz` and then `<id>.done.json` with how it went.
//! The command checks the archive and takes it from there. What is left behind is cleared after a day.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use clap::Args;
use openduct_storage::FileStore;
use serde_json::{Value, json};

use super::make::{self, KeyNote};
use super::place::{self, Dest};
use super::{iso, notes_dir, now_ms};
use crate::workspace::Layout;

/// How long `openduct backup` waits for a running OpenDuct to take its request.
const TAKEN_WITHIN: Duration = Duration::from_secs(20);
/// How often requests are looked for.
const LOOK_EVERY: Duration = Duration::from_millis(500);
/// What is left in the requests folder longer than this is cleared.
const LEFT_FOR: Duration = Duration::from_secs(86_400);

/// Backups on a schedule, as `openduct start` and `openduct serve` are told.
#[derive(Debug, Clone, Default, Args)]
pub(crate) struct ScheduleArgs {
    /// Back up the whole installation every so long, without stopping it: 30m, 6h, 1d. Off unless given.
    #[arg(long, env = "OPENDUCT_BACKUP_EVERY", value_name = "EVERY")]
    pub(crate) backup_every: Option<String>,
    /// Where the scheduled backups go: a folder, s3://bucket/prefix or sftp://user@host/folder. Default: the
    /// workspace's backups folder.
    #[arg(
        long,
        env = "OPENDUCT_BACKUP_TO",
        value_name = "WHERE",
        requires = "backup_every"
    )]
    pub(crate) backup_to: Option<String>,
    /// How many scheduled backups to keep there: the oldest beyond are deleted once a new one is checked.
    #[arg(long, env = "OPENDUCT_BACKUP_KEEP", value_name = "N", default_value_t = 7,
          value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) backup_keep: u32,
    /// For s3:// and sftp://: a file of NAME=value lines only its owner may read (as openduct backup --secrets-file).
    #[arg(
        long,
        env = "OPENDUCT_BACKUP_SECRETS_FILE",
        value_name = "FILE",
        requires = "backup_every"
    )]
    pub(crate) backup_secrets_file: Option<PathBuf>,
    /// Drill the newest scheduled backup every so long - put it back in a scratch folder as a test copy, check it
    /// whole, take it away - with the installation's own key: 1d, 7d. Its report is kept beside the backups, and
    /// `openduct status` and the studio say how the last went. Off unless given.
    #[arg(
        long,
        env = "OPENDUCT_DRILL_EVERY",
        value_name = "EVERY",
        requires = "backup_every"
    )]
    pub(crate) drill_every: Option<String>,
    /// How many drill reports to keep beside the backups.
    #[arg(long, env = "OPENDUCT_DRILL_KEEP", value_name = "N", default_value_t = 10,
          value_parser = clap::value_parser!(u32).range(1..))]
    pub(crate) drill_keep: u32,
}

impl ScheduleArgs {
    /// No backups or drills on a schedule, whatever was asked: a restore's test copy's.
    pub(crate) fn off(&mut self) {
        self.backup_every = None;
        self.backup_to = None;
        self.backup_secrets_file = None;
        self.drill_every = None;
    }
}

/// A schedule, checked.
#[derive(Debug, Clone)]
pub(crate) struct Schedule {
    pub every: Duration,
    pub dest: Dest,
    pub keep: usize,
    pub secrets: Option<PathBuf>,
    /// Drills of the newest: how often, and how many reports are kept (never, without the studio).
    #[cfg_attr(not(feature = "studio"), allow(dead_code))]
    pub drill: Option<(Duration, usize)>,
}

/// `30m`, `6h`, `1d`, `90s`: at least a minute.
pub(crate) fn parse_every(text: &str) -> Result<Duration, String> {
    let text = text.trim();
    let split = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let (n, unit) = text.split_at(split);
    let n: u64 = n
        .parse()
        .map_err(|_| format!("--backup-every: {text:?} is not as 30m, 6h or 1d"))?;
    let secs = match unit {
        "s" => n,
        "m" => n * 60,
        "h" => n * 3600,
        "d" => n * 86_400,
        _ => return Err(format!("--backup-every: {text:?} is not as 30m, 6h or 1d")),
    };
    if secs < 60 {
        return Err("--backup-every: at least a minute".to_owned());
    }
    Ok(Duration::from_secs(secs))
}

impl ScheduleArgs {
    /// The schedule, checked before anything starts; `None` when there is none.
    pub(crate) fn schedule(
        &self,
        layout: Option<&Layout>,
        replicated: bool,
    ) -> Result<Option<Schedule>, String> {
        let Some(every) = &self.backup_every else {
            return Ok(None);
        };
        let every = parse_every(every)?;
        let Some(layout) = layout else {
            return Err("--backup-every: nothing is kept in memory to back up".to_owned());
        };
        if replicated {
            return Err(
                "--backup-every: a broker of a cluster is not backed up this way (docs/backup.md)".to_owned(),
            );
        }
        let dest = match &self.backup_to {
            Some(to) => Dest::parse(to)?,
            None => layout
                .backups()
                .map(Dest::Folder)
                .ok_or("--backup-every with a data directory alone: say where with --backup-to")?,
        };
        if let Dest::File(_) = dest {
            return Err(
                "--backup-to: a folder, s3:// or sftp:// - scheduled backups are kept side by side"
                    .to_owned(),
            );
        }
        let drill = match &self.drill_every {
            None => None,
            #[cfg(feature = "studio")]
            Some(every) => Some((
                parse_every(every).map_err(|e| e.replace("--backup-every", "--drill-every"))?,
                self.drill_keep as usize,
            )),
            #[cfg(not(feature = "studio"))]
            Some(_) => {
                return Err("--drill-every: this build of OpenDuct cannot start a test copy".to_owned());
            }
        };
        Ok(Some(Schedule {
            every,
            dest,
            keep: self.backup_keep as usize,
            secrets: self.backup_secrets_file.clone(),
            drill,
        }))
    }
}

impl Schedule {
    /// In words, for the studio.
    #[cfg(feature = "studio")]
    pub(crate) fn said(&self) -> String {
        let secs = self.every.as_secs();
        let every = match secs {
            s if s % 86_400 == 0 => format!("{}d", s / 86_400),
            s if s % 3600 == 0 => format!("{}h", s / 3600),
            s => format!("{}m", s / 60),
        };
        let words = |secs: u64| match secs {
            s if s % 86_400 == 0 => format!("{}d", s / 86_400),
            s if s % 3600 == 0 => format!("{}h", s / 3600),
            s => format!("{}m", s / 60),
        };
        let drilled = self
            .drill
            .map(|(every, _)| format!("; the newest drilled every {}", words(every.as_secs())))
            .unwrap_or_default();
        format!(
            "every {every} to {}, the newest {} kept{drilled}",
            self.dest.said(),
            self.keep
        )
    }
}

/// A request id as this program makes them: digits, letters and `-`.
fn id_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    let new = path.with_extension("new");
    std::fs::write(&new, value.to_string()).map_err(|e| format!("{}: {e}", new.display()))?;
    std::fs::rename(&new, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Asks the running OpenDuct for a backup: the archive it made, once it has.
pub(crate) async fn ask(layout: &Layout) -> Result<PathBuf, String> {
    let dir = notes_dir(layout, "requests")?;
    let id = format!("{}-{}", now_ms(), std::process::id());
    let asked = dir.join(format!("{id}.json"));
    write_json(&asked, &json!({ "asked": iso(now_ms()) }))?;
    let taken = dir.join(format!("{id}.taken"));
    let done = dir.join(format!("{id}.done.json"));
    let started = std::time::Instant::now();
    while !taken.exists() && !done.exists() {
        if started.elapsed() > TAKEN_WITHIN {
            if std::fs::remove_file(&asked).is_ok() {
                return Err(format!(
                    "OpenDuct is running on {} but did not take the backup request: is it an earlier release? Stop \
                     it and run openduct backup again, or run this as the account OpenDuct runs as",
                    layout.data.display()
                ));
            }
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    while !done.exists() {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let said: Value = std::fs::read(&done)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let _ = std::fs::remove_file(&done);
    if said.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(said
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("the running OpenDuct could not make the backup")
            .to_owned());
    }
    Ok(dir.join(format!("{id}.tar.gz")))
}

/// Answers the requests waiting, one at a time; clears what was left long ago.
fn answer(store: &FileStore, layout: &Layout, key: &KeyNote) {
    // Only looked in: the folder is made by the command that asks, never here.
    let dir = layout.notes().join("requests");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > LEFT_FOR);
        if old {
            let _ = std::fs::remove_file(entry.path());
            continue;
        }
        let Some(id) = name.strip_suffix(".json").filter(|id| id_ok(id)) else {
            continue;
        };
        let taken = dir.join(format!("{id}.taken"));
        if std::fs::rename(entry.path(), &taken).is_err() {
            continue;
        }
        let out = dir.join(format!("{id}.tar.gz"));
        let _ = std::fs::remove_file(&out);
        let made = make::make(store, layout, key, &out, true);
        let said = match &made {
            Ok(m) => json!({ "ok": true, "bytes": m.bytes, "made": m.made }),
            Err(e) => json!({ "ok": false, "error": e }),
        };
        match &made {
            Ok(m) => tracing::info!(archive = %out.display(), bytes = m.bytes, "a backup made, as asked"),
            Err(e) => tracing::warn!(error = %e, "a backup asked for could not be made"),
        }
        let _ = write_json(&dir.join(format!("{id}.done.json")), &said);
        let _ = std::fs::remove_file(&taken);
    }
}

/// One scheduled backup: made, checked, put in its place, the oldest beyond `keep` deleted, the outcome noted.
async fn scheduled(store: &Arc<FileStore>, layout: &Layout, key: &KeyNote, schedule: &Schedule) {
    let outcome = async {
        let staging = notes_dir(layout, "staging")?;
        let name = format!("openduct-backup-{}.tar.gz", make::stamp(now_ms()));
        let out = staging.join(&name);
        let _ = std::fs::remove_file(&out);
        let (s, l, k, o) = (Arc::clone(store), layout.clone(), key.clone(), out.clone());
        let made = tokio::task::spawn_blocking(move || {
            let made = make::make(&s, &l, &k, &o, true)?;
            make::check_file(&o).map_err(|e| format!("the backup does not read back: {e}"))?;
            Ok::<_, String>(made)
        })
        .await
        .map_err(|e| e.to_string())?;
        let made = match made {
            Ok(m) => m,
            Err(e) => {
                let _ = std::fs::remove_file(&out);
                return Err(e);
            }
        };
        let delivered = place::deliver(
            &out,
            &name,
            &schedule.dest,
            schedule.secrets.as_deref(),
            Some(schedule.keep),
        )
        .await;
        let _ = std::fs::remove_file(&out);
        let (at, removed) = delivered?;
        Ok::<_, String>(json!({
            "ok": true, "at": made.made, "at_ms": now_ms(), "archive": at, "bytes": made.bytes,
            "to": schedule.dest.said(), "removed": removed, "scheduled": true,
        }))
    }
    .await;
    let note = match outcome {
        Ok(note) => {
            let archive = note
                .get("archive")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            tracing::info!(archive = %archive, "scheduled backup made");
            note
        }
        Err(e) => {
            tracing::error!(error = %e, to = %schedule.dest.said(), "a scheduled backup failed");
            json!({ "ok": false, "at": iso(now_ms()), "at_ms": now_ms(), "error": e, "to": schedule.dest.said(), "scheduled": true })
        }
    };
    super::note_outcome(layout, &note);
}

/// When the last scheduled backup was made (milliseconds), from the notes.
fn last_scheduled(layout: &Layout) -> Option<i64> {
    let note = crate::status_cmd::note(layout, "backup.json")?;
    (note.get("scheduled").and_then(Value::as_bool) == Some(true))
        .then(|| note.get("at_ms").and_then(Value::as_i64))
        .flatten()
}

/// When the last scheduled drill was made (milliseconds), from the notes.
#[cfg(feature = "studio")]
fn last_drilled(layout: &Layout) -> Option<i64> {
    let note = crate::status_cmd::note(layout, "drill.json")?;
    (note.get("scheduled").and_then(Value::as_bool) == Some(true))
        .then(|| note.get("at_ms").and_then(Value::as_i64))
        .flatten()
}

/// The next scheduled drill, when it is due: started on its own (a drill takes minutes, and requests are answered
/// meanwhile), never two at once.
#[cfg(feature = "studio")]
fn drill_if_due(
    layout: &Layout,
    key_file: Option<&Path>,
    schedule: &Schedule,
    next: &mut Option<i64>,
    going: &mut Option<tokio::task::JoinHandle<()>>,
) {
    let Some((every, keep)) = schedule.drill else {
        return;
    };
    let every = i64::try_from(every.as_millis()).unwrap_or(i64::MAX);
    // The first soon after starting - after the first scheduled backup, made a few seconds in, or once it is there -
    // unless the last is recent.
    let due = *next.get_or_insert_with(|| {
        last_drilled(layout).map_or(now_ms() + 10_000, |last| (last + every).max(now_ms() + 10_000))
    });
    if now_ms() < due || going.as_ref().is_some_and(|g| !g.is_finished()) {
        return;
    }
    *going = Some(tokio::spawn(super::drill::scheduled(
        layout.clone(),
        key_file.map(Path::to_path_buf),
        schedule.dest.clone(),
        schedule.secrets.clone(),
        keep,
    )));
    *next = Some(now_ms() + every);
}

/// Answers backup requests, and makes scheduled backups, while OpenDuct runs.
pub(crate) fn start(
    store: Arc<FileStore>,
    layout: Layout,
    key_file: Option<PathBuf>,
    schedule: Option<Schedule>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        #[cfg(feature = "studio")]
        let (mut next_drill, mut drilling) = (None, None);
        let mut next = schedule.as_ref().map(|s| {
            let every = i64::try_from(s.every.as_millis()).unwrap_or(i64::MAX);
            // The first a few seconds after starting, unless the last is recent.
            last_scheduled(&layout).map_or(now_ms() + 5_000, |last| (last + every).max(now_ms() + 5_000))
        });
        loop {
            // Read each time: the studio makes its key once it starts, after the log is open.
            let key = make::key_note(&layout, key_file.as_deref());
            let (s, l, k) = (Arc::clone(&store), layout.clone(), key.clone());
            let _ = tokio::task::spawn_blocking(move || answer(&s, &l, &k)).await;
            if let (Some(due), Some(schedule)) = (next, &schedule)
                && now_ms() >= due
            {
                scheduled(&store, &layout, &key, schedule).await;
                next = Some(now_ms() + i64::try_from(schedule.every.as_millis()).unwrap_or(i64::MAX));
            }
            #[cfg(feature = "studio")]
            if let Some(schedule) = &schedule {
                drill_if_due(
                    &layout,
                    key_file.as_deref(),
                    schedule,
                    &mut next_drill,
                    &mut drilling,
                );
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    })
}
