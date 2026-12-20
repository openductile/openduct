// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct schema workflow`: the JSON Schema of a workflow file, made by the program from what its own workflow
//! reader takes ([`openduct_flow::file_schema`]), for an editor to check a file and suggest its settings as it is
//! written.

use std::path::{Path, PathBuf};

use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub(crate) enum SchemaCommand {
    /// The JSON Schema of a workflow file (draft-07): every setting, trigger and kind of step this program reads,
    /// and every app's actions and their inputs. A YAML file names it on its first line, as
    /// `# yaml-language-server: $schema=workflow.schema.json`.
    Workflow {
        /// Write it to this file instead of printing it.
        #[arg(long)]
        out: Option<PathBuf>,
        /// A folder of apps of your own (`<dir>/<id>/app.yaml`), described beside those OpenDuct comes with.
        #[arg(long, env = "OPENDUCT_APPS_DIR")]
        apps_dir: Option<PathBuf>,
    },
}

pub(crate) fn command(command: SchemaCommand) -> Result<(), String> {
    match command {
        SchemaCommand::Workflow { out, apps_dir } => {
            if let Some(dir) = &apps_dir {
                openduct_flow::app_files::add_dir(dir)?;
            }
            let text = workflow_schema()?;
            match out {
                Some(path) => write(&path, &text),
                None => {
                    println!("{text}");
                    Ok(())
                }
            }
        }
    }
}

/// The schema, as JSON on one line: it describes every app's actions, and indented it would be twice the size.
pub(crate) fn workflow_schema() -> Result<String, String> {
    serde_json::to_string(&openduct_flow::file_schema::workflow())
        .map_err(|e| format!("cannot write the schema: {e}"))
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, format!("{text}\n")).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    eprintln!("wrote {}", path.display());
    Ok(())
}
