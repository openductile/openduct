// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A step's run on this machine's interpreter: a working folder of its own (removed after), its code and the wrapper
//! written there, its packages' environment beside, the interpreter started through the launcher with the step's
//! time and memory, and its answer read back.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Map, Value as Json, json};

use super::confine::DEVICES;
use super::process::{self, Launch};
use super::{Kind, Runtimes, State, clean_env, private_dir, random_name, wrappers};
use crate::{Answer, Failure, MAX_ANSWER, MAX_CODE, kept_logs};

/// How much of what the code prints is read; the logs keep less (see [`crate::MAX_LOGS`]).
const MOST_PRINTED: usize = 1024 * 1024;
/// The time the interpreter has to start, beyond the step's own.
const START: Duration = Duration::from_secs(5);

/// A step to run.
#[derive(Debug, Clone)]
pub struct Request {
    pub kind: Kind,
    /// Its packages, as written (`requests==2.32.3`); none runs on the interpreter alone.
    pub packages: Vec<String>,
    pub code: String,
    /// `value`, `steps`, `trigger` ... as JSON.
    pub names: Map<String, Json>,
    pub time: Duration,
    pub memory: u64,
}

fn shown_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 * 1024 {
        format!("{} GiB", bytes / (1024 * 1024 * 1024))
    } else {
        format!("{} MiB", bytes / (1024 * 1024))
    }
}

impl Runtimes {
    /// The folder of a step's packages, ready - or why it is not, in plain words. Never installs anything itself
    /// beyond starting an install that was never tried.
    fn ready_folder(self: &std::sync::Arc<Self>, request: &Request) -> Result<Option<PathBuf>, String> {
        if request.packages.is_empty() {
            return Ok(None);
        }
        let env = self.environment(request.kind, &request.packages)?;
        match self.state(&env) {
            State::Ready(_) => Ok(Some(self.folder(&env))),
            State::Installing => Err(
                "this step's packages are being installed on this machine: try again once they are"
                    .to_owned(),
            ),
            State::Failed(why) => Err(format!("this step's packages could not be installed: {why}")),
            State::NotInstalled => {
                self.ensure(&env, false);
                Err("this step's packages were not installed on this machine yet: they are being installed now (or \
                     run `openduct packages install`), and the step runs once they are"
                    .to_owned())
            }
        }
    }

