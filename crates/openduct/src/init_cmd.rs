// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct init`: a folder to write workflows in as files - an example workflow, the JSON Schema of a workflow file
//! for the editor, and `AGENTS.md`, which tells an AI coding assistant (or a person) how a file is written, where
//! the schema and the reference come from, and how a file is checked, tried and pushed. Nothing there is
//! overwritten.

use std::path::{Path, PathBuf};

use clap::Args;

#[derive(Debug, Args)]
pub(crate) struct InitArgs {
    /// The folder: made when it is not there (by default this one).
    #[arg(default_value = ".")]
    pub folder: PathBuf,
}

/// The schema's file, beside `workflows/`: a push sends every file of that folder, so the schema stays out of it.
pub(crate) const SCHEMA_FILE: &str = "workflow.schema.json";
/// The example workflow's file.
pub(crate) const EXAMPLE_FILE: &str = "workflows/large-orders.yaml";

/// The example: it checks without a warning, its sample runs, and both its cases pass (tests/coding_assistant.rs).
pub(crate) const EXAMPLE: &str = r#"# yaml-language-server: $schema=../workflow.schema.json
format: 2
name: Large orders
description: >-
  An order that comes to more than 100 is written up as a note, ready for a later step to send. An order of 100 or
  less ends the run there.
trigger: manual
# What `openduct workflow test` runs on: a record as the trigger gives it.
sample: { id: 1001, total: 250, customer: Ann }
steps:
  - name: large
    where: "{{ value.total > 100 }}"
  - name: note
    set:
      text: '{{ "Order " & value.id & " from " & value.customer & " comes to " & value.total }}'
      total: "{{ value.total }}"
# Kept cases: `openduct workflow test <file> --cases` runs each and compares what it gives with what it expects.
cases:
  - name: a-large-order
    expect:
      steps:
        note: { text: "Order 1001 from Ann comes to 250" }
  - name: a-small-order
    input: { id: 1002, total: 40, customer: Bo }
    expect: { ends: skipped }
"#;

/// How workflows are written here, for an AI coding assistant: every command in it is run by
/// tests/coding_assistant.rs.
pub(crate) const AGENTS: &str = r#"# OpenDuct workflows

This folder holds OpenDuct workflows as files: one workflow a file, in YAML, in `workflows/`. `workflow.schema.json` is
the JSON Schema of a workflow file; an editor reads it from the first line of each file
(`# yaml-language-server: $schema=../workflow.schema.json`).

## A workflow file

- `format: 2` at the top, then `name`, a `trigger` and `steps`. A step has a `name` (letters, digits and `_`) and
  exactly one kind - `set`, `where`, `if`, `for_each`, `http`, an app's id - holding its settings.
- Formulas are written only between `{{` and `}}`. A text field is text with formulas in it:
  `"Order {{ value.id }} is late"`. A value that is not text - a condition (`where`, an `if`'s `when`), a `set` step's
  values, a loop's `items` - is one formula in braces and nothing else: `where: "{{ value.total > 100 }}"`,
  `label: '{{ "Order " & value.id }}'`. Never write a formula without braces, and never start one with `=`.
- A formula reads `value` (the record the run started with), `steps.<name>` (what an earlier step gave), and `item`
  and `index` in a loop.
- `sample` is the record a test run starts from. `cases` are kept inputs, each with what it should give.
- A credential is named, never written into a file: `credential: <its name in the studio>`.

## What a file may say

- `openduct reference`: the file's settings, formulas, the triggers and the kinds of step.
- `openduct reference steps`, or one kind as `openduct reference for_each`: its settings and a real example.
- `openduct reference apps`, then `openduct app show <app>`: an app's actions, their inputs, its credentials and its
  triggers. Add `--json` to any of these for JSON.
- `openduct schema workflow --out workflow.schema.json` writes the schema again, after OpenDuct is upgraded.

## The loop

1. Write or change a file in `workflows/`.
2. `openduct workflow check workflows/large-orders.yaml`: fix every error, and look at every warning.
3. `openduct workflow test workflows/large-orders.yaml`: runs it on its `sample`, sending nothing. Then
   `openduct workflow test workflows/large-orders.yaml --cases`: every kept case must pass.
4. Push the folder to the studio as drafts, switched off:
   `openduct workflow push workflows --draft --studio <the studio's address>`, with an API token in `OPENDUCT_TOKEN`.
   A workflow that is live is refused, and nothing is turned on: a person looks at the draft and turns it on in the
   studio.

Push only with `--draft`. Do not use `--activate` or `--prune` unless the person asks.
"#;

pub(crate) fn command(args: &InitArgs) -> Result<(), String> {
    let made = init(&args.folder)?;
    for path in &made {
        println!("wrote {}", path.display());
    }
    println!(
        "next: openduct workflow check {}",
        args.folder.join(EXAMPLE_FILE).display()
    );
    Ok(())
}

/// The starter files written in `folder`: refused, with nothing written, when any is there already.
pub(crate) fn init(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let schema = format!("{}\n", crate::schema_cmd::workflow_schema()?);
    let files = [
        (folder.join("AGENTS.md"), AGENTS.to_owned()),
        (folder.join(SCHEMA_FILE), schema),
        (folder.join(EXAMPLE_FILE), EXAMPLE.to_owned()),
    ];
    let there: Vec<String> = files
        .iter()
        .filter(|(p, _)| p.exists())
        .map(|(p, _)| p.display().to_string())
        .collect();
    if !there.is_empty() {
        return Err(format!(
            "{} there already: nothing was written (init writes only new files)",
            there.join(", ")
        ));
    }
    let workflows = folder.join("workflows");
    std::fs::create_dir_all(&workflows).map_err(|e| format!("cannot make {}: {e}", workflows.display()))?;
    let mut made = Vec::new();
    for (path, text) in files {
        std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        made.push(path);
    }
    Ok(made)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_example_and_the_agents_file_hold_no_formula_outside_braces() {
        let example = openduct_flow::Workflow::parse(EXAMPLE).unwrap();
        assert_eq!(example.name, "Large orders");
        let schema = openduct_flow::file_schema::workflow();
        let file = openduct_flow::yaml_to_json(EXAMPLE).unwrap();
        openduct_flow::file_schema::check(&schema, &file).unwrap();
        assert!(!AGENTS.contains("<!--") && AGENTS.contains("{{"));
    }

    #[test]
    fn nothing_is_overwritten() {
        let dir = std::env::temp_dir().join(format!("openduct-init-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let made = init(&dir).unwrap();
        assert_eq!(made.len(), 3);
        std::fs::write(dir.join("AGENTS.md"), "mine").unwrap();
        let said = init(&dir).unwrap_err();
        assert!(
            said.contains("AGENTS.md") && said.contains("nothing was written"),
            "{said}"
        );
        assert_eq!(std::fs::read_to_string(dir.join("AGENTS.md")).unwrap(), "mine");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
