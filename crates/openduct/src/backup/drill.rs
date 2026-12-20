// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct backup --drill`: proof that a backup restores.
//!
//! A backup proves nothing until it has been put back. A drill puts it back - in a scratch folder of its own, never
//! where the installation is - and starts it as a restore's test copy (test_copy.rs: every trigger paused, steps
//! reaching nothing outside), as another `openduct start` on ports of its own. Then it checks what came back against
//! what the backup noted when it was made: the counts of workflows, versions, runs, credentials, schedules and data
//! tables, the newest version saved and the newest run kept, every workflow's definition, and every credential
//! opened with the key given (to see that it opens: its values are dropped at once). It times the restore and the
//! start, stops the copy, takes the scratch folder away and keeps a report beside the backups (report.rs).
//!
//! Every drill leaves a report, a failed one most of all, and any failed check makes the command exit non-zero.
//! It never makes a run: a test copy starts none, a run would reach outside, and a test run in the editor needs a
//! person signed in - the report says the check was skipped, and why.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use openduct_studio::inventory::{Counts, Tally};
use serde_json::{Value, json};

use super::make::{self, Checked};
use super::place::{self, Dest, Kept};
use super::report::{Report, base_name};
use super::{iso, notes_dir, now_ms, release, restore, test_copy};
use crate::workspace::{How, Layout, bytes_said};

/// How long the copy may take to start: a large log is read whole first, and a debug build is slow.
const START_WITHIN: Duration = Duration::from_secs(300);
/// How long it has to stop once asked.
const STOP_WITHIN: Duration = Duration::from_secs(20);

/// What a drill is given.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    /// A file, `latest` (the newest at `dest`), or the whole address of one at an s3:// or sftp:// place.
    pub from: String,
    /// The backups' place: where `latest` is looked for and the reports are kept. Default: beside the backup.
    pub dest: Option<Dest>,
    pub secrets: Option<PathBuf>,
    /// The key that opens the credentials.
    pub key_file: Option<PathBuf>,
    /// Where the scratch folder is made. Default: the system's temporary folder.
    pub scratch: Option<PathBuf>,
    pub keep_reports: usize,
    /// The installation whose notes say how the last drill went (`openduct status`, the studio).
    pub notes: Option<Layout>,
    pub scheduled: bool,
}

/// A drill done: its report, and where the report was kept.
#[derive(Debug)]
pub(crate) struct Done {
    pub report: Report,
    pub kept: Vec<String>,
}

/// A folder for this account alone.
fn private_dir(path: &Path) -> Result<(), String> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(path)
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// Drills the backup `asked.from`; the report is kept even when a check fails (see `Done::report.ok`).
pub(crate) async fn drill(asked: &Asked) -> Result<Done, String> {
    let began = Instant::now();
    let at = now_ms();
    let stamp = make::stamp(at);
    let mut report = Report::new(&iso(at), asked.scheduled);
    let root = asked.scratch.clone().unwrap_or_else(std::env::temp_dir);
    let scratch = root.join(format!("openduct-drill-{stamp}-{}", std::process::id()));
    private_dir(&scratch)?;
    let report_dest = steps(asked, &scratch, &mut report).await;
    if let Err(e) = std::fs::remove_dir_all(&scratch) {
        report.failed(
            "clean up",
            format!(
                "the scratch copy {} could not be taken away: {e}",
                scratch.display()
            ),
        );
    }
    report.seconds.total = began.elapsed().as_secs_f64();
    let kept = keep(&report, &stamp, report_dest.as_ref(), asked).await;
    if let Some(layout) = &asked.notes {
        note(layout, &report, &kept, at);
    }
    Ok(Done { report, kept })
}

/// Where the reports go when not told: beside the backup.
fn beside(from: &str) -> Option<Dest> {
    if from.starts_with("s3://") || from.starts_with("sftp://") {
        return Dest::parse(from.rsplit_once('/')?.0).ok();
    }
    let parent = std::path::absolute(from).ok()?.parent()?.to_path_buf();
    Some(Dest::Folder(parent))
}

