// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `command` or `ssh` step's settings, read and checked when the workflow is: only the settings it takes, every
//! limit within its most, and nothing that would let a value become a command line.

use std::time::Duration;

use openduct_expr::Compiled;
use serde_json::{Map, Value as Json};

use super::{
    Args, CommandStep, Common, MAX_ARGS, MAX_SCRIPT, MAX_VARIABLES, MEMORY, MOST_MEMORY, MOST_OUTPUT,
    MOST_TIME, OUTPUT, SHELLS, ShellStep, SshStep, TIME, What,
};
use crate::template::Template;

type Templates<'a> = &'a dyn Fn(&Json, &str) -> Result<Template, String>;
type Expressions<'a> = &'a dyn Fn(&Json, &str) -> Result<Compiled, String>;

const COMMON: &[&str] = &[
    "args",
    "script",
    "shell",
    "input",
    "timeout",
    "max_output",
    "fail_on_exit",
    "sample",
];
const COMMAND: &[&str] = &["program", "root", "folder", "env", "secrets", "memory"];
const SSH: &[&str] = &["credential", "command"];

/// Variables a step may not set: they change what the program loads or how a shell reads, or are OpenDuct's own.
const NOT_SET: &[&str] = &[
    "PATH",
    "IFS",
    "ENV",
    "BASH_ENV",
    "SHELLOPTS",
    "BASHOPTS",
    "PS4",
    "PROMPT_COMMAND",
    "CDPATH",
    "GLOBIGNORE",
];
const NOT_SET_STARTING: &[&str] = &["LD_", "DYLD_", "OPENDUCT_", "BASH_FUNC_"];

fn text(v: Option<&Json>) -> Option<&str> {
    v.and_then(Json::as_str)
}

/// A size as `512KB`, `4MB` or `1GB` (or a count of bytes).
pub(crate) fn size(written: &str) -> Option<u64> {
    let written = written.trim();
    let digits: String = written.chars().take_while(char::is_ascii_digit).collect();
    let n: u64 = digits.parse().ok()?;
    let unit = written.get(digits.len()..)?.trim().to_ascii_uppercase();
    let by: u64 = match unit.as_str() {
        "" | "B" => 1,
        "KB" | "K" | "KIB" => 1024,
        "MB" | "M" | "MIB" => 1024 * 1024,
        "GB" | "G" | "GIB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    n.checked_mul(by)
}

fn sized(
    s: &Map<String, Json>,
    name: &str,
    at: &str,
    default: u64,
    (least, most): (u64, u64),
) -> Result<u64, String> {
    let said = || {
        format!(
            "{at}.{name}: a size as 512KB or 4MB, from {} KB to {} MB",
            least / 1024,
            most / (1024 * 1024)
        )
    };
    match s.get(name) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::String(t)) => size(t).filter(|n| (least..=most).contains(n)).ok_or_else(said),
        Some(Json::Number(n)) => n.as_u64().filter(|n| (least..=most).contains(n)).ok_or_else(said),
        Some(_) => Err(said()),
    }
}

fn variable_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !NOT_SET.contains(&name)
        && !NOT_SET_STARTING.iter().any(|p| name.starts_with(p))
}

fn variable(name: &str, at: &str) -> Result<(), String> {
    if variable_ok(name) {
        Ok(())
    } else {
        Err(format!(
            "{at}.{name}: a variable's name is letters, digits and '_', and is not one that changes how programs \
             are found or loaded (PATH, LD_..., DYLD_..., IFS, ENV, BASH_ENV) or one of OpenDuct's own"
        ))
    }
}

