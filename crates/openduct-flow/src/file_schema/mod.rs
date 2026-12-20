// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The JSON Schema (draft-07) of a workflow file: what an editor checks and completes a file with as it is written,
//! printed by `openduct schema workflow`.
//!
//! It is written from the reader's own lists, so it says what the reader takes: a file's settings
//! ([`crate::WORKFLOW_SETTINGS`] and [`crate::runs::SETTINGS`]), its triggers ([`crate::TRIGGER_KINDS`]), its kinds of
//! step ([`crate::STEP_KINDS`] and the model steps of [`crate::apps::APPS`]) and what every step may say
//! ([`crate::STEP_SETTINGS`]); and from each app's definition ([`crate::app_files`]): its actions, their inputs and
//! which are needed, its sign-ins and its triggers. Where a step holds steps of its own ([`HELD`]) those are checked
//! and completed too. A built-in step's own settings are left open: `openduct workflow check` reads them.
//!
//! [`check`] reads a file against the schema with OpenDuct's own schema checker, which is how the tests hold every
//! template to it.

mod apps;
#[cfg(test)]
mod tests;

use serde_json::{Map, Value as Json, json};

/// The draft of JSON Schema the schema is written in: the one editors' YAML and JSON support reads best.
pub const DRAFT: &str = "http://json-schema.org/draft-07/schema#";

/// Each setting a file may say at its top, in a line: what an editor shows beside it.
pub const SETTINGS_SAID: &[(&str, &str)] = &[
    ("name", "The workflow's name: 1 to 100 characters."),
    (
        "id",
        "Its id: letters, digits and '-', at most 64. Made from the name when left out.",
    ),
    (
        "language",
        "The language of its expressions when it says no format (cel unless said).",
    ),
    (
        "format",
        "2: what is between {{ and }} is a formula. A file written now says format: 2.",
    ),
    (
        "trigger",
        "What starts a run: manual (by hand, the default), webhook, schedule, topic, form, failed, chat, a \
         database's new rows, storage, a feed, a mailbox, or an app's own trigger under the app's id.",
    ),
    (
        "triggers",
        "Several ways in, in place of trigger: a list of up to 10, each with its own name and trigger \
         ({ name: nightly, trigger: { schedule: ... } }); each run says which started it (trigger.name).",
    ),
    (
        "steps",
        "The steps, run in order. Each holds one kind of step (set, if, http, an app's id, ...) and may say name, \
         retry, on_error, idempotency_key, undo and off.",
    ),
    ("description", "What it does, in a few sentences."),
    ("category", "A word that groups it with others."),
    ("runs_at_once", "How many of its runs go at once."),
    (
        "expect_run_every",
        "How often it runs at the least, as 6h or 1d: a run that does not start in time is said.",
    ),
    (
        "sample",
        "The event a test run starts on, as the trigger gives it: what openduct workflow test runs.",
    ),
    (
        "timeout",
        "How long a run may take before it is stopped and failed, as 30s, 10m or 2h.",
    ),
    (
        "looked_at",
        "The reminders before it goes live that were looked at and set aside.",
    ),
    (
        "tool",
        "Offered to AI assistants as a tool of the workspace's MCP server: its name, description and inputs.",
    ),
    (
        "contract",
        "What it takes and answers, held for every way in (run_workflow, webhook, form, MCP): input (each field's \
         type, required, choices, format), answer or outcomes (the fields an answer must have), strict (true: input \
         fields it does not name are refused).",
    ),
    ("notes", "Notes on the canvas. Never read by a run."),
    ("groups", "Groups of steps on the canvas. Never read by a run."),
    ("on_failure", "The id of a workflow its failed runs are sent to."),
    (
        "catcherr",
        "Failed records tried again later, then handed to a person: {run_again: {times: 3, first: 5m, most: 2h}, \
         alert: {oldest_over: 30m}}.",
    ),
    (
        "keep_runs",
        "What its history keeps: {for: 30d, most: 1000, successful: all or steps, failed, by_hand}.",
    ),
    ("hide_values", "true: its runs are shown without their values."),
    ("time_saved", "What one run saves a person, as 5m."),
    ("goal", "What it is for, with a number each run is held to."),
    (
        "cases",
        "Kept cases: inputs it is tried on, each with what is expected. openduct workflow test --cases runs them.",
    ),
    (
        "budget",
        "The most its model calls may cost: {per_run: 0.50, per_day: 20}.",
    ),
    (
        "on_shape_change",
        "What a run does when a field the workflow reads is gone from a step's answer, or changed kind: stop, note \
         or off. Left out: stop when a step after it writes, note otherwise.",
    ),
    (
        "on",
        "In a file pushed to a studio: true turns the workflow on, false turns it off; left out, it stays as it is.",
    ),
];

