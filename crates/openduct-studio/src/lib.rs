// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! OpenDuct's studio: the page in the browser where workflows are built and watched, and the API behind it. The
//! `openduct start` command runs it beside the broker, in the same program; what it keeps lives in the broker's own
//! topics, so it needs no database, and every node of a cluster serves the same studio.
//!
//! Safe on a network from the start: an owner's account is made on the first visit and every request after it is
//! signed in; sessions are signed cookies (HttpOnly, SameSite=Strict); a change carries the session's token and
//! comes as JSON from the studio's own page; a request must name one of the studio's host names, so a site that
//! points its own name at this machine reaches nothing; failed sign-ins slow an address down.

#![forbid(unsafe_code)]
// A request that cannot go on stops at its answer: the HTTP answer is the natural error of a request's checks.
#![allow(clippy::result_large_err)]

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::net::TcpListener;

pub use install::Install;
pub use installation::read_token as read_installation_token; // installation
pub use pipelines::{PipelineRun, PipelineRunner};
pub use scripts::ScriptLimits;
pub use setup_token::read as read_setup_token;
pub use tls::Tls;
mod alerts;
mod api;
mod api_tokens; // developer CI/CD
mod app_catalog;
mod app_hooks; // app triggers
mod approvals; // approvals
mod assets;
mod audit; // audit log
mod auth;
mod browser; // browser
mod chat; // chat trigger
mod cicd; // developer CI/CD
mod commands; // command and SSH
mod computer; // computer use
mod costs; // what runs cost: the installation's price list, and each run's cost as it is read
mod credential_check; // a credential checked, as a step would ask it
mod credential_rename; // a credential renamed, and what names it with it
mod credentials;
mod custom_apps; // app generator: a workspace's own apps
mod dashboard;
mod files;
mod try_real; // Preview and Run in the editor: on what the trigger really gives
// forms-and-resume
mod caller; // webhook guards: who is calling
mod cases; // a workflow's kept cases: run on request, and before it is turned on
mod form_page;
mod forms;
mod goals; // a workflow's goal across its runs
mod history;
pub mod hook_guard; // webhook guards: failed sign-ins and refusals
mod hook_sign_in; // webhook sign-ins
mod hook_stream; // a webhook's answer as it is written
mod hooks;
mod http;
mod install; // the studio set up as it starts, without a first visit
mod installation; // the installation's own API: its hold, usage and activity
mod keeping; // Keep nothing: what the installation keeps of its runs' values
mod keys;
mod logs;
mod manager;
mod mcp; // MCP
mod messaging; // messaging
mod model;
mod oauth;
mod oauth_state; // app sign-ins: the state, signed and naming the installation
mod organise; // folders and tags
mod own_api; // the openduct step: a workflow's requests to the studio's API
mod packages; // steps on this machine's Python and Node.js: their packages
mod pipeline_secrets;
mod pipelines;
mod records;
mod replays; // a kept run put through a version again, and kept as a case
// cron-schedules: a schedule's next times, for the trigger's window.
mod embed; // the studio framed by named sites, signed in
mod public_api; // the public API and its OpenAPI description
mod run_files; // files
mod run_views; // failed runs sent on, runs shown without their values, runs found by their data
mod schedules;
mod scripts;
mod setup_token; // the first account of a studio other machines reach
mod step_text; // a part of a workflow as YAML, and read back
mod storage; // storage
mod studio_key; // unattended setup: the studio's key from a file
mod tables; // data tables
mod templates;
mod tls; // the studio over HTTPS
mod usage; // the installation's usage, by day and workspace
mod uses; // what uses what
mod variables; // a workspace's variables
mod versions; // named versions, compared and restored
// developer CI/CD
/// Workflows as files in a folder: what the command line's pull, diff and push and Git sync read and write.
pub mod workflow_files;
mod workflows;
mod workspaces;

