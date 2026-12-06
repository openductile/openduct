// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Why an install failed, in plain words: pip's and npm's own messages read for the few things that go wrong - a
//! version the index does not have, a package it does not know, a file that is not the one locked, an index that
//! cannot be reached, a package that must be compiled - and otherwise their last error line.

fn last_error(text: &str, marks: &[&str]) -> String {
    let line = text
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| marks.iter().any(|m| l.starts_with(m)) && l.len() > 12)
        .or_else(|| text.lines().rev().map(str::trim).find(|l| !l.is_empty()))
        .unwrap_or("it gave no reason");
    let mut line = line.to_owned();
    for m in marks {
        if let Some(rest) = line.strip_prefix(m) {
            line = rest.trim().to_owned();
        }
    }
    line.chars().take(400).collect()
}

/// Python could not make an environment.
pub(crate) fn venv(stderr: &str, stdout: &[u8]) -> String {
    let said = format!("{stderr}\n{}", String::from_utf8_lossy(stdout));
    if said.contains("ensurepip") || said.contains("No module named venv") {
        return "this machine's Python cannot make environments for packages: install python3-venv (Debian, Ubuntu) \
                and save the workflow again"
            .to_owned();
    }
    format!(
        "this machine's Python could not make an environment for the packages: {}",
        last_error(&said, &["Error:", "ERROR:"])
    )
}

/// pip failed.
pub(crate) fn pip(stderr: &str, index: &str) -> String {
    if stderr.contains("DO NOT MATCH THE HASHES") {
        let which: Vec<&str> = stderr
            .lines()
            .map(str::trim)
            .filter(|l| l.contains("==") && l.contains(" from "))
            .filter_map(|l| l.split_whitespace().next())
            .collect();
        return format!(
            "a package file is not the one installed before - its SHA-256 differs from the lock ({}): nothing was \
             installed. If the package was published again on purpose, remove its lock with `openduct packages \
             forget`",
            if which.is_empty() {
                "see the index".to_owned()
            } else {
                which.join(", ")
            }
        );
    }
    let unreachable = [
        "NewConnectionError",
        "Max retries exceeded",
        "ConnectTimeoutError",
        "ProxyError",
        "SSLError",
    ]
    .iter()
    .any(|m| stderr.contains(m));
    if let Some(line) = stderr
        .lines()
        .find(|l| l.contains("Could not find a version that satisfies the requirement"))
    {
        let asked = line
            .split("the requirement ")
            .nth(1)
            .and_then(|r| r.split_whitespace().next())
            .unwrap_or("a package");
        let has = line
            .split("(from versions: ")
            .nth(1)
            .map(|v| v.trim_end_matches(')').trim());
        if unreachable {
            return format!(
                "the package index could not be reached ({index}): check this machine's network or proxy"
            );
        }
        if stderr.contains("require a different python version") {
            return format!("{asked}: the package index has no file of it for this machine's Python version");
        }
        return match has {
            Some("none") | None => {
                format!("{asked}: the package index ({index}) has no package by that name")
            }
            Some(versions) => format!("{asked}: the package index has no such version (it has {versions})"),
        };
    }
    if unreachable {
        return format!(
            "the package index could not be reached ({index}): check this machine's network or proxy"
        );
    }
    if let Some(line) = stderr
        .lines()
        .find(|l| l.contains("Failed building wheel for") || l.contains("Failed to build"))
    {
        let which = line.rsplit(' ').next().unwrap_or("a package").trim();
        return format!(
            "{which} could not be built on this machine: it has parts that must be compiled, and this machine lacks \
             the compiler or libraries for them. Pick a version that comes ready-made for this machine, or have the \
             admin install the build tools"
        );
    }
    format!(
        "pip could not install the packages: {}",
        last_error(stderr, &["ERROR:", "error:"])
    )
}