/// The backup to drill, as a file here: fetched into the scratch folder when it is not on this machine. Its name,
/// and where it was.
async fn located(asked: &Asked, scratch: &Path) -> Result<(PathBuf, String, String), String> {
    let secrets = asked.secrets.as_deref();
    let (dest, name) = if asked.from == "latest" {
        let dest = asked
            .dest
            .clone()
            .ok_or("latest: say where the backups are with --to")?;
        let all = place::list(&dest, secrets).await?;
        let (name, _) = all
            .last()
            .cloned()
            .ok_or_else(|| format!("no backups in {}: nothing to drill", dest.said()))?;
        (dest, name)
    } else if asked.from.starts_with("s3://") || asked.from.starts_with("sftp://") {
        let (place, name) = asked
            .from
            .rsplit_once('/')
            .filter(|(_, n)| n.ends_with(".tar.gz"))
            .ok_or("the backup's whole address, its file name at the end")?;
        (Dest::parse(place)?, name.to_owned())
    } else {
        let path = std::path::absolute(&asked.from).map_err(|e| e.to_string())?;
        if !path.is_file() {
            return Err(format!("{}: no such backup", path.display()));
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let from = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        return Ok((path, name, from));
    };
    let from = dest.said();
    if let Dest::Folder(dir) = &dest {
        return Ok((dir.join(&name), name, from));
    }
    let local = scratch.join(&name);
    place::fetch(&dest, &name, secrets, &local).await?;
    Ok((local, name, from))
}

/// A reader that takes the SHA-256 of everything read through it.
struct Hashing<R> {
    inner: R,
    sha: ring::digest::Context,
    bytes: u64,
}

impl<R: Read> Read for Hashing<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.sha.update(buf.get(..n).unwrap_or_default());
        self.bytes += n as u64;
        Ok(n)
    }
}

/// The backup read whole and checked; its SHA-256 and size, taken as it is read.
fn checked_with_sha(archive: &Path) -> (Result<Checked, String>, String, u64) {
    let file = match std::fs::File::open(archive) {
        Ok(f) => f,
        Err(e) => return (Err(format!("{}: {e}", archive.display())), String::new(), 0),
    };
    let mut reader = Hashing {
        inner: BufReader::new(file),
        sha: ring::digest::Context::new(&ring::digest::SHA256),
        bytes: 0,
    };
    let checked = make::check(&mut reader);
    // Whatever is left past the archive's end is the file's too.
    let _ = std::io::copy(&mut reader, &mut std::io::sink());
    let sha = super::archive::hex(reader.sha.finish().as_ref());
    (checked, sha, reader.bytes)
}