/// How the studio runs.
#[derive(Debug, Clone)]
pub struct Config {
    /// The address to listen on.
    pub listen: SocketAddr,
    /// The broker to keep records in (`host:port`).
    pub broker: String,
    /// Host names the studio is reached by, beside `localhost`, `127.0.0.1`, `::1` and its listen address.
    pub hosts: Vec<String>,
    /// Where the key sessions are signed with is kept; `None` for a key of this run alone.
    pub key_dir: Option<PathBuf>,
    /// Mark cookies `Secure` (the studio is reached over HTTPS, through a proxy that ends TLS).
    pub secure_cookies: bool,
    /// Serve HTTPS, and nothing else, with this certificate (`--studio-tls-cert`, `--studio-tls-key`); `None`: plain
    /// HTTP, as before. Cookies are then `Secure` whatever `secure_cookies` says.
    pub tls: Option<Tls>,
    /// Let workflows' HTTP steps reach this machine's own network (loopback, private ranges).
    pub allow_private_network: bool,
    /// Send workflows' models the text as it is, personal data and secrets in it unmasked (`--model-calls-unmasked`).
    pub model_calls_unmasked: bool,
    /// The cluster secret, when OpenDuct runs as a cluster: every node then uses the same studio keys, kept in the
    /// cluster sealed with a key derived from it, instead of key files of its own.
    pub cluster_secret: Option<String>,
    /// Where OpenDuct keeps its own log (OpenTelemetry records, a file a day), for the Logs page; `None`: no file.
    pub log_dir: Option<PathBuf>,
    /// What runs the pipelines turned on in the studio; `None`: a program built without pipelines.
    pub pipelines: Option<Arc<dyn PipelineRunner>>,
    /// Whether this node runs pipelines that read a connector: one node of a cluster does, so none is read twice.
    pub runs_connector_sources: bool,
    /// The desktops the admin runs for computer steps (`--desktop name=host:port`).
    pub desktops: Arc<openduct_flow::computer::Desktops>,
    /// The address people and other systems reach the studio by (`https://flows.example.com`): what the one-time
    /// addresses of runs that wait start with. `None`: the first studio host, or the address it listens on.
    pub public_url: Option<String>,
    /// The name app sign-ins' states give this installation (`--installation-id`): a host name's first label.
    /// `None`: sixteen hex digits derived from its key.
    pub installation: Option<String>,
    /// The DevTools address of the browser the admin runs for browser steps (`--browser ws://...`).
    pub browser: Option<openduct_flow::browser::Address>,
    /// The folders of this machine workflows' storage steps may reach (`--files-root name=path`).
    pub files_roots: Arc<openduct_flow::storage::Roots>,
    /// What the admin allows of commands (`--allow-commands`, `--command name=path`).
    pub commands: Arc<openduct_flow::shell::Commands>,
    /// The proxies in front of the studio (`--trusted-proxy`): only from them is a forwarded caller's address
    /// believed. None: never.
    pub trusted_proxies: Vec<openduct_flow::ip_range::IpRange>,
    /// The limit on failed sign-ins to a webhook.
    pub webhook_sign_ins: hook_guard::SignInLimits,
    /// What the installation keeps of its runs' values, unless its admin chose otherwise (`--keep-values`).
    pub keep_values: openduct_flow::keep_values::KeepValues,
    /// How often, keeping nothing, the records runs are done with are taken from the disk.
    pub trim_every: std::time::Duration,
    /// The installation's token (`--installation-token-file`): what a program sends to use the installation's own
    /// API - its hold, usage and activity. None: only the installation's admin, signed in, uses it.
    pub installation_token: Option<String>,
    /// This machine's Python and Node.js, for steps that run on them, and their packages' environments.
    pub runtimes: Arc<openduct_script::runtimes::Runtimes>,
    /// The setup token its admin gave (`--studio-setup-token-file`): what the first account is made with. `None`: a
    /// studio that listens beyond this machine makes one of its own, and one on this machine alone asks for none.
    pub setup_token: Option<String>,
    /// How the installation is set up and signed in to: by its first visitor (unless said), or unattended, with or
    /// without passwords, its key in a file.
    pub install: Install,
    /// What each script's process may take, and how many run at once.
    pub scripts: ScriptLimits,
    /// The shortest time a schedule may leave between two runs, or a trigger between two looks for new items: a
    /// workflow that would start runs more often is refused when it is saved or turned on. `None`: any.
    pub fastest_schedule: Option<std::time::Duration>,
}

