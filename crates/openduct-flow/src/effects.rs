// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The effects of a real run: HTTP calls, and messages written to the broker's topics.
//!
//! An HTTP step cannot reach this machine's own network unless the operator allows it: an address on loopback, a
//! private range, link-local (where clouds answer with their machines' credentials) and the like is refused when a
//! name resolves to it, when a URL names it, and when a redirect leads to it. A workflow written by one client of an
//! agency must not be able to read what sits beside the studio.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use openduct_broker::client::{Outgoing, Routed, records};
use openduct_expr::Value;
use serde_json::{Value as Json, json};
use tokio::sync::Mutex;

use openduct_connect::postgres::sql::{Database, Refusal, query};

use crate::apps::Credential;
use crate::run::{Effects, HttpRequest, SqlRequest, WRITES};

mod guarded; // the send guard: held requests, checked e-mails, production accounts refused
mod sending; // what became of each request: not sent, answered, or may have arrived
mod stream; // chat trigger: an answer read as it comes
mod unpack; // an answer packed with gzip, deflate or br

/// The largest answer an HTTP step reads - once unpacked, for one that came packed.
pub const MAX_ANSWER: usize = 10 * 1024 * 1024;
pub(crate) type Pending<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;

/// Where a run's credentials come from: the studio's, kept encrypted.
pub trait Secrets: Send + Sync + std::fmt::Debug {
    /// The credential called `name`, its secrets in it.
    fn get(&self, name: &str) -> Option<Credential>;
    /// The credential called `name`, or why it cannot be had (a value kept in an outside store that cannot be read).
    fn read(&self, name: &str) -> Result<Credential, String> {
        self.get(name)
            .ok_or_else(|| format!("there is no credential called {name:?}: add it under Credentials"))
    }
    /// The install's own registration with app `app`'s vendor (OAuth client id and secret), if an admin gave one.
    fn registration(&self, app: &str) -> Option<Credential> {
        let _ = app;
        None
    }
    /// Keeps new fields of the credential called `name` (a refreshed token), merged into what it holds.
    fn keep<'a>(&'a self, name: &'a str, fields: BTreeMap<String, String>) -> Pending<'a> {
        let _ = (name, fields);
        Box::pin(async { Err("credentials cannot be changed here".to_owned()) })
    }
    /// Whether the credential called `name` is marked as a production account (the send guard refuses it in a
    /// development or test workspace).
    fn production(&self, name: &str) -> bool {
        let _ = name;
        false
    }
}

/// A workspace's variables: named values its workflows read as `vars` (`{{ vars.region }}`), set by its editors. Not
/// secrets - a key or a password is a credential's.
pub trait Variables: Send + Sync + std::fmt::Debug {
    /// Every variable, by name, as text.
    fn values(&self) -> crate::variables::Values<'_>;
}

/// Where a run's lookup files come from: its workspace's.
pub trait Files: Send + Sync + std::fmt::Debug {
    /// The rows of the file at `path` (a list of records).
    fn rows<'a>(&'a self, path: &'a str) -> Pending<'a>;
}

/// Where a run finds the other workflows it may run (run_workflow): its workspace's, and no other's.
pub trait Workflows: Send + Sync + std::fmt::Debug {
    /// The definition of workflow `id`, as JSON.
    fn definition<'a>(&'a self, id: &'a str) -> Pending<'a>;
    /// The version of workflow `id` its definition is, its number: null where versions are not kept.
    fn version<'a>(&'a self, id: &'a str) -> Pending<'a> {
        let _ = id;
        Box::pin(async { Ok(Value::Null) })
    }
}

/// Where a run's scripts run: each in a process of its own, with limits (the studio's).
pub trait Scripts: Send + Sync + std::fmt::Debug {
    /// Runs a script; answers `{result, logs}`, or why it failed with what it logged before.
    fn run<'a>(&'a self, request: crate::run::ScriptRequest) -> Pending<'a>;
}

// AI agents: where agents' memories are kept.
/// Where agents' conversations are kept between runs: [`crate::LogMemory`], on the broker.
pub trait Memory: Send + Sync + std::fmt::Debug {
    /// The conversation under `key`: its turns, or null.
    fn recall<'a>(&'a self, key: &'a str) -> Pending<'a>;
    /// Keeps `turns` under `key` until `keep` after now; with none, forgets it.
    fn remember<'a>(&'a self, key: &'a str, turns: Option<Value>, keep: Duration) -> Pending<'a>;
}