/// Every step, each said in the report; the place the reports go, once it is known.
async fn steps(asked: &Asked, scratch: &Path, report: &mut Report) -> Option<Dest> {
    let mut dest = asked.dest.clone().or_else(|| beside(&asked.from));
    let (archive, name, from) = match located(asked, scratch).await {
        Ok(found) => found,
        Err(e) => {
            report.failed("backup", e);
            return dest;
        }
    };
    if dest.is_none() {
        dest = Some(Dest::Folder(PathBuf::from(&from)));
    }
    report.backup.name = name;
    report.backup.from = from;
    // 1. Read whole, every file as it was written.
    let (checked, sha, bytes) = {
        let path = archive.clone();
        match tokio::task::spawn_blocking(move || checked_with_sha(&path)).await {
            Ok(done) => done,
            Err(e) => (Err(e.to_string()), String::new(), 0),
        }
    };
    report.backup.sha256 = sha;
    report.backup.bytes = bytes;
    let checked = match checked {
        Ok(c) => c,
        Err(e) => {
            report.failed("archive", e);
            return dest;
        }
    };
    let m = &checked.manifest;
    let said = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("?").to_owned();
    report.backup.made = said("made");
    report.backup.openduct = said("openduct");
    report.backup.running = m.get("running").and_then(Value::as_bool).unwrap_or(false);
    report.passed(
        "archive",
        format!(
            "every file as it was written ({} files, its log {})",
            checked.files,
            bytes_said(checked.data_bytes)
        ),
    );
    // 2. Its release, before anything is written.
    match release::judge(m.get("openduct").and_then(Value::as_str), checked.log_format) {
        Ok(judged) => report.passed(
            "release",
            judged
                .words()
                .unwrap_or_else(|| format!("made by this release ({})", release::THIS)),
        ),
        Err(e) => {
            report.failed("release", e);
            return dest;
        }
    }
    // 3. The key.
    let Some(key) = key_checked(asked, m, report) else {
        return dest;
    };
    // 4. Put back, as a test copy.
    let copy = Layout::of_workspace(&scratch.join("copy"), How::Given);
    let restoring = Instant::now();
    let restored = {
        let (archive, copy, key_file) = (archive.clone(), copy.clone(), asked.key_file.clone());
        let marker = test_copy::Marker::now(&archive, &report.backup.made, true);
        tokio::task::spawn_blocking(move || {
            restore::restore(&restore::Asked {
                archive: &archive,
                layout: &copy,
                key_file: key_file.as_deref(),
                session_key_file: None,
                without_key: key_file.is_none(),
                replace: false,
                test_copy: Some(marker),
            })
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r)
    };
    report.seconds.restore = restoring.elapsed().as_secs_f64();
    // A backup fetched for the drill is not needed past here.
    if archive.starts_with(scratch) {
        let _ = std::fs::remove_file(&archive);
    }
    let restored = match restored {
        Ok(r) => r,
        Err(e) => {
            report.failed("restore", e);
            return dest;
        }
    };
    report.passed(
        "restore",
        format!("put back as a test copy in {:.1} s", report.seconds.restore),
    );
    // 5. Started, paused; then what came back, checked.
    let studio_key = (restored.key_kept == "key file")
        .then(|| asked.key_file.clone())
        .flatten();
    started_and_checked(&copy, studio_key, &checked, key.as_ref(), scratch, report).await;
    dest
}

/// The key given, checked against the backup's fingerprint: `None` when the drill cannot go on (said in the report);
/// `Some(None)` when there is no key to check the credentials with.
fn key_checked(asked: &Asked, manifest: &Value, report: &mut Report) -> Option<Option<[u8; 32]>> {
    let kept = manifest
        .pointer("/key/kept")
        .and_then(Value::as_str)
        .unwrap_or("none found");
    let expected = manifest.pointer("/key/fingerprint").and_then(Value::as_str);
    let Some(file) = &asked.key_file else {
        if kept == "none found" {
            report.skipped("key", "the backup noted no key: its credentials are not opened");
            return Some(None);
        }
        report.failed(
            "key",
            "the backup's credentials are sealed with a key it does not hold: give a copy of it with --key-file",
        );
        return None;
    };
    let given = match make::read_key(file) {
        Ok(k) => k,
        Err(e) => {
            report.failed("key", e);
            return None;
        }
    };
    let fingerprint = make::fingerprint(&given);
    report.key_fingerprint = Some(fingerprint.clone());
    match expected {
        Some(expected) if expected != fingerprint => {
            report.failed(
                "key",
                format!(
                    "{} is not the key this backup's credentials are sealed with: its fingerprint is {fingerprint}, \
                     the backup's {expected}",
                    file.display()
                ),
            );
            None
        }
        Some(_) => {
            report.passed(
                "key",
                format!("the key's fingerprint is the backup's ({fingerprint})"),
            );
            Some(Some(given))
        }
        None => {
            report.skipped(
                "key",
                "the backup noted no fingerprint: the key is checked by opening the credentials",
            );
            Some(Some(given))
        }
    }
}

/// The copy started, as another `openduct start`: stopped (and killed, if need be) when dropped.
struct Started {
    child: Child,
    broker: String,
}

impl Drop for Started {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        #[cfg(unix)]
        {
            // As a service manager stops it: it closes its log cleanly.
            let _ = Command::new("kill")
                .args(["-TERM", &self.child.id().to_string()])
                .status();
            let deadline = Instant::now() + STOP_WITHIN;
            while Instant::now() < deadline {
                if matches!(self.child.try_wait(), Ok(Some(_))) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts the test copy in `copy`, on ports of its own, its log in `log`: once it says where it is, and that it is
/// a test copy. Nothing of the environment's OpenDuct settings reaches it: they are the installation's.
fn start_copy(copy: &Layout, studio_key: Option<&Path>, log: &Path) -> Result<Started, String> {
    let program = std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?;
    let mut command = Command::new(program);
    command.arg("start").arg("--workspace").arg(copy.top()).args([
        "--listen",
        "127.0.0.1:0",
        "--studio-listen",
        "127.0.0.1:0",
    ]);
    if let Some(key) = studio_key {
        command.arg("--studio-key-file").arg(key);
    }
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("OPENDUCT_") {
            command.env_remove(name);
        }
    }
    let log_file = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(log_file)
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("the copy could not be started: {e}"))?;
    let stdout = child.stdout.take().ok_or("the copy says nothing")?;
    let mut started = Started {
        child,
        broker: String::new(),
    };
    let (said, heard) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if said.send(line).is_err() {
                // Read on and let go, so its output is never a closed pipe.
                continue;
            }
        }
    });
    let deadline = Instant::now() + START_WITHIN;
    let mut test_copy = false;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match heard.recv_timeout(left.min(Duration::from_millis(500))) {
            Ok(line) => {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("Broker:") {
                    rest.trim()
                        .split(' ')
                        .next()
                        .unwrap_or_default()
                        .clone_into(&mut started.broker);
                }
                test_copy |= line.starts_with("Test copy:");
                if line.starts_with("Open the studio") {
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if let Ok(Some(status)) = started.child.try_wait() {
                    return Err(format!(
                        "the copy stopped as it started ({status}): {}",
                        last_words(log)
                    ));
                }
                if left.is_zero() {
                    return Err(format!(
                        "the copy did not start within {} s: {}",
                        START_WITHIN.as_secs(),
                        last_words(log)
                    ));
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(format!("the copy stopped as it started: {}", last_words(log)));
            }
        }
    }
    if started.broker.is_empty() {
        return Err("the copy did not say where its broker is".to_owned());
    }
    if !test_copy {
        return Err("the copy did not start as a test copy: it was stopped at once".to_owned());
    }
    Ok(started)
}