#[derive(Debug)]
pub(crate) struct State {
    log_dir: Option<PathBuf>,
    pipeline_runner: Option<Arc<dyn PipelineRunner>>,
    runs_connector_sources: bool,
    pipes: pipelines::Pipes,
    hosts: http::Hosts,
    /// The certificate the studio serves HTTPS with; `None`: plain HTTP.
    tls: Option<Tls>,
    keys: auth::Keys,
    failures: auth::Failures,
    setup: tokio::sync::Mutex<()>,
    /// What the first account is made with, when the studio asks for it ([`setup_token`]).
    setup_token: Option<String>,
    /// Who the installation's admin is, its token, whether passwords are taken.
    install: install::Held,
    /// The shortest time between two runs a trigger may ask for.
    fastest_schedule: Option<std::time::Duration>,
    secure_cookies: bool,
    /// Where vendors send a person back after an app sign-in; `None`: app sign-ins need `--studio-url`.
    sign_in_return: Option<String>,
    /// The states of app sign-ins: made, signed, and taken once.
    oauth_states: oauth_state::States,
    allow_private_network: bool,
    /// What workflows' models are sent is not masked: the installation's choice.
    model_calls_unmasked: bool,
    model: Arc<model::Model>,
    vault: Arc<credentials::Vault>,
    broker: String,
    /// The node's connections to the cluster, shared by every workflow on it: a few, however many workflows run.
    shared: Arc<openduct_broker::client::Shared>,
    manager: manager::Manager,
    scripts: Arc<scripts::Scripts>,
    /// This machine's Python and Node.js, and the steps' packages installed for them.
    runtimes: Arc<openduct_script::runtimes::Runtimes>,
    /// Agents' memories, on the broker: one store for the node, each workspace's under its own keys.
    memory: Arc<openduct_flow::LogMemory>,
    /// MCP: each token's requests a minute, the calls running in each workspace, wrong tokens by address.
    mcp: mcp::Limits,
    /// Chats' conversations and limits on this node.
    chat: chat::Chats,
    /// API tokens, workspaces' delivery settings, versions' sources.
    cicd: cicd::Store,
    // forms-and-resume: the runs that wait, and what guards forms and one-time addresses.
    waits: Arc<openduct_flow::waits::Waits>,
    forms: forms::Guard,
    tables: Arc<tables::Store>, // data tables
    /// The desktops computer steps may work, and their sessions on this node.
    desktops: Arc<openduct_flow::computer::Desktops>,
    // browser: where the admin's browser is.
    browser: Option<openduct_flow::browser::Address>,
    // storage
    files_roots: Arc<openduct_flow::storage::Roots>,
    /// The agents' calls that wait for a person, on this node.
    approvals: Arc<approvals::Approvals>,
    // command and SSH: what the admin allows.
    commands: Arc<openduct_flow::shell::Commands>,
    // webhook guards: who is calling, and the failed sign-ins and refusals counted on this node.
    trusted_proxies: Vec<openduct_flow::ip_range::IpRange>,
    hook_guard: hook_guard::Guard,
    /// Keep nothing: how often what runs are done with is taken from the disk.
    trim_every: std::time::Duration,
    /// The installation's token and its hold.
    installation: installation::Installation,
    /// The installation's usage counts.
    usage: usage::Usage,
    /// The studio itself, once it is shared: what its runs' openduct steps ask.
    own: std::sync::OnceLock<std::sync::Weak<State>>,
}

/// Lookup files read from a folder of this machine, as the studio reads its own: for `openduct workflow test`.
#[must_use]
pub fn local_files(dir: &std::path::Path) -> Arc<dyn openduct_flow::Files> {
    Arc::new(files::LocalFiles {
        dir: dir.to_path_buf(),
    })
}

/// Where scripts run, each in a process of its own: for `openduct workflow test` as for the studio.
#[must_use]
pub fn script_runner() -> Arc<dyn openduct_flow::Scripts> {
    Arc::new(scripts::Scripts::of_this_program())
}

