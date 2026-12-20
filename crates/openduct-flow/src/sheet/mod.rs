// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's handover sheet: one page in plain words for the person who takes a workflow over - what it is for,
//! what starts it, what it reads and sends, the cases it handles differently, what happens when something fails, how
//! it is tested, what it relies on and who looks after it.
//!
//! It is made from the workflow's own file, so it cannot go out of date, and by rules alone, so the same workflow
//! always gives the same sheet: no model writes it. What only an installation knows - the version kept, the runs so
//! far, the cases' results, the owners - is handed in ([`Known`]); where it is not, the sheet says so rather than
//! guess. It never holds a value from a run: definitions and counts only.

mod reach;
mod steps;
mod words;

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::Value as Json;

pub use reach::{Field, Reach, reaches};
use steps::Seen;

use crate::model::{Trigger, Workflow};

/// What an installation knows of a workflow beyond its file. Everything left out is said to be unknown.
#[derive(Debug, Clone, Default)]
pub struct Known {
    /// The version the sheet is made of, as `version 14, saved 2026-12-12`.
    pub version: Option<String>,
    /// Its runs so far; none: they were not read (a sheet made from a file alone).
    pub runs: Option<Runs>,
    /// Its kept cases as they last went; empty: they were not tried.
    pub cases: Vec<CaseKnown>,
    /// Who looks after it, by name.
    pub owners: Vec<String>,
    /// Where its alerts go.
    pub alerts: Option<String>,
}

/// A workflow's runs so far, as counts.
#[derive(Debug, Clone, Default)]
pub struct Runs {
    pub count: u64,
    /// The goal's sentence for the latest run measured.
    pub goal_latest: Option<String>,
    /// How many measured runs met the goal, and how many missed it.
    pub met: u64,
    pub missed: u64,
}

/// One kept case as it last went.
#[derive(Debug, Clone)]
pub struct CaseKnown {
    pub name: String,
    pub passed: bool,
    /// The day it was tried, as `2026-12-14`; none: just now, for this sheet.
    pub on: Option<String>,
    /// The steps that ran in it, by name.
    pub ran: Vec<String>,
}

impl CaseKnown {
    /// A case as a test run of it went.
    pub fn of(run: &crate::cases::CaseRun, on: Option<String>) -> Self {
        let ran = run
            .run
            .get("steps")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(|s| s.get("name").and_then(Json::as_str))
            .map(str::to_owned)
            .collect();
        Self {
            name: run.name.clone(),
            passed: run.passed,
            on,
            ran,
        }
    }
}

fn steps_of(definition: &Json) -> &[Json] {
    definition
        .get("steps")
        .and_then(Json::as_array)
        .map_or(&[][..], Vec::as_slice)
}

/// A list's items in one line: `a, b and c`.
fn joined(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// The sheet of `workflow`, read from `definition` (its file), as Markdown.
pub fn markdown(workflow: &Workflow, definition: &Json, known: &Known) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Handover sheet: {}\n", workflow.name);
    let version = known.version.as_deref().unwrap_or("the workflow's file");
    let _ = writeln!(
        out,
        "Made from {version}, by rules alone: no model wrote it. It holds definitions and counts, never a value \
         from a run.\n"
    );
    purpose(&mut out, workflow, definition, known);
    starts(&mut out, workflow, definition);
    data(&mut out, definition);
    cases(&mut out, definition);
    failures(&mut out, workflow, definition);
    tested(&mut out, workflow, definition, known);
    relies_on(&mut out, workflow, definition);
    looked_after(&mut out, known);
    out
}

/// The sheet as a PDF, laid out by OpenDuct's own PDF writer (its letters are Latin-1's; any other shows as `?`).
pub fn pdf(workflow: &Workflow, definition: &Json, known: &Known) -> Result<Vec<u8>, String> {
    crate::files::document_pdf(&markdown(workflow, definition, known))
}

