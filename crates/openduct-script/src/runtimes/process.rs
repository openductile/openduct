// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Starting an interpreter through `openduct __runtime` (see `launch`): its settings handed over in the launcher's
//! only variable, a process group of its own (what it starts ends with it), its outputs kept to a size, and stopped
//! when its time is up.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::RUNTIME_ARG;

/// The variable the launcher reads its settings from (gone from the interpreter's environment), the exit code of a
/// launch refused before the interpreter started, and what starts the line that says why (see `launch`).
pub(crate) const LAUNCH_VAR: &str = "OPENDUCT_LAUNCH";
pub(crate) const REFUSED: i32 = 125;
pub(crate) const REFUSED_SAYS: &str = "openduct-launch: ";

/// What to start, and what it may reach.
#[derive(Debug, Clone, Default)]
pub(crate) struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub dir: PathBuf,
    /// Read (and run) only these, on Linux.
    pub read: Vec<PathBuf>,
    /// Write only these, on Linux.
    pub write: Vec<PathBuf>,
    /// Devices read and written: /dev/null and the like.
    pub devices: Vec<PathBuf>,
    pub memory: u64,
    pub cpu: Duration,
    pub file_size: u64,
    /// Run even where the process cannot be kept to `read` and `write` (the admin's
    /// --allow-unconfined-code-steps, where this system cannot confine it).
    pub unconfined: bool,
}

/// What it gave.
#[derive(Debug, Default)]
pub(crate) struct Ended {
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// Whether its time ran out (it was stopped).
    pub timed_out: bool,
    /// Why the launcher refused to start it.
    pub refused: Option<String>,
}

impl Ended {
    pub(crate) fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

fn list(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|p| p.to_string_lossy().into_owned()).collect()
}

/// Reads an output to its end, keeping its first `most` bytes: the rest is read and let go.
async fn keep(mut from: impl tokio::io::AsyncRead + Unpin, most: usize) -> Vec<u8> {
    let mut kept = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        match from.read(&mut chunk).await {
            Ok(0) | Err(_) => return kept,
            Ok(n) => {
                let room = most.saturating_sub(kept.len());
                kept.extend_from_slice(chunk.get(..n.min(room)).unwrap_or_default());
            }
        }
    }
}

#[cfg(unix)]
fn end_group(pid: Option<u32>) {
    let pid = pid
        .and_then(|p| i32::try_from(p).ok())
        .and_then(rustix::process::Pid::from_raw);
    if let Some(pid) = pid {
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
}

#[cfg(not(unix))]
fn end_group(_: Option<u32>) {}

#[cfg(unix)]
fn signal_of(status: std::process::ExitStatus) -> Option<i32> {
    std::os::unix::process::ExitStatusExt::signal(&status)
}

#[cfg(not(unix))]
fn signal_of(_: std::process::ExitStatus) -> Option<i32> {
    None
}

/// Starts `launch` through `launcher`, gives it `input`, and waits up to `time`.
pub(crate) async fn run(
    launcher: &Path,
    launch: &Launch,
    input: Vec<u8>,
    time: Duration,
    (out_most, err_most): (usize, usize),
) -> Result<Ended, String> {
    let settings = json!({
        "program": launch.program.to_string_lossy(),
        "args": launch.args,
        "env": launch.env.iter().map(|(k, v)| [k, v]).collect::<Vec<_>>(),
        "dir": launch.dir.to_string_lossy(),
        "read": list(&launch.read),
        "write": list(&launch.write),
        "devices": list(&launch.devices),
        "memory": launch.memory,
        "cpu": launch.cpu.as_secs(),
        "file_size": launch.file_size,
        "unconfined": launch.unconfined,
    });
    let mut command = tokio::process::Command::new(launcher);
    command
        .arg(RUNTIME_ARG)
        .env_clear()
        .env(LAUNCH_VAR, settings.to_string())
        .current_dir(&launch.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", launch.program.display()))?;
    let pid = child.id();
    let stdout = child.stdout.take().map(|o| tokio::spawn(keep(o, out_most)));
    let stderr = child.stderr.take().map(|o| tokio::spawn(keep(o, err_most)));
    let writing = child.stdin.take().map(|mut stdin| {
        tokio::spawn(async move {
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        })
    });
    let waited = tokio::time::timeout(time, child.wait()).await;
    // What it started and left behind ends with it.
    end_group(pid);
    let mut ended = Ended::default();
    match waited {
        Ok(Ok(status)) => {
            ended.code = status.code();
            ended.signal = signal_of(status);
        }
        Ok(Err(e)) => return Err(format!("it could not be waited for: {e}")),
        Err(_) => {
            let _ = child.kill().await;
            ended.timed_out = true;
        }
    }
    if let Some(w) = writing {
        w.abort();
    }
    let collect = |task: Option<tokio::task::JoinHandle<Vec<u8>>>| async {
        let Some(mut task) = task else {
            return Vec::new();
        };
        match tokio::time::timeout(Duration::from_secs(2), &mut task).await {
            Ok(kept) => kept.unwrap_or_default(),
            Err(_) => {
                task.abort();
                Vec::new()
            }
        }
    };
    ended.stdout = collect(stdout).await;
    ended.stderr = collect(stderr).await;
    if ended.code == Some(REFUSED) {
        let said = ended.stderr_text();
        ended.refused = said
            .lines()
            .rev()
            .find_map(|l| l.strip_prefix(REFUSED_SAYS))
            .map(str::to_owned);
    }
    Ok(ended)
}