impl State {
    /// The effects of a workspace's runs: its own credentials and files, and nothing of any other workspace.
    pub(crate) fn effects_for(&self, workspace: &str) -> Result<Arc<dyn openduct_flow::Effects>, String> {
        let secrets = credentials::Secrets {
            vault: Arc::clone(&self.vault),
            model: Arc::clone(&self.model),
            workspace: workspace.to_owned(),
            environment: model::PRODUCTION.to_owned(),
        };
        let files = files::Files::new(Arc::clone(&self.model), &self.broker, workspace);
        // files: its runs' files, kept in the workspace's own topic.
        let run_files = Arc::new(run_files::Store::new(Arc::clone(&self.shared), workspace));
        let live = openduct_flow::Live::new(&self.broker, self.allow_private_network)?
            .with_model_calls_masked(!self.model_calls_unmasked)
            .with_shared(Arc::clone(&self.shared))
            .in_workspace(workspace)
            .with_secrets(Arc::new(secrets))
            .with_variables(self.variables_for(workspace))
            .with_files(Arc::new(files))
            .with_scripts(Arc::clone(&self.scripts) as Arc<dyn openduct_flow::Scripts>)
            .with_workflows(self.workflows_for(workspace))
            // the openduct step
            .with_studio(Arc::new(own_api::Own {
                state: self.own.get().cloned().unwrap_or_default(),
                workspace: workspace.to_owned(),
            }))
            .with_memory(Arc::clone(&self.memory) as Arc<dyn openduct_flow::Memory>) // AI agents
            // forms-and-resume
            .with_waits(Arc::clone(&self.waits))
            .with_tables(self.tables_for(workspace)) // data tables
            // money caps: the price list, and each workflow's spend for the day
            .with_ledger(Arc::new(costs::Ledger {
                model: Arc::clone(&self.model),
                tables: Arc::clone(&self.tables),
                workspace: workspace.to_owned(),
            }))
            .with_desktops(Arc::clone(&self.desktops)) // computer use
            .with_file_store(run_files) // files
            .with_storage_roots(Arc::clone(&self.files_roots)); // storage
        // browser
        let live = live.with_browser(self.browser.clone());
        // approvals
        let live = live.with_approver(Arc::new(approvals::People {
            approvals: Arc::clone(&self.approvals),
            workspace: workspace.to_owned(),
        }));
        // command and SSH
        let live = live.with_commands(Arc::clone(&self.commands));
        Ok(Arc::new(live))
    }

    /// A workspace's variables, as its runs read them (`vars`): its own.
    pub(crate) fn variables_for(&self, workspace: &str) -> Arc<dyn openduct_flow::Variables> {
        Arc::new(variables::Held {
            model: Arc::clone(&self.model),
            workspace: workspace.to_owned(),
        })
    }

    /// The workflows a workspace's runs may run (run_workflow): its own.
    pub(crate) fn workflows_for(&self, workspace: &str) -> Arc<dyn openduct_flow::Workflows> {
        Arc::new(workflows::Definitions {
            model: Arc::clone(&self.model),
            workspace: workspace.to_owned(),
        })
    }

    /// A workspace's data tables and its workflows' state, and no other workspace's.
    pub(crate) fn tables_for(&self, workspace: &str) -> Arc<dyn openduct_flow::tables::Tables> {
        Arc::new(tables::WorkspaceTables {
            store: Arc::clone(&self.tables),
            workspace: workspace.to_owned(),
        })
    }

    /// Where a test run's scripts run: as a live run's.
    pub(crate) fn scripts_for(&self) -> Arc<dyn openduct_flow::Scripts> {
        Arc::clone(&self.scripts) as Arc<dyn openduct_flow::Scripts>
    }

    /// A workspace's files, as a test run reads them.
    pub(crate) fn files_for(&self, workspace: &str) -> Arc<dyn openduct_flow::Files> {
        Arc::new(files::Files::new(
            Arc::clone(&self.model),
            &self.broker,
            workspace,
        ))
    }
}

