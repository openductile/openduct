// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow test --cases` and `openduct workflow compare`: a workflow file run on its kept cases - those
//! it carries in itself (`cases:`) and those of the folder beside it (`<workflow>.cases/<name>.yaml`) - each a test
//! run that sends nothing and asks no model, with a plain table of what passed and what differed; and two versions
//! of a workflow run on the same cases, case by case, with one verdict.

use std::path::{Path, PathBuf};

use openduct_flow::cases::{self, Case, CaseRun};
use openduct_flow::{DryRun, Workflow};

/// The endings a case file has.
const ENDINGS: &[&str] = &["yaml", "yml", "json"];

/// What a test run of a file reads beside it: lookup files, other workflows.
pub(crate) struct Beside<'a> {
    pub files_dir: Option<&'a Path>,
    pub workflows_dir: Option<&'a Path>,
}

impl Beside<'_> {
    /// A test run's effects: nothing is sent.
    pub(crate) fn effects(&self) -> DryRun {
        DryRun {
            scripts: Some(openduct_studio::script_runner()),
            files: self.files_dir.map(openduct_studio::local_files),
            workflows: self.workflows_dir.map(crate::workflow_folder::of),
            ..DryRun::default()
        }
    }
}

/// The folder a workflow file's cases are kept in: `month-end.yaml` has `month-end.cases/`.
pub(crate) fn folder_of(file: &Path) -> PathBuf {
    file.with_extension("cases")
}

/// The cases of the files in `dir`, in file-name order, each named by its file.
fn in_folder(dir: &Path) -> Result<Vec<Case>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read the cases in {}: {e}", dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
        })
        .collect();
    files.sort();
    files
        .iter()
        .map(|path| {
            let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or_default();
            let text =
                std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            Case::parse(name, &text).map_err(|e| format!("{}: {e}", path.display()))
        })
        .collect()
}

/// The cases a workflow file is run on: its own, then those of `given` (the folder `--cases` names) or, with none
/// named, of the folder beside the file when there is one.
pub(crate) fn of(file: &Path, workflow: &Workflow, given: Option<&Path>) -> Result<Vec<Case>, String> {
    let mut all = workflow.runs.cases.clone();
    let beside = folder_of(file);
    let dir = match given.filter(|g| !g.as_os_str().is_empty()) {
        Some(dir) => Some(dir.to_path_buf()),
        None => beside.is_dir().then_some(beside.clone()),
    };
    if let Some(dir) = &dir {
        for case in in_folder(dir)? {
            if all.iter().any(|c| c.name == case.name) {
                return Err(format!(
                    "two cases are called {}: one in {} and one in the workflow",
                    case.name,
                    dir.display()
                ));
            }
            all.push(case);
        }
    }
    if all.is_empty() {
        return Err(format!(
            "{} has no cases: write one in {} (input, and what is expected), or in the workflow under cases:",
            file.display(),
            beside.join("<name>.yaml").display()
        ));
    }
    Ok(all)
}

/// The workflow's own sample, for a case with no input.
fn sample_of(file: &Path) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(file).ok()?;
    openduct_flow::yaml_to_json(&text).ok()?.get("sample").cloned()
}

async fn run(file: &Path, workflow: &Workflow, cases: &[Case], beside: &Beside<'_>) -> Vec<CaseRun> {
    cases::run_all(workflow, cases, &beside.effects(), sample_of(file).as_ref()).await
}

/// `openduct workflow test <file> --cases`: every case run, the table printed; an error when any failed.
pub(crate) async fn test(
    file: &Path,
    workflow: &Workflow,
    given: Option<&Path>,
    beside: &Beside<'_>,
) -> Result<(), String> {
    let cases = of(file, workflow, given)?;
    cases::check(&workflow.steps, &cases).map_err(|e| format!("{}: {e}", file.display()))?;
    let runs = run(file, workflow, &cases, beside).await;
    print!("{}", cases::table(&runs));
    for run in &runs {
        if let Some(goal) = &run.goal {
            println!("  {}: {}", run.name, goal.says);
        }
    }
    println!("{}", cases::PROVES);
    let failed = runs.iter().filter(|r| !r.passed).count();
    if failed > 0 {
        return Err(format!(
            "{}: {failed} case{} failed",
            file.display(),
            if failed == 1 { "" } else { "s" }
        ));
    }
    Ok(())
}

/// `openduct workflow compare <old> <new> --cases`: both versions run on the same cases - the new file's, or the
/// folder named - the comparison printed; an error when the new version is worse.
pub(crate) async fn compare(
    old: (&Path, &Workflow),
    new: (&Path, &Workflow),
    given: Option<&Path>,
    beside: &Beside<'_>,
) -> Result<(), String> {
    // The new version's cases, or - when it has none of its own yet - the old one's.
    let cases = of(new.0, new.1, given).or_else(|e| of(old.0, old.1, given).map_err(|_| e))?;
    let was = run(old.0, old.1, &cases, beside).await;
    let is = run(new.0, new.1, &cases, beside).await;
    let goals = old.1.runs.goal.as_ref().zip(new.1.runs.goal.as_ref());
    let compared = cases::compare::compare(&was, &is, goals);
    println!("old: {}", old.0.display());
    print!("{}", indented(&cases::table(&was)));
    println!("new: {}", new.0.display());
    print!("{}", indented(&cases::table(&is)));
    print!("{}", compared.table());
    println!("{}", cases::PROVES);
    if compared.verdict() == cases::compare::Verdict::Worse {
        return Err(format!(
            "{} is worse than {} on these cases",
            new.0.display(),
            old.0.display()
        ));
    }
    Ok(())
}

fn indented(table: &str) -> String {
    table.lines().map(|line| format!("  {line}\n")).collect()
}