/// What every step may say besides its kind, in a line each.
pub const STEP_SETTINGS_SAID: &[(&str, &str)] = &[
    (
        "name",
        "The step's name: letters, digits and '_', starting with a letter. Later steps read its result as \
         steps.<name>.",
    ),
    (
        "retry",
        "How often it is tried, and the first wait: {attempts: 3, wait: 2s} (1 to 10 attempts).",
    ),
    (
        "on_error",
        "stop (the default): a failure fails the run. continue: the next step runs.",
    ),
    (
        "idempotency_key",
        "false: an http step's or an app action's POST or PATCH carries no Idempotency-Key.",
    ),
    (
        "undo",
        "A step, or a list of up to 5, run when a later step makes the run fail.",
    ),
    ("off", "true: the step is switched off and the run goes past it."),
    (
        "on_shape_change",
        "For this step's answer, in place of the workflow's: stop, note or off.",
    ),
];

/// Each built-in kind of step: its name in the studio, and the page of the documentation that says how to use it.
pub const STEPS_SAID: &[(&str, &str, &str)] = &[
    ("set", "Set fields", "docs/studio.md"),
    ("where", "Filter (only if)", "docs/studio.md"),
    ("if", "Branch (if / else)", "docs/studio.md"),
    ("for_each", "Loop (for each)", "docs/studio/flow-control.md"),
    ("parallel", "Branches at once", "docs/studio/flow-control.md"),
    ("repeat", "Repeat until good", "docs/studio/flow-control.md"),
    ("rounds", "Rounds of changes", "docs/studio/forms.md"),
    ("http", "HTTP request", "docs/studio/http.md"),
    ("lookup", "Look up a file", "docs/studio.md"),
    (
        "postgres",
        "Query a database (PostgreSQL)",
        "docs/studio/sql-databases.md",
    ),
    ("javascript", "Code: JavaScript", "docs/studio/code-steps.md"),
    ("python", "Code: Python", "docs/studio/code-steps.md"),
    ("email", "Send an e-mail", "docs/studio/email-and-messengers.md"),
    (
        "suppression",
        "Suppression list",
        "docs/studio/email-and-messengers.md",
    ),
    ("switch", "Switch (several ways)", "docs/studio/flow-control.md"),
    ("merge", "Merge", "docs/studio/data-steps.md"),
    (
        "list",
        "List tools (keep, sort, de-duplicate, limit)",
        "docs/studio.md",
    ),
    ("group", "Group and summarise", "docs/studio.md"),
    ("respond", "Respond to webhook", "docs/studio/triggers.md"),
    ("run_workflow", "Run a workflow", "docs/extending.md"),
    ("datetime", "Date and time", "docs/studio/data-steps.md"),
    ("topic", "Write to a topic", "docs/studio.md"),
    ("wait", "Wait", "docs/studio/forms.md"),
    ("stop", "Stop", "docs/studio.md"),
    ("classify", "Classify text", "docs/ai-steps.md"),
    ("extract", "Extract fields", "docs/ai-steps.md"),
    ("summarise", "Summarise", "docs/ai-steps.md"),
    ("sentiment", "Sentiment", "docs/ai-steps.md"),
    ("agent", "AI agent", "docs/studio/ai-agents.md"),
    ("memory", "Agent memory", "docs/studio/ai-agents.md"),
    ("guard", "Guard a text", "docs/ai-steps.md"),
    ("mcp", "MCP tool", "docs/studio/mcp.md"),
    (
        "device_connect",
        "Call a device (Device Connect)",
        "docs/connectors/device_connect.md",
    ),
    ("split_text", "Split text", "docs/studio/documents.md"),
    ("vector_store", "Vector store", "docs/studio/documents.md"),
    ("ask_documents", "Ask your documents", "docs/studio/documents.md"),
    ("form", "Ask with a form", "docs/studio/forms.md"),
    ("approval", "Ask for approval", "docs/studio/forms.md"),
    ("table", "Data table", "docs/studio/data-tables.md"),
    ("state", "Keep between runs", "docs/studio/data-tables.md"),
    ("extract_file", "Extract from a file", "docs/studio/files.md"),
    ("convert", "Convert to a file", "docs/studio/files.md"),
    ("file_details", "File details", "docs/studio/files.md"),
    ("share_file", "Share a file by link", "docs/studio/files.md"),
    ("picture", "Change a picture", "docs/studio/pictures.md"),
    ("read_einvoice", "Read an e-invoice", "docs/studio/e-invoices.md"),
    (
        "intake",
        "Fill in fields by conversation",
        "docs/studio/intake.md",
    ),
    ("computer", "Use a computer", "docs/studio/computer-use.md"),
    ("mysql", "MySQL", "docs/studio/sql-databases.md"),
    ("sqlserver", "SQL Server", "docs/studio/sql-databases.md"),
    ("mongodb", "MongoDB", "docs/studio/mongodb.md"),
    ("ldap", "LDAP directory", "docs/studio/ldap.md"),
    (
        "storage",
        "Files on a server or a folder",
        "docs/studio/storage.md",
    ),
    ("compress", "Zip and unzip", "docs/studio/storage.md"),
    ("redis", "Redis", "docs/studio/storage.md"),
    ("browser", "Use a browser", "docs/studio/browser.md"),
    ("web", "Read a web page", "docs/studio/web-pages.md"),
    ("mailbox", "Mailbox (IMAP)", "docs/studio/email-and-messengers.md"),
    ("command", "Run a command", "docs/studio/commands.md"),
    ("ssh", "Run a command over SSH", "docs/studio/commands.md"),
    ("jwt", "JSON Web Token", "docs/studio/data-steps.md"),
    ("markdown", "Markdown and HTML", "docs/studio/data-steps.md"),
    ("compare", "Compare lists", "docs/studio/data-steps.md"),
    ("only_new", "Only new items", "docs/studio/data-steps.md"),
    ("match", "Find the row people meant", "docs/studio/data-steps.md"),
    ("invoice_check", "Check an invoice", "docs/studio/e-invoices.md"),
    (
        "email_check",
        "Check e-mail addresses",
        "docs/studio/data-steps.md",
    ),
    ("price", "Price a cart by rules", "docs/studio/pricing.md"),
    ("run_data", "Save with the run", "docs/studio/data-steps.md"),
    ("chat_message", "Chat message", "docs/studio/chat.md"),
    ("openduct", "The studio's own API", "docs/studio.md"),
    ("ai", "Ask AI", "docs/ai-steps.md"),
    ("embed", "Embed text", "docs/ai-steps.md"),
    ("transcribe", "Transcribe audio", "docs/ai-steps.md"),
    ("make_image", "Make a picture", "docs/ai-steps.md"),
    ("make_video", "Make a video", "docs/ai-steps.md"),
    ("speak", "Read a text aloud", "docs/ai-steps.md"),
];

