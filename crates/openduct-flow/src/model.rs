// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow as written - YAML in a file, JSON from the studio - read, checked and compiled: every expression and
//! template compiled, every step named, so a mistake is found before the first event and said with where it is.

use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use openduct_expr::Compiled;
use serde_json::{Map, Value as Json};

use crate::template::Template;

mod agent; // AI agents
mod ai_steps; // more AI steps
mod app_trigger; // app triggers
mod browser; // browser
mod computer; // computer use
mod data; // data steps: jwt, markdown, compare, only_new, match
mod files; // files
mod guard; // guards
mod hook_idempotency; // a webhook's repeats taken as one
mod hook_stream; // a webhook's answer as it is written
mod http;
mod kinds;
mod lane; // a trigger's events lined up by who sent them
mod mailbox; // messaging
mod webhook; // the webhook trigger's settings
pub use kinds::{KINDS, SETTINGS, TRIGGER_NAMES, TRIGGERS};
mod mcp; // MCP
mod merge;
mod more;
pub use hook_idempotency::{AfterFailure, Idempotency, KeyFormula, MAX_KEY_CHARS}; // a webhook's repeats taken as one
pub use hook_stream::HookStream;
pub use lane::{Formula, Gather, Lane}; // a trigger's events lined up by who sent them
pub use more::{MAX_RESPOND_WITHIN, RESPOND_WITHIN, Respond};
mod repeat; // steps tried until good
mod retrieval; // retrieval
mod retry; // a step's tries, and an agent tool's
mod rounds; // rounds of changes: make, ask, again
mod shell; // command and SSH
mod step_more; // a step's fingerprint and its key
mod undo; // what undoes a step
pub(crate) use repeat::Repeat;
mod together; // steps that go at the same time
pub(crate) use together::Branch;
mod trigger; // what starts its runs: one trigger, or several named
pub use trigger::{MAX_TRIGGERS, Named, Trigger, sample_of, test_details};
mod storage; // storage
pub(crate) mod tables; // data tables
mod waits; // forms-and-resume
mod web; // web

pub use app_trigger::AppTrigger; // app triggers
pub(crate) use merge::{Join, Merge, MergeMode, Prefer};
pub use more::duration;
pub(crate) use step_more::StepMore;

/// The most steps a workflow has, branches and loops included.
pub const MAX_STEPS: usize = 200;
/// The longest a `wait` step waits within a run.
pub const MAX_WAIT: Duration = Duration::from_secs(3600);

/// A workflow, ready to run.
#[derive(Debug, Clone)]
pub struct Workflow {
    /// Letters, digits and `-`: names its topics and its group.
    pub id: String,
    pub name: String,
    /// What starts its runs: its one `trigger:` (no name), or each of its `triggers:`, by name - never none.
    pub triggers: Vec<Named>,
    pub steps: Vec<Step>,
    /// How many of its runs go at once on each node (`runs_at_once`, 1 to 50; 1 runs each record after the one
    /// before). Records with the same key always run in order.
    pub runs_at_once: u32,
    /// MCP: offered as a tool (`tool:`), to AI assistants through the studio's MCP server and to agents.
    pub tool: Option<crate::tool::Tool>,
    /// What it takes and answers, held for every way in (`contract:`): [`crate::contract`].
    pub contract: Option<crate::contract::Contract>,
    /// How long a run may take (`timeout: 10m`, at most 3 hours, the most any run takes): one that takes longer is
    /// stopped where it is and fails. Time spent waiting for a form, an approval or a time to come is not counted.
    pub timeout: Option<Duration>,
    /// Where its failed runs go, what its history keeps and shows, the time each run saves (see [`crate::runs`]).
    pub runs: crate::runs::RunSettings,
    /// What each step has besides its kind and its tries, by the step's name.
    pub(crate) more: std::collections::HashMap<String, StepMore>,
    /// The fields its own text reads from each step's answer, watched for a change ([`crate::shape_change`]).
    pub(crate) shape: crate::shape_change::Watch,
    /// policies: the kinds of its steps as written (`http`, `command`, an app's name), nested steps and agents' tools
    /// too (an agent's `browse` tool as `browser`).
    pub kinds: BTreeSet<String>,
}

/// One step.
#[derive(Debug, Clone)]
pub struct Step {
    /// What later steps read its result by: `steps.<name>`.
    pub name: String,
    pub kind: Kind,
    /// Tries in all, for a step that fails; at least 1.
    pub attempts: u32,
    /// The wait before trying again; doubled each time.
    pub retry_wait: Duration,
    /// Whether the run goes on when the step fails at its last try (its result is then `{"error": ...}`).
    pub continue_on_error: bool,
    /// What undoes it, when a later step makes the run fail ([`undo`]): none for most steps.
    pub undo: Vec<Step>,
}

