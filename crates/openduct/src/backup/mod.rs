// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct backup` and `openduct restore`: a whole installation in one file, and back.
//!
//! A backup holds the log - accounts, workspaces and members, credentials (still sealed), every version of every
//! workflow and pipeline, runs and their history, CatchErr, data tables, lookup files, schedules and what waits -
//! caught at one moment while OpenDuct runs on, with the workspace folder's plain copies beside it. It never holds
//! the keys: the one that opens the credentials is kept apart, and a restore asks for it.
//!
//! **While OpenDuct runs**, the log is its alone (its lock is held): `openduct backup` asks it through a folder of
//! its notes (`.openduct/requests`), and it makes the archive itself without stopping. **When it is stopped**, the
//! command opens the log and makes it. Either way the archive is read back and checked before it is put where it
//! goes, and only then are the oldest beyond `--keep` deleted.
//!
//! A backup is proved by putting it back: `openduct backup --drill` does, in a scratch folder, as a test copy that
//! acts on nothing outside (drill.rs, test_copy.rs), and `openduct restore --test-copy` puts one back to look at.

pub(crate) mod archive;
#[cfg(feature = "studio")]
mod counts; // what a backup holds, counted as it is made
#[cfg(feature = "studio")]
pub(crate) mod drill; // proof that a backup restores
pub(crate) mod make;
pub(crate) mod place;
pub(crate) mod release; // which release may put a backup back
#[cfg(feature = "studio")]
pub(crate) mod report; // a drill's report
pub(crate) mod restore;
pub(crate) mod serving;
pub(crate) mod test_copy; // a restore's test copy, and going live
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use clap::Args;
use serde_json::json;

use crate::workspace::{Layout, Purpose, Where, bytes_said, resolve};
use place::Dest;

pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A time in UTC as ISO 8601, to the second: `2026-12-13T21:35:01Z`.
pub(crate) fn iso(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rest = secs.rem_euclid(86_400);
    // Days since 1970-01-01 to a date (the proleptic Gregorian calendar).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[derive(Debug, Args)]
pub(crate) struct BackupArgs {
    #[command(flatten)]
    place: Where,
    /// Where the backup goes: a folder (each backup a file named by its time), a file ending .tar.gz,
    /// s3://bucket/prefix, or sftp://user@host[:port]/folder. Default: the workspace's backups folder.
    #[arg(long, value_name = "WHERE")]
    to: Option<String>,
    /// Keep the newest N backups at that place, deleting older ones once the new one is checked.
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..))]
    keep: Option<u32>,
    /// For s3:// and sftp://: a file of NAME=value lines that only its owner may read - access_key, secret_key,
    /// region, endpoint (a store other than AWS), path_style; or password or private_key, and host_key.
    #[arg(long, value_name = "FILE")]
    secrets_file: Option<PathBuf>,
    /// The key file OpenDuct is started with (--studio-key-file), if it is: noted in the backup, never put in it.
    #[arg(long, value_name = "FILE")]
    studio_key_file: Option<PathBuf>,
    /// List the backups at that place instead.
    #[arg(long, conflicts_with = "check")]
    list: bool,
    /// Check a backup file instead: read it whole, every file against what was written.
    #[arg(long, value_name = "FILE")]
    check: Option<PathBuf>,
    /// Drill a backup instead - prove it restores: put it back in a scratch folder, start it as a test copy (every
    /// trigger paused, nothing reaching outside), check that everything came back and every credential opens, then
    /// take it all away. A file, `latest` (the newest at --to), or s3://.../<name> or sftp://.../<name>. A report is
    /// kept beside the backups; a failed check exits non-zero.
    #[arg(long, value_name = "BACKUP", conflicts_with_all = ["list", "check"])]
    drill: Option<String>,
    /// With --drill: a copy of the key that opens the credentials, checked against the backup and used to open each
    /// one (to see that it opens; nothing is shown or kept).
    #[arg(long, value_name = "FILE", requires = "drill")]
    key_file: Option<PathBuf>,
    /// With --drill: where its scratch folder is made, and taken away. Default: the system's temporary folder.
    #[arg(long, value_name = "FOLDER", requires = "drill")]
    scratch: Option<PathBuf>,
    /// With --drill: how many drill reports to keep beside the backups.
    #[arg(long, value_name = "N", default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..))]
    keep_reports: u32,
}

