// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A run's lineage in the open format, OpenLineage: which data sets a workflow's run read and which it wrote.
//!
//! Each finished run is two events, as the standard has them: `START`, at the time it started, and `COMPLETE` or
//! `FAIL` at the time it ended, both naming the job (the workflow), the run, its inputs and its outputs.
//!
//! **Which data sets.** Those a workflow names outright, so nothing is guessed: the topic a workflow is started by
//! and the table whose rows start it (inputs); a `topic` step's topic (an output); a `table` step's data table (an
//! input when it reads, an output when it adds, changes or removes rows). A step counts only when it ran in this run
//! and did not fail. Steps that run SQL or work with files are not read for the tables and files they touch: they
//! are not in the lineage yet.
//!
//! **What an event never holds:** a record, a row, a value. Names only.
//!
//! **Where they go** is the program's to say ([`keep_in`]): each event is handed over as one line of JSON, the form
//! OpenLineage's file transport appends. With nowhere to go, nothing is made.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde_json::{Value as Json, json};

use crate::model::tables::TableAction;
use crate::model::{Kind, Step, Trigger, Workflow};
use crate::run::{Outcome, RunRecord, StepRecord};

/// The version of the standard the events follow.
const SPEC: &str = "https://openlineage.io/spec/2-0-2/OpenLineage.json#/$defs/RunEvent";
const JOB_TYPE: &str = "https://openlineage.io/spec/facets/2-0-3/JobTypeJobFacet.json#/$defs/JobTypeJobFacet";
const ENGINE: &str =
    "https://openlineage.io/spec/facets/1-1-1/ProcessingEngineRunFacet.json#/$defs/ProcessingEngineRunFacet";
const ERROR: &str =
    "https://openlineage.io/spec/facets/1-0-0/ErrorMessageRunFacet.json#/$defs/ErrorMessageRunFacet";
/// Who made the events.
const PRODUCER: &str = concat!(
    "https://github.com/openductile/openduct/tree/v",
    env!("CARGO_PKG_VERSION")
);

/// The data sets a run read and wrote, by name: `topics/<topic>`, `tables/<table>`,
/// `databases/<credential>/<table>` - a workspace's own beginning as the broker names them (`w.<workspace>.`), so
/// two workspaces' `orders` are two data sets.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lineage {
    pub inputs: BTreeSet<String>,
    pub outputs: BTreeSet<String>,
}

impl Lineage {
    /// What a run of `workflow` read and wrote - started by `event`, from the trigger its details say, its steps
    /// having gone as `records` say.
    pub(crate) fn of(
        workflow: &Workflow,
        event: &crate::run::Event,
        records: &[StepRecord],
        own: &str,
    ) -> Self {
        let mut found = Self::default();
        match workflow.started_by(&event.details).map(|t| &t.trigger) {
            Some(Trigger::Topic { name, .. }) => {
                found.inputs.insert(format!("topics/{}", owned(own, name)));
            }
            Some(Trigger::Rows(rows)) => {
                found
                    .inputs
                    .insert(format!("databases/{own}{}/{}", rows.credential, rows.table));
            }
            _ => {}
        }
        found.steps(&workflow.steps, records, own);
        found
    }

    fn steps(&mut self, steps: &[Step], records: &[StepRecord], own: &str) {
        for step in steps {
            let ran = records.iter().any(|r| r.name == step.name && r.error.is_none());
            match &step.kind {
                Kind::If { then, otherwise, .. } => {
                    self.steps(then, records, own);
                    self.steps(otherwise, records, own);
                }
                Kind::ForEach { steps, .. } => self.steps(steps, records, own),
                Kind::Parallel(_) | Kind::Repeat(_) => {
                    for held in step.kind.held() {
                        self.steps(held, records, own);
                    }
                }
                Kind::Switch { cases, otherwise } => {
                    for case in cases {
                        self.steps(&case.steps, records, own);
                    }
                    self.steps(otherwise, records, own);
                }
                Kind::Topic { name, .. } if ran => {
                    self.outputs.insert(format!("topics/{}", owned(own, name)));
                }
                Kind::Table(table) if ran => {
                    let name = format!("tables/{}", owned(own, &table.table));
                    match table.action {
                        TableAction::Get { .. } | TableAction::Count { .. } => self.inputs.insert(name),
                        _ => self.outputs.insert(name),
                    };
                }
                _ => {}
            }
        }
    }
}