/// Each kind of trigger: what starts a run, and the page of the documentation that says how to use it.
pub const TRIGGERS_SAID: &[(&str, &str, &str)] = &[
    (
        "manual",
        "By hand (or from another workflow)",
        "docs/studio/triggers.md",
    ),
    (
        "webhook",
        "A request to the workflow's own address",
        "docs/studio/triggers.md",
    ),
    (
        "schedule",
        "At an interval, or at set times",
        "docs/studio/triggers.md",
    ),
    (
        "topic",
        "Each message written to a topic",
        "docs/studio/triggers.md",
    ),
    ("form", "A form filled in", "docs/studio/forms.md"),
    (
        "failed",
        "Another workflow's failed runs",
        "docs/studio/triggers.md",
    ),
    ("chat", "A chat's messages", "docs/studio/chat.md"),
    (
        "postgres",
        "New or changed rows of a PostgreSQL table",
        "docs/studio/sql-databases.md",
    ),
    (
        "mysql",
        "New or changed rows of a MySQL table",
        "docs/studio/sql-databases.md",
    ),
    (
        "sqlserver",
        "New or changed rows of a SQL Server table",
        "docs/studio/sql-databases.md",
    ),
    (
        "storage",
        "New or changed files in storage",
        "docs/studio/storage.md",
    ),
    ("redis", "Redis messages or keys", "docs/studio/storage.md"),
    (
        "feed",
        "New items of a feed (RSS or Atom)",
        "docs/studio/web-pages.md",
    ),
    (
        "mailbox",
        "New mail in a mailbox (IMAP)",
        "docs/studio/email-and-messengers.md",
    ),
    (
        "device_connect",
        "Events of devices (Device Connect)",
        "docs/connectors/device_connect.md",
    ),
];

/// Where a step holds steps of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// A list of steps.
    List,
    /// Names, each with its list of steps (a parallel step's branches).
    Named,
    /// A list of records, each with its list of steps under `steps` (a switch's cases).
    Records,
    /// A list of names, or records with a name, a description and their steps (a classify step's categories).
    Labels,
}

