// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The process a script runs in: it reads the script, takes on its limits - memory, CPU time, no files written, no
//! processes or threads started, on Linux no file or network access at all - runs it, and writes the answer.

use std::io::{Read, Write};
use std::process::ExitCode;

use serde_json::{Value as Json, json};

use crate::{MEMORY, MEMORY_MIB, Script, engine, on_big_stack};

/// The most input read: the script and what it is given.
const MAX_INPUT: u64 = 64 * 1024 * 1024;

/// `openduct __script` - or `openduct __runtime`, which starts a step's own interpreter (see [`crate::runtimes`]).
pub fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == crate::RUNTIME_ARG)
    {
        return crate::launch::main();
    }
    let mut input = Vec::new();
    let read = std::io::stdin().take(MAX_INPUT).read_to_end(&mut input);
    let script = read
        .map_err(|e| e.to_string())
        .and_then(|_| serde_json::from_slice::<Json>(&input).map_err(|e| e.to_string()))
        .and_then(|json| Script::from_json(&json).map(|s| (s, memory_of(&json))));
    drop(input);
    let answer = match script {
        Err(e) => json!({ "error": format!("not a script: {e}") }),
        Ok((script, memory)) => {
            let ran = on_big_stack(move || {
                // From here this process starts nothing more: not even a thread, so the script's is made first.
                limit(&script, memory);
                confine();
                engine(&script)
            });
            match ran {
                // data tables: `state`, when the script was given one.
                Ok(answer) => json!({ "result": answer.result, "logs": answer.logs, "state": answer.state }),
                Err(failure) => json!({ "error": failure.error, "logs": failure.logs }),
            }
        }
    };
    let mut out = std::io::stdout().lock();
    let written = serde_json::to_writer(&mut out, &answer)
        .map_err(std::io::Error::from)
        .and_then(|()| out.flush());
    if written.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The memory the process may take, as the program that started it says: within [`MEMORY_MIB`], [`MEMORY`] when it
/// says nothing.
fn memory_of(request: &Json) -> u64 {
    const MIB: u64 = 1024 * 1024;
    request.get("memory").and_then(Json::as_u64).map_or(MEMORY, |m| {
        m.clamp(MEMORY_MIB.start() * MIB, MEMORY_MIB.end() * MIB)
    })
}

/// The limits the process is held to, each with its value.
fn limits(script: &Script, memory: u64) -> [(rustix::process::Resource, u64); 7] {
    use rustix::process::Resource;
    // A backstop: the program stops the script at its time well before this.
    let cpu = script.time.as_secs() + 10;
    [
        (Resource::As, memory),
        (Resource::Data, memory),
        (Resource::Cpu, cpu),
        (Resource::Fsize, 0),
        (Resource::Core, 0),
        (Resource::Nofile, 16),
        (Resource::Nproc, 0),
    ]
}

/// Limits the operating system holds the process to. One it does not take (macOS keeps no address-space limit) is let
/// go: the time limit and the engines' own confinement still hold.
fn limit(script: &Script, memory: u64) {
    use rustix::process::{Rlimit, setrlimit};
    for (resource, value) in limits(script, memory) {
        let _ = setrlimit(
            resource,
            Rlimit {
                current: Some(value),
                maximum: Some(value),
            },
        );
    }
}

/// On Linux: no file opened, none made, no network connection, no signal to another process, from here on
/// (Landlock, as much of it as the kernel has).
#[cfg(target_os = "linux")]
fn confine() {
    use landlock::{ABI, Access, AccessFs, AccessNet, Ruleset, RulesetAttr, Scope};
    let abi = ABI::V6;
    let made = Ruleset::default()
        .handle_access(AccessFs::from_all(abi))
        .and_then(|r| r.handle_access(AccessNet::from_all(abi)))
        .and_then(|r| r.scope(Scope::from_all(abi)))
        .and_then(|r| r.create());
    if let Ok(ruleset) = made {
        let _ = ruleset.restrict_self();
    }
}

#[cfg(not(target_os = "linux"))]
const fn confine() {}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use rustix::process::Resource;

    #[test]
    fn the_memory_is_the_one_the_program_gives_within_bounds_and_1_gib_unless_said() {
        const MIB: u64 = 1024 * 1024;
        assert_eq!(memory_of(&json!({})), MEMORY);
        assert_eq!(memory_of(&json!({ "memory": 768 * MIB })), 768 * MIB);
        assert_eq!(
            memory_of(&json!({ "memory": MIB })),
            MEMORY_MIB.start() * MIB,
            "never less than the engine needs"
        );
        assert_eq!(memory_of(&json!({ "memory": "lots" })), MEMORY);
        let script =
            Script::from_json(&json!({ "language": "javascript", "code": "", "time_ms": 5000 })).unwrap();
        let held = limits(&script, 768 * MIB);
        assert!(held.contains(&(Resource::As, 768 * MIB)) && held.contains(&(Resource::Data, 768 * MIB)));
        assert!(held.contains(&(Resource::Cpu, 15)) && held.contains(&(Resource::Nproc, 0)));
    }
}
