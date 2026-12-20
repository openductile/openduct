// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow's contract on the command line (`contract:`, what it takes and answers):
//!
//! - `openduct workflow check <file> --workflows-dir <dir>` checks this file's `run_workflow` calls against the
//!   contracts of the workflows they run in the folder, and - when this file has a contract - the folder's calls to
//!   it: a field it needs and a caller does not give, a field it does not take, a value written into the step that is
//!   not of its type, format or choices. Each problem names the caller and its step; any one fails the check.
//! - `openduct workflow test` checks each sample event against the contract before it runs, as every way in does.

use std::path::Path;

use openduct_flow::Workflow;
use openduct_flow::contract::{Contract, callers};
use serde_json::{Value, json};

/// What the contract says, in a line: what it takes and what it answers.
pub(crate) fn said(contract: &Contract) -> String {
    let takes = match &contract.input {
        None => "takes whatever it is given".to_owned(),
        Some(fields) => format!(
            "takes {} field(s){}",
            fields.len(),
            if contract.strict {
                ", no others"
            } else {
                ", and others"
            }
        ),
    };
    let answers = if !contract.outcomes.is_empty() {
        let names: Vec<&str> = contract.outcomes.iter().map(|(n, _)| n.as_str()).collect();
        format!("answers with an outcome: {}", names.join(", "))
    } else if contract.answer.is_empty() {
        "says nothing of its answer".to_owned()
    } else {
        let names: Vec<&str> = contract.answer.iter().map(|f| f.name.as_str()).collect();
        format!("answers {}", names.join(", "))
    };
    format!("contract: {takes}; {answers}")
}

/// The problems of the calls between `file` and the workflows of `dir`: this file's calls to those that have a
/// contract, and theirs to this file when it has one - each naming the caller, its file and its step.
pub(crate) fn callers_of(
    file: &Path,
    workflow: &Workflow,
    definition: &Value,
    dir: &Path,
) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut problems, mut notes) = (Vec::new(), Vec::new());
    let file_name = |p: &Path| {
        p.file_name()
            .map_or_else(String::new, |f| f.to_string_lossy().into_owned())
    };
    // Its own calls: each workflow it names, once.
    let mut named: Vec<String> = callers::calls(definition).into_iter().map(|(_, n)| n).collect();
    named.sort();
    named.dedup();
    for callee in &named {
        let Ok(theirs) = crate::workflow_folder::find(dir, callee) else {
            notes.push(format!(
                "calls {callee}: not found in {}, not checked",
                dir.display()
            ));
            continue;
        };
        let Some(contract) = Workflow::from_json(&theirs, None).ok().and_then(|w| w.contract) else {
            continue;
        };
        for p in callers::problems(definition, &[callee.as_str()], &contract) {
            problems.push(format!(
                "{} ({}), step {p} - to {callee}",
                workflow.name,
                file_name(file)
            ));
        }
    }
    // The folder's calls to it: by its name, or its file's name without the ending.
    if let Some(contract) = &workflow.contract {
        let stem = file
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let names = [workflow.name.as_str(), stem.as_str()];
        let same = |p: &Path| p.canonicalize().ok() == file.canonicalize().ok();
        let mut calling = 0;
        for (path, theirs) in crate::workflow_folder::every(dir)? {
            if same(&path)
                || !callers::calls(&theirs)
                    .iter()
                    .any(|(_, n)| names.contains(&n.as_str()))
            {
                continue;
            }
            calling += 1;
            let caller = theirs
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("a workflow")
                .to_owned();
            for p in callers::problems(&theirs, &names, contract) {
                problems.push(format!("{caller} ({}), step {p}", file_name(&path)));
            }
        }
        notes.push(format!("called by {calling} workflow(s) in {}", dir.display()));
    }
    Ok((problems, notes))
}