/// Effects that reach outside.
#[derive(Debug)]
pub struct Live {
    http: reqwest::Client,
    allow_private: bool,
    /// Personal data and secrets masked in what its models are sent: on unless the installation turned it off.
    model_calls_masked: bool,
    broker: String,
    client: Mutex<Option<Routed>>,
    secrets: Option<Arc<dyn Secrets>>,
    files: Option<Arc<dyn Files>>,
    scripts: Option<Arc<dyn Scripts>>,
    workflows: Option<Arc<dyn Workflows>>,
    /// The studio the runs are in, for the openduct step.
    studio: Option<Arc<dyn crate::own_api::Studio>>,
    tables: Option<Arc<dyn crate::tables::Tables>>, // data tables
    /// The price list, and each workflow's spend for the day: money caps.
    ledger: Option<Arc<dyn crate::budget::Ledger>>,
    /// The workspace's send ledger and suppression list: this process's own when none is given.
    sends: Option<Arc<dyn crate::sending::Sends>>,
    variables: Option<Arc<dyn Variables>>,
    /// What the topics a run names are named on the broker: a workspace's own, kept apart from every other's.
    topic_prefix: String,
    /// The node's connections, shared: a topic step borrows one instead of keeping its own.
    shared: Option<Arc<openduct_broker::client::Shared>>,
    // AI agents: where agents' memories are kept.
    memory: Option<Arc<dyn Memory>>,
    // forms-and-resume: where its runs that wait are kept.
    waits: Option<Arc<crate::waits::Waits>>,
    /// The desktops the admin gave, and the workspace these effects are of.
    desktops: Arc<crate::computer::Desktops>,
    workspace: String,
    /// Where its runs' files are kept.
    file_store: Option<Arc<dyn crate::files::FileStore>>,
    /// Where its runs' files are shared by link: none while the installation's admin has not turned links on.
    links: Option<Arc<dyn crate::files::share::Links>>,
    /// The folders its storage steps may reach, and whether servers on this machine's network may be.
    storage: crate::storage::Places,
    /// The browser the installation's admin gave.
    browser: crate::browser::Browser,
    web: crate::web::Net, // web
    /// Who approves an agent's calls that need a person's yes.
    approver: Option<Arc<dyn crate::approval::Approver>>,
    /// What its `command` and `ssh` steps may use.
    shell: crate::shell::Local,
    /// Clients for the HTTP steps whose requests go another way (a certificate unchecked, a proxy), by that way.
    ways: std::sync::Mutex<Vec<(crate::http_step::way::Way, reqwest::Client)>>,
    /// Why nothing reaches outside, when nothing may: a restore's test copy. Every request a step makes is refused
    /// with these words, and the steps that reach by other means (storage, the web, a browser, a desktop, commands
    /// and this machine's interpreters) only say what they would do, as in a test run.
    outbound_blocked: Option<Arc<str>>,
    /// The workspace's send guard, read at each send ([`crate::send_guard`]).
    guard: Option<Arc<dyn crate::send_guard::Source>>,
}

/// The most clients kept for HTTP steps' other ways; past it, the oldest is let go.
const MAX_WAYS: usize = 16;

/// How every HTTP request is sent: a time to connect, OpenDuct's name, and the guard against this machine's network.
fn http_builder(allow_private: bool) -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .user_agent(concat!("openduct/", env!("CARGO_PKG_VERSION")));
    // The same rules as pipelines' connectors: names, addresses and redirects to this machine's network refused.
    openduct_connect::reach::guard(builder, allow_private, "workflows")
}

/// The name on the broker of a workspace's topic `name`: its topics kept apart from every other workspace's, so two
/// workspaces may each have an `orders` of their own.
pub fn workspace_topic(workspace: &str, name: &str) -> String {
    format!("{}{name}", workspace_prefix(workspace))
}

/// What every topic of a workspace's is named on the broker beginning with.
pub fn workspace_prefix(workspace: &str) -> String {
    format!("w.{workspace}.")
}