impl Kind {
    /// The lists of steps a step holds and runs itself: a branch's, a loop's, a case's, a parallel step's branches'
    /// (not an AI step's routes).
    pub(crate) fn held(&self) -> Vec<&[Step]> {
        match self {
            Kind::If { then, otherwise, .. } => vec![then, otherwise],
            Kind::ForEach { steps, .. } => vec![steps],
            Kind::Switch { cases, otherwise } => cases
                .iter()
                .map(|c| c.steps.as_slice())
                .chain([otherwise.as_slice()])
                .collect(),
            Kind::Parallel(branches) => branches.iter().map(|b| b.steps.as_slice()).collect(),
            Kind::Repeat(r) => vec![&r.steps],
            _ => Vec::new(),
        }
    }

    /// The same, to change.
    pub(crate) fn held_mut(&mut self) -> Vec<&mut Vec<Step>> {
        match self {
            Kind::If { then, otherwise, .. } => vec![then, otherwise],
            Kind::ForEach { steps, .. } => vec![steps],
            Kind::Switch { cases, otherwise } => cases
                .iter_mut()
                .map(|c| &mut c.steps)
                .chain([otherwise])
                .collect(),
            Kind::Parallel(branches) => branches.iter_mut().map(|b| &mut b.steps).collect(),
            Kind::Repeat(r) => vec![&mut r.steps],
            _ => Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Kind {
    /// A record of fields, each an expression.
    Set(Vec<(String, Compiled)>),
    /// The run goes on only when this is true.
    Where(Compiled),
    If {
        when: Compiled,
        then: Vec<Step>,
        otherwise: Vec<Step>,
    },
    ForEach {
        items: Compiled,
        steps: Vec<Step>,
        /// How many items go at the same time: 1 (one after another, the default) to 10.
        at_once: usize,
    },
    /// Branches of steps that go at the same time ([`together`]).
    Parallel(Vec<Branch>),
    /// Steps tried again until a condition holds ([`repeat`]).
    Repeat(Box<Repeat>),
    Http(Http),
    /// A step that talks to a model (see [`crate::apps`]).
    App(App),
    /// A step that runs an action of an app defined by a file (see [`crate::app_files`]).
    Defined(Defined),
    /// Rows of a lookup file whose columns hold the given text: the first (or every one, with `all`).
    Lookup {
        file: String,
        matching: Vec<(String, Template)>,
        all: bool,
    },
    /// SQL run on a Postgres database, its values passed as parameters ($1, $2 ...), never written into it.
    Sql {
        credential: String,
        sql: String,
        params: Vec<Compiled>,
    },
    /// A JavaScript or Python script: it computes an answer from what it is given, and reaches nothing outside.
    Script {
        language: &'static str,
        code: String,
        time: Duration,
        /// It is given the workflow's state (`state`), and what it leaves there is kept.
        state: bool,
        /// It runs on this machine's Python or Node.js, with packages (see [`crate::script_runtime`]); none: on the
        /// built-in engine.
        runtime: Option<Box<crate::script_runtime::OnMachine>>,
    },
    /// An e-mail, through the mail server a credential names.
    Email(Email),
    /// The steps of the first case whose condition holds; the default's when none does.
    Switch {
        cases: Vec<Case>,
        otherwise: Vec<Step>,
    },
    /// Lists, or records, made one: appended, joined, paired, matched, or the one input that has something.
    Merge(Box<Merge>),
    /// A list's items kept, ordered, made unique and cut short, in that order (each an expression over `item`).
    List(ListOps),
    /// A list's items grouped by a key, each group counted and summed, averaged, its least and greatest found.
    Group(GroupOps),
    /// The answer a webhook's caller gets: a body, or a file.
    Respond(Box<Respond>),
    /// Another workflow of the same workspace, run for a record and its result given back.
    RunWorkflow {
        workflow: String,
        input: Option<Compiled>,
        /// Its key: a second call with the same key and input gets the first answer (contract/once.rs).
        once: Option<crate::contract::Once>,
    },
    /// A time: read, moved, and written in a zone and a form.
    DateTime(DateTimeOps),
    /// A message written to a topic.
    Topic {
        name: String,
        key: Option<Template>,
        value: Tree,
    },
    Wait(Duration),
    /// The run ends here: well, or failed with the reason.
    Stop {
        error: Option<Template>,
    },
    /// An AI step with a task of its own: classify, sentiment, extract, summarise, or `ai` with a schema.
    Ai(Box<crate::ai_steps::AiStep>),
    // AI agents
    /// A model that chooses tools to reach a goal, over several turns (see [`crate::agent`]).
    Agent(Box<crate::agent::Agent>),
    /// MCP: a tool of an MCP server called, or its tools listed (see [`crate::mcp`]).
    Mcp(crate::mcp::McpStep),
    /// Text split into pieces, a vector store's pieces added, found or deleted, an answer from documents.
    Retrieval(crate::retrieval::Retrieval), // retrieval
    /// The run stops here until an answer comes - a form, an approval, a call, a time - and goes on from here.
    Pause(crate::waits::Pause),
    /// Rows of a workspace's data table: got, counted, added, changed, taken away.
    Table(tables::TableStep),
    /// The workflow's own values, kept between its runs.
    State(tables::StateAction),
    /// Rows, a value or text read from a file.
    Extract(crate::files::Extract),
    /// A file made of rows, a value, text or Base64.
    Convert(crate::files::Convert),
    /// A file's details, and the file again - renamed when asked.
    FileDetails(crate::files::Details),
    /// A text checked: personal data masked; words, patterns, links, topics refused (see [`crate::guard`]).
    Guard(Box<crate::guard::GuardStep>),
    /// An agent's conversation read, added to or cleared (see [`crate::agent::memory_step`]).
    Memory(Box<crate::agent::memory_step::MemoryStep>),
    /// A model works a desktop the admin runs, from pictures of it (see [`crate::computer`]).
    Computer(Box<crate::computer::ComputerStep>),
    Database(Box<crate::databases::Query>), // sql databases: MySQL, SQL Server, newer PostgreSQL
    /// A MongoDB collection's documents found, inserted, updated, deleted or aggregated (see [`crate::databases::mongo`]).
    Mongo(Box<crate::databases::mongo::MongoStep>),
    /// A directory's entries searched, added, changed or deleted over LDAP (see [`crate::ldap`]).
    Ldap(Box<crate::ldap::LdapStep>),
    /// Files in a folder or on a server, an archive, or Redis's keys (see [`crate::storage`]).
    Storage(crate::storage::StorageStep),
    /// A page of a real browser opened, acted on and read (see [`crate::browser`]).
    Browser(Box<crate::browser::BrowserStep>),
    /// A page fetched, fields picked out of it, a site crawled, a sitemap or a feed read (see [`crate::web`]).
    Web(Box<crate::web::WebStep>),
    /// A mailbox's messages over IMAP: listed, read, marked, moved, deleted (see [`crate::mailbox`]).
    Mailbox(Box<crate::mailbox::MailboxStep>),
    /// A program run on this machine, or a command on a server over SSH (see [`crate::shell`]).
    Shell(crate::shell::ShellStep),
    /// A JSON Web Token signed, checked or read; Markdown written as HTML and back; two lists compared; only the
    /// items not seen before (see [`crate::data`]).
    Data(Box<crate::data::DataStep>),
    /// A few named values saved with the run, to find its runs by (see [`crate::runs::data`]).
    RunData(crate::runs::data::RunData),
    /// A step of a module of its own: a message in the chat (see [`crate::extra_steps`]).
    Extra(Box<crate::extra_steps::ExtraStep>),
}

/// One case of a switch: its label, its condition, its steps.
#[derive(Debug, Clone)]
pub struct Case {
    pub label: String,
    pub when: Compiled,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone)]
pub struct ListOps {
    pub items: Compiled,
    pub filter: Option<Compiled>,
    pub sort: Option<Compiled>,
    pub descending: bool,
    pub unique: Option<Compiled>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aggregate {
    Sum,
    Average,
    Min,
    Max,
}

#[derive(Debug, Clone)]
pub struct GroupOps {
    pub items: Compiled,
    pub by: Compiled,
    /// Each a field of the group's result: what it is and of which expression.
    pub fields: Vec<(String, Aggregate, Compiled)>,
}

#[derive(Debug, Clone)]
pub struct DateTimeOps {
    pub value: Option<Compiled>,
    pub add: Option<Duration>,
    pub subtract: Option<Duration>,
    pub timezone: Option<String>,
    pub format: Option<String>,
}

/// An e-mail step: each field a template; to, cc and bcc hold addresses separated by commas.
#[derive(Debug, Clone)]
pub struct Email {
    pub credential: String,
    pub to: Template,
    pub cc: Option<Template>,
    pub bcc: Option<Template>,
    pub reply_to: Option<Template>,
    pub subject: Template,
    pub text: Option<Template>,
    pub html: Option<Template>,
    /// Files it carries: each expression a file or a list of files.
    pub attachments: Vec<Compiled>,
    /// The provider it goes through, its key sent once, what a suppressed address does ([`crate::sending`]).
    pub sending: Box<crate::sending::Settings>,
}

/// A step that talks to an app.
#[derive(Debug, Clone)]
pub struct App {
    /// `ai`, `telegram`, `slack`...
    pub app: &'static str,
    /// The credential it uses, by name.
    pub credential: String,
    /// Its fields: text or a formula, or JSON with them as its texts (`messages`).
    pub fields: Vec<(String, Tree)>,
}

/// A step that runs an app's action: the app (by its definition), the action, the credential, and the inputs.
#[derive(Debug, Clone)]
pub struct Defined {
    pub app: &'static crate::app_files::AppDef,
    pub action: String,
    pub credential: String,
    pub inputs: Vec<(String, Tree)>,
    /// An action that sends e-mail: its key sent once, what a suppressed address does ([`crate::sending`]).
    pub sending: Option<Box<crate::sending::Settings>>,
}

#[derive(Debug, Clone)]
pub struct Http {
    /// A credential added to the request, by name: bearer, header or basic, or an app's (to that app's hosts only).
    pub credential: Option<String>,
    pub method: String,
    pub url: Template,
    pub headers: Vec<(String, Template)>,
    pub query: Vec<(String, Template)>,
    pub body: Body,
    pub timeout: Duration,
    /// An answer of 400 or above fails the step (unless false: the answer is the result either way).
    pub fail_on_status: bool,
    /// What its answer's body is made: a file when it is one (auto), always a file, or always text.
    pub response: crate::files::Response,
    pub sample: Option<Json>, // test runs: the answer's body a test run gives, sending nothing
    /// A list read page after page, and a pause after each batch of its requests (see `crate::http_step::pages`).
    pub pages: Option<Box<crate::http_step::pages::Pages>>,
    pub batch: Option<crate::http_step::pages::Batch>,
    /// The server's certificate taken unchecked (`certificate: unchecked`), and a proxy (see `crate::http_step::way`).
    pub certificate_unchecked: bool,
    pub proxy: Option<crate::http_step::way::ProxySetting>,
}

#[derive(Debug, Clone)]
pub enum Body {
    None,
    Json(Tree),
    Text(Template),
    Form(Vec<(String, Template)>),
    /// A file's bytes, with its media type.
    File(Compiled),
    /// A multipart form: text fields and files.
    Multipart(Vec<(String, crate::files::Part)>),
}

/// JSON with templates in its text: what a step sends.
#[derive(Debug, Clone)]
pub enum Tree {
    Literal(Json),
    Template(Template),
    List(Vec<Tree>),
    Record(Vec<(String, Tree)>),
}

impl Workflow {
    /// Reads a workflow file: YAML (JSON is YAML too).
    pub fn parse(text: &str) -> Result<Self, String> {
        let json = crate::yaml::to_json(text)?;
        Self::from_json(&json, None)
    }

    /// Reads a workflow from its JSON form; `id` when the studio keeps it under one.
    pub fn from_json(json: &Json, id: Option<&str>) -> Result<Self, String> {
        let top = json
            .as_object()
            .ok_or("a workflow is a set of settings: name, trigger, steps")?;
        for key in top.keys() {
            if !SETTINGS.contains(&key.as_str()) && !crate::runs::SETTINGS.contains(&key.as_str()) {
                return Err(format!(
                    "{key:?} is not a workflow setting: name, trigger, triggers, steps, description, category, format, language, \
                     runs_at_once, expect_run_every, timeout, sample, looked_at, notes, groups, tool, contract, {}",
                    crate::runs::SETTINGS.join(", ")
                ));
            }
        }
        let name = text(top.get("name"))
            .ok_or("name: the workflow's name")?
            .trim()
            .to_owned();
        if name.is_empty() || name.chars().count() > 100 {
            return Err("name: a name of 1 to 100 characters".to_owned());
        }
        let id = match id
            .map(str::to_owned)
            .or_else(|| text(top.get("id")).map(str::to_owned))
        {
            Some(id) => id,
            None => slug(&name),
        };
        if id.is_empty() || id.len() > 64 || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("id: {id:?} is letters, digits and '-', at most 64"));
        }
        let language = text(top.get("language"))
            .unwrap_or(openduct_expr::DEFAULT)
            .to_owned();
        openduct_expr::language(&language).map_err(|e| format!("language: {e}"))?;
        let mut triggers = trigger::read(top, &id)?;
        crate::watch::expected(top.get("expect_run_every"))?;
        let mut reader = Reader {
            language,
            format: crate::template::Format::read(top.get("format"))?,
            names: HashSet::new(),
            count: 0,
            more: std::collections::HashMap::new(),
            reads: std::cell::RefCell::default(),
            kinds: BTreeSet::new(),
        };
        for (i, named) in triggers.iter_mut().enumerate() {
            hook_idempotency::compile(&mut named.trigger, &|source, at| reader.template(source, at))?; // its key, as written
            let at = named.at(i);
            lane::compile(&mut named.lane, &at, &|source, at| reader.template(source, at))?;
        }
        let mut steps = reader.steps(top.get("steps"), "steps")?;
        crate::canvas::check(top.get("notes"), top.get("groups"), &reader.names)?; // never read by a run
        crate::agent::memory_step::link(&mut steps)?; // memory step: the agent's memory it reaches
        let mut tool = crate::tool::offered(top.get("tool"), &name, &triggers)?; // MCP
        let contract = crate::contract::read(top.get("contract"), tool.as_mut())?;
        // A chat's or a webhook's answer as it is written; steps that wait only where their runs may.
        trigger::checked_with(&triggers, &steps)?;
        let runs_at_once = match top.get("runs_at_once") {
            None | Some(Json::Null) => crate::runner::RUNS_AT_ONCE,
            Some(n) => n
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| (1..=crate::runner::MAX_RUNS_AT_ONCE).contains(n))
                .ok_or_else(|| {
                    format!(
                        "runs_at_once: how many runs go at once, 1 to {}",
                        crate::runner::MAX_RUNS_AT_ONCE
                    )
                })?,
        };
        let timeout = match top.get("timeout") {
            None | Some(Json::Null) => None,
            given => Some(
                text(given)
                    .and_then(duration)
                    .filter(|d| !d.is_zero() && *d <= crate::run::MAX_RUN)
                    .ok_or("timeout: how long a run may take before it is stopped and failed, as 30s, 10m or 2h: at most 3h")?,
            ),
        };
        let runs = crate::runs::read(top, &id, &|source, at| reader.template(source, at))?;
        crate::cases::check(&steps, &runs.cases)?;
        crate::catcherr::check(&triggers, runs.catcherr.as_ref())?;
        if runs.keep.keeps_steps_only() && answers_from_history(&triggers, tool.as_ref()) {
            return Err("keep_runs: a chat's and a tool's answers are read from their runs: keep its successful runs \
                        whole (all)"
                .to_owned());
        }
        Ok(Self {
            id,
            name,
            triggers,
            runs_at_once,
            tool, // MCP
            contract,
            timeout,
            runs,
            shape: crate::shape_change::Watch::read(top, &steps, &reader.more, reader.reads.take())?,
            steps,
            more: reader.more,
            kinds: reader.kinds, // policies
        })
    }
}

