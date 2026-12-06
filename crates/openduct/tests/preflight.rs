// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow check` says what to look at before a workflow goes live, and `--strict` makes it a failure.

#![allow(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::process::Command;

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");

const OPEN: &str = "
name: Orders
trigger: webhook
steps:
  - name: tell
    http: { url: \"https://api.example.com/tell\", method: POST }
";

fn check(dir: &tempfile::TempDir, text: &str, strict: bool) -> (bool, String) {
    let file = dir.path().join("orders.yaml");
    std::fs::write(&file, text).unwrap();
    let mut command = Command::new(OPENDUCT);
    command.args(["workflow", "check"]).arg(&file);
    if strict {
        command.arg("--strict");
    }
    let out = command.output().unwrap();
    (
        out.status.success(),
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
    )
}

#[test]
fn a_ready_workflow_is_still_ready_and_told_what_to_look_at() {
    let dir = tempfile::tempdir().unwrap();
    let (ok, said) = check(&dir, OPEN, false);
    assert!(ok, "{said}");
    assert!(said.contains("1 steps, ready"), "{said}");
    assert!(said.contains("before it goes live, 2 to look at:"), "{said}");
    assert!(
        said.contains("[open-webhook]") && said.contains("[no-failure-plan]"),
        "{said}"
    );
}

#[test]
fn strict_fails_on_anything_to_look_at_and_passes_a_workflow_with_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (ok, said) = check(&dir, OPEN, true);
    assert!(!ok, "{said}");
    assert!(said.contains("2 to look at (--strict)"), "{said}");

    let sound = OPEN
        .replace(
            "trigger: webhook",
            "trigger: { webhook: { token: a-token-callers-send } }",
        )
        .replace("method: POST }", "method: POST }\n    retry: { attempts: 3 }");
    let (ok, said) = check(&dir, &sound, true);
    assert!(ok, "{said}");
    assert!(!said.contains("to look at"), "{said}");
}
