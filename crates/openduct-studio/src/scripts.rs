// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's JavaScript and Python steps, each in a process of its own (see `openduct-script`): the same for a live
//! run, a preview and a test run, since a script only computes. A step on this machine's own Python or Node.js
//! (`runtime`) runs with its packages, in a live run only (see `openduct_flow::script_runtime`).

use std::sync::Arc;

use openduct_expr::Value;
use openduct_flow::ScriptRequest;
use openduct_script::runtimes::{Kind, Request, Runtimes};
use openduct_script::{Answer, Failure, Isolated, Language, Script};
use serde_json::json;

type Pending<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

/// Scripts run by this program, as `openduct __script`; steps on this machine's interpreters, by `runtimes`.
#[derive(Debug)]
pub(crate) struct Scripts {
    runner: Result<Isolated, String>,
    runtimes: Arc<Runtimes>,
}

impl Scripts {
    /// Built-in scripts only: what a test run needs, which runs no step on this machine's interpreters.
    pub(crate) fn of_this_program() -> Self {
        let launcher = std::env::current_exe().unwrap_or_default();
        Self::with_runtimes(Arc::new(Runtimes::none(launcher)))
    }

    pub(crate) fn with_runtimes(runtimes: Arc<Runtimes>) -> Self {
        Self {
            runner: Isolated::this_program(),
            runtimes,
        }
    }

    /// Each script's process given `limits`' memory, and only so many at once; steps on this machine's interpreters
    /// by `runtimes`.
    pub(crate) fn with_limits(limits: &ScriptLimits, runtimes: Arc<Runtimes>) -> Self {
        let runner = Isolated::this_program().and_then(|runner| {
            let runner = match limits.memory_mib {
                Some(mib) => runner.with_memory_mib(mib)?,
                None => runner,
            };
            Ok(match limits.at_once {
                Some(n) => runner.with_at_once(n),
                None => runner,
            })
        });
        Self { runner, runtimes }
    }
}

/// What the installation gives scripts: memory for each process (1 GiB unless said), and how many run at once (any
/// number unless said; more wait their turn).
#[derive(Debug, Clone, Copy, Default)]
pub struct ScriptLimits {
    pub memory_mib: Option<u64>,
    pub at_once: Option<usize>,
}

fn answered(ran: Result<Answer, Failure>) -> Result<Value, String> {
    match ran {
        // data tables: `state`, what the script left in its workflow's state.
        Ok(answer) => Ok(Value::from_json(
            &json!({ "result": answer.result, "logs": answer.logs, "state": answer.state }),
        )),
        Err(failure) if failure.logs.is_empty() => Err(failure.error),
        Err(failure) => Err(format!(
            "{}\n--- what it logged ---\n{}",
            failure.error,
            failure.logs.join("\n")
        )),
    }
}

impl openduct_flow::Scripts for Scripts {
    fn run<'a>(&'a self, request: ScriptRequest) -> Pending<'a> {
        Box::pin(async move {
            if let Some(on) = &request.runtime {
                let kind =
                    Kind::parse(on.runtime).ok_or_else(|| format!("{} is not a runtime", on.runtime))?;
                let asked = Request {
                    kind,
                    packages: on.packages.clone(),
                    code: request.code,
                    names: request.names,
                    time: request.time,
                    memory: on.memory,
                };
                return answered(self.runtimes.run(&asked).await);
            }
            let runner = self.runner.as_ref().map_err(Clone::clone)?;
            let language = Language::parse(request.language)
                .ok_or_else(|| format!("{} is not a language scripts are written in", request.language))?;
            let script = Script {
                language,
                code: request.code,
                names: request.names,
                time: request.time,
            };
            answered(runner.run(&script).await)
        })
    }
}