/// The last line of the copy's own log that says something went wrong, to say why it did not start.
fn last_words(log: &Path) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    text.lines()
        .rev()
        .find(|l| l.contains("ERROR") || l.contains("error"))
        .or_else(|| text.lines().last())
        .unwrap_or("its log says nothing")
        .chars()
        .take(400)
        .collect()
}

/// Each count, as the backup noted it and as it came back: the words of those that differ.
fn differences(noted: &Counts, back: &Counts) -> Vec<String> {
    let pairs = [
        ("workflows", noted.workflows, back.workflows),
        ("versions", noted.versions, back.versions),
        ("runs", noted.runs, back.runs),
        ("credentials", noted.credentials, back.credentials),
        ("schedules", noted.schedules, back.schedules),
        ("data tables", noted.tables, back.tables),
        ("rows", noted.rows, back.rows),
    ];
    pairs
        .iter()
        .filter(|(_, a, b)| a != b)
        .map(|(what, a, b)| format!("{what}: {a} in the backup, {b} came back"))
        .collect()
}

fn counted_words(c: &Counts) -> String {
    format!(
        "{}, {}, {}, {}, {} on, {} ({})",
        many(c.workflows, "workflow"),
        many(c.versions, "version"),
        many(c.runs, "run"),
        many(c.credentials, "credential"),
        many(c.schedules, "schedule"),
        many(c.tables, "data table"),
        many(c.rows, "row")
    )
}