fn common(
    kind: &str,
    s: &Map<String, Json>,
    program: Option<String>,
    shells: &[&'static str],
    at: &str,
    template: Templates<'_>,
    expression: Expressions<'_>,
) -> Result<Common, String> {
    let named = if kind == "ssh" { "command" } else { "program" };
    let what = match (program, s.get("script")) {
        (Some(_), Some(_)) => return Err(format!("{at}: {named} or script, not both")),
        (Some(p), None) => {
            if s.contains_key("shell") {
                return Err(format!("{at}.shell: only with script"));
            }
            What::Program(p)
        }
        (None, Some(script)) => {
            let script = script
                .as_str()
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| format!("{at}.script: the script's text"))?;
            if script.len() > MAX_SCRIPT {
                return Err(format!("{at}.script: at most {} KiB", MAX_SCRIPT / 1024));
            }
            if script.contains("{{") {
                return Err(format!(
                    "{at}.script: values are not written into a script: give them in args (the script reads $1, $2 \
                     ...){} and leave {{{{ }}}} out of the script",
                    if kind == "command" { " or env" } else { "" }
                ));
            }
            let shell = text(s.get("shell")).unwrap_or("sh");
            let shell = shells
                .iter()
                .copied()
                .find(|known| *known == shell)
                .ok_or_else(|| format!("{at}.shell: {}, not {shell:?}", shells.join(" or ")))?;
            What::Script {
                shell,
                text: script.to_owned(),
            }
        }
        (None, None) => return Err(format!("{at}: {named} (what to run) or script")),
    };
    let args = match s.get("args") {
        None | Some(Json::Null) => Args::Each(Vec::new()),
        Some(Json::Array(items)) => {
            if items.len() > MAX_ARGS {
                return Err(format!("{at}.args: at most {MAX_ARGS}"));
            }
            Args::Each(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| template(v, &format!("{at}.args[{i}]")))
                    .collect::<Result<_, _>>()?,
            )
        }
        Some(of @ Json::String(_)) => Args::List(expression(of, &format!("{at}.args"))?),
        Some(_) => {
            return Err(format!(
                "{at}.args: a list, each item one argument - or an expression that gives the list"
            ));
        }
    };
    let timeout = match s.get("timeout") {
        None | Some(Json::Null) => TIME,
        Some(t) => t
            .as_str()
            .and_then(crate::model::duration)
            .filter(|d| *d >= Duration::from_secs(1) && *d <= MOST_TIME)
            .ok_or_else(|| {
                format!(
                    "{at}.timeout: as 30s or 5m, from 1s to {}m",
                    MOST_TIME.as_secs() / 60
                )
            })?,
    };
    let max_output = sized(s, "max_output", at, OUTPUT as u64, (1024, MOST_OUTPUT as u64))?;
    let fail_on_exit = match s.get("fail_on_exit") {
        None | Some(Json::Null) => true,
        Some(Json::Bool(b)) => *b,
        Some(_) => return Err(format!("{at}.fail_on_exit: true or false")),
    };
    Ok(Common {
        what,
        args,
        input: s
            .get("input")
            .filter(|v| !v.is_null())
            .map(|v| template(v, &format!("{at}.input")))
            .transpose()?,
        timeout,
        max_output: usize::try_from(max_output).unwrap_or(OUTPUT),
        fail_on_exit,
        sample: s.get("sample").filter(|v| !v.is_null()).cloned(),
        tool: false,
    })
}

fn only(kind: &str, s: &Map<String, Json>, own: &[&str], at: &str) -> Result<(), String> {
    match s
        .keys()
        .find(|k| !COMMON.contains(&k.as_str()) && !own.contains(&k.as_str()))
    {
        Some(k) => Err(format!(
            "{at}.{k}: not a setting of {kind} ({}, {})",
            own.join(", "),
            COMMON.join(", ")
        )),
        None => Ok(()),
    }
}

/// A program's name, as the admin's list has it; over SSH, the command as one plain word.
fn word(given: Option<&Json>, at: &str, what: &str) -> Result<Option<String>, String> {
    let Some(given) = given.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '+');
    match given.as_str() {
        Some(w) if !w.is_empty() && w.len() <= 256 && w.chars().all(fine) && !w.starts_with('-') => {
            Ok(Some(w.to_owned()))
        }
        _ => Err(format!(
            "{at}: {what} - one word of letters, digits and _ - . / + (its arguments go in args, each one item)"
        )),
    }
}