/// The settings of a step that hold steps, as the reader reads them.
pub const HELD: &[(&str, &[(&str, Held)])] = &[
    ("if", &[("then", Held::List), ("else", Held::List)]),
    ("for_each", &[("steps", Held::List)]),
    ("repeat", &[("steps", Held::List)]),
    ("rounds", &[("steps", Held::List)]),
    ("parallel", &[("branches", Held::Named)]),
    ("switch", &[("cases", Held::Records), ("default", Held::List)]),
    (
        "classify",
        &[("categories", Held::Labels), ("default", Held::List)],
    ),
    ("sentiment", &[("labels", Held::Labels)]),
];

/// The schema of a workflow file: every app this program knows (those it carries, and those added) included.
#[must_use]
pub fn workflow() -> Json {
    let mut definitions = Map::new();
    definitions.insert("steps".to_owned(), steps_schema());
    let step = step_schema(&mut definitions);
    definitions.insert("step".to_owned(), step);
    let trigger = trigger_schema(&mut definitions);
    definitions.insert("trigger".to_owned(), trigger);
    let mut properties = Map::new();
    for (name, said) in SETTINGS_SAID {
        properties.insert((*name).to_owned(), setting(name, said));
    }
    json!({
        "$schema": DRAFT,
        "title": format!("OpenDuct workflow file ({})", env!("CARGO_PKG_VERSION")),
        "description": "A workflow: what starts it, and its steps. Written by openduct schema workflow from the \
                        workflow reader's own lists and the apps' definitions; openduct workflow check reads \
                        everything the schema leaves open.",
        "type": "object",
        "required": ["name"],
        "properties": properties,
        "additionalProperties": false,
        "definitions": definitions,
    })
}

/// How a workflow file (as JSON, its YAML read) misses `schema`, each mismatch with where it is.
pub fn check(schema: &Json, file: &Json) -> Result<(), Vec<String>> {
    crate::schema::validate_file(schema, file)
}

/// The schema of one of a file's top settings.
fn setting(name: &str, said: &str) -> Json {
    let mut out = match name {
        "name" => json!({ "type": "string", "minLength": 1, "maxLength": 100 }),
        "id" => json!({ "type": "string", "pattern": "^[A-Za-z0-9-]{1,64}$" }),
        "format" => json!({ "enum": [2, null] }),
        "language" | "description" | "category" | "timeout" | "expect_run_every" | "on_failure" => {
            json!({ "type": ["string", "null"] })
        }
        "runs_at_once" => {
            json!({ "type": ["integer", "null"], "minimum": 1, "maximum": crate::runner::MAX_RUNS_AT_ONCE })
        }
        "hide_values" | "on" => json!({ "type": ["boolean", "null"] }),
        "on_shape_change" => json!({ "enum": ["stop", "note", "off", null] }),
        "contract" => json!({ "type": ["object", "null"] }),
        "trigger" => json!({ "allOf": [{ "$ref": "#/definitions/trigger" }] }),
        "steps" => json!({ "allOf": [{ "$ref": "#/definitions/steps" }] }),
        _ => json!({}),
    };
    if let Some(fields) = out.as_object_mut() {
        fields.insert("description".to_owned(), json!(said));
    }
    out
}

/// A list of steps, or nothing (none yet).
fn steps_schema() -> Json {
    json!({ "type": ["array", "null"], "items": { "$ref": "#/definitions/step" } })
}

/// A step: what every step may say, and exactly one kind - a built-in one, a model's or an app's.
fn step_schema(definitions: &mut Map<String, Json>) -> Json {
    let mut properties = Map::new();
    for (name, said) in STEP_SETTINGS_SAID {
        properties.insert((*name).to_owned(), step_setting(name, said));
    }
    let mut kinds: Vec<String> = Vec::new();
    for kind in crate::STEP_KINDS {
        let id = format!("kind-{kind}");
        definitions.insert(id.clone(), built_in(kind));
        properties.insert(
            (*kind).to_owned(),
            json!({ "$ref": format!("#/definitions/{id}") }),
        );
        kinds.push((*kind).to_owned());
    }
    for (kind, schema) in apps::model_steps() {
        if properties.contains_key(&kind) {
            continue;
        }
        let id = format!("kind-{kind}");
        definitions.insert(id.clone(), schema);
        properties.insert(kind.clone(), json!({ "$ref": format!("#/definitions/{id}") }));
        kinds.push(kind);
    }
    for (app, schema) in apps::app_steps() {
        if properties.contains_key(&app) {
            continue;
        }
        let id = format!("app-{app}");
        definitions.insert(id.clone(), schema);
        properties.insert(app.clone(), json!({ "$ref": format!("#/definitions/{id}") }));
        kinds.push(app);
    }
    let one_of: Vec<Json> = kinds.iter().map(|k| json!({ "required": [k] })).collect();
    json!({
        "type": "object",
        "description": "A step: one kind (set, if, http, an app's id, ...) holding its settings, and what every \
                        step may say beside it.",
        "properties": properties,
        "additionalProperties": false,
        "oneOf": one_of,
    })
}