/// Whether a workflow's answers to those who call it are read from its runs' history: a chat's, a tool's.
pub(crate) fn answers_from_history(triggers: &[Named], tool: Option<&crate::tool::Tool>) -> bool {
    triggers.iter().any(|t| matches!(t.trigger, Trigger::Chat(_))) || tool.is_some()
}

impl Workflow {
    /// Whether it names its triggers (`triggers:`): its runs say which one started them, in `trigger.name`.
    pub fn several(&self) -> bool {
        self.triggers.iter().any(|t| t.name.is_some())
    }

    /// Its trigger called `name`; with none asked for, its one trigger (`trigger:`).
    pub fn trigger_named(&self, name: Option<&str>) -> Option<&Named> {
        self.triggers.iter().find(|t| t.name.as_deref() == name)
    }

    /// The trigger that started a run, by the run's details: the one its `name` says, or the workflow's one.
    pub fn started_by(&self, details: &openduct_expr::Value) -> Option<&Named> {
        let name = match details {
            openduct_expr::Value::Record(fields) if self.several() => {
                Some(crate::template::as_text(fields.get("name")?))
            }
            _ => None,
        };
        self.trigger_named(name.as_deref())
    }

    /// Its triggers of a kind: those for which `which` is true.
    pub fn triggers_where(&self, which: impl Fn(&Trigger) -> bool) -> impl Iterator<Item = &Named> {
        self.triggers.iter().filter(move |t| which(&t.trigger))
    }