fn purpose(out: &mut String, workflow: &Workflow, definition: &Json, known: &Known) {
    let _ = writeln!(out, "## What it is for\n");
    match definition.get("description").and_then(Json::as_str) {
        Some(text) if !text.trim().is_empty() => {
            let _ = writeln!(out, "{}\n", text.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        _ => {
            let _ = writeln!(out, "The workflow has no description.\n");
        }
    }
    let Some(goal) = &workflow.runs.goal else {
        let _ = writeln!(
            out,
            "It has no goal with a number, so a run that ends well says only that its steps ran.\n"
        );
        return;
    };
    let _ = writeln!(out, "- Goal: {}.", goal.describe());
    match &known.runs {
        None => {
            let _ = writeln!(out, "- Result: its runs were not read for this sheet.");
        }
        Some(runs) if runs.count == 0 => {
            let _ = writeln!(out, "- Result: no runs yet.");
        }
        Some(runs) => {
            let latest = runs
                .goal_latest
                .as_deref()
                .unwrap_or("none of its runs has been measured yet");
            let _ = writeln!(out, "- Latest result: {latest}.");
            let _ = writeln!(
                out,
                "- Of {} run(s), {} met the goal and {} missed it.",
                runs.count, runs.met, runs.missed
            );
        }
    }
    if let Some(to) = &goal.on_missed {
        let _ = writeln!(out, "- A run that misses the goal is sent to the workflow {to}.");
    }
    out.push('\n');
}

/// The settings of the trigger called `name` in the file (the one trigger's, with no name).
fn trigger_in<'a>(definition: &'a Json, name: Option<&str>) -> Option<&'a Json> {
    match name {
        None => definition.get("trigger"),
        Some(name) => definition
            .get("triggers")?
            .as_array()?
            .iter()
            .find(|t| t.get("name").and_then(Json::as_str) == Some(name)),
    }
}

/// What starts a run, in a sentence.
fn trigger_words(trigger: &Trigger, written: Option<&Json>) -> String {
    let under = |kind: &str, key: &str| -> Option<String> {
        written?.get(kind)?.get(key)?.as_str().map(str::to_owned)
    };
    match trigger {
        Trigger::Webhook {
            token,
            credential,
            allow_from,
            ..
        } => {
            let mut says = "A request to its own address".to_owned();
            // A token written as "" asks for none.
            let token = token.as_deref().is_some_and(|t| !t.trim().is_empty());
            says.push_str(match (token, credential) {
                (_, Some(_)) => ", signed as a credential says",
                (true, None) => ", carrying its token",
                (false, None) if allow_from.is_empty() => {
                    ", with no sign-in: anyone who knows the address can start it"
                }
                (false, None) => ", with no sign-in",
            });
            if !allow_from.is_empty() {
                let _ = write!(says, ", from {} allowed address range(s) only", allow_from.len());
            }
            says
        }
        Trigger::Every(_) | Trigger::Calendar(_) => format!(
            "A schedule: {}",
            crate::calendar::says(trigger).unwrap_or_default()
        ),
        Trigger::Topic { name, .. } => format!("A message on the topic {name}"),
        Trigger::Manual => "A person starts it by hand".to_owned(),
        Trigger::Failed { workflow, .. } => format!("A failed run of the workflow {workflow}"),
        Trigger::FailedRuns => "A failed run of any workflow that sends its failures here".to_owned(),
        Trigger::Chat(_) => "A message in its chat".to_owned(),
        Trigger::Form(_) => match under("form", "title") {
            Some(title) => format!("Someone fills in its form \"{title}\""),
            None => "Someone fills in its form".to_owned(),
        },
        Trigger::App(_) => {
            // The file names the app by its own key, with the event under it.
            let named = written.and_then(Json::as_object).and_then(|fields| {
                fields
                    .iter()
                    .find(|(key, _)| steps::app(key).is_some())
                    .map(|(key, body)| (steps::app(key).map_or(key.clone(), |a| a.name.clone()), body))
            });
            match named {
                Some((app, body)) => {
                    let event = ["event", "trigger", "on"]
                        .iter()
                        .find_map(|k| body.get(k).and_then(Json::as_str));
                    match event {
                        Some(event) => format!("{app}: {}", event.replace('_', " ")),
                        None => format!("An event in {app}"),
                    }
                }
                None => "An event in an app".to_owned(),
            }
        }
        Trigger::Rows(rows) => format!(
            "New or changed rows of the table {} (credential {})",
            rows.table, rows.credential
        ),
        Trigger::Storage(_) => "A new or changed file where it watches".to_owned(),
        Trigger::Feed(_) => "A new item in a feed".to_owned(),
        Trigger::Mailbox(_) => "A new message in a mailbox".to_owned(),
        Trigger::Devices(_) => "An event from a device".to_owned(),
    }
}