impl Live {
    /// Effects that write to the broker at `broker`; `allow_private` lets HTTP steps reach this machine's network.
    pub fn new(broker: &str, allow_private: bool) -> Result<Self, String> {
        // rustls needs a cryptography provider chosen once per process; a second call finds it chosen already.
        let _ = rustls::crypto::ring::default_provider().install_default();
        let builder = http_builder(allow_private);
        Ok(Self {
            ways: std::sync::Mutex::default(),
            // computer use
            desktops: Arc::default(),
            workspace: String::new(),
            http: builder.build().map_err(|e| format!("cannot set up HTTP: {e}"))?,
            allow_private,
            model_calls_masked: true,
            broker: broker.to_owned(),
            client: Mutex::new(None),
            secrets: None,
            files: None,
            scripts: None,
            workflows: None,
            studio: None, // the openduct step
            tables: None, // data tables
            ledger: None,
            sends: None,
            variables: None,
            topic_prefix: String::new(),
            shared: None,
            memory: None,     // AI agents
            waits: None,      // forms-and-resume
            file_store: None, // files
            links: None,      // a run's file shared by link
            storage: crate::storage::Places {
                roots: Arc::default(),
                allow_private,
            }, // storage
            // browser: none until the admin gives one.
            browser: crate::browser::Browser {
                address: None,
                allow_private,
            },
            web: crate::web::Net::new(allow_private), // web
            // approvals
            approver: None,
            // command and SSH: nothing runs until the admin's list is given.
            shell: crate::shell::Local {
                allow_private,
                ..Default::default()
            },
            outbound_blocked: None,
            guard: None, // the send guard
        })
    }

    /// These effects, reaching nothing outside: every request a step makes (HTTP - apps, models, messengers -,
    /// e-mail, databases) refused with `why`, and the steps that reach by other means only saying what they would do.
    /// Topics, tables, files and the studio's own API stay: they are the installation's own.
    #[must_use]
    pub fn with_outbound_blocked(mut self, why: &str) -> Self {
        self.outbound_blocked = Some(Arc::from(why));
        self
    }

    /// The refusal of a request, when nothing may reach outside.
    fn blocked(&self) -> Result<(), String> {
        self.outbound_blocked
            .as_deref()
            .map_or(Ok(()), |why| Err(why.to_owned()))
    }

    // AI agents: where agents' memories are kept.
    /// These effects, with agents' memories kept in `memory` - each workspace's apart, under its own keys.
    #[must_use]
    pub fn with_memory(mut self, memory: Arc<dyn Memory>) -> Self {
        self.memory = Some(memory);
        self
    }

    /// These effects, with their runs that wait kept in `waits`.
    #[must_use]
    pub fn with_waits(mut self, waits: Arc<crate::waits::Waits>) -> Self {
        self.waits = Some(waits);
        self
    }

    /// These effects, with the desktops the installation's admin gave for computer steps.
    #[must_use]
    pub fn with_desktops(mut self, desktops: Arc<crate::computer::Desktops>) -> Self {
        self.desktops = desktops;
        self
    }

    /// These effects, with their runs' files kept in `store`.
    #[must_use]
    pub fn with_file_store(mut self, store: Arc<dyn crate::files::FileStore>) -> Self {
        self.file_store = Some(store);
        self
    }

    /// These effects, with their runs' files shared by link through `links` (the studio's, when links are on).
    #[must_use]
    pub fn with_links(mut self, links: Option<Arc<dyn crate::files::share::Links>>) -> Self {
        self.links = links;
        self
    }

    /// These effects, with the browser at the DevTools address the installation's admin gave.
    #[must_use]
    pub fn with_browser(mut self, address: Option<crate::browser::Address>) -> Self {
        self.browser.address = address;
        self
    }

    /// These effects, with the folders of this machine the admin allows for storage steps.
    #[must_use]
    pub fn with_storage_roots(mut self, roots: Arc<crate::storage::Roots>) -> Self {
        self.shell.roots = Arc::clone(&roots); // command and SSH
        self.storage.roots = roots;
        self
    }

    /// These effects, with what the installation's admin allows of commands; a command works in the folders
    /// storage steps reach.
    #[must_use]
    pub fn with_commands(mut self, commands: Arc<crate::shell::Commands>) -> Self {
        self.shell.commands = commands;
        self
    }

    /// These effects, with the people who approve an agent's calls asked through `approver`.
    #[must_use]
    pub fn with_approver(mut self, approver: Arc<dyn crate::approval::Approver>) -> Self {
        self.approver = Some(approver);
        self
    }

    /// These effects, with their runs' lookup files read from `files`.
    #[must_use]
    pub fn with_files(mut self, files: Arc<dyn Files>) -> Self {
        self.files = Some(files);
        self
    }