    /// Whether any of its triggers is one `which` is true for.
    pub fn has_trigger(&self, which: impl Fn(&Trigger) -> bool) -> bool {
        self.triggers.iter().any(|t| which(&t.trigger))
    }
}

fn text(v: Option<&Json>) -> Option<&str> {
    v.and_then(Json::as_str)
}

/// A name as an id: small letters, digits and '-'.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(64).collect()
}

/// The longest script, and how long one runs: by default and at most.
const MAX_SCRIPT: usize = 256 * 1024;
const SCRIPT_TIME: Duration = Duration::from_secs(10);
const MAX_SCRIPT_TIME: Duration = Duration::from_secs(60);
/// The most parameters a `postgres` step passes.
const MAX_PARAMS: usize = 100;
/// What every step may say besides its kind.
pub const COMMON: &[&str] = &[
    "name",
    "retry",
    "on_error",
    "idempotency_key",
    "undo",
    "off",
    "on_shape_change",
];

struct Reader {
    language: String,
    /// What is between a field's `{{` and `}}`.
    format: crate::template::Format,
    names: HashSet<String>,
    count: usize,
    /// What each step read has besides its kind and its tries.
    more: std::collections::HashMap<String, StepMore>,
    /// The paths each field read so far reads, by where the field is: what the workflow watches in its answers.
    reads: std::cell::RefCell<crate::shape_change::Reads>,
    /// policies: the kinds of the steps read.
    kinds: BTreeSet<String>,
}