fn starts(out: &mut String, workflow: &Workflow, definition: &Json) {
    let _ = writeln!(out, "## What starts it\n");
    for named in &workflow.triggers {
        let written = trigger_in(definition, named.name.as_deref());
        let words = trigger_words(&named.trigger, written);
        match &named.name {
            Some(name) => {
                let _ = writeln!(out, "- {name}: {words}.");
            }
            None => {
                let _ = writeln!(out, "- {words}.");
            }
        }
    }
    // Said only where the file sets it: the default is the installation's business, not a reader's.
    if definition.get("runs_at_once").is_some() {
        let _ = writeln!(
            out,
            "- At most {} of its runs go at the same time on each node.",
            workflow.runs_at_once
        );
    }
    out.push('\n');
}

/// A step's fields in one line, the personal ones marked.
fn fields_line(fields: &[Field]) -> String {
    if fields.is_empty() {
        return "It names no field of the run.".to_owned();
    }
    let each: Vec<String> = fields
        .iter()
        .map(|f| {
            if f.personal {
                format!("{} (looks personal)", f.path)
            } else {
                f.path.clone()
            }
        })
        .collect();
    format!("Fields it names: {}.", each.join(", "))
}

fn data(out: &mut String, definition: &Json) {
    let _ = writeln!(out, "## What it reads and sends\n");
    let all = reaches(definition);
    if all.is_empty() {
        let _ = writeln!(out, "No step reaches outside the workflow's own data.\n");
        return;
    }
    for reach in &all {
        let mut line = format!("- {}: {}", reach.step, reach.service);
        if reach.kind == "app" || reach.kind == "model" {
            // An app's step says `Slack: send`: beside the app's name, the action alone.
            let does = reach
                .does
                .strip_prefix(&format!("{}: ", reach.service))
                .unwrap_or(&reach.does);
            if does != reach.service {
                let _ = write!(line, " ({does})");
            }
        }
        if let Some(model) = &reach.model {
            let _ = write!(line, ", the model {model}");
        }
        match &reach.credential {
            Some(credential) => {
                let _ = write!(line, ", through the credential {credential}");
            }
            None => line.push_str(", naming no credential"),
        }
        let _ = writeln!(out, "{line}. {}", fields_line(&reach.fields));
    }
    let _ = writeln!(
        out,
        "\nA field looks personal by its name or by what the form says it is; nothing was run to find out.\n"
    );
}

fn cases(out: &mut String, definition: &Json) {
    let _ = writeln!(out, "## The cases it handles differently\n");
    let mut lines = Vec::new();
    steps::each(steps_of(definition), &mut |seen| match seen.kind {
        "where" => {
            let when = seen.body.as_str().map(words::condition).unwrap_or_default();
            lines.push(format!(
                "- {}: the run goes on only when {when}; otherwise it ends there, as skipped.",
                seen.name
            ));
        }
        "if" => {
            let when = seen
                .body
                .get("when")
                .and_then(Json::as_str)
                .map(words::condition)
                .unwrap_or_default();
            let branch = |key: &str| {
                steps::direct(
                    seen.body
                        .get(key)
                        .and_then(Json::as_array)
                        .map_or(&[][..], Vec::as_slice),
                )
            };
            let (then, otherwise) = (branch("then"), branch("else"));
            let mut line = format!("- {}: when {when}: {}", seen.name, done(&then));
            if !otherwise.is_empty() {
                let _ = write!(line, "; otherwise: {}", done(&otherwise));
            }
            lines.push(format!("{line}."));
        }
        "switch" => {
            for part in steps::held("switch", seen.body) {
                let does = done(&steps::direct(part.steps));
                lines.push(match part.when {
                    Some(when) => format!(
                        "- {} ({}): when {}: {does}.",
                        seen.name,
                        part.label,
                        words::condition(when)
                    ),
                    None if part.steps.is_empty() => return,
                    None => format!("- {} (none of its cases): {does}.", seen.name),
                });
            }
        }
        _ => {}
    });
    if lines.is_empty() {
        let _ = writeln!(
            out,
            "Every run takes the same steps: it has no branch and no condition.\n"
        );
        return;
    }
    let _ = writeln!(out, "{}\n", lines.join("\n"));
}

/// What a branch does: its steps in order, or nothing.
fn done(steps: &[String]) -> String {
    if steps.is_empty() {
        "nothing more".to_owned()
    } else {
        steps.join(", then ")
    }
}