    /// These effects, writing through the node's shared connections.
    #[must_use]
    pub fn with_shared(mut self, shared: Arc<openduct_broker::client::Shared>) -> Self {
        self.shared = Some(shared);
        self
    }

    /// These effects, writing to a workspace's own topics: `orders` is `w.<workspace>.orders` on the broker.
    #[must_use]
    pub fn in_workspace(mut self, workspace: &str) -> Self {
        self.topic_prefix = workspace_prefix(workspace);
        self.workspace = workspace.to_owned(); // computer use
        self
    }

    /// These effects, with the other workflows their runs may run found in `workflows`.
    #[must_use]
    pub fn with_workflows(mut self, workflows: Arc<dyn Workflows>) -> Self {
        self.workflows = Some(workflows);
        self
    }

    /// These effects, with what their models are sent masked (`true`, as they start) or not: the installation's
    /// choice ([`crate::masking`]).
    #[must_use]
    pub fn with_model_calls_masked(mut self, masked: bool) -> Self {
        self.model_calls_masked = masked;
        self
    }

    /// These effects, with the studio their runs are in: what an openduct step asks.
    #[must_use]
    pub fn with_studio(mut self, studio: Arc<dyn crate::own_api::Studio>) -> Self {
        self.studio = Some(studio);
        self
    }

    /// These effects, with their runs' data tables and workflow state kept in `tables`.
    #[must_use]
    pub fn with_tables(mut self, tables: Arc<dyn crate::tables::Tables>) -> Self {
        self.tables = Some(tables);
        self
    }

    /// Its workspace's send ledger and suppression list ([`crate::sending`]).
    #[must_use]
    pub fn with_sends(mut self, sends: Arc<dyn crate::sending::Sends>) -> Self {
        self.sends = Some(sends);
        self
    }

    /// These effects, with the price list and each workflow's spend for the day read from `ledger`: what the caps on
    /// what its models cost are held by ([`crate::budget`]).
    #[must_use]
    pub fn with_ledger(mut self, ledger: Arc<dyn crate::budget::Ledger>) -> Self {
        self.ledger = Some(ledger);
        self
    }

    /// These effects, with their runs' scripts run by `scripts`.
    #[must_use]
    pub fn with_scripts(mut self, scripts: Arc<dyn Scripts>) -> Self {
        self.scripts = Some(scripts);
        self
    }

    /// These effects, with their runs' variables (`vars`) read from `variables`.
    #[must_use]
    pub fn with_variables(mut self, variables: Arc<dyn Variables>) -> Self {
        self.variables = Some(variables);
        self
    }

    /// These effects, with their runs' credentials read from `secrets`.
    #[must_use]
    pub fn with_secrets(mut self, secrets: Arc<dyn Secrets>) -> Self {
        self.secrets = Some(secrets);
        self
    }

    async fn send(&self, r: HttpRequest) -> Result<Value, String> {
        if let Some(held) = self.raw_held(&r) {
            return Ok(held); // the send guard: a messaging service reached past its app's check
        }
        // files: the request is sent by send_raw; its answer read as before.
        let raw = self.send_raw(r).await?;
        let (status, headers, body) = raw;
        let body = crate::files::body_value(&headers, &body);
        Ok(Value::from_json(
            &json!({ "status": status, "headers": headers, "body": body }),
        ))
    }

    /// Sends a request; answers its status, its headers and its body's bytes as they came. What became of it - not
    /// sent, answered, or sent whole with no answer that settles it - is said for its step ([`crate::delivery`]).
    async fn send_raw(
        &self,
        r: HttpRequest,
    ) -> Result<(u16, serde_json::Map<String, Json>, Vec<u8>), String> {
        let (method, read) = (r.method.clone(), r.read);
        let said = |delivery| sending::said(&method, read, delivery);
        let (request, whole, unpacks) = match self.prepared(r) {
            Ok(prepared) => prepared,
            Err(e) => {
                said(crate::delivery::Delivery::NotSent);
                return Err(e);
            }
        };
        let answer = match request.send().await {
            Ok(answer) => answer,
            Err(e) => {
                said(sending::failed(&e, &whole));
                return Err(sending::describe(&e));
            }
        };
        let status = answer.status().as_u16();
        match read_answer(answer, unpacks).await {
            Ok((headers, body)) => {
                said(crate::delivery::Delivery::answered(status));
                Ok((status, headers, body))
            }
            Err(e) => {
                said(crate::delivery::Delivery::cut_short(status));
                Err(e)
            }
        }
    }