impl Reader {
    fn expression(&self, source: &Json, at: &str) -> Result<Compiled, String> {
        let source = match source {
            Json::String(s) => s.clone(),
            Json::Bool(_) | Json::Number(_) => source.to_string(),
            _ => return Err(format!("{at}: an expression")),
        };
        let read = openduct_expr::compile(&self.language, &source).map_err(|e| format!("{at}: {e}"))?;
        self.reads.borrow_mut().push((at.to_owned(), read.paths()));
        Ok(read)
    }

    fn template(&self, source: &Json, at: &str) -> Result<Template, String> {
        match source {
            Json::String(s) => {
                let read =
                    Template::read(s, &self.language, self.format).map_err(|e| format!("{at}: {e}"))?;
                self.reads.borrow_mut().push((at.to_owned(), read.paths()));
                Ok(read)
            }
            Json::Bool(_) | Json::Number(_) => Ok(Template::text(&source.to_string())),
            _ => Err(format!("{at}: text")),
        }
    }

    fn tree(&self, source: &Json, at: &str) -> Result<Tree, String> {
        Ok(match source {
            Json::String(_) => Tree::Template(self.template(source, at)?),
            Json::Array(items) => Tree::List(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, v)| self.tree(v, &format!("{at}[{i}]")))
                    .collect::<Result<_, _>>()?,
            ),
            Json::Object(fields) => Tree::Record(
                fields
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), self.tree(v, &format!("{at}.{k}"))?)))
                    .collect::<Result<_, String>>()?,
            ),
            other => Tree::Literal(other.clone()),
        })
    }

    fn pairs(&self, source: Option<&Json>, at: &str) -> Result<Vec<(String, Template)>, String> {
        match source {
            None | Some(Json::Null) => Ok(Vec::new()),
            Some(Json::Object(fields)) => fields
                .iter()
                .map(|(k, v)| Ok((k.clone(), self.template(v, &format!("{at}.{k}"))?)))
                .collect(),
            Some(_) => Err(format!("{at}: names and their text")),
        }
    }

    fn steps(&mut self, source: Option<&Json>, at: &str) -> Result<Vec<Step>, String> {
        let items = match source {
            None | Some(Json::Null) => return Ok(Vec::new()),
            Some(Json::Array(items)) => items,
            Some(_) => return Err(format!("{at}: a list of steps")),
        };
        items
            .iter()
            .enumerate()
            .map(|(i, item)| self.step(item, &format!("{at}[{i}]")))
            .collect()
    }

    fn step(&mut self, source: &Json, at: &str) -> Result<Step, String> {
        self.count += 1;
        if self.count > MAX_STEPS {
            return Err(format!("more than {MAX_STEPS} steps"));
        }
        let fields = source
            .as_object()
            .ok_or_else(|| format!("{at}: a step, as {{http: ...}} or {{set: ...}}"))?;
        let kinds: Vec<&String> = fields
            .keys()
            .filter(|k| {
                KINDS.contains(&k.as_str())
                    || crate::apps::app(k).is_some()
                    || crate::app_files::find(k).is_some()
            })
            .collect();
        let [kind] = kinds[..] else {
            return Err(format!("{at}: one of {} in each step", KINDS.join(", ")));
        };
        self.kinds.insert(kind.clone()); // policies
        if let Some(other) = fields.keys().find(|k| {
            !KINDS.contains(&k.as_str())
                && crate::apps::app(k).is_none()
                && crate::app_files::find(k).is_none()
                && !COMMON.contains(&k.as_str())
        }) {
            return Err(format!(
                "{at}.{other}: not a step setting ({})",
                COMMON.join(", ")
            ));
        }
        let name = match text(fields.get("name")) {
            Some(n) => n.to_owned(),
            None => format!("{kind}_{}", self.count),
        };
        let at = format!("{at} ({name})");
        if !name.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            || name.len() > 64
        {
            return Err(format!(
                "{at}: a step's name is letters, digits and '_', starting with a letter"
            ));
        }
        if !self.names.insert(name.clone()) {
            return Err(format!("{at}: another step has this name"));
        }
        let (attempts, retry_wait) = retry::read(fields, &at)?;
        let continue_on_error = match text(fields.get("on_error")) {
            None | Some("stop") => false,
            Some("continue") => true,
            Some(other) => return Err(format!("{at}.on_error: stop or continue, not {other:?}")),
        };
        let body = fields.get(kind.as_str()).unwrap_or(&Json::Null);
        let kind = self.kind(kind, &name, body, &format!("{at}.{kind}"))?;
        together::tried_as_one(fields, &kind, &at)?;
        let undo = self.undo(fields.get("undo"), &format!("{at}.undo"))?;
        repeat::tried_itself(fields, &kind, &at)?;
        self.more
            .insert(name.clone(), step_more::more(fields, &kind, &at)?);
        Ok(Step {
            name,
            kind,
            attempts,
            retry_wait,
            continue_on_error,
            undo,
        })
    }

    fn kind(&mut self, kind: &str, name: &str, body: &Json, at: &str) -> Result<Kind, String> {
        let settings = || body.as_object().ok_or_else(|| format!("{at}: a set of settings"));
        Ok(match kind {
            "set" => {
                let fields = settings()?;
                if fields.is_empty() {
                    return Err(format!("{at}: at least one field"));
                }
                Kind::Set(
                    fields
                        .iter()
                        .map(|(k, v)| Ok((k.clone(), self.expression(v, &format!("{at}.{k}"))?)))
                        .collect::<Result<_, String>>()?,
                )
            }
            "where" => Kind::Where(self.expression(body, at)?),
            "if" => {
                let s = settings()?;
                Kind::If {
                    when: self.expression(s.get("when").unwrap_or(&Json::Null), &format!("{at}.when"))?,
                    then: self.steps(s.get("then"), &format!("{at}.then"))?,
                    otherwise: self.steps(s.get("else"), &format!("{at}.else"))?,
                }
            }
            "for_each" => {
                let s = settings()?;
                let at_once = together::at_once(s, at)?;
                let steps = self.steps(s.get("steps"), &format!("{at}.steps"))?;
                undo::none_inside(&steps, &format!("{at}.steps"), "a loop")?;
                if at_once > 1 {
                    together::goes_alone(&steps, &format!("{at}.steps"))?;
                }
                Kind::ForEach {
                    items: self.expression(s.get("items").unwrap_or(&Json::Null), &format!("{at}.items"))?,
                    steps,
                    at_once,
                }
            }
            "parallel" => self.parallel(body, at)?,
            "repeat" => self.repeat(body, at)?,
            "rounds" => self.rounds(body, at)?,
            "http" => Kind::Http(self.http(settings()?, at)?),
            "lookup" => self.lookup(body, at)?,
            "postgres" => self.postgres(body, at)?,
            "email" => self.email(body, at)?,
            "javascript" | "python" => self.script(kind, body, at)?,
            "switch" => self.switch(body, at)?,
            "merge" => self.merge(body, at)?,
            "list" => self.list_ops(body, at)?,
            "group" => self.group(body, at)?,
            "respond" => self.respond(body, at)?,
            "run_workflow" => self.run_workflow(body, at)?,
            "datetime" => self.datetime(body, at)?,
            // more AI steps
            "classify" | "extract" | "summarise" | "sentiment" => self.ai_step(kind, body, at)?,
            "ai" if body.get("schema").is_some() => self.ai_step(kind, body, at)?,
            "mcp" => self.mcp(body, at)?, // MCP
            "split_text" | "vector_store" | "ask_documents" => self.retrieval(kind, body, at)?, // retrieval
            "table" => self.table(body, at)?, // data tables
            "state" => self.state(body, at)?, // data tables
            "memory" => self.memory_step(body, at)?,
            "guard" => self.guard(body, at)?,
            "computer" => self.computer(body, at)?, // computer use
            "mysql" | "sqlserver" => self.database(kind, body, at)?, // sql databases
            "mongodb" => Kind::Mongo(Box::new(crate::databases::mongo::parse(body, at, &|v, a| {
                self.template(v, a)
            })?)),
            "ldap" => Kind::Ldap(Box::new(crate::ldap::parse(body, at, &|v, a| {
                self.template(v, a)
            })?)),
            "topic" => {
                let s = settings()?;
                let name = text(s.get("name"))
                    .ok_or_else(|| format!("{at}.name: the topic to write"))?
                    .to_owned();
                Kind::Topic {
                    name,
                    key: s
                        .get("key")
                        .map(|k| self.template(k, &format!("{at}.key")))
                        .transpose()?,
                    value: self.tree(
                        s.get("value").unwrap_or(&Json::String("{{ value }}".into())),
                        &format!("{at}.value"),
                    )?,
                }
            }
            "wait" => {
                // forms-and-resume: a wait for a call, until a time, or longer than an hour is kept on the log.
                if let Some(kept) = self.durable_wait(body, at)? {
                    return Ok(kept);
                }
                let written = match body {
                    Json::String(s) => s.as_str(),
                    Json::Object(o) => text(o.get("for")).unwrap_or_default(),
                    _ => "",
                };
                let wait = duration(written).ok_or_else(|| format!("{at}: how long, as 10s or 5m"))?;
                if wait > MAX_WAIT {
                    return Err(format!("{at}: at most 1h within a run"));
                }
                Kind::Wait(wait)
            }
            // forms-and-resume
            "form" | "approval" => self.form_step(kind, body, at)?,
            "stop" => Kind::Stop {
                error: body
                    .get("error")
                    .map(|e| self.template(e, &format!("{at}.error")))
                    .transpose()?,
            },
            "agent" => self.agent(body, at)?, // AI agents
            "extract_file" | "convert" | "file_details" | "share_file" | "picture" => {
                self.file_step(kind, body, at)?
            } // files
            "storage" | "compress" | "redis" => self.storage(kind, body, at)?, // storage
            "browser" => self.browser(body, at)?, // browser
            "web" => self.web(body, at)?,     // web
            "mailbox" => self.mailbox(body, at)?, // messaging
            "command" | "ssh" => self.shell(kind, body, at)?, // command and SSH
            "jwt" | "markdown" | "compare" | "only_new" | "match" | "invoice_check" | "email_check"
            | "price" => {
                self.data_step(kind, name, body, at)? // data steps
            }
            "run_data" => Kind::RunData(crate::runs::data::read(body, at, |v, a| self.template(v, a))?),
            "chat_message" => self.chat_step(body, at)?, // chat during a run
            k if kinds::EXTRA.contains(&k) => self.extra_step(kind, body, at)?, // own API, e-invoices, intake, mail, devices
            other => match (crate::app_files::find(other), crate::apps::app(other)) {
                (Some(def), _) => Kind::Defined(self.defined(def, settings()?, at)?),
                (None, Some(spec)) => Kind::App(self.app(spec, settings()?, at)?),
                (None, None) => return Err(format!("{at}: not a step")),
            },
        })
    }

    /// An app's step: `action` (or the app's default), `credential`, and the action's inputs.
    fn defined(
        &self,
        def: &'static crate::app_files::AppDef,
        s: &Map<String, Json>,
        at: &str,
    ) -> Result<Defined, String> {
        let named = text(s.get("action"));
        let Some((action_name, action)) = def.action(named) else {
            let have: Vec<&str> = def.actions.iter().map(|(n, _)| n.as_str()).collect();
            return Err(match named {
                Some(n) => format!(
                    "{at}.action: {} has no action {n:?}: it has {}",
                    def.name,
                    have.join(", ")
                ),
                None => format!(
                    "{at}.action: which of {}'s actions ({})",
                    def.name,
                    have.join(", ")
                ),
            });
        };
        let credential = crate::app_files::credential_named(def, text(s.get("credential")), at)?;
        let known: Vec<&str> = action.inputs.iter().map(|i| i.name.as_str()).collect();
        let mut inputs = Vec::new();
        for (k, v) in s {
            if k == "credential" || k == "action" || crate::sending::app_setting(action, k) {
                continue;
            }
            if !known.contains(&k.as_str()) {
                return Err(format!(
                    "{at}.{k}: not an input of {}'s {action_name} ({}, credential)",
                    def.name,
                    known.join(", ")
                ));
            }
            inputs.push((k.clone(), self.tree(v, &format!("{at}.{k}"))?));
        }
        for required in action.inputs.iter().filter(|i| i.required) {
            if !s.contains_key(&required.name) {
                return Err(format!(
                    "{at}.{}: {}'s {action_name} needs it",
                    required.name, def.name
                ));
            }
        }
        // An action that sends e-mail: sent once, never to a suppressed address.
        let sending = self.app_sending(action, s, at)?;
        Ok(Defined {
            app: def,
            action: action_name.to_owned(),
            credential,
            inputs,
            sending,
        })
    }

    fn app(
        &self,
        spec: &'static crate::apps::AppKind,
        s: &Map<String, Json>,
        at: &str,
    ) -> Result<App, String> {
        let credential = text(s.get("credential"))
            .ok_or_else(|| {
                format!(
                    "{at}.credential: the credential to use ({})",
                    spec.credentials.join(" or ")
                )
            })?
            .to_owned();
        let known: Vec<&str> = spec.fields.iter().map(|f| f.trim_end_matches('?')).collect();
        let mut fields = Vec::new();
        for (k, v) in s {
            if k == "credential" {
                continue;
            }
            if !known.contains(&k.as_str()) {
                return Err(format!(
                    "{at}.{k}: not a setting of {} ({}, credential)",
                    spec.kind,
                    known.join(", ")
                ));
            }
            crate::apps::check_field(spec.kind, k, v, &format!("{at}.{k}"))?; // a fallback's form, a choice's
            fields.push((k.clone(), self.tree(v, &format!("{at}.{k}"))?));
        }
        for required in spec.fields.iter().filter(|f| !f.ends_with('?')) {
            if !s.contains_key(*required) {
                return Err(format!("{at}.{required}: {} needs it", spec.kind));
            }
        }
        Ok(App {
            app: spec.kind,
            credential,
            fields,
        })
    }
}