/// Reads a `command` step.
pub(crate) fn command(
    body: &Json,
    at: &str,
    template: Templates<'_>,
    expression: Expressions<'_>,
) -> Result<ShellStep, String> {
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: a set of settings"))?;
    only("command", s, COMMAND, at)?;
    let program = word(
        s.get("program"),
        &format!("{at}.program"),
        "the program, by the name the installation's admin gave it",
    )?;
    if program.as_deref().is_some_and(|p| p.contains('/')) {
        return Err(format!(
            "{at}.program: the name the installation's admin gave the program (--command name=/path), not a path"
        ));
    }
    let common = common("command", s, program, SHELLS, at, template, expression)?;
    let root = match s.get("root") {
        None | Some(Json::Null) => None,
        Some(Json::String(r)) if !r.trim().is_empty() => Some(r.trim().to_owned()),
        Some(_) => {
            return Err(format!(
                "{at}.root: one of the installation's folders, by its name"
            ));
        }
    };
    let folder = s
        .get("folder")
        .filter(|v| !v.is_null())
        .map(|v| template(v, &format!("{at}.folder")))
        .transpose()?;
    if folder.is_some() && root.is_none() {
        return Err(format!(
            "{at}.folder: a folder inside root - name the root (one of the installation's folders) too"
        ));
    }
    let mut env = Vec::new();
    match s.get("env") {
        None | Some(Json::Null) => {}
        Some(Json::Object(fields)) => {
            for (k, v) in fields {
                variable(k, &format!("{at}.env"))?;
                env.push((k.clone(), template(v, &format!("{at}.env.{k}"))?));
            }
        }
        Some(_) => return Err(format!("{at}.env: variables and their text")),
    }
    let mut secrets = Vec::new();
    match s.get("secrets") {
        None | Some(Json::Null) => {}
        Some(Json::Object(fields)) => {
            for (k, v) in fields {
                variable(k, &format!("{at}.secrets"))?;
                let (credential, field) = v
                    .as_str()
                    .and_then(|t| t.rsplit_once('.'))
                    .filter(|(c, f)| !c.trim().is_empty() && !f.trim().is_empty() && !c.contains("{{"))
                    .ok_or_else(|| {
                        format!(
                            "{at}.secrets.{k}: a credential's field, as billing-api.token (credential.field)"
                        )
                    })?;
                if env.iter().any(|(name, _)| name == k) {
                    return Err(format!("{at}.secrets.{k}: env sets this variable too"));
                }
                secrets.push((k.clone(), credential.trim().to_owned(), field.trim().to_owned()));
            }
        }
        Some(_) => return Err(format!("{at}.secrets: variables, each a credential's field")),
    }
    if env.len() + secrets.len() > MAX_VARIABLES {
        return Err(format!("{at}: at most {MAX_VARIABLES} variables"));
    }
    let memory = sized(s, "memory", at, MEMORY, (16 * 1024 * 1024, MOST_MEMORY))?;
    Ok(ShellStep::Command(Box::new(CommandStep {
        common,
        root,
        folder,
        env,
        secrets,
        memory,
    })))
}

/// Reads an `ssh` step.
pub(crate) fn ssh(
    body: &Json,
    at: &str,
    template: Templates<'_>,
    expression: Expressions<'_>,
) -> Result<ShellStep, String> {
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: a set of settings"))?;
    only("ssh", s, SSH, at)?;
    let credential = text(s.get("credential"))
        .filter(|c| !c.trim().is_empty())
        .ok_or_else(|| format!("{at}.credential: the server's ssh credential"))?
        .to_owned();
    let command = word(
        s.get("command"),
        &format!("{at}.command"),
        "the command to run on the server",
    )?;
    let common = common("ssh", s, command, &["sh", "bash"], at, template, expression)?;
    Ok(ShellStep::Ssh(Box::new(SshStep { common, credential })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_read_with_their_units() {
        assert_eq!(size("512KB"), Some(512 * 1024));
        assert_eq!(size("4 MB"), Some(4 * 1024 * 1024));
        assert_eq!(size("1gb"), Some(1024 * 1024 * 1024));
        assert_eq!(size("100"), Some(100));
        assert_eq!(size("4 parsecs"), None);
        assert_eq!(size("99999999999999999999GB"), None);
    }

    #[test]
    fn variables_that_change_how_programs_load_are_refused() {
        for bad in [
            "PATH",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
            "IFS",
            "BASH_ENV",
            "OPENDUCT_KEY",
            "1A",
            "A-B",
            "",
        ] {
            assert!(!variable_ok(bad), "{bad}");
        }
        for fine in ["REGION", "api_token", "_X1"] {
            assert!(variable_ok(fine), "{fine}");
        }
    }
}
