// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What in a workflow keeps values from one run to the next inside OpenDuct - a data table's rows, the workflow's
//! state, an agent's memory kept by OpenDuct, the items an `only_new` step remembers, the list a `compare` step keeps
//! to compare with next time, the keys a webhook that treats
//! repeats as one keeps (`idempotency`), a conversation's record an `intake` step keeps - and what is started by another
//! workflow's set-aside failures: none of it can
//! be in an installation that keeps no record values. A workflow that has any is refused when it is saved, checked or
//! turned on, and does not run, saying what needs "Keep run data and tables". Stores of the customer's own (a
//! database, Redis, a vector store) are theirs to keep and are not refused.
//!
//! This is the one list of what needs keeping: a new step that keeps values between runs is added here.

use crate::agent::MemoryStore;
use crate::model::{Kind, Step, Trigger, Workflow};

/// What in `workflow` keeps values between its runs, in words (`step "count": the workflow's state`); none when
/// nothing does.
pub fn what_keeps(workflow: &Workflow) -> Option<String> {
    if let Some(Trigger::Failed { workflow: other, .. }) = workflow
        .triggers
        .iter()
        .map(|t| &t.trigger)
        .find(|t| matches!(t, Trigger::Failed { .. }))
    {
        return Some(format!(
            "its trigger: the failures workflow {other:?} sets aside (send them with on_failure in that workflow \
             instead)"
        ));
    }
    if workflow.triggers.iter().any(|t| {
        matches!(
            &t.trigger,
            Trigger::Webhook {
                idempotency: Some(_),
                ..
            }
        )
    }) {
        return Some(
            "its trigger: webhook.idempotency, the keys of the calls it took, kept to answer their repeats"
                .to_owned(),
        );
    }
    if workflow.runs.budget.as_ref().is_some_and(|b| b.per_day.is_some()) {
        return Some(
            "budget.per_day: what its runs' models cost each day, kept to hold them to it".to_owned(),
        );
    }
    let mut found = None;
    crate::tables::wanted::walk(&workflow.steps, 0, &mut |step| {
        if found.is_none()
            && let Some(what) = keeps(step)
        {
            found = Some(format!("step {:?}: {what}", step.name));
        }
    });
    found
}

/// What one step keeps between runs, if anything (its branches are walked by the caller).
fn keeps(step: &Step) -> Option<&'static str> {
    match &step.kind {
        Kind::Table(_) => Some("a data table"),
        Kind::State(_) | Kind::Script { state: true, .. } => Some("the workflow's state"),
        Kind::Agent(agent) if crate::agent::table_tool::uses_tables(agent) => {
            Some("a data table, one of its tools")
        }
        Kind::Agent(agent) => agent
            .memory
            .as_ref()
            .filter(|m| kept_by_openduct(&m.store))
            .map(|_| "the agent's memory"),
        Kind::Memory(step) => step
            .memory
            .as_ref()
            .filter(|m| kept_by_openduct(&m.store))
            .map(|_| "an agent's memory"),
        // Its rules in a data table, or its quotes kept in one.
        Kind::Data(data)
            if matches!(&**data, crate::data::DataStep::Price(p)
                if p.quote.is_some() || matches!(p.rules, crate::pricing::RulesFrom::Table(_))) =>
        {
            Some("a data table")
        }
        Kind::Data(data) if matches!(**data, crate::data::DataStep::OnlyNew(_)) => {
            Some("the items it remembers as seen")
        }
        Kind::Data(data) if matches!(&**data, crate::data::DataStep::Compare(c) if c.last_time.is_some()) => {
            Some("the list it compares with on its next run")
        }
        // A link's file kept by OpenDuct after the run: a store's (`via`) is the customer's own.
        Kind::Extra(extra) => match &**extra {
            crate::extra_steps::ExtraStep::ShareFile(share) if share.via.is_none() => {
                Some("a file kept for its link (give via: a storage credential instead)")
            }
            // A conversation's record, kept by OpenDuct: a store of the workflow's own is the customer's.
            crate::extra_steps::ExtraStep::Intake(intake) if intake.kept_by_openduct() => {
                Some("a conversation's record (keep it in a store of your own: postgres, redis or mongodb)")
            }
            _ => None,
        },
        _ => None,
    }
}

/// Whether an agent's memory is kept by OpenDuct itself: on its broker, or in a data table.
fn kept_by_openduct(store: &MemoryStore) -> bool {
    matches!(store, MemoryStore::Broker | MemoryStore::Table { .. })
}

