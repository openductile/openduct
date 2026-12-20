// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct workflow`: a workflow file checked, or tried out on sample events without sending anything - the way to
//! get a workflow right before it goes into the studio.

use std::path::{Path, PathBuf};

use clap::Subcommand;
use openduct_expr::Value;
use openduct_flow::{DryRun, Event, Workflow};
use serde_json::json;

#[derive(Debug, Subcommand)]
pub(crate) enum WorkflowCommand {
    /// Check a workflow file: its trigger, every step, every expression - without running it - and say what to
    /// look at before it goes live (nothing set for a failing step, an open webhook, a key written into a step).
    Check {
        /// The workflow file (YAML or JSON).
        file: PathBuf,
        /// Fail when there is something to look at (for a pipeline that lets no such workflow through).
        #[arg(long)]
        strict: bool,
        /// A folder of apps of your own (`<dir>/<id>/app.yaml`), beside - or in place of - those OpenDuct comes with.
        #[arg(long, env = "OPENDUCT_APPS_DIR")]
        apps_dir: Option<PathBuf>,
        /// A folder of workflow files: this file's `run_workflow` calls are checked against the contracts of the
        /// workflows they run there, and the folder's calls to this file against its own. Fails when one would break.
        #[arg(long)]
        workflows_dir: Option<PathBuf>,
    },
    /// Rewrite workflow files (and apps' definitions) made before formulas, so that what is between `{{` and `}}` is a
    /// formula (`format: 2`): shows what would change, or with --write changes the files. A file with anything it is
    /// not sure of is left as it was, and it says why.
    ToFormulas {
        /// The workflow files, or apps' app.yaml files.
        files: Vec<PathBuf>,
        /// Write the files; without it, only say what would change.
        #[arg(long)]
        write: bool,
        /// Rewrite fields given one a line on standard input, each as JSON text; answers one a line, the field as
        /// JSON text or null with the reason. For tools that rewrite fields kept somewhere else than a file.
        #[arg(long)]
        fields: bool,
    },
    // developer CI/CD: pull, diff, push, rollback and promote against a running studio.
    #[command(flatten)]
    Remote(crate::workflow_remote::RemoteCommand),
    /// Run a workflow file on sample events, sending nothing: prints each run, step by step.
    Test {
        /// The workflow file (YAML or JSON).
        file: PathBuf,
        /// The events: one JSON value per line. Without it, the workflow's own `sample`.
        #[arg(long)]
        input: Option<PathBuf>,
        /// Of a workflow's several triggers, the one whose runs to try (its name): on its own `sample`, or the
        /// workflow's. Without it, each trigger with a sample of its own is tried on it - or, when none has one, the
        /// first on the workflow's.
        #[arg(long)]
        trigger: Option<String>,
        /// A folder its lookup files are read from (`/rates.csv` is `<dir>/rates.csv`).
        #[arg(long)]
        files_dir: Option<PathBuf>,
        /// A folder of apps of your own (`<dir>/<id>/app.yaml`), beside - or in place of - those OpenDuct comes with:
        /// a test run answers their actions from their recorded exchanges (`<id>/tests`).
        #[arg(long, env = "OPENDUCT_APPS_DIR")]
        apps_dir: Option<PathBuf>,
        /// A folder of workflow files its `run_workflow` steps find the workflows they run in: by a workflow's
        /// name, or its file's name without the ending. They run as test runs too.
        #[arg(long)]
        workflows_dir: Option<PathBuf>,
        /// Run its kept cases instead of a sample: those in the workflow (`cases:`) and those of a folder of case
        /// files - the one given, or `<file>.cases` beside the workflow. Prints which passed and what differed.
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "DIR")]
        cases: Option<String>,
    },
    /// Run two versions of a workflow on the same kept cases, sending nothing, and say for each case whether the new
    /// version is better, the same or worse - by what the case expects, then by the workflow's goal. Fails when the
    /// new version is worse.
    Compare {
        /// The version that runs now (YAML or JSON).
        old: PathBuf,
        /// The version to compare with it.
        new: PathBuf,
        /// A folder of case files; without it, the cases of the new file (in it, and in `<file>.cases` beside it).
        #[arg(long, num_args = 0..=1, default_missing_value = "", value_name = "DIR")]
        cases: Option<String>,
        /// A folder its lookup files are read from.
        #[arg(long)]
        files_dir: Option<PathBuf>,
        /// A folder of apps of your own, beside those OpenDuct comes with.
        #[arg(long, env = "OPENDUCT_APPS_DIR")]
        apps_dir: Option<PathBuf>,
        /// A folder of workflow files the workflow's `run_workflow` steps find the workflows they run in.
        #[arg(long)]
        workflows_dir: Option<PathBuf>,
    },
    /// Put a kept run through a workflow file again - its outside steps answered from what the run recorded, nothing
    /// sent - and say what this version would have done differently, step by step. Fails when it differs. With
    /// --keep-as, keep the run as a case instead.
    Replay(crate::workflow_replay::ReplayArgs),
    /// Print a workflow file's handover sheet: one page in plain words - what it is for, what starts it, what it
    /// reads and sends, the cases it handles differently, what happens when something fails, how it is tested and
    /// what it relies on. Made from the file by rules alone; with --out, written as Markdown or a PDF.
    Sheet(crate::workflow_sheet::SheetArgs),
    /// Show what a running studio keeps of the shape of a workflow's answers - the fields the workflow reads from
    /// each step's answer, and their kinds - or, with --accept, take a step's new answer as it is.
    Shape(crate::workflow_shape::ShapeArgs),
    /// Run a workflow's kept cases once for each of several models, its AI steps asking that model, and set the
    /// results side by side: cases passed, the goal's measure, tokens in and out, time. Without --ask nothing is
    /// sent: each AI step gives the answer its case holds for it.
    CompareModels(crate::workflow_models::ModelsArgs),
}

