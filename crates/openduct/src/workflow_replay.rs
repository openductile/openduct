// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow replay`: a kept run - saved to a file from the studio's API - put through a workflow file
//! again, its outside steps answered from what the run recorded, and what this version would have done differently
//! said step by step. With `--keep-as`, the run is kept as a case beside the workflow's file instead, masked.
//!
//! Nothing is sent and no model is asked. The run must be one kept whole: an installation that keeps no record
//! values, and a workflow that keeps only its runs' steps or hides their values, have nothing to replay.

use std::path::{Path, PathBuf};

use openduct_flow::cases::replay;
use serde_json::Value;

#[derive(Debug, clap::Args)]
pub(crate) struct ReplayArgs {
    /// The workflow file (YAML or JSON): the version the run is put through.
    file: PathBuf,
    /// The kept run, as JSON: one run as `GET /api/workflows/<id>/runs` gives it - or that request's whole answer,
    /// with --id naming the run.
    #[arg(long, value_name = "FILE")]
    run: PathBuf,
    /// The run to take from a file of several, by its id.
    #[arg(long)]
    id: Option<String>,
    /// Keep the run as a case of this name, in the folder of cases beside the workflow's file, instead of replaying
    /// it: its input and its outside steps' results, masked as a request to a model is.
    #[arg(long, value_name = "NAME")]
    keep_as: Option<String>,
    /// Print the result as JSON.
    #[arg(long)]
    json: bool,
    /// A folder its lookup files are read from.
    #[arg(long)]
    files_dir: Option<PathBuf>,
    /// A folder of apps of your own, beside those OpenDuct comes with.
    #[arg(long, env = "OPENDUCT_APPS_DIR")]
    apps_dir: Option<PathBuf>,
    /// A folder of workflow files the workflow's `run_workflow` steps find the workflows they run in.
    #[arg(long)]
    workflows_dir: Option<PathBuf>,
}

/// The run a file holds: itself, or the one of several its id names.
fn run_of(file: &Path, id: Option<&str>) -> Result<Value, String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let json: Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: not JSON: {e}", file.display()))?;
    let several = json
        .get("runs")
        .and_then(Value::as_array)
        .or_else(|| json.as_array());
    let Some(runs) = several else {
        return Ok(json.get("run").filter(|r| r.is_object()).cloned().unwrap_or(json));
    };
    let named = |run: &&Value| id.is_none_or(|id| run.get("run").and_then(Value::as_str) == Some(id));
    let mut found = runs.iter().filter(named);
    match (found.next(), found.next(), id) {
        (Some(run), None, _) => Ok(run.clone()),
        (Some(_), Some(_), _) => Err(format!(
            "{} holds {} runs: name one with --id",
            file.display(),
            runs.len()
        )),
        (None, _, Some(id)) => Err(format!("{} holds no run {id}", file.display())),
        (None, _, None) => Err(format!("{} holds no run", file.display())),
    }
}

pub(crate) async fn command(args: ReplayArgs) -> Result<(), String> {
    if let Some(dir) = &args.apps_dir {
        openduct_flow::app_files::add_dir(dir)?;
    }
    let text = std::fs::read_to_string(&args.file)
        .map_err(|e| format!("cannot read {}: {e}", args.file.display()))?;
    let definition =
        openduct_studio::workflow_files::read(&args.file.display().to_string(), &text)?.definition;
    let workflow = openduct_flow::Workflow::from_json(&definition, None)
        .map_err(|e| format!("{}: {e}", args.file.display()))?;
    let kept = run_of(&args.run, args.id.as_deref())?;
    let beside = crate::workflow_cases::Beside {
        files_dir: args.files_dir.as_deref(),
        workflows_dir: args.workflows_dir.as_deref(),
    };
    if let Some(name) = &args.keep_as {
        let mut case = replay::case_of(&workflow, &kept, name)?;
        // The file's name is the case's.
        if let Some(fields) = case.as_object_mut() {
            fields.shift_remove("name");
        }
        let dir = crate::workflow_cases::folder_of(&args.file);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        let path = dir.join(format!("{name}.yaml"));
        if path.exists() {
            return Err(format!(
                "{} is there already: give the case another name",
                path.display()
            ));
        }
        std::fs::write(&path, openduct_studio::workflow_files::to_yaml(&case))
            .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        println!("Kept as the case {name}: {}", path.display());
        println!(
            "It holds the run's input and its outside steps' results, masked as a request to a model is. Read it before \
             you share it: masking finds what has the shape of personal data or a secret, not everything that is one."
        );
        println!(
            "Run it with: openduct workflow test {} --cases",
            args.file.display()
        );
        return Ok(());
    }
    let replayed = replay::replay(&workflow, &kept, &beside.effects()).await?;
    if args.json {
        println!("{}", replayed.to_json());
    } else {
        print!("{}", replayed.table());
        println!("{}", replay::STORED);
    }
    if replayed.same() {
        Ok(())
    } else {
        Err(format!(
            "{} does not do the same with this run's record",
            args.file.display()
        ))
    }
}