/// A workspace's topic or table as the broker names it: `own` before its name, once - a topic a workflow is started
/// by is already named so when the run has it.
fn owned(own: &str, name: &str) -> String {
    if own.is_empty() || name.starts_with(own) {
        name.to_owned()
    } else {
        format!("{own}{name}")
    }
}

type Line = Box<dyn Fn(String) + Send + Sync>;

struct Kept {
    namespace: String,
    line: Line,
}

static KEPT: OnceLock<Kept> = OnceLock::new();

/// Says where lineage goes: each event is handed to `line` as one line of JSON; jobs and data sets are of
/// `namespace`. Said once, when the program starts.
pub fn keep_in(namespace: &str, line: impl Fn(String) + Send + Sync + 'static) {
    let _ = KEPT.set(Kept {
        namespace: namespace.to_owned(),
        line: Box::new(line),
    });
}

/// Hands a finished run over, when lineage is kept.
pub(crate) fn hand_over(workflow: &str, run: &str, record: &RunRecord) {
    if let Some(kept) = KEPT.get() {
        for event in events_of(&kept.namespace, workflow, run, record) {
            (kept.line)(event.to_string());
        }
    }
}

/// A run's id as the standard wants one, a UUID: always the same for the same run of the same workflow.
pub fn run_id(workflow: &str, run: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, format!("{workflow}/{run}").as_bytes());
    let mut b = [0_u8; 16];
    for (to, from) in b.iter_mut().zip(digest.as_ref()) {
        *to = *from;
    }
    // Version 8 (made by its maker's own rule), the standard variant.
    b[6] = (b[6] & 0x0f) | 0x80;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    let part = |from: usize, to: usize| hex.get(from..to).unwrap_or_default();
    format!(
        "{}-{}-{}-{}-{}",
        part(0, 8),
        part(8, 12),
        part(12, 16),
        part(16, 20),
        part(20, 32)
    )
}

