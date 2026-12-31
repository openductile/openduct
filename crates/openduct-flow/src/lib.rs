// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! OpenDuct's workflows: what starts a run (a webhook, a schedule, a topic's messages, a person, another workflow's
//! failed run) and the steps it takes - working out fields, deciding (if, switch), going through lists (for_each,
//! list, group, merge), dates and times, calling HTTP APIs and other workflows, answering a webhook's caller,
//! writing to topics, waiting. Fields
//! that compute a value are expressions ([`openduct_expr`]); what configures a step (a URL, a message's text) is text
//! with `=expression` in it.
//!
//! ```
//! use openduct_flow::{DryRun, Event, Outcome, Workflow, run};
//! use openduct_expr::Value;
//!
//! let workflow = Workflow::parse(r#"
//! name: Big orders
//! trigger: webhook
//! steps:
//!   - name: total
//!     set: { amount: "value.qty * value.price" }
//!   - where: "steps.total.amount > 100"
//!   - name: tell
//!     http: { method: POST, url: "https://example.com/hook", json: { text: 'Order of {{ steps.total.amount }}' } }
//! "#).unwrap();
//! let event = Event { value: Value::parse_json(r#"{"qty": 3, "price": 50}"#).unwrap(), details: Value::Null };
//! let record = tokio::runtime::Runtime::new().unwrap().block_on(run(&workflow, &event, &DryRun::default()));
//! assert_eq!(record.outcome, Outcome::Done);
//! ```

#![forbid(unsafe_code)]

pub mod agent; // AI agents
mod ai;
mod ai_fallback; // a second model when the first fails
mod ai_make; // transcribe, make_image, speak
mod ai_media; // a run's files given to a model
mod ai_steps; // more AI steps
pub mod app_files;
pub mod approval; // approvals
pub mod apps;
pub mod browser; // browser
// cron-schedules: schedules at set times, in a time zone.
pub mod calendar;
pub mod canvas; // notes and groups on the canvas
pub mod cases; // kept cases: a workflow tried on inputs with what is expected of each
pub mod catcherr; // failed records tried again later, then handed to a person
pub mod chat; // chat trigger
pub mod computer; // computer use
pub mod contract; // what a workflow takes and answers, for every way in
pub mod data; // data steps: tokens
pub mod databases; // sql databases
pub mod delivery; // what became of a request: not sent, answered, or may have arrived
pub mod devices; // devices on Device Connect, for agents
mod effects;
mod einvoice; // e-invoices: XRechnung, Peppol BIS, Factur-X, ZUGFeRD read
mod email;
mod extra_steps; // steps of modules of their own: chat messages
pub mod http_step; // the http step: an app's sign-in, pages, and more
pub mod intake; // a conversation that fills in fields: the model reads, rules decide
pub mod ip_range; // webhook guards: the addresses allowed to call a webhook, and trusted proxies
pub mod keep_values; // Keep nothing: what the installation keeps of its runs' values
pub mod mcp; // MCP
// forms-and-resume
pub mod budget; // money caps: an agent's max_cost, a workflow's budget per run and per day
pub mod file_schema; // the JSON Schema of a workflow file, for editors
pub mod files; // files
pub mod forms;
pub mod guard; // text checked: personal data masked, words, links, topics, JSON refused
pub mod ldap; // LDAP directories
pub mod lineage;
pub mod mailbox; // messaging
pub mod masking; // personal data and secrets of a known shape masked in requests to a model, put back in its answer
mod messenger_wait; // send and wait in a messenger
/// An approval answered by a press in the chat: the presses a messenger sends back, read and checked by the studio.
pub use messenger_wait::in_chat;
pub mod meters;
mod model;
pub mod own_api; // the openduct step: the studio's own API from a workflow
pub mod preflight; // what to look at before a workflow goes live
mod preview;
pub mod prices; // what a run cost: its tokens times the price list the installation's admin sets
pub mod pricing; // the price step: a cart priced by a business's own rules, and quotes kept
mod retrieval; // retrieval
mod run;
pub mod run_events; // log streaming: each finished run, for the studio's log streams
pub mod runner;
pub mod runs; // where failed runs go, what a history keeps and shows, a run's own data, time saved
mod schema; // more AI steps: JSON schemas a model's answer must meet
pub mod script_runtime; // steps on this machine's Python and Node.js, with packages
pub mod send_guard; // a development or test workspace's runs reach only its test list
pub mod sending; // e-mail sent once, through any provider; bounces and complaints suppressed
pub mod shape_change; // a field the workflow reads that went missing or changed kind, caught
pub mod sheet; // a workflow's handover sheet, made from its file
pub mod shell; // command and SSH
pub mod storage; // storage
pub mod switched_off; // the steps a workflow's own settings switch off, found without running it
pub mod tables; // data tables
mod template;
pub mod to_formulas; // a file written with {{ }}, as formulas
mod tool; // MCP
pub mod traces; // OpenTelemetry traces // OpenLineage
pub mod unsaid; // the secrets a run was handed, taken out of what it says when something fails
pub mod usage; // what a run used, and what runs are going: the installation's usage and activity
pub mod variables; // a workspace's variables
// forms-and-resume
pub mod journal; // a run's steps kept as it goes, for a run cut short to go on from where it was
pub mod waits;
pub mod watch; // the run that should have started and did not
pub mod web; // web
pub mod working_hours; // a workspace's working days and hours, for waits counted in them
mod yaml;

