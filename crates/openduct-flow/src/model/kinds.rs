// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading the steps that reach outside a workflow's own data: a lookup file, a database, an e-mail, a script.

use openduct_expr::Compiled;
use serde_json::{Map, Value as Json};

use super::{Email, Kind, MAX_PARAMS, MAX_SCRIPT, MAX_SCRIPT_TIME, Reader, SCRIPT_TIME, duration, text};

/// A step's settings, as a record.
fn settings<'a>(body: &'a Json, at: &str) -> Result<&'a Map<String, Json>, String> {
    body.as_object().ok_or_else(|| format!("{at}: a set of settings"))
}

impl Reader {
    /// A step of a module of its own: `openduct` (the studio's own API), `read_einvoice` (an e-invoice read), `intake`
    /// (a conversation that fills in fields), `suppression` (the suppression list kept).
    pub(super) fn extra_step(&self, kind: &str, body: &Json, at: &str) -> Result<Kind, String> {
        // One function called on one device on Device Connect.
        if kind == "device_connect" {
            let step =
                crate::devices::step::read(body, at, |v, a| self.template(v, a), |v, a| self.tree(v, a))?;
            return Ok(Kind::Extra(Box::new(crate::extra_steps::ExtraStep::Device(
                Box::new(step),
            ))));
        }
        if kind == "intake" {
            let step = crate::intake::read(body, at, |v, a| self.template(v, a))?;
            return Ok(Kind::Extra(Box::new(crate::extra_steps::ExtraStep::Intake(
                Box::new(step),
            ))));
        }
        // The workspace's suppression list kept from delivery events, or by hand.
        if kind == "suppression" {
            let step =
                crate::sending::events::read(body, at, |v, a| self.template(v, a), |v, a| self.tree(v, a))?;
            return Ok(Kind::Extra(Box::new(crate::extra_steps::ExtraStep::Suppression(
                Box::new(step),
            ))));
        }
        if kind == "read_einvoice" {
            let step = crate::einvoice::read_step(body, at, |v, a| self.expression(v, a))?;
            return Ok(Kind::Extra(Box::new(crate::extra_steps::ExtraStep::EInvoice(
                Box::new(step),
            ))));
        }
        self.own_api(body, at)
    }

    /// An `openduct` step: the studio's own API.
    fn own_api(&self, body: &Json, at: &str) -> Result<Kind, String> {
        let readers = crate::own_api::Readers {
            template: |v: &Json, at: &str| self.template(v, at),
            tree: |v: &Json, at: &str| self.tree(v, at),
        };
        let step = crate::own_api::read(body, at, &readers)?;
        Ok(Kind::Extra(Box::new(crate::extra_steps::ExtraStep::OwnApi(
            Box::new(step),
        ))))
    }

    pub(super) fn lookup(&self, body: &Json, at: &str) -> Result<Kind, String> {
        let s = settings(body, at)?;
        if let Some(k) = s.keys().find(|k| !matches!(k.as_str(), "file" | "where" | "all")) {
            return Err(format!("{at}.{k}: not a setting of lookup (file, where, all)"));
        }
        let file = text(s.get("file")).ok_or_else(|| format!("{at}.file: the file's path, as /rates.csv"))?;
        Ok(Kind::Lookup {
            file: file.to_owned(),
            matching: self.pairs(s.get("where"), &format!("{at}.where"))?,
            all: s.get("all").and_then(Json::as_bool).unwrap_or(false),
        })
    }

    pub(super) fn postgres(&self, body: &Json, at: &str) -> Result<Kind, String> {
        // sql databases: with the settings every SQL step has, it is read as they are.
        if crate::databases::newer(body) {
            return self.database("postgres", body, at);
        }
        let s = settings(body, at)?;
        if let Some(k) = s
            .keys()
            .find(|k| !matches!(k.as_str(), "credential" | "sql" | "params"))
        {
            return Err(format!(
                "{at}.{k}: not a setting of postgres (credential, sql, params)"
            ));
        }
        let credential = text(s.get("credential"))
            .filter(|c| !c.trim().is_empty())
            .ok_or_else(|| format!("{at}.credential: the database's credential"))?
            .to_owned();
        let sql = text(s.get("sql"))
            .filter(|q| !q.trim().is_empty())
            .ok_or_else(|| format!("{at}.sql: the SQL to run, with $1, $2 ... where its values go"))?
            .to_owned();
        if crate::template::is_worked_out(&sql) {
            return Err(format!(
                "{at}.sql: values are not written into SQL: put $1, $2 ... where they go, and the values in \
                 params"
            ));
        }
        let params: Vec<Compiled> = match s.get("params") {
            None | Some(Json::Null) => Vec::new(),
            Some(Json::Array(items)) => items
                .iter()
                .enumerate()
                .map(|(i, v)| self.expression(v, &format!("{at}.params[{i}]")))
                .collect::<Result<_, _>>()?,
            Some(_) => {
                return Err(format!(
                    "{at}.params: a list of expressions, the first for $1, the next for $2 ..."
                ));
            }
        };
        if params.len() > MAX_PARAMS {
            return Err(format!("{at}.params: at most {MAX_PARAMS}"));
        }
        Ok(Kind::Sql {
            credential,
            sql,
            params,
        })
    }

