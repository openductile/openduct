// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow sheet`: a workflow file's handover sheet ([`openduct_flow::sheet`]) - one page in plain words
//! for whoever takes the workflow over - printed as Markdown, or written as Markdown or a PDF.
//!
//! It is made from the file alone, so it says nothing of runs or owners (the studio knows those). The file's kept
//! cases are tried first, as test runs that send nothing, so the sheet can say which passed and which branches no
//! case takes.

use std::path::{Path, PathBuf};

use openduct_flow::Workflow;
use openduct_flow::sheet::{self, CaseKnown, Known};

#[derive(Debug, clap::Args)]
pub(crate) struct SheetArgs {
    /// The workflow file (YAML or JSON).
    file: PathBuf,
    /// Where the sheet is written: a name ending in .pdf gives a PDF, any other Markdown. Printed when left out.
    #[arg(long)]
    out: Option<PathBuf>,
    /// Leave the kept cases untried: the sheet then lists them, and says nothing of which branches they take.
    #[arg(long)]
    no_cases: bool,
    /// A folder its lookup files are read from, for the cases.
    #[arg(long)]
    files_dir: Option<PathBuf>,
    /// A folder of apps of your own (`<dir>/<id>/app.yaml`), beside those OpenDuct comes with.
    #[arg(long, env = "OPENDUCT_APPS_DIR")]
    apps_dir: Option<PathBuf>,
    /// A folder of workflow files the workflow's `run_workflow` steps find the workflows they run in.
    #[arg(long)]
    workflows_dir: Option<PathBuf>,
}

/// The workflow a file holds, and the file as it was written.
fn load(file: &Path) -> Result<(Workflow, serde_json::Value), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let read = openduct_studio::workflow_files::read(&file.display().to_string(), &text)?;
    let workflow =
        Workflow::from_json(&read.definition, None).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok((workflow, read.definition))
}

/// The file's kept cases - its own and those of the folder beside it - as they go now; none when it has none.
async fn cases_tried(
    args: &SheetArgs,
    workflow: &Workflow,
    sample: Option<&serde_json::Value>,
) -> Vec<CaseKnown> {
    if workflow.runs.cases.is_empty() && !crate::workflow_cases::folder_of(&args.file).is_dir() {
        return Vec::new();
    }
    let Ok(cases) = crate::workflow_cases::of(&args.file, workflow, None) else {
        return Vec::new();
    };
    if openduct_flow::cases::check(&workflow.steps, &cases).is_err() {
        return Vec::new();
    }
    let beside = crate::workflow_cases::Beside {
        files_dir: args.files_dir.as_deref(),
        workflows_dir: args.workflows_dir.as_deref(),
    };
    openduct_flow::cases::run_all(workflow, &cases, &beside.effects(), sample)
        .await
        .iter()
        .map(|run| CaseKnown::of(run, None))
        .collect()
}

pub(crate) async fn command(args: SheetArgs) -> Result<(), String> {
    if let Some(dir) = &args.apps_dir {
        openduct_flow::app_files::add_dir(dir)?;
    }
    let (workflow, definition) = load(&args.file)?;
    let cases = if args.no_cases {
        Vec::new()
    } else {
        cases_tried(&args, &workflow, definition.get("sample")).await
    };
    let known = Known {
        cases,
        ..Known::default()
    };
    let Some(out) = &args.out else {
        print!("{}", sheet::markdown(&workflow, &definition, &known));
        return Ok(());
    };
    let pdf = out
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let bytes = if pdf {
        sheet::pdf(&workflow, &definition, &known)?
    } else {
        sheet::markdown(&workflow, &definition, &known).into_bytes()
    };
    std::fs::write(out, bytes).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    println!("the handover sheet of {} is in {}", workflow.name, out.display());
    Ok(())
}