    /// A request as it is sent, how it is known to have left whole, and whether its answer is unpacked.
    fn prepared(&self, r: HttpRequest) -> Result<(reqwest::RequestBuilder, sending::Whole, bool), String> {
        self.blocked()?;
        self.refuse_held(&r)?; // the send guard, for every way a request leaves
        crate::unsaid::sent(&r.headers); // what signs it is not said again in an error
        let mut url =
            reqwest::Url::parse(&r.url).map_err(|e| sending::not_an_address(&r.url, &e.to_string()))?;
        if !r.query.is_empty() {
            url.query_pairs_mut()
                .extend_pairs(r.query.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        }
        if !matches!(url.scheme(), "http" | "https") {
            return Err(sending::not_http(&r.url));
        }
        if !self.allow_private && url.host_str().and_then(literal_ip).is_some_and(private) {
            return Err(format!(
                "{} is on this machine's own network: start OpenDuct with --allow-private-network to let workflows \
                 reach it",
                url.host_str().unwrap_or_default()
            ));
        }
        let method = reqwest::Method::from_bytes(r.method.as_bytes()).map_err(|e| e.to_string())?;
        let client = match crate::http_step::way::current() {
            Some(way) => self.client_for(&way)?,
            None => self.http.clone(),
        };
        let mut request = client.request(method, url).timeout(r.timeout);
        for (name, value) in &r.headers {
            request = request.header(name, value);
        }
        // Answers packed the ways OpenDuct unpacks, and unpacked - unless the request names its own Accept-Encoding
        // (storage's `identity`: an object's bytes as they are kept), or asks for a part of an answer (a range of
        // packed bytes cannot be unpacked): its answer is then as it came.
        let unpacks = !r
            .headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("accept-encoding") || k.eq_ignore_ascii_case("range"));
        if unpacks {
            request = request.header(reqwest::header::ACCEPT_ENCODING, unpack::ACCEPTED);
        }
        let mut whole = sending::Whole::default();
        if let Some((kind, bytes)) = r.body {
            // A Content-Type the request gives itself (an app's `application/x-amz-json-1.0`) is the body's: one is
            // sent, not two.
            if !r
                .headers
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            {
                request = request.header(reqwest::header::CONTENT_TYPE, kind);
            }
            crate::usage::sent(bytes.len());
            let (body, handed) = sending::body(bytes);
            whole = handed;
            request = request.body(body);
        }
        Ok((request, whole, unpacks))
    }

    /// The client for an HTTP step's requests that go `way`: made once, kept for the next.
    fn client_for(&self, way: &crate::http_step::way::Way) -> Result<reqwest::Client, String> {
        let mut ways = self.ways.lock().map_err(|_| "HTTP is not set up".to_owned())?;
        if let Some((_, client)) = ways.iter().find(|(w, _)| w == way) {
            return Ok(client.clone());
        }
        let client =
            crate::http_step::way::client(way, http_builder(self.allow_private), self.allow_private)?;
        if ways.len() >= MAX_WAYS {
            ways.remove(0);
        }
        ways.push((way.clone(), client.clone()));
        Ok(client)
    }

    async fn produce(&self, topic: &str, key: Option<String>, value: String) -> Result<Value, String> {
        if let Some(shared) = &self.shared {
            let mut client = shared
                .lend()
                .await
                .map_err(|e| format!("cannot reach the broker: {e}"))?;
            return write_to(&mut client, topic, key, value).await;
        }
        let mut held = self.client.lock().await;
        if held.is_none() {
            let client = Routed::connect(&self.broker, Duration::from_secs(10))
                .await
                .map_err(|e| format!("cannot reach the broker: {e}"))?;
            *held = Some(client);
        }
        let client = held.as_mut().ok_or("no connection to the broker")?;
        let outcome = write_to(client, topic, key, value).await;
        if outcome.is_err() {
            *held = None;
        }
        outcome
    }
}