/// A time in milliseconds since 1970 as the standard writes one: `2026-11-30T09:26:20.123Z`.
fn time(ms: u128) -> String {
    let ms = i64::try_from(ms).unwrap_or(0);
    chrono::DateTime::from_timestamp_millis(ms)
        .unwrap_or_default()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

/// A finished run's events: its start, and how it ended.
pub fn events_of(namespace: &str, workflow: &str, run: &str, record: &RunRecord) -> Vec<Json> {
    // A run that could not be taken up again has no time of its own: nothing to say of it.
    let Some(trace) = &record.trace else {
        return Vec::new();
    };
    let started = trace.started / 1_000_000;
    let ended = started + u128::from(record.ms);
    let sets = |names: &BTreeSet<String>| -> Vec<Json> {
        names
            .iter()
            .map(|name| json!({ "namespace": namespace, "name": name }))
            .collect()
    };
    let job = json!({
        "namespace": namespace,
        // A name is not its workflow's alone - another workspace may use it - so its id is with it.
        "name": format!("{} ({workflow})", trace.workflow),
        "facets": { "jobType": {
            "_producer": PRODUCER, "_schemaURL": JOB_TYPE,
            "processingType": "STREAMING", "integration": "OPENDUCT", "jobType": "WORKFLOW",
        }},
    });
    let engine = json!({
        "_producer": PRODUCER, "_schemaURL": ENGINE, "version": env!("CARGO_PKG_VERSION"), "name": "OpenDuct",
    });
    let event = |kind: &str, at: u128, facets: Json| {
        json!({
            "eventType": kind,
            "eventTime": time(at),
            "producer": PRODUCER,
            "schemaURL": SPEC,
            "run": { "runId": run_id(workflow, run), "facets": facets },
            "job": job,
            "inputs": sets(&record.lineage.inputs),
            "outputs": sets(&record.lineage.outputs),
        })
    };
    let (kind, facets) = match &record.outcome {
        Outcome::Done | Outcome::Skipped { .. } => ("COMPLETE", json!({ "processing_engine": engine })),
        // It waits - for a form, an approval, a time - and goes on when that comes.
        Outcome::Waiting { .. } => ("RUNNING", json!({ "processing_engine": engine })),
        Outcome::Failed { at, error } => (
            "FAIL",
            json!({ "processing_engine": engine, "errorMessage": {
                "_producer": PRODUCER, "_schemaURL": ERROR,
                // What went wrong, without what the other system answered: as a trace keeps it.
                "message": format!("{at}: {}", crate::traces::reason(error)),
                "programmingLanguage": "OpenDuct workflow",
            }}),
        ),
    };
    vec![
        event("START", started, json!({ "processing_engine": engine })),
        event(kind, ended, facets),
    ]
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use crate::traces::Trace;

    #[test]
    fn a_run_s_id_is_a_uuid_and_the_same_each_time() {
        let id = run_id("wf-1", "0-42");
        assert_eq!(id, run_id("wf-1", "0-42"));
        assert_ne!(id, run_id("wf-1", "0-43"));
        assert_ne!(id, run_id("wf-2", "0-42"));
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(parts[2].starts_with('8') && matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'));
        assert_eq!(time(1_796_060_862_285), "2026-11-30T17:47:42.285Z");
        assert_eq!(owned("w.ws1.", "orders"), "w.ws1.orders");
        assert_eq!(owned("w.ws1.", "w.ws1.orders"), "w.ws1.orders");
        assert_eq!(owned("", "orders"), "orders");
    }

    #[test]
    fn a_run_is_a_start_and_how_it_ended_with_what_it_read_and_wrote() {
        let mut trace = Trace::begin("Fulfil an order", &json!({}));
        trace.started = 1_796_060_862_285_000_000;
        let mut record = RunRecord {
            outcome: Outcome::Done,
            steps: Vec::new(),
            ms: 120,
            trace: Some(trace),
            lineage: Lineage {
                inputs: ["topics/orders".to_owned(), "tables/stock".to_owned()].into(),
                outputs: ["topics/shipments".to_owned()].into(),
            },
            goal: None,
            shape_change: None,
        };
        let events = events_of("openduct", "wf-1", "0-42", &record);
        assert_eq!(events.len(), 2);
        let (start, end) = (&events[0], &events[1]);
        assert_eq!(start["eventType"], "START");
        assert_eq!(start["eventTime"], "2026-11-30T17:47:42.285Z");
        assert_eq!(end["eventType"], "COMPLETE");
        assert_eq!(end["eventTime"], "2026-11-30T17:47:42.405Z");
        for event in &events {
            assert_eq!(event["schemaURL"], SPEC);
            assert!(
                event["producer"]
                    .as_str()
                    .unwrap()
                    .starts_with("https://github.com/openductile/openduct/tree/v")
            );
            assert_eq!(event["run"]["runId"], run_id("wf-1", "0-42"));
            assert_eq!(
                event["job"],
                json!({
                    "namespace": "openduct", "name": "Fulfil an order (wf-1)",
                    "facets": { "jobType": { "_producer": PRODUCER, "_schemaURL": JOB_TYPE,
                        "processingType": "STREAMING", "integration": "OPENDUCT", "jobType": "WORKFLOW" } },
                })
            );
            assert_eq!(
                event["inputs"],
                json!([
                    { "namespace": "openduct", "name": "tables/stock" },
                    { "namespace": "openduct", "name": "topics/orders" },
                ])
            );
            assert_eq!(
                event["outputs"],
                json!([{ "namespace": "openduct", "name": "topics/shipments" }])
            );
            assert_eq!(event["run"]["facets"]["processing_engine"]["name"], "OpenDuct");
        }

        record.outcome = Outcome::Failed {
            at: "charge".to_owned(),
            error: "answered 402: the card's own number".to_owned(),
        };
        let failed = &events_of("openduct", "wf-1", "0-42", &record)[1];
        assert_eq!(failed["eventType"], "FAIL");
        let error = &failed["run"]["facets"]["errorMessage"];
        assert_eq!(error["message"], "charge: answered 402");
        assert_eq!(error["programmingLanguage"], "OpenDuct workflow");
        assert!(!failed.to_string().contains("own number"));

        record.trace = None;
        assert!(events_of("openduct", "wf-1", "0-42", &record).is_empty());
    }
}