/// How many next times `check` shows for a schedule.
const NEXT_SHOWN: usize = 5;

/// For a schedule: what it is in plain words, and its next times - on its own clock, and in UTC. With a spread (give
/// or take), the times planned for this workflow, each with the time it is due. Of several triggers, each schedule's,
/// by its name.
fn schedule_lines(workflow: &Workflow, now: i64) -> Vec<String> {
    let mut lines = Vec::new();
    for named in &workflow.triggers {
        let Some(says) = openduct_flow::calendar::says(&named.trigger) else {
            continue;
        };
        lines.push(match &named.name {
            Some(name) => format!("{name} runs {says}; next:"),
            None => format!("runs {says}; next:"),
        });
        let trigger = &named.trigger;
        let spread = !openduct_flow::calendar::spread(trigger).is_zero();
        for next in openduct_flow::calendar::planned_runs(trigger, &workflow.id, now, NEXT_SHOWN) {
            let local = openduct_flow::calendar::local(trigger, next.at);
            let utc = openduct_flow::runner::iso(next.at);
            let shown = if local == utc {
                format!("  {utc}")
            } else {
                format!("  {local}  ({utc})")
            };
            lines.push(if spread {
                format!(
                    "{shown}  due {}",
                    openduct_flow::calendar::local(trigger, next.due)
                )
            } else {
                shown
            });
        }
    }
    lines
}

/// What a test runs: for each trigger tried (its name, of several), the events - one JSON value a line - and where
/// they come from. `--input` for the trigger asked (or the first); without it, the samples (see `Test`).
fn samples_of(
    file: &Path,
    workflow: &Workflow,
    input: Option<&Path>,
    trigger: Option<&str>,
) -> Result<Vec<(Option<String>, String, String)>, String> {
    if let Some(input) = input {
        let text =
            std::fs::read_to_string(input).map_err(|e| format!("cannot read {}: {e}", input.display()))?;
        return Ok(vec![(
            trigger.map(str::to_owned),
            text,
            input.display().to_string(),
        )]);
    }
    let raw = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let json = openduct_flow::yaml_to_json(&raw).map_err(|e| format!("{}: {e}", file.display()))?;
    let of = |name: &str| format!("{}'s sample of its trigger {name}", file.display());
    // Several triggers and none asked for: each that has a sample of its own, on it.
    let own: Vec<(Option<String>, String, String)> = workflow
        .triggers
        .iter()
        .filter_map(|t| t.name.as_deref())
        .filter(|_| trigger.is_none())
        .filter_map(|name| {
            let entry = json
                .get("triggers")?
                .as_array()?
                .iter()
                .find(|t| t["name"] == name)?;
            Some((Some(name.to_owned()), entry.get("sample")?.to_string(), of(name)))
        })
        .collect();
    if !own.is_empty() {
        return Ok(own);
    }
    let sample = openduct_flow::sample_of(&json, trigger).ok_or_else(|| {
        format!(
            "{}: no sample in it: give the events with --input",
            file.display()
        )
    })?;
    let from = match trigger {
        Some(name) => of(name),
        None => format!("{}'s sample", file.display()),
    };
    Ok(vec![(trigger.map(str::to_owned), sample.to_string(), from)])
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0))
}

fn load(file: &Path) -> Result<Workflow, String> {
    load_with_definition(file).map(|(workflow, _)| workflow)
}