/// An answer's headers and its body: as it came, or unpacked when `unpacks`.
async fn read_answer(
    mut answer: reqwest::Response,
    unpacks: bool,
) -> Result<(serde_json::Map<String, Json>, Vec<u8>), String> {
    let mut headers = serde_json::Map::new();
    for (name, value) in answer.headers() {
        if let Ok(v) = value.to_str() {
            // Every challenge kept, one after another: a service may offer several ways to sign in, each in a header
            // of its own, and the one answered (a digest) need not be the last.
            let v = match headers.get(name.as_str()) {
                Some(Json::String(before)) if name == reqwest::header::WWW_AUTHENTICATE => {
                    format!("{before}, {v}")
                }
                _ => v.to_owned(),
            };
            headers.insert(name.as_str().to_owned(), Json::String(v));
        }
    }
    let mut body = Vec::new();
    while let Some(chunk) = answer.chunk().await.map_err(|e| sending::describe(&e))? {
        if body.len() + chunk.len() > MAX_ANSWER {
            return Err(format!("an answer of more than {MAX_ANSWER} bytes"));
        }
        body.extend_from_slice(&chunk);
    }
    crate::usage::received(body.len()); // as it came over the network
    let body = if unpacks {
        unpack::unpacked(&mut headers, body, MAX_ANSWER)?
    } else {
        body
    };
    Ok((headers, body))
}

async fn write_to(
    client: &mut Routed,
    topic: &str,
    key: Option<String>,
    value: String,
) -> Result<Value, String> {
    let partitions = match client.partition_count(topic).await {
        Ok(n) => n,
        Err(_) => {
            // A topic a workflow writes to is made the first time, with one partition.
            match client.create_topic(topic, 1, None).await {
                Ok(()) | Err(openduct_broker::client::ClientError::Refused { code: 36, .. }) => {}
                Err(e) => return Err(format!("cannot make the topic {topic}: {e}")),
            }
            client
                .partition_count(topic)
                .await
                .map_err(|e| format!("cannot write to {topic}: {e}"))?
        }
    };
    let partition = key
        .as_ref()
        .map_or(0, |k| records::partition_for(k.as_bytes(), partitions));
    let message = Outgoing {
        key: key.map(|k| Bytes::from(k.into_bytes())),
        value: Some(Bytes::from(value.into_bytes())),
        headers: Vec::new(),
    };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    let offset = client
        .produce(topic, partition, &[message], now)
        .await
        .map_err(|e| format!("cannot write to {topic}: {e}"))?;
    Ok(Value::from_json(
        &json!({ "topic": topic, "partition": partition, "offset": offset }),
    ))
}

impl Live {
    /// A `postgres` step's SQL, on the database its credential names: refused, unless allowed, when the database's
    /// name leads to this machine's own network.
    async fn run_sql(&self, r: SqlRequest) -> Result<Value, String> {
        self.blocked()?;
        let field = |name: &str| {
            r.credential
                .fields
                .get(name)
                .filter(|v| !v.trim().is_empty())
                .cloned()
        };
        let mut db = Database {
            url: field("url").ok_or("the credential has no url: postgres://host:port/database")?,
            username: field("username").ok_or("the credential has no username")?,
            password: field("password"),
            tls: field("tls").unwrap_or_else(|| "require".to_owned()),
            ca: field("ca"),
            address: None,
        };
        let (host, port) = db.host()?;
        let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|e| format!("cannot find the database {host}: {e}"))?
            .collect();
        if !self.allow_private && found.iter().any(|a| private(a.ip())) {
            return Err(format!(
                "{host} is on this machine's own network: start OpenDuct with --allow-private-network to let \
                 workflows reach it"
            ));
        }
        db.address = Some(
            *found
                .first()
                .ok_or_else(|| format!("cannot find the database {host}"))?,
        );
        match query(&db, &r.sql, &r.params, r.read_only).await {
            Ok(answer) => Ok(Value::from_json(&json!({
                "rows": answer.rows,
                "count": answer.rows.len(),
                "columns": answer.columns,
                "command": answer.command,
            }))),
            Err(Refusal::Writes) => Err(WRITES.to_owned()),
            Err(Refusal::Failed(e)) => Err(e),
        }
    }
}

impl Effects for Live {
    // forms-and-resume
    fn waits(&self) -> Option<Arc<crate::waits::Waits>> {
        self.waits.clone()
    }