pub use agent::LogMemory; // AI agents
pub use ai::{models_in, models_request};
pub use ai_steps::AiStep; // more AI steps
pub use apps::{Credential, MASK};
pub use effects::Memory; // AI agents
pub use effects::{
    Files, Live, MAX_ANSWER, Scripts, Secrets, Variables, Workflows, private, workspace_prefix,
    workspace_topic,
};
pub use model::AppTrigger; // app triggers
pub use model::HookStream; // a webhook's answer as it is written
pub use model::{AfterFailure, Idempotency, KeyFormula, MAX_KEY_CHARS}; // a webhook's repeats taken as one
pub use model::{App, Body, Email, Http, Kind, MAX_STEPS, MAX_WAIT, Step, Trigger, Workflow, duration, slug};
// What a workflow file may say, as the reader takes it: a file's settings, its triggers, its kinds of step, and what
// every step may say (`file_schema` writes them out for editors).
pub use model::{
    COMMON as STEP_SETTINGS, KINDS as STEP_KINDS, SETTINGS as WORKFLOW_SETTINGS, TRIGGER_NAMES,
    TRIGGERS as TRIGGER_KINDS,
};
pub use model::{Formula, Gather, Lane}; // a sender's events gathered, one run at a time
pub use model::{MAX_RESPOND_WITHIN, RESPOND_WITHIN, Respond}; // the respond step
pub use model::{MAX_TRIGGERS, Named, sample_of, test_details}; // several triggers on one workflow
pub use own_api::Studio; // the openduct step
pub use preview::Preview;
pub use run::{
    DryRun, Effects, EmailRequest, Event, HttpRequest, MAX_ITEMS, MAX_RESULT, Outcome, RunRecord,
    ScriptRequest, SqlRequest, StepRecord, run,
};
pub use runner::polling::{Newest, newest}; // a test on the newest item an app trigger finds
pub use template::{Format, Template, as_text, is_worked_out};
pub use tool::{Input, InputKind, MAX_INPUTS, MAX_TOOL_TIME, TOOL_TIME, Tool, tool_name_ok}; // MCP

/// A workflow file's YAML (or JSON) as the JSON a workflow is kept as.
pub fn yaml_to_json(text: &str) -> Result<serde_json::Value, String> {
    yaml::to_json(text)
}