/// `workflow`, as an installation that keeps no record values takes it: refused, saying why, when something in it
/// keeps values between runs. Any workflow, when the installation keeps values.
pub fn check(workflow: &Workflow) -> Result<(), String> {
    if super::keeps() {
        return Ok(());
    }
    match what_keeps(workflow) {
        Some(what) => Err(format!(
            "{what} {}: this installation keeps no record values",
            super::NEEDS
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::{Value as Json, json};

    use super::*;

    fn workflow(steps: Json) -> Workflow {
        Workflow::from_json(
            &json!({ "name": "Kept", "trigger": "manual", "steps": steps }),
            None,
        )
        .unwrap()
    }

    #[test]
    fn what_keeps_values_between_runs_is_found_wherever_it_is() {
        for (steps, said) in [
            (
                json!([{ "name": "add", "table": { "name": "orders", "action": "insert", "row": { "id": "{{ value.id }}" } } }]),
                "step \"add\": a data table",
            ),
            (
                json!([{ "name": "found", "table": { "name": "notes", "action": "get",
                    "nearest": { "column": "embedding", "to": "{{ value.vector }}" } } }]),
                "step \"found\": a data table",
            ),
            (
                json!([{ "name": "count", "state": { "set": { "runs": "{{ 1 }}" } } }]),
                "step \"count\": the workflow's state",
            ),
            (
                json!([{ "name": "when", "if": { "when": "{{ true }}", "then": [
                    { "name": "seen", "only_new": { "items": "{{ value.items }}" } }
                ] } }]),
                "step \"seen\": the items it remembers as seen",
            ),
            (
                json!([{ "name": "drift", "compare": { "a": "{{ value.sites }}", "against": "last_time", "on": "site" } }]),
                "step \"drift\": the list it compares with on its next run",
            ),
            (
                json!([{ "name": "helper", "agent": {
                    "credential": "model",
                    "input": "{{ value.text }}",
                    "tools": [{ "name": "orders", "description": "Orders.", "table": { "name": "orders" } }],
                } }]),
                "step \"helper\": a data table, one of its tools",
            ),
            (
                json!([{ "name": "link", "share_file": { "file": "{{ value.photo }}" } }]),
                "step \"link\": a file kept for its link (give via: a storage credential instead)",
            ),
            (
                json!([{ "name": "report", "intake": {
                    "key": "{{ value.from }}", "message": "{{ value.text }}",
                    "fields": [{ "name": "unit", "ask": "Which unit?" }],
                } }]),
                "step \"report\": a conversation's record (keep it in a store of your own: postgres, redis or mongodb)",
            ),
        ] {
            let w = workflow(steps.clone());
            assert_eq!(what_keeps(&w).as_deref(), Some(said), "{steps}");
        }
    }

    #[test]
    fn a_budget_per_day_keeps_the_day_s_spend_and_a_budget_per_run_keeps_nothing() {
        let steps = json!([{ "name": "shape", "set": { "id": "{{ value.id }}" } }]);
        let with = |budget: Json| {
            Workflow::from_json(
                &json!({ "name": "Kept", "trigger": "manual", "budget": budget, "steps": steps }),
                None,
            )
            .unwrap()
        };
        assert_eq!(
            what_keeps(&with(json!({ "per_run": 1, "per_day": 10 }))).as_deref(),
            Some("budget.per_day: what its runs' models cost each day, kept to hold them to it")
        );
        assert_eq!(what_keeps(&with(json!({ "per_run": 1 }))), None);
    }

    #[test]
    fn a_webhook_that_treats_repeats_as_one_keeps_their_keys() {
        let hook = |idempotency: Json| {
            Workflow::from_json(
                &json!({ "name": "Pay", "trigger": { "webhook": { "idempotency": idempotency } },
                         "steps": [{ "name": "a", "set": { "b": "1" } }] }),
                None,
            )
            .unwrap()
        };
        assert_eq!(
            what_keeps(&hook(json!({ "key": "{{ value.id }}" }))).as_deref(),
            Some(
                "its trigger: webhook.idempotency, the keys of the calls it took, kept to answer their repeats"
            )
        );
        assert_eq!(what_keeps(&hook(Json::Null)), None);
    }

    #[test]
    fn steps_that_keep_nothing_between_runs_are_not_refused() {
        let w = workflow(json!([
            { "name": "shape", "set": { "id": "{{ value.id }}" } },
            { "name": "label", "run_data": { "order": "{{ value.id }}" } },
            { "name": "link", "share_file": { "file": "{{ value.photo }}", "via": "media" } },
            { "name": "report", "intake": {
                "key": "{{ value.from }}", "message": "{{ value.text }}",
                "fields": [{ "name": "unit", "ask": "Which unit?" }],
                "store": { "store": "redis", "credential": "cache" },
            } },
        ]));
        assert_eq!(what_keeps(&w), None);
    }
}