/// For `workflow test`: the line a sample event its contract refuses is shown as, in place of its run. None when the
/// event fits, the workflow has no contract, or the trigger tried gives what it gives (a schedule, a topic).
pub(crate) fn refused(workflow: &Workflow, trigger: Option<&str>, event: &Value) -> Option<Value> {
    let contract = workflow.contract.as_ref()?;
    let tried = match trigger {
        Some(name) => workflow.triggers.iter().find(|t| t.name.as_deref() == Some(name)),
        None => workflow.triggers.first(),
    };
    if tried.is_some_and(|t| !openduct_flow::contract::takes_input(&t.trigger)) {
        return None;
    }
    let problems = contract.check_input(event).err()?;
    Some(json!({ "status": "refused", "error": "the input does not fit the contract", "problems": problems }))
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::*;

    const RULES: &str = "name: Booking rules\ntrigger: webhook\ncontract:\n  input:\n    \
                         lead_id: { type: string, required: true }\n    \
                         timezone: { type: string, required: true, format: timezone }\n  \
                         outcomes:\n    booked: { slot_start: { required: true, format: datetime } }\n    \
                         no_slot: { reason: { required: true } }\nsteps: []\n";

    fn load(path: &Path) -> (Workflow, Value) {
        let text = std::fs::read_to_string(path).unwrap();
        let definition = openduct_studio::workflow_files::read("w.yaml", &text)
            .unwrap()
            .definition;
        (Workflow::from_json(&definition, None).unwrap(), definition)
    }

    #[test]
    fn a_caller_that_lost_a_field_is_named_with_its_step_both_ways() {
        let dir = tempfile::tempdir().unwrap();
        let write = |file: &str, text: &str| {
            std::fs::write(dir.path().join(file), text).unwrap();
            dir.path().join(file)
        };
        let rules = write("booking-rules.yaml", RULES);
        let intake = write(
            "lead-intake.yaml",
            "name: Lead intake\nformat: 2\ntrigger: manual\nsteps:\n  - name: book\n    run_workflow:\n      \
             workflow: booking-rules\n      input: '{{ { lead_id: value.lead } }}'\n",
        );
        write(
            "rebook.yaml",
            "name: Rebook\nformat: 2\ntrigger: manual\nsteps:\n  - name: again\n    run_workflow:\n      \
             workflow: Booking rules\n      input: '{{ { lead_id: value.lead, timezone: \"Europe/Berlin\" } }}'\n",
        );
        // From the shared workflow: its callers in the folder.
        let (w, d) = load(&rules);
        let (problems, notes) = callers_of(&rules, &w, &d, dir.path()).unwrap();
        assert_eq!(
            problems,
            ["Lead intake (lead-intake.yaml), step book: it does not give `timezone`"]
        );
        assert!(
            notes.iter().any(|n| n.starts_with("called by 2 workflow(s)")),
            "{notes:?}"
        );
        // From the caller: the workflows it runs.
        let (w, d) = load(&intake);
        let (problems, _) = callers_of(&intake, &w, &d, dir.path()).unwrap();
        assert_eq!(
            problems,
            ["Lead intake (lead-intake.yaml), step book: it does not give `timezone` - to booking-rules"]
        );
        assert!(w.contract.is_none());
        assert_eq!(
            said(load(&rules).0.contract.as_ref().unwrap()),
            "contract: takes 2 field(s), no others; answers with an outcome: booked, no_slot"
        );
    }

    #[test]
    fn a_sample_the_contract_refuses_is_shown_with_its_problems_and_a_schedule_s_is_not_checked() {
        let w = Workflow::parse(RULES).unwrap();
        assert!(refused(&w, None, &json!({ "lead_id": "L", "timezone": "UTC" })).is_none());
        let shown = refused(&w, None, &json!({ "lead_id": "L" })).unwrap();
        assert_eq!(shown["problems"], json!(["timezone: it is needed"]));
        let scheduled =
            Workflow::parse(&RULES.replace("trigger: webhook", "trigger: { schedule: { every: 1h } }"))
                .unwrap();
        assert!(refused(&scheduled, None, &json!({})).is_none());
    }
}