/// `1 run`, `2 runs`.
fn many(n: u64, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

/// The copy started and what came back checked, each check said in the report.
async fn started_and_checked(
    copy: &Layout,
    studio_key: Option<PathBuf>,
    checked: &Checked,
    key: Option<&[u8; 32]>,
    scratch: &Path,
    report: &mut Report,
) {
    let starting = Instant::now();
    let started = {
        let (copy, log) = (copy.clone(), scratch.join("openduct.log"));
        tokio::task::spawn_blocking(move || start_copy(&copy, studio_key.as_deref(), &log))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r)
    };
    report.seconds.start = starting.elapsed().as_secs_f64();
    let started = match started {
        Ok(s) => s,
        Err(e) => {
            report.failed("start", e);
            return;
        }
    };
    report.passed(
        "start",
        format!(
            "started as a test copy in {:.1} s: every trigger paused, steps reaching nothing outside",
            report.seconds.start
        ),
    );
    let checking = Instant::now();
    match openduct_studio::inventory::of_broker(&started.broker).await {
        Ok(tally) => compared(&tally, checked, key, report),
        Err(e) => report.failed("counts", format!("what came back could not be read: {e}")),
    }
    report.skipped(
        "test run",
        "a test copy starts no run - a run would reach outside, and a test run in the editor needs a person signed in",
    );
    let stopping = tokio::task::spawn_blocking(move || drop(started));
    let _ = stopping.await;
    report.seconds.checks = checking.elapsed().as_secs_f64();
}

/// What came back, against what the backup noted.
fn compared(tally: &Tally, checked: &Checked, key: Option<&[u8; 32]>, report: &mut Report) {
    let back = tally.counts();
    let noted: Option<Counts> = checked
        .manifest
        .get("inventory")
        .filter(|v| !v.is_null())
        .and_then(|v| serde_json::from_value(v.clone()).ok());
    report.counts = json!({ "backup": noted, "restored": back });
    match &noted {
        None => report.skipped(
            "counts",
            format!(
                "the backup was made before backups counted what they hold; came back: {}",
                counted_words(&back)
            ),
        ),
        Some(noted) => {
            let wrong = differences(noted, &back);
            if wrong.is_empty() {
                report.passed("counts", format!("{}: all came back", counted_words(&back)));
            } else {
                report.failed("counts", wrong.join("; "));
            }
        }
    }
    match key {
        None => report.skipped("credentials", "no key: not opened"),
        Some(key) => match tally.credentials_open(key) {
            Ok(o) if o.not_opened == 0 => report.passed(
                "credentials",
                format!(
                    "{} {} with the key{}",
                    o.opened,
                    if o.opened == 1 { "opens" } else { "open" },
                    if o.empty > 0 {
                        format!(" ({} never given values)", o.empty)
                    } else {
                        String::new()
                    }
                ),
            ),
            Ok(o) => report.failed(
                "credentials",
                format!(
                    "{} of {} do not open with the key: {}",
                    o.not_opened,
                    o.opened + o.not_opened,
                    o.named.join(", ")
                ),
            ),
            Err(e) => report.failed("credentials", e),
        },
    }
    newest_checked(tally, noted.as_ref(), report);
}