/// The workflow of a file, with the file as it was read (its steps are looked through for keys written into them).
fn load_with_definition(file: &Path) -> Result<(Workflow, serde_json::Value), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    // developer CI/CD: a file's `on: true` (whether a push turns it on) is the file's, not the workflow's.
    let read = openduct_studio::workflow_files::read(&file.display().to_string(), &text)?;
    let workflow =
        Workflow::from_json(&read.definition, None).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok((workflow, read.definition))
}

pub(crate) async fn command(command: WorkflowCommand) -> Result<(), String> {
    match command {
        WorkflowCommand::ToFormulas { fields: true, .. } => {
            use std::io::BufRead;
            for line in std::io::stdin().lock().lines() {
                let line = line.map_err(|e| e.to_string())?;
                let answer = match serde_json::from_str::<String>(&line) {
                    Ok(field) => match openduct_expr::formula::from_cel::field(&field) {
                        Ok(Some(converted)) => {
                            json!({ "field": converted.field, "notes": converted.notes })
                        }
                        Ok(None) => json!({ "field": field }),
                        Err(why) => json!({ "field": null, "why": why }),
                    },
                    Err(e) => json!({ "field": null, "why": format!("not JSON text: {e}") }),
                };
                println!("{answer}");
            }
            Ok(())
        }
        WorkflowCommand::ToFormulas { files, write, .. } => {
            let (mut converted, mut left) = (0, 0);
            for file in &files {
                let text = std::fs::read_to_string(file)
                    .map_err(|e| format!("cannot read {}: {e}", file.display()))?;
                let report = openduct_flow::to_formulas::convert(&text);
                for (line, why) in &report.left {
                    println!(
                        "{}:{line}: cannot be converted, so the file is left as it was: {why}",
                        file.display()
                    );
                }
                for (line, note) in &report.notes {
                    println!("{}:{line}: look at: {note}", file.display());
                }
                converted += report.converted;
                left += report.left.len();
                if write && report.converted > 0 {
                    // Only a file that still reads as a workflow is written.
                    // An app's definition is read as one; a workflow kept for CI/CD says `on:` at its top - whether it
                    // runs - which is the studio's to read.
                    let reads = if report.text.lines().any(|line| line.starts_with("app:")) {
                        openduct_flow::app_files::AppDef::parse(&report.text, &file.to_string_lossy())
                            .map(|_| ())
                    } else {
                        let definition: String = report
                            .text
                            .split_inclusive('\n')
                            .filter(|line| !line.starts_with("on:"))
                            .collect();
                        Workflow::parse(&definition).map(|_| ())
                    };
                    match reads {
                        Ok(()) => std::fs::write(file, &report.text)
                            .map_err(|e| format!("cannot write {}: {e}", file.display()))?,
                        Err(e) => {
                            println!(
                                "{}: not written: with formulas it no longer reads ({e})",
                                file.display()
                            );
                            left += report.converted;
                            converted -= report.converted;
                        }
                    }
                }
            }
            println!(
                "{converted} field(s) {} formulas in {} file(s); {left} left as they were",
                if write { "now" } else { "would be" },
                files.len()
            );
            Ok(())
        }
        WorkflowCommand::Check {
            file,
            strict,
            apps_dir,
            workflows_dir,
        } => {
            if let Some(dir) = &apps_dir {
                openduct_flow::app_files::add_dir(dir)?;
            }
            let (w, definition) = load_with_definition(&file)?;
            // Every step, those in branches and loops too: as the warnings below count them.
            let steps = openduct_flow::preflight::step_count(&w);
            println!(
                "workflow {} ({}): {steps} step{}, ready",
                w.name,
                w.id,
                if steps == 1 { "" } else { "s" }
            );
            // Several triggers: each, by its name and kind.
            if w.several() {
                let each: Vec<String> = w
                    .triggers
                    .iter()
                    .map(|t| format!("{} ({})", t.name.as_deref().unwrap_or_default(), t.trigger.kind()))
                    .collect();
                println!("started by any of {} triggers: {}", each.len(), each.join(", "));
            }
            // cron-schedules: a schedule says when it runs next.
            for line in schedule_lines(&w, now_ms()) {
                println!("{line}");
            }
            // MCP: what AI assistants are offered.
            if let Some(tool) = &w.tool {
                println!(
                    "offered as the tool {}, taking {} argument(s)",
                    tool.name,
                    tool.inputs.len()
                );
            }
            // contract: what it takes and answers; and with a folder, the calls between it and the folder's.
            if let Some(contract) = &w.contract {
                println!("{}", crate::workflow_contract::said(contract));
            }
            if let Some(dir) = &workflows_dir {
                let (problems, notes) = crate::workflow_contract::callers_of(&file, &w, &definition, dir)?;
                for note in &notes {
                    println!("{note}");
                }
                if !problems.is_empty() {
                    println!("{} call(s) would break:", problems.len());
                    for problem in &problems {
                        println!("  - {problem}");
                    }
                    return Err(format!(
                        "{}: {} call(s) do not fit a contract",
                        file.display(),
                        problems.len()
                    ));
                }
            }
            // What it is for, and the number each run is held to.
            if let Some(goal) = &w.runs.goal {
                println!("goal: {}", goal.describe());
                if let Some(to) = &goal.on_missed {
                    println!("  a run that misses it is also sent to the workflow {to}");
                }
            }
            // Values kept between runs (an agent's memory, a data table): an installation that keeps nothing of its
            // runs refuses the workflow when it is pushed, which this check, made without one, cannot see.
            if let Some(what) = openduct_flow::keep_values::needs::what_keeps(&w) {
                println!(
                    "keeps values between runs - {what}: the installation it is pushed to must keep run data and \
                     tables (Settings, or PUT /api/installation/keeping); one that keeps nothing refuses it"
                );
            }
            if !w.runs.cases.is_empty() || crate::workflow_cases::folder_of(&file).is_dir() {
                let cases = crate::workflow_cases::of(&file, &w, None)?;
                openduct_flow::cases::check(&w.steps, &cases)
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                println!(
                    "{} kept case(s): run them with openduct workflow test --cases",
                    cases.len()
                );
            }
            // Before it goes live: what works in a test and hurts afterwards.
            let look = openduct_flow::preflight::warnings(&w, &definition);
            if !look.is_empty() {
                println!("before it goes live, {} to look at:", look.len());
                for warning in &look {
                    println!("  - [{}] {}", warning.code, warning.text);
                }
                if strict {
                    return Err(format!(
                        "{}: {} to look at (--strict)",
                        file.display(),
                        look.len()
                    ));
                }
            }
            Ok(())
        }
        WorkflowCommand::Test {
            file,
            input,
            trigger,
            files_dir,
            apps_dir,
            workflows_dir,
            cases,
        } => {
            if let Some(dir) = &apps_dir {
                openduct_flow::app_files::add_dir(dir)?;
            }
            let workflow = load(&file)?;
            if let Some(given) = &cases {
                let beside = crate::workflow_cases::Beside {
                    files_dir: files_dir.as_deref(),
                    workflows_dir: workflows_dir.as_deref(),
                };
                return crate::workflow_cases::test(&file, &workflow, Some(Path::new(given)), &beside).await;
            }
            let tried = samples_of(&file, &workflow, input.as_deref(), trigger.as_deref())?;
            for (name, text, from) in tried {
                // What a run of the trigger tried is told started it: a test, and of several, which trigger.
                let details = openduct_flow::test_details(&workflow.triggers, name.as_deref())
                    .map_err(|e| format!("{}: {e}", file.display()))?;
                for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
                    let value = Value::parse_json(line).map_err(|e| format!("{from} line {}: {e}", n + 1))?;
                    // contract: an event it does not take is refused before anything runs, as every way in does.
                    let given: serde_json::Value = serde_json::from_str(line).unwrap_or_default();
                    if let Some(mut shown) =
                        crate::workflow_contract::refused(&workflow, name.as_deref(), &given)
                    {
                        if let Some(fields) = shown.as_object_mut() {
                            fields.insert("line".to_owned(), json!(n + 1));
                        }
                        println!("{shown}");
                        continue;
                    }
                    let event = Event {
                        value,
                        details: Value::from_json(&details),
                    };
                    let test = DryRun {
                        scripts: Some(openduct_studio::script_runner()),
                        files: files_dir.as_deref().map(openduct_studio::local_files),
                        workflows: workflows_dir.as_deref().map(crate::workflow_folder::of),
                        ..DryRun::default()
                    };
                    let record = openduct_flow::run(&workflow, &event, &test).await;
                    let mut shown = record.to_json();
                    if let Some(fields) = shown.as_object_mut() {
                        fields.insert("line".to_owned(), json!(n + 1));
                        if let Some(name) = details.get("name") {
                            fields.insert("trigger".to_owned(), name.clone());
                        }
                    }
                    println!("{shown}");
                }
            }
            Ok(())
        }
        WorkflowCommand::Compare {
            old,
            new,
            cases,
            files_dir,
            apps_dir,
            workflows_dir,
        } => {
            if let Some(dir) = &apps_dir {
                openduct_flow::app_files::add_dir(dir)?;
            }
            let (was, is) = (load(&old)?, load(&new)?);
            let beside = crate::workflow_cases::Beside {
                files_dir: files_dir.as_deref(),
                workflows_dir: workflows_dir.as_deref(),
            };
            crate::workflow_cases::compare(
                (&old, &was),
                (&new, &is),
                cases.as_deref().map(Path::new),
                &beside,
            )
            .await
        }
        WorkflowCommand::CompareModels(args) => crate::workflow_models::command(args).await,
        WorkflowCommand::Replay(args) => crate::workflow_replay::command(args).await,
        WorkflowCommand::Sheet(args) => crate::workflow_sheet::command(args).await,
        WorkflowCommand::Shape(args) => crate::workflow_shape::command(args).await,
        WorkflowCommand::Remote(remote) => crate::workflow_remote::command(remote).await, // developer CI/CD
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_schedule_says_when_it_runs_next() {
        let w = Workflow::parse(
            "name: Report\ntrigger:\n  schedule:\n    every: week\n    on: monday\n    at: '08:00'\n    \
             timezone: Europe/Berlin\n",
        )
        .unwrap();
        // Friday 27 November 2026, 10:00 UTC.
        let lines = schedule_lines(&w, 1_795_773_600_000);
        assert_eq!(
            lines[0],
            "runs every week on Monday at 08:00 (Europe/Berlin); next:"
        );
        assert_eq!(lines[1], "  2026-11-30T08:00:00+01:00  (2026-11-30T07:00:00Z)");
        assert_eq!(lines.len(), 1 + NEXT_SHOWN);
        let every = Workflow::parse("name: Tick\ntrigger: { schedule: { every: 1h } }\n").unwrap();
        assert_eq!(
            schedule_lines(&every, 1_795_773_600_000)[..2],
            [
                "runs every 1h, counted from midnight UTC; next:",
                "  2026-11-27T11:00:00Z"
            ]
        );
        assert!(schedule_lines(&Workflow::parse("name: By hand\n").unwrap(), 0).is_empty());
        // Of several triggers, each schedule's, by its name.
        let two = Workflow::parse(
            "name: Two\ntriggers:\n  - { name: hourly, schedule: { every: 1h } }\n  - { name: hook, webhook: {} }\n",
        )
        .unwrap();
        let lines = schedule_lines(&two, 1_795_773_600_000);
        assert_eq!(lines[0], "hourly runs every 1h, counted from midnight UTC; next:");
        assert_eq!(lines.len(), 1 + NEXT_SHOWN);
    }

    #[test]
    fn a_schedule_with_a_spread_shows_its_planned_times_and_when_each_is_due() {
        let w = Workflow::parse(
            "name: Post\ntrigger:\n  schedule:\n    every: day\n    at: '09:30'\n    spread: 10m\n    \
             timezone: America/New_York\n",
        )
        .unwrap();
        // Friday 27 November 2026, 10:00 UTC: 05:00 in New York.
        let now = 1_795_773_600_000;
        let lines = schedule_lines(&w, now);
        assert_eq!(
            lines[0],
            "runs every day at 09:30 (America/New_York), each run up to 10m after its time; next:"
        );
        assert_eq!(lines.len(), 1 + NEXT_SHOWN);
        let planned = openduct_flow::calendar::planned_runs(&w.triggers[0].trigger, &w.id, now, NEXT_SHOWN);
        for (line, next) in lines[1..].iter().zip(&planned) {
            let local = openduct_flow::calendar::local(&w.triggers[0].trigger, next.at);
            let utc = openduct_flow::runner::iso(next.at);
            let due = openduct_flow::calendar::local(&w.triggers[0].trigger, next.due);
            assert_eq!(*line, format!("  {local}  ({utc})  due {due}"));
            assert!(next.at >= next.due && next.at <= next.due + 600_000, "{next:?}");
        }
        assert!(
            lines[1].ends_with("due 2026-11-27T09:30:00-05:00"),
            "{}",
            lines[1]
        );
        // An interval's times are shown in UTC alone.
        let every =
            Workflow::parse("name: Tick\ntrigger: { schedule: { every: 4h, spread: 15m } }\n").unwrap();
        let lines = schedule_lines(&every, now);
        assert_eq!(
            lines[0],
            "runs every 4h, counted from midnight UTC, each run up to 15m after its time; next:"
        );
        assert!(lines[1].ends_with("  due 2026-11-27T12:00:00Z"), "{}", lines[1]);
        assert!(lines[1].starts_with("  2026-11-27T12:"), "{}", lines[1]);
    }
}