#[derive(Debug, Args)]
pub(crate) struct RestoreArgs {
    /// The backup: a file, or s3://bucket/prefix/<name> or sftp://user@host/folder/<name>.
    from: String,
    /// Where to put it back: --workspace (its log in the workspace's data folder), or --data-dir alone. Default: the
    /// workspace's place on this machine. It must be empty unless --replace is given.
    #[command(flatten)]
    place: Where,
    /// A copy of the key that opens the credentials (keys/credentials.key, or the --studio-key-file the installation
    /// ran with): checked against the backup before anything is written.
    #[arg(long, value_name = "FILE")]
    key_file: Option<PathBuf>,
    /// A copy of keys/session.key: people stay signed in. Without it a new one is made, and everyone signs in again.
    #[arg(long, value_name = "FILE")]
    session_key_file: Option<PathBuf>,
    /// Restore without the key: the credentials stay sealed (and steps that use them fail) until the key is put in
    /// its place.
    #[arg(long, conflicts_with = "key_file")]
    without_key: bool,
    /// Move what is in the place aside first (to <place>.before-restore-<time>; nothing is deleted).
    #[arg(long)]
    replace: bool,
    /// Put it back as a test copy, to look at: every trigger paused and nothing reaching outside, on ports of its own
    /// (19092, the studio 15480), until `openduct go-live` takes the marker off. Default place: beside the
    /// workspace, named <workspace>-test-copy. It never replaces anything.
    #[arg(long, conflicts_with = "replace")]
    test_copy: bool,
    /// For s3:// and sftp://, as for openduct backup.
    #[arg(long, value_name = "FILE")]
    secrets_file: Option<PathBuf>,
}

/// The words every backup is reported with: what restore needs beside it.
pub(crate) fn key_words(note: &make::KeyNote) -> String {
    match (note.kept, &note.path) {
        ("keys", Some(path)) => format!(
            "The key that opens the credentials is not in the backup (as it should not be): it is {}. A restore \
             needs it. Keep a copy apart from the backups - in a password manager (base64 < {}) or on a USB stick \
             in a drawer - and restore with --key-file.",
            path.display(),
            path.display()
        ),
        ("key file", Some(path)) => format!(
            "The key that opens the credentials is not in the backup: it is the key file {}. Keep a copy apart from \
             the backups; restore with --key-file, and start the restored installation with --studio-key-file.",
            path.display()
        ),
        _ => "No key was found where OpenDuct keeps it: if OpenDuct is started with --studio-key-file, that file \
              opens the credentials. Keep a copy apart from the backups; a restore needs it."
            .to_owned(),
    }
}