/// The schema of a setting every step may say.
fn step_setting(name: &str, said: &str) -> Json {
    let mut out = match name {
        "name" => json!({ "type": "string", "pattern": "^[A-Za-z][A-Za-z0-9_]{0,63}$" }),
        "retry" => json!({
            "type": "object",
            "properties": {
                "attempts": { "type": "integer", "minimum": 1, "maximum": 10 },
                "wait": { "type": "string" },
            },
            "required": ["attempts"],
        }),
        "on_error" => json!({ "enum": ["stop", "continue", null] }),
        "on_shape_change" => json!({ "enum": ["stop", "note", "off", null] }),
        "idempotency_key" | "off" => json!({ "type": "boolean" }),
        "undo" => json!({
            "type": ["object", "array", "null"],
            "items": { "$ref": "#/definitions/step" },
            "if": { "type": "object" },
            "then": { "$ref": "#/definitions/step" },
        }),
        _ => json!({}),
    };
    if let Some(fields) = out.as_object_mut() {
        fields.insert("description".to_owned(), json!(said));
    }
    out
}

/// What a built-in kind's settings are said to be: its name in the studio, and where it is documented.
fn said_of(kind: &str) -> String {
    match STEPS_SAID.iter().find(|(k, _, _)| *k == kind) {
        Some((_, label, page)) => format!("{label}. See {page}, or openduct reference {kind}."),
        None => format!("See openduct reference {kind}."),
    }
}

/// A built-in kind of step: its settings open (the reader checks them), but for the steps it holds.
fn built_in(kind: &str) -> Json {
    let mut out = Map::new();
    out.insert("description".to_owned(), json!(said_of(kind)));
    if let Some((_, held)) = HELD.iter().find(|(k, _)| *k == kind) {
        let mut properties = Map::new();
        for (setting, how) in *held {
            properties.insert((*setting).to_owned(), held_schema(*how));
        }
        out.insert("properties".to_owned(), Json::Object(properties));
    }
    Json::Object(out)
}

/// The schema of a setting that holds steps.
fn held_schema(how: Held) -> Json {
    let list = json!({ "$ref": "#/definitions/steps" });
    match how {
        Held::List => list,
        Held::Named => json!({ "type": "object", "additionalProperties": list }),
        Held::Records => json!({
            "type": "array",
            "items": { "type": "object", "properties": { "steps": list } },
        }),
        Held::Labels => json!({
            "type": "array",
            "items": {
                "anyOf": [
                    { "type": "string" },
                    {
                        "type": "object",
                        "properties": { "name": { "type": "string" }, "description": {}, "steps": list },
                        "additionalProperties": false,
                    },
                ],
            },
        }),
    }
}

/// What starts a run: a trigger's name alone, or one kind - a built-in one, or an app's - holding its settings.
fn trigger_schema(definitions: &mut Map<String, Json>) -> Json {
    let mut properties = Map::new();
    let mut kinds = Vec::new();
    for kind in crate::TRIGGER_KINDS {
        let said = match TRIGGERS_SAID.iter().find(|(k, _, _)| k == kind) {
            Some((_, label, page)) => format!("{label}. See {page}."),
            None => String::new(),
        };
        properties.insert(
            (*kind).to_owned(),
            json!({ "type": ["object", "null"], "description": said }),
        );
        kinds.push((*kind).to_owned());
    }
    for (app, schema) in apps::app_triggers() {
        if properties.contains_key(&app) {
            continue;
        }
        let id = format!("trigger-{app}");
        definitions.insert(id.clone(), schema);
        properties.insert(app.clone(), json!({ "$ref": format!("#/definitions/{id}") }));
        kinds.push(app);
    }
    let one_of: Vec<Json> = kinds.iter().map(|k| json!({ "required": [k] })).collect();
    json!({
        "description": SETTINGS_SAID.iter().find(|(k, _)| *k == "trigger").map(|(_, s)| *s),
        "type": ["string", "object"],
        "if": { "type": "string" },
        "then": { "enum": crate::TRIGGER_NAMES },
        "else": { "properties": properties, "additionalProperties": false, "oneOf": one_of },
    })
}