/// A step's tries, as its `retry` writes them.
fn tries(seen: &Seen<'_>) -> String {
    let retry = seen.fields.get("retry");
    let attempts = retry
        .and_then(|r| r.get("attempts"))
        .and_then(Json::as_u64)
        .unwrap_or(1);
    if attempts <= 1 {
        return "tried once; if it fails".to_owned();
    }
    let after = "if it still fails";
    match retry.and_then(|r| r.get("wait")).and_then(Json::as_str) {
        Some(wait) => format!("{attempts} tries, {wait} apart at first and longer each time; {after}"),
        None => format!("{attempts} tries; {after}"),
    }
}

fn failures(out: &mut String, workflow: &Workflow, definition: &Json) {
    let _ = writeln!(out, "## When something fails\n");
    let declared = reach::declared_personal(definition);
    let (mut any, mut waits, mut undone) = (false, Vec::new(), Vec::new());
    steps::each(steps_of(definition), &mut |seen| {
        if let Some(of) = &seen.undoes {
            undone.push(format!(
                "- If a later step fails after {of} has run, it is undone by {}.",
                steps::named(seen)
            ));
            return;
        }
        if matches!(seen.kind, "form" | "approval")
            && let Some(timeout) = seen.body.get("timeout").and_then(Json::as_str)
        {
            let then = match seen.body.get("on_timeout").and_then(Json::as_str) {
                Some("continue") => "the run goes on without an answer",
                _ => "the run fails",
            };
            waits.push(format!(
                "- {} waits up to {timeout} for a person; after that {then}.",
                seen.name
            ));
        }
        if reach::of(seen, &declared).is_none() && seen.kind != "run_workflow" {
            return;
        }
        any = true;
        let after = if seen.fields.get("on_error").and_then(Json::as_str) == Some("continue") {
            "the run goes on without it"
        } else {
            "the run fails"
        };
        let _ = writeln!(out, "- {}: {}, {after}.", seen.name, tries(seen));
    });
    if !any {
        let _ = writeln!(out, "- No step reaches outside, so none can fail for a moment.");
    }
    for line in undone.iter().chain(&waits) {
        let _ = writeln!(out, "{line}");
    }
    if let Some(timeout) = definition.get("timeout").and_then(Json::as_str) {
        let _ = writeln!(
            out,
            "- A run that takes longer than {timeout} is stopped and fails (time spent waiting for a person is not \
             counted)."
        );
    }
    let again = workflow
        .runs
        .catcherr
        .as_ref()
        .is_some_and(|c| c.run_again.is_some());
    let _ = writeln!(
        out,
        "- A failed run is kept on the workflow's failed list (CatchErr), {}.",
        if again {
            "and is tried again later by itself"
        } else {
            "where a person can look at it and run it again"
        }
    );
    match &workflow.runs.on_failure {
        Some(to) => {
            let _ = writeln!(
                out,
                "- Each failed run is also sent to the workflow {to}, which acts on it."
            );
        }
        None => {
            let _ = writeln!(
                out,
                "- No workflow is told of a failed run (`on_failure` is not set): somebody has to look."
            );
        }
    }
    out.push('\n');
}

/// The branches of the file: where each is, and the names of the steps directly in it.
fn branches(definition: &Json) -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    steps::each(steps_of(definition), &mut |seen| {
        if !matches!(seen.kind, "if" | "switch") {
            return;
        }
        for part in steps::held(seen.kind, seen.body) {
            if part.steps.is_empty() {
                continue;
            }
            let names = steps::direct_names(part.steps)
                .into_iter()
                .map(str::to_owned)
                .collect();
            out.push((format!("{}: {}", seen.name, part.label), names));
        }
    });
    out
}