    // computer use. Reaching nothing outside, each of these steps says what it would do, as in a test run: a test
    // copy's steps reach nothing, by the same means a test run's do.
    fn computer(&self) -> crate::computer::Reach<'_> {
        if self.outbound_blocked.is_some() {
            return crate::computer::Reach::Shown;
        }
        crate::computer::Reach::Live(&self.desktops, &self.workspace)
    }

    // storage
    fn storage(&self) -> crate::storage::Reach<'_> {
        if self.outbound_blocked.is_some() {
            return crate::storage::Reach::Shown;
        }
        crate::storage::Reach::Live(&self.storage)
    }

    // browser
    fn browser(&self) -> crate::browser::Reach<'_> {
        if self.outbound_blocked.is_some() {
            return crate::browser::Reach::Shown;
        }
        crate::browser::Reach::Live(&self.browser)
    }

    // web
    fn web(&self) -> crate::web::Reach<'_> {
        if self.outbound_blocked.is_some() {
            return crate::web::Reach::Shown;
        }
        crate::web::Reach::Live(&self.web)
    }

    fn devices(&self) -> crate::devices::Reach {
        crate::devices::Reach::of(self.outbound_blocked.is_none(), self.allow_private) // devices
    }

    // command and SSH; and steps on this machine's interpreters, which may reach other systems.
    fn shell(&self) -> crate::shell::Reach<'_> {
        if self.outbound_blocked.is_some() {
            return crate::shell::Reach::Shown;
        }
        crate::shell::Reach::Live(&self.shell)
    }

    // approvals
    fn approve<'a>(&'a self, ask: crate::approval::Ask) -> Pending<'a> {
        match &self.approver {
            Some(approver) => approver.ask(ask),
            None => Box::pin(async { Err("nobody can be asked here".to_owned()) }),
        }
    }

    fn sql<'a>(&'a self, request: SqlRequest) -> Pending<'a> {
        Box::pin(self.run_sql(request))
    }

    fn database<'a>(&'a self, request: crate::databases::DatabaseRequest) -> Pending<'a> {
        if let Err(why) = self.blocked() {
            return Box::pin(async move { Err(why) });
        }
        Box::pin(crate::databases::run_live(request, self.allow_private)) // sql databases
    }

    fn mail_servers<'a>(&'a self, domain: &'a str) -> Pending<'a> {
        if let Err(why) = self.blocked() {
            return Box::pin(async move { Err(why) });
        }
        Box::pin(crate::data::email_check::look_up(domain))
    }

    fn email<'a>(&'a self, request: crate::run::EmailRequest) -> Pending<'a> {
        if let Err(why) = self.blocked() {
            return Box::pin(async move { Err(why) });
        }
        let request = match self.mail_checked(request) {
            Ok(request) => request,
            Err(held) => return Box::pin(async move { Ok(held) }), // the send guard
        };
        Box::pin(crate::email::send(request, self.allow_private))
    }

    fn studio<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        match &self.studio {
            Some(s) => s.call(request),
            None => Box::pin(async {
                Err("this run is not in a studio: an openduct step runs in openduct start".to_owned())
            }),
        }
    }

    fn workflow<'a>(&'a self, id: &'a str) -> Pending<'a> {
        match &self.workflows {
            Some(w) => w.definition(id),
            None => Box::pin(async move { Err(format!("there is no workflow {id} this run can reach")) }),
        }
    }

    fn workflow_version<'a>(&'a self, id: &'a str) -> Pending<'a> {
        match &self.workflows {
            Some(w) => w.version(id),
            None => Box::pin(async { Ok(Value::Null) }),
        }
    }

    fn script<'a>(&'a self, request: crate::run::ScriptRequest) -> Pending<'a> {
        match &self.scripts {
            Some(scripts) => scripts.run(request),
            None => Box::pin(async { Err("scripts are not set up here".to_owned()) }),
        }
    }

    fn http<'a>(&'a self, request: HttpRequest) -> Pending<'a> {
        Box::pin(self.send(request))
    }

    // chat trigger: a model's answer handed over as it is made
    fn http_parts<'a>(&'a self, request: HttpRequest, part: crate::chat::Parts<'a>) -> Pending<'a> {
        Box::pin(self.send_parts(request, part))
    }

    fn write<'a>(&'a self, topic: &'a str, key: Option<String>, value: String) -> Pending<'a> {
        Box::pin(async move {
            self.produce(&format!("{}{topic}", self.topic_prefix), key, value)
                .await
        })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        match &self.files {
            Some(files) => files.rows(path),
            None => Box::pin(async move { Err(format!("there is no file {path} here")) }),
        }
    }

    fn model_calls_masked(&self) -> bool {
        self.model_calls_masked
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        // Read through `read`, which may fetch a value kept in an outside store of secrets - or say why it cannot.
        let found = match self.secrets.as_ref() {
            Some(s) => s.read(name)?,
            None => {
                return Err(format!(
                    "there is no credential called {name:?}: add it under Credentials"
                ));
            }
        };
        self.checked_credential(name, found) // the send guard: a production account
    }

    fn send_guard(&self) -> Option<Arc<crate::send_guard::Guard>> {
        self.guard_now()
    }

    fn registration(&self, app: &str) -> Option<Credential> {
        self.secrets
            .as_ref()?
            .registration(app)
            .inspect(crate::unsaid::handed)
    }

    fn ledger(&self) -> Option<&dyn crate::budget::Ledger> {
        self.ledger.as_deref()
    }

    fn sends(&self) -> Option<Arc<dyn crate::sending::Sends>> {
        Some(
            self.sends
                .clone()
                .unwrap_or_else(crate::sending::store::in_memory),
        )
    }

    // data tables
    fn tables(&self) -> crate::tables::Access<'_> {
        self.tables
            .as_deref()
            .map_or(crate::tables::Access::None, crate::tables::Access::Write)
    }

    fn variables<'a>(&'a self) -> Pending<'a> {
        Box::pin(async move { crate::variables::of(self.variables.as_deref()).await })
    }

    fn keep_credential<'a>(&'a self, name: &'a str, fields: BTreeMap<String, String>) -> Pending<'a> {
        match &self.secrets {
            Some(s) => {
                crate::unsaid::kept(&fields);
                s.keep(name, fields)
            }
            None => Box::pin(async { Err("credentials cannot be changed here".to_owned()) }),
        }
    }

    // AI agents: a memory's keys are the workspace's own (`w.<workspace>.<workflow>/<step>/<key>`).
    fn recall<'a>(&'a self, key: &'a str) -> Pending<'a> {
        match &self.memory {
            Some(m) => Box::pin(async move { m.recall(&format!("{}{key}", self.topic_prefix)).await }),
            None => Box::pin(async { Err("agents' memory is not set up here".to_owned()) }),
        }
    }

    // AI agents: a memory's keys are the workspace's own.
    fn remember<'a>(&'a self, key: &'a str, turns: Option<Value>, keep: Duration) -> Pending<'a> {
        match &self.memory {
            Some(m) => Box::pin(async move {
                m.remember(&format!("{}{key}", self.topic_prefix), turns, keep)
                    .await
            }),
            None => Box::pin(async { Err("agents' memory is not set up here".to_owned()) }),
        }
    }

    // vector stores: a memory kept in a store of the workflow's own has the broker's keys, the workspace's own.
    fn memory_prefix(&self) -> String {
        self.topic_prefix.clone()
    }

    // files: an answer's bytes as they came; files kept in the store, and read back from it.
    fn http_bytes<'a>(
        &'a self,
        request: HttpRequest,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<crate::files::RawAnswer, String>> + Send + 'a>> {
        Box::pin(async move {
            if let Some(held) = self.raw_held(&request) {
                return Ok(crate::files::RawAnswer {
                    answer: held,
                    body: None,
                }); // the send guard
            }
            let (status, headers, body) = self.send_raw(request).await?;
            Ok(crate::files::RawAnswer {
                answer: Value::from_json(&json!({ "status": status, "headers": headers })),
                body: Some(body),
            })
        })
    }

    fn keep_file<'a>(
        &'a self,
        bytes: Arc<Vec<u8>>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Option<String>, String>> + Send + 'a>> {
        Box::pin(async move {
            match &self.file_store {
                Some(store) => store.keep(bytes).await.map(Some),
                None => Ok(None),
            }
        })
    }

    fn load_file<'a>(
        &'a self,
        place: &'a str,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Vec<u8>, String>> + Send + 'a>> {
        match &self.file_store {
            Some(store) => store.load(place),
            None => Box::pin(async { Err("no files are kept here".to_owned()) }),
        }
    }

    // a run's file shared by link: refused while the installation keeps nothing of its runs' values.
    fn share_file<'a>(
        &'a self,
        link: crate::files::share::NewLink,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Option<crate::files::share::Made>, String>> + Send + 'a>>
    {
        Box::pin(async move {
            if !crate::keep_values::keeps() {
                return Err(crate::files::share::KEEP_NOTHING.to_owned());
            }
            match &self.links {
                Some(links) => links.make(link).await.map(Some),
                None => Err(crate::files::share::OFF.to_owned()),
            }
        })
    }
}

pub use openduct_connect::reach::{literal_ip, private};

#[cfg(test)]
mod tests;