    /// Runs a step on this machine's interpreter, with its packages.
    pub async fn run(self: &std::sync::Arc<Self>, request: &Request) -> Result<Answer, Failure> {
        if request.code.len() > MAX_CODE {
            return Err(Failure::new(format!(
                "a script is at most {} KiB",
                MAX_CODE / 1024
            )));
        }
        let interpreter = self.interpreter(request.kind).map_err(Failure::new)?.clone();
        let packages = self.ready_folder(request).map_err(Failure::new)?;
        // Beside the environments, not in /tmp: a container may keep everything but its data read-only.
        let work = private_dir(&self.runs_folder().map_err(Failure::new)?, "step-").map_err(Failure::new)?;
        let (program, args, bin) = self.prepare(request, &interpreter.path, packages.as_deref(), &work.0)?;
        let mut read = self.reads().to_vec();
        read.extend(packages.iter().cloned());
        read.push(work.0.clone());
        let launch = Launch {
            program,
            args,
            env: clean_env(&work.0, &interpreter.path, bin.as_deref()),
            dir: work.0.clone(),
            read,
            write: vec![work.0.clone()],
            devices: DEVICES.iter().map(PathBuf::from).collect(),
            memory: request.memory,
            cpu: request.time + Duration::from_secs(10),
            file_size: request.memory,
            unconfined: self.unconfined,
        };
        let mark = format!(
            "\u{1e}openduct-answer-{}\u{1e}",
            random_name().map_err(Failure::new)?
        );
        let input = json!({ "mark": mark, "names": request.names })
            .to_string()
            .into_bytes();
        let ended = process::run(
            &self.settings().launcher,
            &launch,
            input,
            request.time + START,
            (MAX_ANSWER + 64 * 1024, MOST_PRINTED),
        )
        .await
        .map_err(Failure::new)?;
        let logs = kept_logs(ended.stderr_text().lines().map(str::to_owned).collect());
        let fail = |error: String| Failure {
            error,
            logs: logs.clone(),
        };
        if let Some(why) = &ended.refused {
            return Err(fail(why.clone()));
        }
        if ended.timed_out {
            return Err(fail(format!(
                "the script ran longer than {} s: it was stopped",
                request.time.as_secs_f64()
            )));
        }
        let out = String::from_utf8_lossy(&ended.stdout);
        let Some(said) = out.rfind(&mark).and_then(|at| out.get(at + mark.len()..)) else {
            let printed = ended.stderr_text();
            let memory = ended.signal == Some(9)
                || printed.contains("MemoryError")
                || printed.contains("heap out of memory")
                || printed.contains("Cannot allocate memory");
            return Err(fail(if memory {
                format!(
                    "the script used more memory than it may ({}): it was stopped",
                    shown_size(request.memory)
                )
            } else {
                match (ended.code, ended.signal) {
                    (Some(code), _) => format!("the script ended with exit code {code}, before its answer"),
                    (None, Some(signal)) => {
                        format!("the script was ended by signal {signal}, before its answer")
                    }
                    _ => "the script ended before its answer".to_owned(),
                }
            }));
        };
        let answer: Json = serde_json::from_str(said.trim_end())
            .map_err(|_| fail("the script's answer is not JSON".to_owned()))?;
        if said.len() > MAX_ANSWER {
            return Err(fail(format!(
                "the script's answer is larger than {} MiB",
                MAX_ANSWER / 1024 / 1024
            )));
        }
        match answer.get("error").and_then(Json::as_str) {
            Some(error) => Err(fail(error.to_owned())),
            None => Ok(Answer {
                result: answer.get("result").cloned().unwrap_or(Json::Null),
                logs,
                state: None,
            }),
        }
    }

    /// Writes the step's files in `work`; answers the program, its arguments, and a folder of programs for its PATH.
    fn prepare(
        &self,
        request: &Request,
        interpreter: &Path,
        packages: Option<&Path>,
        work: &Path,
    ) -> Result<(PathBuf, Vec<String>, Option<PathBuf>), Failure> {
        let write = |name: &str, text: &str| {
            std::fs::write(work.join(name), text)
                .map_err(|e| Failure::new(format!("cannot write the step's {name}: {e}")))
        };
        match request.kind {
            Kind::Python => {
                write("run.py", wrappers::PYTHON)?;
                write("step.py", &request.code)?;
                let (program, bin) = match packages {
                    Some(folder) => {
                        let bin = folder.join("venv").join("bin");
                        (bin.join("python"), Some(bin))
                    }
                    None => (interpreter.to_path_buf(), None),
                };
                let args = ["-I", "-B", "-u"]
                    .iter()
                    .map(|s| (*s).to_owned())
                    .chain([work.join("run.py").to_string_lossy().into_owned()]);
                Ok((program, args.collect(), bin))
            }
            Kind::Node => {
                write("run.mjs", wrappers::NODE)?;
                write("step.mjs", &wrappers::node_step(&request.code))?;
                if let Some(folder) = packages {
                    link(&folder.join("node_modules"), &work.join("node_modules"))?;
                }
                // Most of the memory for the JavaScript heap; the rest for the engine itself.
                let heap = (request.memory / (1024 * 1024)).saturating_mul(3) / 4;
                let args = vec![
                    format!("--max-old-space-size={}", heap.max(64)),
                    work.join("run.mjs").to_string_lossy().into_owned(),
                ];
                Ok((interpreter.to_path_buf(), args, None))
            }
        }
    }
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> Result<(), Failure> {
    std::os::unix::fs::symlink(target, at)
        .map_err(|e| Failure::new(format!("cannot reach the step's packages: {e}")))
}

#[cfg(not(unix))]
fn link(_: &Path, _: &Path) -> Result<(), Failure> {
    Err(Failure::new(
        "steps run on this machine's Node.js on Linux and macOS",
    ))
}