/// The newest change before the backup - its newest version saved and newest run kept - is there, as it was; and
/// every workflow's definition.
fn newest_checked(tally: &Tally, noted: Option<&Counts>, report: &mut Report) {
    match noted.and_then(|n| n.newest_version.as_ref()) {
        None => report.skipped("newest version", "the backup noted none"),
        Some(v) if tally.has_version(v) => report.passed(
            "newest version",
            format!(
                "version {} of {:?}, saved {}, is there as saved",
                v.version,
                v.name,
                iso(i64::try_from(v.saved).unwrap_or(0))
            ),
        ),
        Some(v) => report.failed(
            "newest version",
            format!("version {} of {:?} did not come back as saved", v.version, v.name),
        ),
    }
    match noted.and_then(|n| n.newest_run.as_ref()) {
        None => report.skipped("newest run", "the backup noted none"),
        Some(r) if tally.has_run(r) => {
            report.passed("newest run", format!("the run kept {} is there", iso(r.kept)))
        }
        Some(r) => report.failed(
            "newest run",
            format!("the run kept {} did not come back", iso(r.kept)),
        ),
    }
    let missing = tally.without_definition();
    if missing.is_empty() {
        report.passed("definitions", "every workflow's newest version is there whole");
    } else {
        report.failed(
            "definitions",
            format!(
                "these workflows' newest versions are missing: {}",
                missing.join(", ")
            ),
        );
    }
}

/// The report written as JSON and text, kept at `dest` with the newest `asked.keep_reports` of each: where they went.
async fn keep(report: &Report, stamp: &str, dest: Option<&Dest>, asked: &Asked) -> Vec<String> {
    let Some(dest) = dest else {
        return Vec::new();
    };
    let mut kept = Vec::new();
    let base = base_name(stamp);
    let staging = std::env::temp_dir().join(format!(".{base}-{}", std::process::id()));
    if private_dir(&staging).is_err() {
        return kept;
    }
    let json = serde_json::to_vec_pretty(&report.json()).unwrap_or_default();
    for (ext, bytes) in [(".json", json), (".txt", report.text().into_bytes())] {
        let file = staging.join(format!("{base}{ext}"));
        if std::fs::write(&file, &bytes).is_err() {
            continue;
        }
        match place::deliver_kept(
            &file,
            &format!("{base}{ext}"),
            dest,
            asked.secrets.as_deref(),
            Some(asked.keep_reports),
            Kept::Reports(ext),
        )
        .await
        {
            Ok((at, _)) => kept.push(at),
            Err(e) => tracing::warn!(error = %e, to = %dest.said(), "a drill's report could not be kept"),
        }
    }
    let _ = std::fs::remove_dir_all(&staging);
    kept
}

/// How the last drill went, for `openduct status` and the studio.
fn note(layout: &Layout, report: &Report, kept: &[String], at: i64) {
    let said = json!({
        "ok": report.ok, "at": report.at, "at_ms": at, "backup": report.backup.name,
        "failed": report.first_failure(), "report": kept.first(), "scheduled": report.scheduled,
        "seconds": report.seconds.total,
    });
    if let Ok(dir) = notes_dir(layout, "") {
        let new = dir.join(".drill.json.new");
        if std::fs::write(&new, said.to_string()).is_ok() {
            let _ = std::fs::rename(&new, dir.join("drill.json"));
        }
    }
}

/// One scheduled drill: the newest scheduled backup, with the installation's own key.
pub(crate) async fn scheduled(
    layout: Layout,
    key_file: Option<PathBuf>,
    dest: Dest,
    secrets: Option<PathBuf>,
    keep: usize,
) {
    let key = key_file.or_else(|| Some(layout.credentials_key()).filter(|k| k.is_file()));
    let asked = Asked {
        from: "latest".to_owned(),
        dest: Some(dest),
        secrets,
        key_file: key,
        scratch: None,
        keep_reports: keep,
        notes: Some(layout),
        scheduled: true,
    };
    match drill(&asked).await {
        Ok(done) if done.report.ok => {
            tracing::info!(report = ?done.kept.first(), "a scheduled restore drill passed")
        }
        Ok(done) => tracing::error!(
            failed = done.report.first_failure().unwrap_or_default(),
            report = ?done.kept.first(),
            "a scheduled restore drill FAILED"
        ),
        Err(e) => tracing::error!(error = %e, "a scheduled restore drill could not be made"),
    }
}
