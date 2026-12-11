// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct __runtime`: what a step that runs on this machine's Python or Node.js starts through, and the install of
//! its packages too. It takes on the step's limits (memory, CPU time, the size of a file it writes, no core file)
//! and, on Linux, gives up every file but those it is told (Landlock): it reads only the system's programs and
//! libraries, the interpreter, the step's own packages and its working folder, and writes only its working folder.
//! Then it becomes the interpreter, which keeps all of that. The network stays open: a step's packages reach other
//! systems.
//!
//! Where the process cannot be confined - Linux without Landlock, macOS, Windows - nothing is run, since the step
//! would read what OpenDuct keeps: unless the admin allowed it (`--allow-unconfined-code-steps`), and then the step
//! runs with the rights of the user OpenDuct runs as.

use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::Value as Json;

use crate::runtimes::process::{LAUNCH_VAR, REFUSED, REFUSED_SAYS};

struct Launch {
    program: PathBuf,
    args: Vec<String>,
    env: Vec<(String, String)>,
    dir: PathBuf,
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    devices: Vec<PathBuf>,
    memory: u64,
    cpu: u64,
    file_size: u64,
    unconfined: bool,
}

/// What a step that cannot be confined is told, and how an admin may let it run anyway. The editor and the start say
/// it too, before any step runs: it reads right in both.
const ALLOW: &str = "so steps on this machine's Python and Node.js are not run. An admin may run them anyway with \
                     --allow-unconfined-code-steps, and they can then read OpenDuct's own files";

fn paths(json: &Json, name: &str) -> Vec<PathBuf> {
    json.get(name)
        .and_then(Json::as_array)
        .map(|l| l.iter().filter_map(Json::as_str).map(PathBuf::from).collect())
        .unwrap_or_default()
}

fn read() -> Result<Launch, String> {
    let text = std::env::var(LAUNCH_VAR).map_err(|_| "started without its settings".to_owned())?;
    let json: Json = serde_json::from_str(&text).map_err(|e| format!("its settings: {e}"))?;
    let number = |name: &str| json.get(name).and_then(Json::as_u64).unwrap_or(0);
    let program = json.get("program").and_then(Json::as_str).ok_or("no program")?;
    Ok(Launch {
        program: PathBuf::from(program),
        args: json
            .get("args")
            .and_then(Json::as_array)
            .map(|l| l.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default(),
        env: json
            .get("env")
            .and_then(Json::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(|pair| {
                        let k = pair.get(0).and_then(Json::as_str)?;
                        let v = pair.get(1).and_then(Json::as_str)?;
                        Some((k.to_owned(), v.to_owned()))
                    })
                    .collect()
            })
            .unwrap_or_default(),
        dir: json
            .get("dir")
            .and_then(Json::as_str)
            .map_or_else(|| PathBuf::from("/"), PathBuf::from),
        read: paths(&json, "read"),
        write: paths(&json, "write"),
        devices: paths(&json, "devices"),
        memory: number("memory"),
        cpu: number("cpu"),
        file_size: number("file_size"),
        unconfined: json.get("unconfined").and_then(Json::as_bool).unwrap_or(false),
    })
}

fn limit(launch: &Launch) {
    use rustix::process::{Resource, Rlimit, setrlimit};
    let mut limits = vec![(Resource::Core, 0)];
    if launch.memory > 0 {
        // Data, not address space: Node.js reserves far more address space than it uses.
        limits.push((Resource::Data, launch.memory));
    }
    if launch.cpu > 0 {
        limits.push((Resource::Cpu, launch.cpu));
    }
    if launch.file_size > 0 {
        limits.push((Resource::Fsize, launch.file_size));
    }
    for (resource, value) in limits {
        let _ = setrlimit(
            resource,
            Rlimit {
                current: Some(value),
                maximum: Some(value),
            },
        );
    }
}

#[cfg(target_os = "linux")]
fn confine(launch: &Launch) -> Result<(), String> {
    use landlock::{
        ABI, Access, AccessFs, Ruleset, RulesetAttr, RulesetCreatedAttr, RulesetStatus, Scope,
        path_beneath_rules,
    };
    let abi = ABI::V6;
    let device = AccessFs::ReadFile | AccessFs::WriteFile | AccessFs::IoctlDev;
    let status = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))
        .and_then(|r| r.scope(Scope::from_all(abi)))
        .and_then(|r| r.create())
        .and_then(|r| r.add_rules(path_beneath_rules(&launch.read, AccessFs::from_read(abi))))
        .and_then(|r| r.add_rules(path_beneath_rules(&launch.devices, device)))
        .and_then(|r| r.add_rules(path_beneath_rules(&launch.write, AccessFs::from_all(abi))))
        .and_then(|r| r.restrict_self());
    match status {
        Ok(s) if s.ruleset != RulesetStatus::NotEnforced => Ok(()),
        // The admin's word: run with the user's rights where Landlock is missing.
        _ if launch.unconfined => Ok(()),
        Ok(_) => Err(format!(
            "this machine's kernel cannot keep the step away from OpenDuct's files (Landlock, Linux 5.13 or newer, \
             allowed by the container's seccomp profile), {ALLOW}"
        )),
        Err(e) => Err(format!(
            "the step could not be kept away from OpenDuct's files ({e}), {ALLOW}"
        )),
    }
}

/// Elsewhere there is nothing to give up the files with: the process would keep the user's rights.
#[cfg(not(target_os = "linux"))]
fn confine(launch: &Launch) -> Result<(), String> {
    let _ = (&launch.read, &launch.write, &launch.devices);
    if launch.unconfined {
        return Ok(());
    }
    Err(format!(
        "this system cannot keep the step away from OpenDuct's files (only Linux can, with Landlock), {ALLOW}"
    ))
}

fn refused(why: &str) -> ExitCode {
    eprintln!("{REFUSED_SAYS}{why}");
    ExitCode::from(u8::try_from(REFUSED).unwrap_or(1))
}

/// `openduct __runtime`.
pub(crate) fn main() -> ExitCode {
    let launch = match read() {
        Ok(l) => l,
        Err(e) => return refused(&e),
    };
    limit(&launch);
    if let Err(e) = confine(&launch) {
        return refused(&e);
    }
    let mut command = std::process::Command::new(&launch.program);
    command
        .args(&launch.args)
        .env_clear()
        .envs(launch.env.iter().map(|(k, v)| (k, v)))
        .current_dir(&launch.dir);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let failed = command.exec();
        refused(&format!("cannot start {}: {failed}", launch.program.display()))
    }
    #[cfg(not(unix))]
    {
        let _ = command;
        refused("steps run on this machine's interpreters on Linux and macOS")
    }
}