type Using<'c, T> = std::pin::Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'c>>;

impl State {
    /// Runs `f` with one of the node's connections to the broker.
    pub(crate) async fn with_client<T>(
        &self,
        f: impl for<'c> FnOnce(&'c mut openduct_broker::client::Routed) -> Using<'c, T>,
    ) -> Result<T, String> {
        // One of the node's shared connections (a few, lent out and given back): requests of the studio's page and
        // deliveries to webhooks do not wait in line behind one another on a single connection.
        let mut client = self
            .shared
            .lend()
            .await
            .map_err(|e| format!("cannot reach the broker: {e}"))?;
        f(&mut client).await
    }
}

/// The address people reach the studio by (`--studio-url`), checked: `None` when none is given.
fn checked_public_url(given: Option<&str>) -> Result<Option<String>, String> {
    let Some(url) = given.map(str::trim).filter(|u| !u.is_empty()) else {
        return Ok(None);
    };
    let url = url.trim_end_matches('/');
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    let host = rest.map(|r| r.split('/').next().unwrap_or_default());
    let fine = host.is_some_and(|h| !h.is_empty())
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '?' | '#' | '@' | '\\'));
    if fine {
        Ok(Some(url.to_owned()))
    } else {
        Err(format!(
            "--studio-url {url:?}: the address people reach the studio by, as https://flows.example.com (no query, \
             no user name)"
        ))
    }
}

/// Where vendors send a person back after an app sign-in: the studio's public address (`--studio-url`); without
/// one, this machine's own address (`localhost`) when the studio listens there and is not reached through an HTTPS
/// proxy; else none, and app sign-ins say so. Never what a request names: a forged `Host` cannot send a code
/// elsewhere.
fn sign_in_return(public: Option<&str>, listen: SocketAddr, behind_https: bool, tls: bool) -> Option<String> {
    if let Some(url) = public {
        return Some(format!("{url}/oauth/callback"));
    }
    let local = listen.ip().is_loopback() || listen.ip().is_unspecified();
    let scheme = if tls { "https" } else { "http" };
    (local && !behind_https).then(|| format!("{scheme}://localhost:{}/oauth/callback", listen.port()))
}

/// What the one-time addresses of runs that wait start with: the address given, else the first studio host (over
/// HTTPS when cookies are marked Secure - a proxy's - or on the studio's own port, over HTTPS when it serves it
/// itself), else the address the studio listens on.
fn public_url(public: Option<&str>, config: &Config, addr: SocketAddr) -> String {
    public_address(
        public,
        &config.hosts,
        config.secure_cookies,
        config.tls.is_some(),
        addr,
    )
}

fn public_address(
    given: Option<&str>,
    hosts: &[String],
    behind_https: bool,
    tls: bool,
    addr: SocketAddr,
) -> String {
    if let Some(url) = given.filter(|u| !u.trim().is_empty()) {
        return url.trim().trim_end_matches('/').to_owned();
    }
    let scheme = if tls { "https" } else { "http" };
    if let Some(host) = hosts.first() {
        return if behind_https {
            format!("https://{host}")
        } else {
            format!("{scheme}://{host}:{}", addr.port())
        };
    }
    if addr.ip().is_unspecified() {
        format!("{scheme}://localhost:{}", addr.port())
    } else {
        format!("{scheme}://{addr}")
    }
}

/// The studio, listening and ready to serve.
#[derive(Debug)]
pub struct Studio {
    listener: TcpListener,
    addr: SocketAddr,
    state: Arc<State>,
}

