// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `command` step's run: one of the admin's programs started directly - no shell between - with its arguments as a
//! list, a clean environment, a folder to work in, and limits. It is a process group of its own, so what it starts
//! ends with it: when its time runs out, and when it ends leaving others behind.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use openduct_expr::Env;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{CommandStep, Kept, Local, MAX_VARIABLE, Ran, What};
use crate::run::Effects;

/// Where a command's own children are looked for: the system's programs, and nothing of whoever started OpenDuct.
#[cfg(unix)]
const SAFE_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
#[cfg(not(unix))]
const SAFE_PATH: &str = "";

/// A folder made for one run, removed when the run is over.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch() -> Result<Scratch, String> {
    let mut random = [0u8; 12];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut random)
        .map_err(|_| "no randomness for a working folder".to_owned())?;
    let name: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let path = std::env::temp_dir().join(format!("openduct-command-{name}"));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(&path)
        .map_err(|e| format!("cannot make a working folder: {e}"))?;
    Ok(Scratch(path))
}

/// Reads an output to its end, keeping its first `most` bytes: the rest is read and let go, so the program is never
/// held up by a reader that stopped.
async fn keep(mut from: impl tokio::io::AsyncRead + Unpin, most: usize) -> Kept {
    let mut kept = Kept::default();
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        match from.read(&mut chunk).await {
            Ok(0) | Err(_) => return kept,
            Ok(n) => kept.take(chunk.get(..n).unwrap_or_default(), most),
        }
    }
}

/// Ends every process of the command's group: what it started and left behind.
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

/// The most memory the program may map, set as it starts (Linux; elsewhere no limit is set).
#[cfg(target_os = "linux")]
fn limit_memory(pid: Option<u32>, bytes: u64) {
    use rustix::process::{Pid, Resource, Rlimit, prlimit};
    let pid = pid.and_then(|p| i32::try_from(p).ok()).and_then(Pid::from_raw);
    if pid.is_some() {
        let limit = Rlimit {
            current: Some(bytes),
            maximum: Some(bytes),
        };
        let _ = prlimit(pid, Resource::As, limit);
        let _ = prlimit(
            pid,
            Resource::Core,
            Rlimit {
                current: Some(0),
                maximum: Some(0),
            },
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn limit_memory(_: Option<u32>, _: u64) {}

fn signal_of(status: std::process::ExitStatus) -> Option<String> {
    #[cfg(unix)]
    {
        std::os::unix::process::ExitStatusExt::signal(&status).map(|n| n.to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = status;
        None
    }
}

/// The step's variables: what it names, and the credentials' fields it asks for.
fn variables(
    effects: &dyn Effects,
    step: &CommandStep,
    env: &Env<'_>,
) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (name, value) in &step.env {
        out.push((
            name.clone(),
            value.render(env).map_err(|e| format!("env.{name}: {e}"))?,
        ));
    }
    for (name, credential, field) in &step.secrets {
        let held = effects.credential(credential)?;
        let value = held
            .fields
            .get(field)
            .ok_or_else(|| format!("secrets.{name}: the credential {credential} has no field {field}"))?;
        out.push((name.clone(), value.clone()));
    }
    if let Some((name, _)) = out
        .iter()
        .find(|(_, v)| v.len() > MAX_VARIABLE || v.contains('\0'))
    {
        return Err(format!(
            "{name}: a variable's value is at most {} KiB, with no NUL character",
            MAX_VARIABLE / 1024
        ));
    }
    Ok(out)
}

/// Runs the step's program with `args`, giving it `input` to read.
pub(super) async fn run(
    effects: &dyn Effects,
    local: &Local,
    step: &CommandStep,
    args: &[String],
    input: Vec<u8>,
    env: &Env<'_>,
) -> Result<Ran, String> {
    let variables = variables(effects, step, env)?;
    let made = scratch()?;
    let folder: PathBuf = match &step.root {
        Some(root) => {
            let inside = match &step.folder {
                Some(t) => t.render(env).map_err(|e| format!("folder: {e}"))?,
                None => String::new(),
            };
            local.roots.folder(root, &inside)?
        }
        None => made.0.clone(),
    };
    // What starts: the program itself, or the shell with the script as a file of the run's own folder.
    let (program, mut argv): (&Path, Vec<String>) = match &step.common.what {
        What::Program(name) => (local.commands.program(name)?, Vec::new()),
        What::Script { shell, text } => {
            let shell_path = local.commands.shell(shell)?;
            let file = made.0.join(if *shell == "powershell" {
                "script.ps1"
            } else {
                "script.sh"
            });
            std::fs::write(&file, text).map_err(|e| format!("cannot keep the script to run: {e}"))?;
            let file = file.to_string_lossy().into_owned();
            let lead: Vec<String> = if *shell == "powershell" {
                ["-NoProfile", "-NonInteractive", "-File"]
                    .iter()
                    .map(|s| (*s).to_owned())
                    .collect()
            } else {
                Vec::new()
            };
            (shell_path, lead.into_iter().chain([file]).collect())
        }
    };
    argv.extend(args.iter().cloned());
    let mut command = tokio::process::Command::new(program);
    command
        .args(&argv)
        .env_clear()
        .env("PATH", SAFE_PATH)
        .env("HOME", &made.0)
        .env("LANG", "C.UTF-8")
        .envs(variables)
        .current_dir(&folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let mut child = command
        .spawn()
        .map_err(|e| format!("it could not be started: {e}"))?;
    let pid = child.id();
    limit_memory(pid, step.memory);
    let most = step.common.max_output;
    let stdout = child.stdout.take().map(|o| tokio::spawn(keep(o, most)));
    let stderr = child.stderr.take().map(|o| tokio::spawn(keep(o, most)));
    let writing = child.stdin.take().map(|mut stdin| {
        tokio::spawn(async move {
            // A program that does not read its input closes it: that is its choice, not a failure.
            let _ = stdin.write_all(&input).await;
            let _ = stdin.shutdown().await;
        })
    });
    let waited = tokio::time::timeout(step.common.timeout, child.wait()).await;
    // What it started and left behind ends with it, so no output is waited for past its own end.
    end_group(pid);
    let status = match waited {
        Ok(Ok(status)) => status,
        Ok(Err(e)) => return Err(format!("it could not be waited for: {e}")),
        Err(_) => {
            let _ = child.kill().await;
            return Err(format!(
                "it ran for more than {}s and was stopped",
                step.common.timeout.as_secs()
            ));
        }
    };
    if let Some(w) = writing {
        w.abort();
    }
    // Its outputs end when it does; one still held open (by something that left its group) is not waited for.
    let collect = |task: Option<tokio::task::JoinHandle<Kept>>| async {
        let Some(mut task) = task else {
            return Kept::default();
        };
        match tokio::time::timeout(std::time::Duration::from_secs(2), &mut task).await {
            Ok(kept) => kept.unwrap_or_default(),
            Err(_) => {
                task.abort();
                Kept {
                    bytes: Vec::new(),
                    cut: true,
                }
            }
        }
    };
    Ok(Ran {
        exit: status.code().map(i64::from),
        signal: signal_of(status),
        stdout: collect(stdout).await,
        stderr: collect(stderr).await,
        ms: 0,
    })
}