/// npm failed.
pub(crate) fn npm(stderr: &str, registry: &str) -> String {
    let lines: Vec<String> = stderr
        .lines()
        .map(|l| {
            l.trim()
                .trim_start_matches("npm error")
                .trim_start_matches("npm ERR!")
                .trim()
                .to_owned()
        })
        .collect();
    let code = lines
        .iter()
        .find_map(|l| l.strip_prefix("code "))
        .map(str::trim)
        .unwrap_or("");
    let said = |mark: &str| lines.iter().find(|l| l.contains(mark)).cloned();
    match code {
        "ETARGET" => {
            let what = said("No matching version found for ")
                .and_then(|l| {
                    l.split("found for ")
                        .nth(1)
                        .map(|w| w.trim_end_matches('.').to_owned())
                })
                .unwrap_or_else(|| "a package".to_owned());
            format!("{what}: the registry has no such version")
        }
        "E404" => {
            let what = said("is not in this registry")
                .and_then(|l| l.split('\'').nth(1).map(str::to_owned))
                .unwrap_or_else(|| "a package".to_owned());
            format!("{what}: the registry ({registry}) has no package by that name")
        }
        "EINTEGRITY" => {
            "a package file is not the one installed before - its hash differs from the lock: nothing \
                         was installed. If the package was published again on purpose, remove its lock with \
                         `openduct packages forget`"
                .to_owned()
        }
        "ECONNREFUSED"
        | "ENOTFOUND"
        | "ETIMEDOUT"
        | "ECONNRESET"
        | "EAI_AGAIN"
        | "SELF_SIGNED_CERT_IN_CHAIN"
        | "UNABLE_TO_GET_ISSUER_CERT_LOCALLY" => {
            format!("the registry could not be reached ({registry}): check this machine's network or proxy")
        }
        _ if said("command failed").is_some() || said("gyp").is_some() => {
            let path = said("path ").unwrap_or_default();
            let which = path
                .rsplit("node_modules/")
                .next()
                .unwrap_or("a package")
                .to_owned();
            format!(
                "{which} could not be built on this machine: its install script failed (it may need a compiler or \
                 libraries this machine lacks)"
            )
        }
        _ => format!(
            "npm could not install the packages: {}",
            last_error(stderr, &["npm error", "npm ERR!"])
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pip_and_npm_failures_are_said_plainly() {
        let missing = "ERROR: Could not find a version that satisfies the requirement greet==9.9 (from versions: 1.0, 2.0)\nERROR: No matching distribution found for greet==9.9";
        assert_eq!(
            pip(missing, "x"),
            "greet==9.9: the package index has no such version (it has 1.0, 2.0)"
        );
        let unknown =
            "ERROR: Could not find a version that satisfies the requirement nope==1 (from versions: none)";
        assert!(pip(unknown, "https://i/simple/").contains("no package by that name"));
        let tampered = "ERROR: THESE PACKAGES DO NOT MATCH THE HASHES FROM THE REQUIREMENTS FILE.\n    shout==1.0 from http://x/shout.whl:\n        Expected sha256 aa";
        assert!(
            pip(tampered, "x").contains("shout==1.0"),
            "{}",
            pip(tampered, "x")
        );
        let built = "error: subprocess-exited-with-error\nERROR: Failed building wheel for fastthing\n";
        assert!(pip(built, "x").starts_with("fastthing could not be built"));
        let target =
            "npm error code ETARGET\nnpm error notarget No matching version found for greet-js@9.9.9.\n";
        assert_eq!(
            npm(target, "r"),
            "greet-js@9.9.9: the registry has no such version"
        );
        let gone = "npm error code E404\nnpm error 404 Not Found - GET http://r/nope - Not found\nnpm error 404  'nope@1.0.0' is not in this registry.";
        assert!(npm(gone, "r").starts_with("nope@1.0.0: the registry"));
        assert!(npm("npm ERR! code ECONNREFUSED\n", "http://r").contains("could not be reached"));
        assert!(venv("Error: ensurepip is not available", b"").contains("python3-venv"));
    }
}