fn tested(out: &mut String, workflow: &Workflow, definition: &Json, known: &Known) {
    let _ = writeln!(out, "## How it is tested\n");
    let mut names: BTreeSet<&str> = workflow.runs.cases.iter().map(|c| c.name.as_str()).collect();
    names.extend(known.cases.iter().map(|c| c.name.as_str()));
    let all = branches(definition);
    if names.is_empty() {
        let _ = writeln!(
            out,
            "It has no kept cases: nothing proves it still works after a change."
        );
    } else {
        let _ = writeln!(
            out,
            "Its kept cases are test runs: nothing is sent and no model is asked, so they prove its fixed steps, \
             not a model's judgement.\n"
        );
        for name in &names {
            let line = match known.cases.iter().find(|c| c.name == *name) {
                Some(case) => format!(
                    "{}{}",
                    if case.passed { "passed" } else { "failed" },
                    case.on
                        .as_ref()
                        .map_or_else(|| " when this sheet was made".to_owned(), |on| format!(" {on}"))
                ),
                None => "not tried for this sheet".to_owned(),
            };
            let _ = writeln!(out, "- {name}: {line}");
        }
    }
    if all.is_empty() {
        out.push('\n');
        return;
    }
    if !names.is_empty() && known.cases.is_empty() {
        let _ = writeln!(
            out,
            "\nThe cases were not tried for this sheet, so which branches they take is not known.\n"
        );
        return;
    }
    let ran: BTreeSet<&str> = known
        .cases
        .iter()
        .flat_map(|c| c.ran.iter().map(String::as_str))
        .collect();
    let untested: Vec<&String> = all
        .iter()
        .filter(|(_, steps)| !steps.iter().any(|s| ran.contains(s.as_str())))
        .map(|(branch, _)| branch)
        .collect();
    if untested.is_empty() {
        let _ = writeln!(out, "\nEvery branch is taken by at least one kept case.\n");
    } else {
        let _ = writeln!(out, "\nBranches no kept case takes (untested):\n");
        for branch in untested {
            let _ = writeln!(out, "- {branch}");
        }
        out.push('\n');
    }
}

fn relies_on(out: &mut String, workflow: &Workflow, definition: &Json) {
    let _ = writeln!(out, "## What it relies on\n");
    let all = reaches(definition);
    let set = |items: BTreeSet<String>| items.into_iter().collect::<Vec<_>>();
    let apps = set(all
        .iter()
        .filter(|r| r.kind == "app")
        .map(|r| {
            if r.hosts.is_empty() {
                r.service.clone()
            } else {
                format!("{} ({})", r.service, r.hosts.join(", "))
            }
        })
        .collect());
    let models = set(all
        .iter()
        .filter(|r| r.kind == "model")
        .map(|r| match (&r.model, &r.credential) {
            (Some(model), Some(credential)) => format!("{model} (credential {credential})"),
            (Some(model), None) => model.clone(),
            (None, Some(credential)) => format!("the model of the credential {credential}"),
            (None, None) => "the workspace's own model".to_owned(),
        })
        .collect());
    let others = set(all
        .iter()
        .filter(|r| r.kind != "app" && r.kind != "model")
        .map(|r| r.service.clone())
        .collect());
    let credentials = set(all.iter().filter_map(|r| r.credential.clone()).collect());
    let mut workflows = BTreeSet::new();
    let (mut tables, mut settings) = (BTreeSet::new(), Vec::new());
    steps::each(steps_of(definition), &mut |seen| {
        let text = |key: &str| seen.body.get(key).and_then(Json::as_str).map(str::to_owned);
        match seen.kind {
            "run_workflow" => workflows.extend(text("workflow")),
            "table" => tables.extend(text("table")),
            // A first step called `settings` holds what people change: by convention, the values a person edits.
            "set" if seen.name == "settings" && seen.within.is_empty() => {
                settings = seen
                    .body
                    .as_object()
                    .map(|fields| fields.keys().cloned().collect())
                    .unwrap_or_default();
            }
            _ => {}
        }
    });
    workflows.extend(workflow.runs.on_failure.clone());
    workflows.extend(workflow.runs.goal.as_ref().and_then(|g| g.on_missed.clone()));
    let mut any = false;
    for (label, items) in [
        ("Apps", apps),
        ("Models", models),
        ("Other services", others),
        ("Credentials, by name", credentials),
        ("Other workflows", set(workflows)),
        ("Data tables", set(tables)),
        ("Settings people edit (the step settings)", settings),
    ] {
        if !items.is_empty() {
            any = true;
            let _ = writeln!(out, "- {label}: {}.", joined(&items));
        }
    }
    if !any {
        let _ = writeln!(out, "Nothing outside itself.");
    }
    out.push('\n');
}

fn looked_after(out: &mut String, known: &Known) {
    let _ = writeln!(out, "## Who looks after it\n");
    if known.owners.is_empty() && known.alerts.is_none() {
        let _ = writeln!(
            out,
            "Not known from the file: the workspace's owners and where its alerts go are in the studio's settings."
        );
        return;
    }
    if !known.owners.is_empty() {
        let _ = writeln!(out, "- Owners: {}.", joined(&known.owners));
    }
    if let Some(alerts) = &known.alerts {
        let _ = writeln!(out, "- Alerts go to: {alerts}.");
    }
}