    /// A `mysql` or `sqlserver` step, or a newer `postgres` one (see [`crate::databases`]).
    pub(super) fn database(&self, kind: &str, body: &Json, at: &str) -> Result<Kind, String> {
        let query = crate::databases::parse(kind, body, at, &|v, a| self.expression(v, a))?;
        Ok(Kind::Database(Box::new(query)))
    }

    pub(super) fn email(&self, body: &Json, at: &str) -> Result<Kind, String> {
        const FIELDS: &[&str] = &[
            "credential",
            "to",
            "cc",
            "bcc",
            "reply_to",
            "subject",
            "text",
            "html",
            "attachments", // files
        ];
        let s = settings(body, at)?;
        let known = |k: &str| FIELDS.contains(&k) || crate::sending::EMAIL_SETTINGS.contains(&k);
        if let Some(k) = s.keys().find(|k| !known(k)) {
            return Err(format!(
                "{at}.{k}: not a setting of email ({}, {})",
                FIELDS.join(", "),
                crate::sending::EMAIL_SETTINGS.join(", ")
            ));
        }
        let credential = text(s.get("credential"))
            .filter(|c| !c.trim().is_empty())
            .ok_or_else(|| format!("{at}.credential: the mail server's credential, or the provider's"))?
            .to_owned();
        // A provider, a key sent once, a provider's template (which may hold its subject and its words).
        let readers = crate::sending::Readers {
            template: |v: &Json, a: &str| self.template(v, a),
            tree: |v: &Json, a: &str| self.tree(v, a),
        };
        let sending = crate::sending::read(s, at, true, &readers)?;
        let template = |name: &str| {
            s.get(name)
                .map(|v| self.template(v, &format!("{at}.{name}")))
                .transpose()
        };
        let to = template("to")?.ok_or_else(|| format!("{at}.to: who it goes to"))?;
        let templated = sending.template.is_some();
        let subject = match template("subject")? {
            Some(subject) => subject,
            None if templated => crate::Template::text(""),
            None => return Err(format!("{at}.subject: its subject")),
        };
        let (body, html) = (template("text")?, template("html")?);
        if body.is_none() && html.is_none() && !templated {
            return Err(format!("{at}: text, html or both"));
        }
        Ok(Kind::Email(Email {
            credential,
            to,
            cc: template("cc")?,
            bcc: template("bcc")?,
            reply_to: template("reply_to")?,
            subject,
            text: body,
            html,
            attachments: self.attachments(s.get("attachments"), at)?, // files
            sending: Box::new(sending),
        }))
    }

    /// The sending settings of an app's step whose action sends e-mail: `once`, `once_for`, `on_suppressed`.
    pub(super) fn app_sending(
        &self,
        action: &crate::app_files::Action,
        s: &Map<String, Json>,
        at: &str,
    ) -> Result<Option<Box<crate::sending::Settings>>, String> {
        crate::sending::of_app(action, s, at, |v, a| self.template(v, a), |v, a| self.tree(v, a))
    }

    pub(super) fn script(&self, kind: &str, body: &Json, at: &str) -> Result<Kind, String> {
        let (code, time) = match body {
            Json::String(code) => (code.as_str(), None),
            Json::Object(s) => {
                // data tables: `state`; steps on this machine's interpreter: runtime, packages, memory, sample
                if let Some(k) = s.keys().find(|k| {
                    !matches!(k.as_str(), "code" | "timeout" | "state")
                        && !crate::script_runtime::SETTINGS.contains(&k.as_str())
                }) {
                    return Err(format!(
                        "{at}.{k}: not a setting of {kind} (code, timeout, state, runtime, packages, memory, sample)"
                    ));
                }
                (text(s.get("code")).unwrap_or_default(), text(s.get("timeout")))
            }
            _ => ("", None),
        };
        // data tables: the workflow's state given to the script, and what it leaves there kept.
        let state = match body.get("state") {
            None | Some(Json::Null) => false,
            Some(Json::Bool(b)) => *b,
            Some(_) => {
                return Err(format!(
                    "{at}.state: true, to give the script the workflow's state"
                ));
            }
        };
        if code.trim().is_empty() {
            return Err(format!("{at}: the code"));
        }
        if code.len() > MAX_SCRIPT {
            return Err(format!("{at}: at most {} KiB of code", MAX_SCRIPT / 1024));
        }
        let runtime = crate::script_runtime::read(kind, body.as_object(), at)?;
        let (default, most) = match runtime {
            Some(_) => (openduct_script::runtimes::TIME, crate::script_runtime::MOST),
            None => (SCRIPT_TIME, MAX_SCRIPT_TIME),
        };
        let time = match time {
            None => default,
            Some(t) => duration(t).ok_or_else(|| format!("{at}.timeout: as 10s or 1m"))?,
        };
        if time > most || time.is_zero() {
            return Err(format!(
                "{at}.timeout: up to {}",
                if runtime.is_some() { "10m" } else { "60s" }
            ));
        }
        Ok(Kind::Script {
            language: if kind == "javascript" {
                "javascript"
            } else {
                "python"
            },
            code: code.to_owned(),
            time,
            state, // data tables
            runtime: runtime.map(Box::new),
        })
    }
}