/// A private folder of OpenDuct's notes, made if missing.
pub(crate) fn notes_dir(layout: &Layout, name: &str) -> Result<PathBuf, String> {
    let dir = layout.notes().join(name);
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

/// The last backup's outcome, for `openduct status` and the studio.
pub(crate) fn note_outcome(layout: &Layout, outcome: &serde_json::Value) {
    if let Ok(dir) = notes_dir(layout, "") {
        let path = dir.join("backup.json");
        let new = dir.join(".backup.json.new");
        if std::fs::write(&new, outcome.to_string()).is_ok() {
            let _ = std::fs::rename(&new, &path);
        }
    }
}

/// Where a backup goes when not told: the workspace's backups folder.
fn default_dest(layout: &Layout) -> Result<Dest, String> {
    layout.backups().map(Dest::Folder).ok_or_else(|| {
        "a data directory has no backups folder: say where with --to (a folder, a file, s3:// or sftp://)"
            .to_owned()
    })
}

pub(crate) async fn backup(args: BackupArgs) -> Result<(), String> {
    if let Some(from) = &args.drill {
        return by_hand_drill(&args, from).await;
    }
    if let Some(file) = &args.check {
        let checked = make::check_file(file)?;
        println!(
            "{}: a whole OpenDuct backup, made {} by OpenDuct {}: {} files, its log {}, every one as it was written.",
            file.display(),
            checked
                .manifest
                .get("made")
                .and_then(|v| v.as_str())
                .unwrap_or("?"),
            checked
                .manifest
                .get("openduct")
                .and_then(|v| v.as_str())
                .unwrap_or("?"),
            checked.files,
            bytes_said(checked.data_bytes)
        );
        return Ok(());
    }
    let layout = resolve(&args.place, Purpose::Look)?;
    let dest = match &args.to {
        Some(to) => Dest::parse(to)?,
        None => default_dest(&layout)?,
    };
    let secrets = args.secrets_file.as_deref();
    if args.list {
        let all = place::list(&dest, secrets).await?;
        if all.is_empty() {
            println!("no backups in {}", dest.said());
        }
        for (name, size) in all {
            println!("{name}  {}", bytes_said(size));
        }
        return Ok(());
    }
    let key = make::key_note(&layout, args.studio_key_file.as_deref());
    let made = make_one(&layout, &key).await?;
    let name = format!("openduct-backup-{}.tar.gz", made.stamp);
    let delivered = place::deliver(
        &made.archive,
        &name,
        &dest,
        secrets,
        args.keep.map(|k| k as usize),
    )
    .await;
    let _ = std::fs::remove_file(&made.archive);
    let (at, removed) = match delivered {
        Ok(d) => d,
        Err(e) => {
            note_outcome(
                &layout,
                &json!({ "ok": false, "at": iso(now_ms()), "error": e, "to": dest.said() }),
            );
            return Err(e);
        }
    };
    note_outcome(
        &layout,
        &json!({ "ok": true, "at": made.made, "archive": at, "bytes": made.bytes, "to": dest.said() }),
    );
    println!("Backed up: {at}");
    println!(
        "  {} files, {} packed (its log {}), made {}{}; read back and checked.",
        made.files,
        bytes_said(made.bytes),
        bytes_said(made.data_bytes),
        made.made,
        if made.running { " while OpenDuct ran" } else { "" }
    );
    if !removed.is_empty() {
        println!(
            "  Older backups deleted (keeping {}): {}",
            args.keep.unwrap_or(0),
            removed.join(", ")
        );
    }
    println!("{}", key_words(&key));
    Ok(())
}

/// A backup made into OpenDuct's notes, and checked: by the running OpenDuct when the log is in use, else here.
#[derive(Debug)]
pub(crate) struct Fresh {
    pub archive: PathBuf,
    pub bytes: u64,
    pub files: usize,
    pub data_bytes: u64,
    pub made: String,
    /// The time in its name: `20261213-213501Z`.
    pub stamp: String,
    pub running: bool,
}

async fn make_one(layout: &Layout, key: &make::KeyNote) -> Result<Fresh, String> {
    if layout.data.join("broker.json").is_file() {
        return Err(
            "this is a broker of a cluster: openduct backup makes a backup of a single installation; a cluster's \
             brokers each hold a copy of the log (docs/backup.md)"
                .to_owned(),
        );
    }
    if !layout.data.join("meta.json").is_file() {
        return Err(format!(
            "{} holds no log yet: nothing to back up",
            layout.data.display()
        ));
    }
    let running = crate::status_cmd::running(&layout.data);
    let stamp = make::stamp(now_ms());
    let archive = if running {
        serving::ask(layout).await?
    } else {
        let staging = notes_dir(layout, "staging")?;
        let out = staging.join(format!("openduct-backup-{stamp}.tar.gz"));
        let _ = std::fs::remove_file(&out);
        let (layout, key, file) = (layout.clone(), key.clone(), out.clone());
        tokio::task::spawn_blocking(move || {
            let store =
                openduct_storage::FileStore::open(&layout.data, openduct_storage::FileStoreConfig::default())
                    .map_err(|e| format!("cannot open the log: {e}"))?;
            make::make(&store, &layout, &key, &file, false)
        })
        .await
        .map_err(|e| e.to_string())??;
        out
    };
    let checked = {
        let path = archive.clone();
        tokio::task::spawn_blocking(move || make::check_file(&path))
            .await
            .map_err(|e| e.to_string())?
    };
    let checked = match checked {
        Ok(c) => c,
        Err(e) => {
            let _ = std::fs::remove_file(&archive);
            return Err(format!("the backup was made but does not read back: {e}"));
        }
    };
    Ok(Fresh {
        bytes: std::fs::metadata(&archive).map_or(0, |m| m.len()),
        files: checked.files,
        data_bytes: checked.data_bytes,
        made: checked
            .manifest
            .get("made")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned(),
        archive,
        stamp,
        running,
    })
}

/// `openduct backup --drill`: the drill, said as it went; an error when any check failed.
#[cfg(feature = "studio")]
async fn by_hand_drill(args: &BackupArgs, from: &str) -> Result<(), String> {
    // The installation, when there is one here: where `latest` is looked for, and whose notes say the last drill.
    let layout = resolve(&args.place, Purpose::Look).ok();
    let dest = match (&args.to, &layout) {
        (Some(to), _) => Some(Dest::parse(to)?),
        (None, Some(layout)) if from == "latest" => Some(default_dest(layout)?),
        _ => None,
    };
    let done = drill::drill(&drill::Asked {
        from: from.to_owned(),
        dest,
        secrets: args.secrets_file.clone(),
        key_file: args.key_file.clone(),
        scratch: args.scratch.clone(),
        keep_reports: args.keep_reports as usize,
        notes: layout,
        scheduled: false,
    })
    .await?;
    print!("{}", done.report.text());
    for at in &done.kept {
        println!("Report: {at}");
    }
    match done.report.first_failure() {
        None => Ok(()),
        Some(failed) => Err(format!("the drill FAILED - {failed}")),
    }
}

#[cfg(not(feature = "studio"))]
async fn by_hand_drill(_: &BackupArgs, _: &str) -> Result<(), String> {
    Err("this build of OpenDuct has no studio to start a test copy with: it cannot drill a backup".to_owned())
}

/// Where a test copy goes when not told: beside the installation's place, named `<it>-test-copy`.
fn test_copy_place() -> Result<Layout, String> {
    let real =
        resolve(&Where::default(), Purpose::Look).or_else(|_| resolve(&Where::default(), Purpose::Use))?;
    let top = real.top();
    let name = format!(
        "{}-test-copy",
        top.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    Ok(Layout::of_workspace(
        &top.with_file_name(name),
        crate::workspace::How::Given,
    ))
}

pub(crate) async fn restore(args: RestoreArgs) -> Result<(), String> {
    let layout = if args.test_copy && args.place.workspace.is_none() && args.place.data_dir.is_none() {
        test_copy_place()?
    } else {
        resolve(&args.place, Purpose::Use)?
    };
    let remote = args.from.starts_with("s3://") || args.from.starts_with("sftp://");
    let (archive, fetched) = if remote {
        let (place, name) = args
            .from
            .rsplit_once('/')
            .filter(|(_, n)| make::is_backup_name(n) || n.ends_with(".tar.gz"))
            .ok_or("the backup's whole address, its file name at the end")?;
        let dest = Dest::parse(place)?;
        let parent = layout
            .top()
            .parent()
            .ok_or("no folder to fetch the backup into")?;
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        let local = parent.join(format!(".{name}.fetching"));
        let _ = std::fs::remove_file(&local);
        if let Err(e) = place::fetch(&dest, name, args.secrets_file.as_deref(), &local).await {
            let _ = std::fs::remove_file(&local);
            return Err(e);
        }
        (local, true)
    } else {
        (std::path::absolute(&args.from).map_err(|e| e.to_string())?, false)
    };
    let done = {
        let asked_layout = layout.clone();
        let (archive, key, session) = (
            archive.clone(),
            args.key_file.clone(),
            args.session_key_file.clone(),
        );
        let (without, replace) = (args.without_key, args.replace);
        // When the backup was made is filled in as it is checked.
        let marker = args
            .test_copy
            .then(|| test_copy::Marker::now(Path::new(&args.from), "", false));
        tokio::task::spawn_blocking(move || {
            restore::restore(&restore::Asked {
                archive: &archive,
                layout: &asked_layout,
                key_file: key.as_deref(),
                session_key_file: session.as_deref(),
                without_key: without,
                replace,
                test_copy: marker,
            })
        })
        .await
        .map_err(|e| e.to_string())?
    };
    if fetched {
        let _ = std::fs::remove_file(&archive);
    }
    let done = done?;
    report(
        &layout,
        &done,
        args.key_file.as_deref(),
        args.session_key_file.is_some(),
    );
    Ok(())
}

fn report(layout: &Layout, done: &restore::Restored, key_file: Option<&Path>, session_key: bool) {
    let m = &done.checked.manifest;
    println!(
        "Restored into {}: the backup made {} by OpenDuct {}, every file checked ({} files, its log {}).",
        layout.top().display(),
        m.get("made").and_then(|v| v.as_str()).unwrap_or("?"),
        m.get("openduct").and_then(|v| v.as_str()).unwrap_or("?"),
        done.checked.files,
        bytes_said(done.checked.data_bytes)
    );
    if let Some(aside) = &done.moved_aside {
        println!("  What was there is kept in {}.", aside.display());
    }
    if let Some(words) = done.release.words() {
        println!("  {words}");
    }
    match (done.key_kept.as_str(), done.key_written, key_file) {
        (_, true, _) => println!(
            "  The key that opens the credentials is in place: {}.",
            layout.credentials_key().display()
        ),
        ("key file", _, Some(file)) => println!(
            "  The credentials open with the key file {}: start with --studio-key-file {}.",
            file.display(),
            file.display()
        ),
        _ => println!(
            "  No key was given: the credentials stay sealed until the key they were sealed with is put in {} (or \
             given with --studio-key-file).",
            layout.credentials_key().display()
        ),
    }
    if !session_key && done.key_kept != "key file" {
        println!(
            "  No session key was given: a new one is made, so everyone signs in again and embed codes are given \
             out again."
        );
    }
    let start = match &layout.workspace {
        Some(w) => format!("openduct start --workspace {}", w.display()),
        None => format!("openduct start --data-dir {}", layout.data.display()),
    };
    if test_copy::read(&layout.data).is_some() {
        println!(
            "  It is a TEST COPY: every trigger is paused - no schedule fires, nothing is polled, webhooks and forms \
             are turned away - and its steps reach nothing outside, until it goes live. It listens on {} (the \
             studio on {}) unless started with other addresses, so it runs beside the installation.",
            test_copy::BROKER,
            test_copy::STUDIO
        );
        println!("Start it: {start}");
        println!(
            "Make it live: stop it, then {} (and start it again)",
            test_copy::go_live_command(layout)
        );
        return;
    }
    println!("Start it: {start}");
}