impl Studio {
    /// Listens, and reads what it keeps from the broker.
    pub async fn start(config: Config) -> Result<Self, String> {
        let public = checked_public_url(config.public_url.as_deref())?;
        let installation = config
            .installation
            .as_deref()
            .map(str::trim)
            .filter(|i| !i.is_empty());
        if installation.is_some_and(|i| !oauth_state::valid_installation(i)) {
            return Err(
                "--installation-id: small letters, digits and '-', at most 63, not starting or ending with '-'"
                    .to_owned(),
            );
        }
        let listener = TcpListener::bind(config.listen)
            .await
            .map_err(|e| format!("the studio cannot listen on {}: {e}", config.listen))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("the studio's address: {e}"))?;
        let model = Arc::new(model::Model::open(&config.broker).await?);
        // Keep nothing: the admin's choice, else the program's - before anything runs.
        openduct_flow::keep_values::set(keeping::chosen(&model.keeping, config.keep_values).await);
        let key_file = config.install.key_file.as_deref(); // unattended setup
        let (session_keys, vault) = match &config.cluster_secret {
            // unattended setup: the key from a file kept apart from the data, on every node alike.
            _ if let Some(file) = key_file => {
                let key = studio_key::read(file)?;
                (
                    auth::Keys::from_key(&studio_key::session_key(&key)?),
                    credentials::Vault::from_key(&key)?,
                )
            }
            Some(secret) => {
                let shared =
                    keys::shared(&config.broker, secret.as_bytes(), config.key_dir.as_deref()).await?;
                (
                    auth::Keys::from_key(&shared.session),
                    credentials::Vault::from_key(&shared.credentials)?,
                )
            }
            None => (
                auth::Keys::load(config.key_dir.as_deref())?,
                credentials::Vault::load(config.key_dir.as_deref())?,
            ),
        };
        let vault = Arc::new(vault);
        studio_key::check(&model, &vault, key_file).await?; // unattended setup
        // unattended setup: the admin and a first workspace, when asked for and not there yet.
        let token = config
            .install
            .admin_token_file
            .as_deref()
            .map(install::read_token)
            .transpose()?;
        let install = install::set_up(&model, &config.install, token.as_deref()).await?;
        drop(token);
        credentials::mark_first_seen(&model).await;
        vault.refresh(&model).await;
        // app sign-ins: the installation's name, and the key its states are signed with.
        let oauth_states = oauth_state::States::new(
            installation.map_or_else(|| session_keys.installation(), str::to_owned),
            session_keys.derived("oauth state"),
        );
        // forms-and-resume
        // Keep nothing: a waiting run's values sealed with the credentials' key.
        let seal: Arc<dyn openduct_flow::waits::Seal> = Arc::clone(&vault) as _;
        let waits = Arc::new(
            openduct_flow::waits::Waits::open_sealed(
                &config.broker,
                &public_url(public.as_deref(), &config, addr),
                Some(seal),
            )
            .await?,
        );
        waits.compact_every(config.trim_every.min(std::time::Duration::from_secs(60)));
        let tables = Arc::new(tables::Store::open(&config.broker).await?); // data tables
        let cicd = cicd::Store::open(&config.broker).await?; // developer CI/CD
        // installation: its hold, read before any workflow starts; its usage counts.
        let installation =
            installation::Installation::open(&config.broker, config.installation_token.as_deref()).await?;
        let usage = usage::Usage::open(&config.broker, config.runs_connector_sources).await?;
        let state = State {
            log_dir: config.log_dir.clone(),
            pipeline_runner: config.pipelines.clone(),
            runs_connector_sources: config.runs_connector_sources,
            pipes: pipelines::Pipes::default(),
            hosts: http::Hosts::new(addr, &config.hosts),
            tls: config.tls.clone(),
            keys: session_keys,
            failures: auth::Failures::default(),
            setup: tokio::sync::Mutex::new(()),
            // A studio set up as it starts is never set up by a visit: it asks for no setup token.
            setup_token: if install.first_visit_sets_up() {
                setup_token::needed(addr, config.setup_token.clone(), config.cluster_secret.as_deref())?
            } else {
                None
            },
            // Served over HTTPS, cookies go only over HTTPS.
            secure_cookies: config.secure_cookies || config.tls.is_some(),
            sign_in_return: sign_in_return(
                public.as_deref(),
                addr,
                config.secure_cookies,
                config.tls.is_some(),
            ),
            oauth_states,
            install,
            fastest_schedule: config.fastest_schedule,
            allow_private_network: config.allow_private_network,
            model_calls_unmasked: config.model_calls_unmasked,
            model,
            vault,
            broker: config.broker.clone(),
            shared: Arc::new(openduct_broker::client::Shared::new(
                &config.broker,
                std::time::Duration::from_secs(10),
                &openduct_broker::client::ClientSecurity::default(),
            )),
            manager: manager::Manager::default(),
            scripts: Arc::new(scripts::Scripts::with_limits(
                &config.scripts,
                Arc::clone(&config.runtimes),
            )),
            runtimes: Arc::clone(&config.runtimes),
            memory: Arc::new(openduct_flow::LogMemory::new(&config.broker)), // AI agents
            mcp: mcp::Limits::default(),                                     // MCP
            chat: chat::Chats::default(),                                    // chat trigger
            cicd,                                                            // developer CI/CD
            waits,
            forms: forms::Guard::default(),
            tables,                                 // data tables
            desktops: Arc::clone(&config.desktops), // computer use
            // browser
            browser: config.browser.clone(),
            // storage
            files_roots: Arc::clone(&config.files_roots),
            // approvals
            approvals: Arc::default(),
            // command and SSH
            commands: Arc::clone(&config.commands),
            // webhook guards
            trusted_proxies: config.trusted_proxies.clone(),
            hook_guard: hook_guard::Guard::new(config.webhook_sign_ins, workflows::now_ms()),
            trim_every: config.trim_every,
            installation,
            usage,
            own: std::sync::OnceLock::new(), // the openduct step
        };
        let state = Arc::new(state);
        let _ = state.own.set(Arc::downgrade(&state)); // the openduct step
        Ok(Self {
            listener,
            addr,
            state,
        })
    }

    /// The address it listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The setup token to tell whoever started it: the one its first account needs, while it has no account and
    /// asks for one. `None` once an account exists, or on this machine alone with none given.
    pub async fn setup_token(&self) -> Option<&str> {
        let token = self.state.setup_token.as_deref()?;
        let _ = self.state.model.users.refresh().await;
        self.state.model.users.is_empty().await.then_some(token)
    }

    /// Whether it serves HTTPS.
    pub fn serves_https(&self) -> bool {
        self.state.tls.is_some()
    }

    /// Whether its page is built into this program.
    pub fn has_page(&self) -> bool {
        assets::built()
    }

    /// Serves until `stop` completes, and keeps every workflow that is on running.
    pub async fn serve(self, stop: impl Future<Output = ()>) {
        let state = Arc::clone(&self.state);
        // Workflows changed by another node of the cluster are picked up within a few seconds.
        let syncing = tokio::spawn(async move {
            loop {
                keeping::sync(&state).await; // Keep nothing: a change made on another node
                state.installation.refresh().await; // a hold set on another node
                state.manager.sync(&state).await;
                state.pipes.sync(&state).await;
                state.vault.refresh(&state.model).await;
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
        });
        // Each workspace's new alerts, to the messengers its admins chose.
        let alerting = tokio::spawn(alerts::keep_alerting(Arc::clone(&self.state)));
        let counting = tokio::spawn(usage::keep_counting(Arc::clone(&self.state))); // installation
        // forms-and-resume: waits whose time has come are answered, on every node (the log says who was first).
        let (stop_sweeping, sweeping_stop) = tokio::sync::watch::channel(false);
        let sweeping = tokio::spawn(openduct_flow::waits::keep_sweeping(
            Arc::clone(&self.state.waits),
            sweeping_stop,
        ));
        // Keep nothing: what runs are done with, taken from the disk.
        let trimming = tokio::spawn(keeping::keep_trimming(
            Arc::clone(&self.state),
            self.state.trim_every,
            stop_sweeping.subscribe(),
        ));
        http::serve(self.listener, Arc::clone(&self.state), stop).await;
        syncing.abort();
        trimming.abort();
        alerting.abort();
        counting.abort();
        let _ = stop_sweeping.send(true);
        sweeping.abort();
        self.state.manager.stop_all().await;
        self.state.pipes.stop_all().await;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::public_address;

    #[test]
    fn one_time_addresses_start_with_https_when_the_studio_serves_it() {
        let at = |listen: &str| listen.parse().unwrap();
        let host = ["flows.example.com".to_owned()];
        let given = Some("https://flows.example.com/ ");
        assert_eq!(
            public_address(given, &host, false, true, at("0.0.0.0:5480")),
            "https://flows.example.com"
        );
        // Plain HTTP, as before.
        assert_eq!(
            public_address(None, &[], false, false, at("0.0.0.0:5480")),
            "http://localhost:5480"
        );
        assert_eq!(
            public_address(None, &host, false, false, at("0.0.0.0:5480")),
            "http://flows.example.com:5480"
        );
        assert_eq!(
            public_address(None, &host, true, false, at("0.0.0.0:5480")),
            "https://flows.example.com"
        );
        // The studio's own HTTPS, on its own port.
        assert_eq!(
            public_address(None, &[], false, true, at("0.0.0.0:5480")),
            "https://localhost:5480"
        );
        assert_eq!(
            public_address(None, &[], false, true, at("10.0.0.7:5480")),
            "https://10.0.0.7:5480"
        );
        assert_eq!(
            public_address(None, &host, false, true, at("0.0.0.0:5480")),
            "https://flows.example.com:5480"
        );
        // Behind a proxy that serves HTTPS on its own port, the proxy's address.
        assert_eq!(
            public_address(None, &host, true, true, at("0.0.0.0:5480")),
            "https://flows.example.com"
        );
    }

    use super::{checked_public_url, sign_in_return};

    #[test]
    fn the_public_address_is_checked_and_trimmed() {
        let ok = |u: &str| checked_public_url(Some(u)).unwrap();
        assert_eq!(
            ok("https://flows.example.com/"),
            Some("https://flows.example.com".to_owned())
        );
        assert_eq!(
            ok(" http://10.0.0.7:5480 "),
            Some("http://10.0.0.7:5480".to_owned())
        );
        assert_eq!(
            ok("https://example.com/openduct/"),
            Some("https://example.com/openduct".to_owned())
        );
        assert_eq!(checked_public_url(None).unwrap(), None);
        assert_eq!(ok("  "), None);
        for bad in [
            "flows.example.com",
            "ftp://flows.example.com",
            "https://",
            "https:///path",
            "https://flows.example.com/?next=x",
            "https://flows.example.com/#top",
            "https://user@flows.example.com",
            "https://flows example.com",
            "https://flows.example.com\\evil",
        ] {
            let e = checked_public_url(Some(bad)).unwrap_err();
            assert!(
                e.starts_with("--studio-url") && e.contains("https://flows.example.com"),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn the_sign_in_return_comes_from_configuration_only() {
        let at = |listen: &str| listen.parse().unwrap();
        let public = Some("https://flows.example.com");
        // The public address, wherever the studio listens and whatever is in front of it.
        for (listen, behind) in [
            ("127.0.0.1:5480", false),
            ("0.0.0.0:5480", true),
            ("10.0.0.7:5480", false),
        ] {
            assert_eq!(
                sign_in_return(public, at(listen), behind, false).as_deref(),
                Some("https://flows.example.com/oauth/callback")
            );
        }
        // Without one: this machine's own address, when the studio listens on it.
        for listen in ["127.0.0.1:5480", "0.0.0.0:5480", "[::1]:5480", "[::]:5480"] {
            assert_eq!(
                sign_in_return(None, at(listen), false, false).as_deref(),
                Some("http://localhost:5480/oauth/callback"),
                "{listen}"
            );
        }
        // Not on this machine's own address, or behind an HTTPS proxy: none, until --studio-url says.
        assert_eq!(sign_in_return(None, at("10.0.0.7:5480"), false, false), None);
        assert_eq!(sign_in_return(None, at("127.0.0.1:5480"), true, false), None);
        // Served over HTTPS by the studio itself: this machine's own address over HTTPS.
        assert_eq!(
            sign_in_return(None, at("127.0.0.1:5480"), false, true).as_deref(),
            Some("https://localhost:5480/oauth/callback")
        );
    }
}