/// What a workflow says at its top, besides what it says of its runs ([`crate::runs::SETTINGS`]): the reader takes
/// these and refuses any other.
pub const SETTINGS: &[&str] = &[
    "name",
    "id",
    "language",
    "format",
    "trigger",
    "triggers",
    "steps",
    "description",
    "category",
    "runs_at_once",
    "expect_run_every",
    "sample",
    "timeout",
    "looked_at", // reminders before it goes live, looked at and set aside
    "tool",      // MCP
    "contract",  // what it takes and answers, for every way in
    "notes",
    "groups", // notes and groups on the canvas
];

/// The kinds of trigger: the reader takes these, and an app's own trigger under the app's id, and refuses any other.
pub const TRIGGERS: &[&str] = &[
    "manual",
    "webhook",
    "schedule",
    "topic",
    "form",
    "failed",
    "chat",
    "postgres",
    "mysql",
    "sqlserver",
    "storage",
    "redis",
    "feed",
    "mailbox",
    "device_connect",
];

/// The triggers that may be written as their name alone (`trigger: webhook`), with no settings.
pub const TRIGGER_NAMES: &[&str] = &["manual", "webhook", "failed"];

/// The kinds of step the reader knows besides the apps' (an app's step is its id): a step holds exactly one.
pub const KINDS: &[&str] = &[
    "set",
    "where",
    "if",
    "for_each",
    "parallel", // steps that go at the same time
    "repeat",   // steps tried until good
    "rounds",   // rounds of changes: make, ask, again
    "http",
    "lookup",
    "postgres",
    "javascript",
    "python",
    "email",
    "switch",
    "merge",
    "list",
    "group",
    "respond",
    "run_workflow",
    "datetime",
    "topic",
    "wait",
    "stop",
    // more AI steps
    "classify",
    "extract",
    "summarise",
    "sentiment",
    "agent", // AI agents
    "memory",
    "guard",
    "mcp",           // MCP
    "split_text",    // retrieval
    "vector_store",  // retrieval
    "ask_documents", // retrieval
    // forms-and-resume
    "form",
    "approval",
    "table", // data tables
    "state", // data tables
    // files
    "extract_file",
    "convert",
    "file_details",
    "share_file", // a run's file shared by link
    "picture",    // pictures
    "computer",   // computer use
    "mysql",      // sql databases
    "sqlserver",  // sql databases
    "mongodb",
    "ldap",
    // storage
    "storage",
    "compress",
    "redis",
    "browser",        // browser
    "web",            // web
    "mailbox",        // messaging
    "command",        // command and SSH
    "ssh",            // command and SSH
    "jwt",            // data steps
    "markdown",       // data steps
    "compare",        // data steps
    "only_new",       // data steps
    "match",          // data steps
    "invoice_check",  // data steps
    "email_check",    // data steps
    "price",          // data steps: a cart priced by rules, and quotes kept
    "run_data",       // a run's own data
    "chat_message",   // chat during a run
    "openduct",       // the studio's own API
    "read_einvoice",  // files: an e-invoice read
    "intake",         // a conversation that fills in fields
    "suppression",    // the suppression list kept
    "device_connect", // a device's function called
];

/// The kinds of step read by [`Reader::extra_step`]: each lives in a module of its own.
pub(super) const EXTRA: &[&str] = &[
    "openduct",
    "read_einvoice",
    "intake",
    "suppression",
    "device_connect",
];

/// The JSON-schema type of an app's input kind.
pub(super) fn json_type(kind: &str) -> &'static str {
    match kind {
        "number" => "number",
        "boolean" => "boolean",
        "list" => "array",
        "record" => "object",
        _ => "string",
    }
}
