// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `openduct start`: OpenDuct in one command - the broker, and beside it the studio, the page in the browser where
//! workflows are built - in one program, stopped together. Every `openduct serve` setting works here too.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use clap::Args;
use tokio::sync::watch;

use crate::serve::{self, ServeArgs, say};

#[derive(Debug, Args)]
pub(crate) struct StartArgs {
    #[command(flatten)]
    serve: ServeArgs,
    /// Address the studio listens on. The default accepts only this machine; 0.0.0.0:5480 accepts others (put it
    /// behind HTTPS, and see --studio-host).
    #[arg(long, env = "OPENDUCT_STUDIO_LISTEN", default_value = "127.0.0.1:5480")]
    studio_listen: SocketAddr,
    /// A name the studio is reached by, beside localhost and its address (flows.example.com); comma-separated or
    /// repeated. A request naming any other is refused, so no other site can reach the studio through its own name.
    #[arg(long = "studio-host", env = "OPENDUCT_STUDIO_HOSTS", value_delimiter = ',')]
    studio_hosts: Vec<String>,
    /// The address people and other systems reach the studio by (https://flows.example.com): the one-time addresses
    /// of runs that wait for a form, an approval or a call start with it (default: the first --studio-host, or the
    /// studio's own address), and vendors send people back to <it>/oauth/callback after an app sign-in (default:
    /// http://localhost:<port>, when the studio listens on this machine's own address; otherwise app sign-ins need it).
    #[arg(long = "studio-url", env = "OPENDUCT_STUDIO_URL")]
    studio_url: Option<String>,
    /// The name app sign-ins' states give this installation (small letters, digits and '-', at most 63): what tells
    /// installations apart when several give vendors one return address. Default: sixteen hex digits derived from the
    /// installation's key.
    #[arg(long = "installation-id", env = "OPENDUCT_INSTALLATION_ID")]
    installation_id: Option<String>,
    /// A desktop a computer step may work, named: office=10.0.0.12:5900 (its VNC address). Repeated or
    /// comma-separated for several; none by default. Run each as a machine or a container of its own: a model acts
    /// on it. Every workspace may use every desktop given here.
    #[arg(long = "desktop", env = "OPENDUCT_DESKTOPS", value_delimiter = ',')]
    desktops: Vec<String>,
    /// Mark session cookies Secure: the studio is reached over HTTPS, through a proxy that ends TLS.
    #[arg(long, env = "OPENDUCT_STUDIO_SECURE_COOKIES")]
    studio_secure_cookies: bool,
    /// The certificate the studio serves HTTPS with (PEM: its own first, then the chain), with --studio-tls-key.
    /// The studio then speaks HTTPS only, TLS 1.3 only, and its cookies are Secure. Read when OpenDuct starts: a
    /// renewed certificate is taken by a restart.
    #[arg(long, env = "OPENDUCT_STUDIO_TLS_CERT", value_name = "FILE")]
    studio_tls_cert: Option<std::path::PathBuf>,
    /// The private key of --studio-tls-cert (PEM).
    #[arg(long, env = "OPENDUCT_STUDIO_TLS_KEY", value_name = "FILE")]
    studio_tls_key: Option<std::path::PathBuf>,
    /// Let workflows share a run's file by link (the share_file step): OpenDuct keeps the file and serves it at an
    /// address nobody can guess until the link expires (at most 7 days). Off by default. Needs the address links are
    /// reached at: --studio-url, or --file-links-url.
    #[arg(long, env = "OPENDUCT_FILE_LINKS")]
    file_links: bool,
    /// Serve file links on a listener of their own, and nothing else on it (0.0.0.0:5490): a file served there
    /// shares no origin with the studio. The studio's own port then serves no link. Needs --file-links-url.
    #[arg(long, env = "OPENDUCT_FILE_LINKS_ADDRESS", requires = "file_links")]
    file_links_address: Option<SocketAddr>,
    /// The address file links start with (https://files.example.net): that of --file-links-address, as people and
    /// services reach it. Default: --studio-url.
    #[arg(long, env = "OPENDUCT_FILE_LINKS_URL", requires = "file_links")]
    file_links_url: Option<String>,
    /// The most the installation's file links may hold at once, in MiB (default 1024): a link beyond it is refused.
    #[arg(long, env = "OPENDUCT_FILE_LINKS_DISK_MIB", requires = "file_links", value_parser = clap::value_parser!(u64).range(1..=1_048_576))]
    file_links_disk_mib: Option<u64>,
    /// Let workflows and the studio's pipelines reach this machine's own network: localhost, private ranges,
    /// link-local (a model server or a database beside OpenDuct, say). Off by default, so no workspace's workflow or
    /// pipeline can read what sits beside OpenDuct - a cloud's metadata service among it.
    #[arg(long, env = "OPENDUCT_ALLOW_PRIVATE_NETWORK")]
    allow_private_network: bool,
    /// Send workflows' models the text as it is. By default the values with a recognisable shape in a request to a
    /// model (e-mail addresses, phone numbers, cards, IBANs, IP addresses, national id numbers, keys, tokens,
    /// passwords in links) are replaced by numbered placeholders such as `[email 1]` before it leaves, and put back
    /// in the answer; names, postal addresses, free text and files' contents are not. For an installation whose
    /// models are its own to see everything (a model on its own machines, say).
    #[arg(long, env = "OPENDUCT_MODEL_CALLS_UNMASKED")]
    model_calls_unmasked: bool,
    /// The DevTools address of a Chrome or Chromium you run for browser steps and agents' browse tools:
    /// ws://127.0.0.1:9222, or a service's wss:// address. OpenDuct starts no browser itself; without this, a
    /// browser step says none is set up. Every workspace's workflows may use it.
    #[arg(long, env = "OPENDUCT_BROWSER")]
    browser: Option<String>,
    /// A folder of apps of your own (`<dir>/<id>/app.yaml`, see docs/apps.md), beside those OpenDuct comes with.
    #[arg(long, env = "OPENDUCT_APPS_DIR")]
    apps_dir: Option<std::path::PathBuf>,
    /// A folder of this machine workflows' storage steps may read and write, named: invoices=/srv/invoices.
    /// Repeated or comma-separated for several; none by default. Every workspace may use every folder given here, and
    /// nothing outside them.
    #[arg(long = "files-root", env = "OPENDUCT_FILES_ROOTS", value_delimiter = ',')]
    files_roots: Vec<String>,
    /// Let workflows' command steps run programs on this machine. Off by default; with it, only the programs named
    /// by --command run. Every workspace's workflows may run them, as the user OpenDuct runs as.
    #[arg(long, env = "OPENDUCT_ALLOW_COMMANDS")]
    allow_commands: bool,
    /// A program command steps may run, named: df=/bin/df. Repeated or comma-separated for several; a step names
    /// a program by this name, never by a path. Needs --allow-commands.
    #[arg(long = "command", env = "OPENDUCT_COMMANDS", value_delimiter = ',')]
    commands: Vec<String>,
    /// A shell command steps' scripts may run through: sh=/bin/sh, bash=/bin/bash, powershell=/usr/bin/pwsh. A
    /// script can do whatever the shell can: none by default. Needs --allow-commands.
    #[arg(long = "script-shell", env = "OPENDUCT_SCRIPT_SHELLS", value_delimiter = ',')]
    script_shells: Vec<String>,
    /// Let an ssh step keep the host key a server shows the first time (and require it from then on). Without it,
    /// an ssh step reaches only a server whose host key its credential holds.
    #[arg(long, env = "OPENDUCT_SSH_TRUST_FIRST_USE")]
    ssh_trust_first_use: bool,
    /// Let an agent's calls of command and ssh tools run without a person approving each one first.
    #[arg(long, env = "OPENDUCT_AGENT_COMMANDS_UNAPPROVED")]
    agent_commands_unapproved: bool,
    /// What each workflow's history keeps, where the workflow's own keep_runs does not say: for=30d (1h to 366d),
    /// most=5000 (the newest runs), and for successful, failed and by_hand runs all (whole) or steps (only their
    /// steps: no values). Repeated or comma-separated. By default every run is kept whole for 14 days.
    #[arg(long = "keep-runs", env = "OPENDUCT_KEEP_RUNS", value_delimiter = ',')]
    keep_runs: Vec<String>,
    /// What the installation keeps of its runs' values: none (Keep nothing: run outlines, configuration and the
    /// audit log; no inputs, results, set-aside failures, data tables or agents' memories) or all (Keep run data and
    /// tables, as each workflow says). The admin can change it while OpenDuct runs; that choice wins at the next
    /// start.
    #[arg(long = "keep-values", env = "OPENDUCT_KEEP_VALUES", value_parser = keep_values_of)]
    keep_values: Option<openduct_flow::keep_values::KeepValues>,
    /// Keeping nothing, how often (in seconds) the records runs are done with are taken from the disk.
    #[arg(long = "trim-every-secs", env = "OPENDUCT_TRIM_EVERY_SECS", default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=3600))]
    trim_every_secs: u64,
    /// A proxy or load balancer in front of the studio, as its address or a range (10.0.0.0/8); repeated or
    /// comma-separated. Only from these is a webhook caller's address read from X-Forwarded-For (or Forwarded):
    /// the right-most address in it that is not one of them. None by default: the connection's address is the
    /// caller's, and a forwarded header is never believed.
    #[arg(
        long = "trusted-proxy",
        env = "OPENDUCT_TRUSTED_PROXIES",
        value_delimiter = ','
    )]
    trusted_proxies: Vec<String>,
    /// Failed sign-ins from one address to one webhook, within --webhook-sign-in-window-secs, before that address
    /// is shut out of it for a cool-off.
    #[arg(long, env = "OPENDUCT_WEBHOOK_SIGN_IN_FAILURES", default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=10_000))]
    webhook_sign_in_failures: u32,
    #[arg(long, env = "OPENDUCT_WEBHOOK_SIGN_IN_WINDOW_SECS", default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=86_400))]
    webhook_sign_in_window_secs: u64,
    /// The first cool-off, in seconds; each next one for the same address is twice as long, up to an hour (or the
    /// first, if longer).
    #[arg(long, env = "OPENDUCT_WEBHOOK_COOL_OFF_SECS", default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=86_400))]
    webhook_cool_off_secs: u64,
    /// A file holding the installation's token: one line, at least 32 characters. A program that sends it
    /// (Authorization: Bearer <token>) may use the installation's own API - hold and release runs, read usage and
    /// activity (docs/studio/installation.md). Without it, only the installation's admin, signed in, may.
    #[arg(long, env = "OPENDUCT_INSTALLATION_TOKEN_FILE")]
    installation_token_file: Option<std::path::PathBuf>,
    /// A file holding the setup token: one line, at least 16 characters. The studio's first account - its admin's -
    /// is made only with it. Without this, a studio that listens on other than this machine's own address
    /// (127.0.0.1) makes a token at its start and writes it to its output; one on 127.0.0.1 asks for none. The nodes
    /// of a cluster all write the same token. Not used once an account exists.
    #[arg(long, env = "OPENDUCT_STUDIO_SETUP_TOKEN_FILE")]
    studio_setup_token_file: Option<std::path::PathBuf>,
    /// A file naming the identity providers people sign in to the studio with: OpenID Connect, Entra ID, SAML, LDAP
    /// directories, and a proxy in front of the studio that signs people in (docs/studio/sign-in.md). Their secrets
    /// are files of their own, which it names. Read when OpenDuct starts; passwords and the admin token go on working
    /// beside it.
    #[arg(long, env = "OPENDUCT_SIGN_IN_FILE", value_name = "FILE")]
    sign_in_file: Option<std::path::PathBuf>,
    /// Steps on this machine's Python and Node.js: which interpreters, and where their packages come from.
    #[command(flatten)]
    runtimes: crate::packages_cmd::RuntimeArgs,
    #[command(flatten)]
    unattended: Unattended,
}

/// Setting the studio up without a first visit, and what it allows: for a studio that is part of a service of its own,
/// or open to the internet from its first minute.
#[derive(Debug, Args)]
struct Unattended {
    /// The installation's admin, made as it starts (ops@example.com): the first visit then makes no account. Needs
    /// --admin-token-file. Where people sign in with a password, the admin's first password is the token.
    #[arg(long, env = "OPENDUCT_SETUP_ADMIN", requires = "admin_token_file")]
    setup_admin: Option<String>,
    /// A file holding the token that acts as the installation's admin on the studio's API (Authorization: Bearer):
    /// 32 to 256 characters, made beforehand (openssl rand -hex 32). Needs --setup-admin.
    #[arg(long, env = "OPENDUCT_ADMIN_TOKEN_FILE", requires = "setup_admin")]
    admin_token_file: Option<std::path::PathBuf>,
    /// Take no passwords: signing in with one, the first visit's setup and changing one are refused, and members are
    /// made without one. People come in another way: a frame a site makes for them, or a token.
    #[arg(long, env = "OPENDUCT_NO_PASSWORD_SIGN_IN")]
    no_password_sign_in: bool,
    /// A file holding the key credentials are sealed with (32 random bytes, or their base64 or hex), kept outside the
    /// data directory: a copy of the data alone opens no credential. Never made: a missing or wrong file stops the
    /// start, and so does starting without it once it was used.
    #[arg(long, env = "OPENDUCT_STUDIO_KEY_FILE")]
    studio_key_file: Option<std::path::PathBuf>,
    /// The memory each script's process may take, in MiB (1024 unless set).
    #[arg(long, env = "OPENDUCT_SCRIPT_MEMORY_MIB", value_parser = clap::value_parser!(u64).range(512..=65_536))]
    script_memory_mib: Option<u64>,
    /// How many scripts run at once; more wait their turn, in order, none refused. Any number unless set.
    #[arg(long, env = "OPENDUCT_SCRIPTS_AT_ONCE", value_parser = clap::value_parser!(u64).range(1..=4096))]
    scripts_at_once: Option<u64>,
    /// The shortest time in seconds a schedule may leave between two runs, or a trigger that looks for new items
    /// between two looks: a workflow asking for more is refused when it is saved or turned on. Any unless set.
    #[arg(long, env = "OPENDUCT_FASTEST_SCHEDULE_SECS", value_parser = clap::value_parser!(u64).range(1..=86_400))]
    fastest_schedule_secs: Option<u64>,
}

impl Unattended {
    fn install(&self) -> openduct_studio::Install {
        openduct_studio::Install {
            setup_admin: self.setup_admin.clone(),
            admin_token_file: self.admin_token_file.clone(),
            no_password_sign_in: self.no_password_sign_in,
            key_file: self.studio_key_file.clone(),
        }
    }

    fn scripts(&self) -> openduct_studio::ScriptLimits {
        openduct_studio::ScriptLimits {
            memory_mib: self.script_memory_mib,
            at_once: self.scripts_at_once.and_then(|n| usize::try_from(n).ok()),
        }
    }
}

fn keep_values_of(text: &str) -> Result<openduct_flow::keep_values::KeepValues, String> {
    openduct_flow::keep_values::KeepValues::parse(text)
}

/// What is kept when `--keep-values` does not say.
fn keep_values_given(
    given: Option<openduct_flow::keep_values::KeepValues>,
) -> openduct_flow::keep_values::KeepValues {
    given.unwrap_or(openduct_flow::keep_values::KeepValues::All)
}

pub(crate) async fn run(mut args: StartArgs) -> Result<(), String> {
    // Where everything is kept: worked out, and said, before anything else.
    args.serve.settle()?;
    args.serve
        .studio_key_file
        .clone_from(&args.unattended.studio_key_file);
    // A restore's test copy: its studio beside the installation's too, and told what it is.
    let test_copy = match (&args.serve.test_copy, args.serve.layout()) {
        (Some(marker), Some(layout)) => {
            if args.studio_listen == crate::backup::test_copy::DEFAULT_STUDIO {
                args.studio_listen = crate::backup::test_copy::STUDIO;
            }
            Some((
                marker.shown(layout),
                crate::backup::test_copy::said(marker, layout),
            ))
        }
        _ => None,
    };
    say(&args.serve.said());
    serve::init_logging(args.serve.log_format, args.serve.log_files());
    // Steps on this machine's interpreters, unconfined: never where OpenDuct is started with the installation's token.
    args.runtimes.check()?;
    // What the workflows' histories keep, where a workflow does not say.
    openduct_flow::runs::keep::set_installation(openduct_flow::runs::KeepRuns::from_flags(&args.keep_runs)?)?;
    // the studio over HTTPS: the certificate and key are read before anything starts.
    let studio_tls = studio_tls(args.studio_tls_cert.as_deref(), args.studio_tls_key.as_deref())?;
    // computer use: the desktops given are read before anything starts.
    let desktops = std::sync::Arc::new(openduct_flow::computer::Desktops::parse(&args.desktops)?);
    if !desktops.names().is_empty() {
        tracing::warn!(
            desktops = desktops.names().join(", "),
            "desktops computer steps may work"
        );
    }
    if args.model_calls_unmasked {
        tracing::warn!(
            "--model-calls-unmasked: workflows' models are sent personal data and secrets as written"
        );
    }
    if let Some(dir) = &args.apps_dir {
        let added = openduct_flow::app_files::add_dir(dir)?;
        tracing::info!(apps = added.len(), dir = %dir.display(), "apps of your own added");
    }
    // webhook guards: the proxies named are checked before anything starts.
    let trusted_proxies = args
        .trusted_proxies
        .iter()
        .filter(|p| !p.trim().is_empty())
        .map(|p| openduct_flow::ip_range::IpRange::parse(p).map_err(|e| format!("--trusted-proxy: {e}")))
        .collect::<Result<Vec<_>, _>>()?;
    if !trusted_proxies.is_empty() {
        let named: Vec<String> = trusted_proxies.iter().map(ToString::to_string).collect();
        tracing::info!(
            proxies = named.join(", "),
            "webhook callers' forwarded addresses are believed from these proxies"
        );
    }
    // browser: the address is read before anything starts.
    let browser = args
        .browser
        .as_deref()
        .map(openduct_flow::browser::Address::parse)
        .transpose()?;
    if let Some(browser) = &browser {
        tracing::info!(
            browser = browser.shown(),
            "the browser workflows' browser steps drive"
        );
    }
    // storage: the folders allowed are checked before anything starts.
    let files_roots = std::sync::Arc::new(openduct_flow::storage::Roots::parse(&args.files_roots)?);
    if !files_roots.names().is_empty() {
        tracing::info!(
            folders = files_roots.names().join(", "),
            "folders workflows may reach"
        );
    }
    // command and SSH: what the admin allows is checked before anything starts, and said.
    let mut commands =
        openduct_flow::shell::Commands::parse(args.allow_commands, &args.commands, &args.script_shells)?;
    commands.ssh_trust_first_use = args.ssh_trust_first_use;
    commands.tools_unapproved = args.agent_commands_unapproved;
    if commands.enabled() {
        tracing::warn!(
            programs = commands.programs().join(", "),
            script_shells = commands.shells().join(", "),
            "workflows may run these programs on this machine, as the user OpenDuct runs as"
        );
    }
    // installation: its token is read before anything starts, and never written anywhere.
    let installation_token = args
        .installation_token_file
        .as_deref()
        .map(openduct_studio::read_installation_token)
        .transpose()?;
    if installation_token.is_some() {
        tracing::info!("the installation's own API takes its token");
    }
    let setup_token = args
        .studio_setup_token_file
        .as_deref()
        .map(openduct_studio::read_setup_token)
        .transpose()?;
    let setup_token_given = setup_token.is_some();
    // Steps on this machine's Python and Node.js: found, and kept away from the data folder and every key given.
    let layout = args.serve.layout().cloned();
    let runtimes = crate::packages_cmd::discover(
        args.runtimes.settings(
            layout.as_ref().map(|l| l.data.as_path()),
            crate::packages_cmd::private_paths(
                &layout
                    .as_ref()
                    .map(crate::workspace::Layout::private)
                    .unwrap_or_default(),
            ),
        )?,
    )
    .await;
    let unconfined = runtimes.unconfined();
    let first_node = args.serve.first_node();
    let (stop, stopping) = watch::channel(false);
    let (ready, broker_ready) = tokio::sync::oneshot::channel();
    let key_dir = layout.as_ref().map(|l| l.keys.clone());
    let cluster_secret = args.serve.cluster.shared_secret()?;
    let (place, data) = match &layout {
        None => ("Data:", "in memory (lost when it stops)".to_owned()),
        Some(l) => match &l.workspace {
            Some(w) => (
                "Workspace:",
                format!(
                    "{}   (workflows, pipelines, files, backups: openduct status)",
                    w.display()
                ),
            ),
            None => ("Data:", l.data.display().to_string()),
        },
    };
    // The installation's folders, and its backups' schedule, for the studio to show.
    let folder = layout
        .as_ref()
        .map(|l| {
            let mut shown = l.shown();
            shown.backups = args
                .serve
                .backups
                .schedule(Some(l), false)
                .ok()
                .flatten()
                .map(|s| s.said());
            shown
        })
        .unwrap_or_default();
    let mut broker = tokio::spawn(serve::run_until(
        args.serve,
        stopped(stopping.clone()),
        move |addr| {
            let _ = ready.send(addr);
        },
        Some(openduct_flow::meters::prometheus),
    ));
    let listening = tokio::select! {
        addr = broker_ready => addr.ok(),
        ended = &mut broker => {
            return match ended {
                Ok(Ok(())) => Err("the broker stopped before it was ready".to_owned()),
                Ok(Err(e)) => Err(e),
                Err(e) => Err(format!("the broker failed: {e}")),
            };
        }
    };
    let Some(listening) = listening else {
        return Err("the broker stopped before it was ready".to_owned());
    };
    let studio = openduct_studio::Studio::start(openduct_studio::Config {
        listen: args.studio_listen,
        broker: reachable(listening).to_string(),
        hosts: args.studio_hosts,
        key_dir,
        secure_cookies: args.studio_secure_cookies,
        tls: studio_tls, // the studio over HTTPS
        allow_private_network: args.allow_private_network,
        model_calls_unmasked: args.model_calls_unmasked,
        cluster_secret,
        log_dir: crate::otel_log::dir(),
        folder,
        pipelines: pipeline_runner(&reachable(listening).to_string()),
        runs_connector_sources: first_node,
        desktops, // computer use
        // forms-and-resume
        public_url: args.studio_url,
        installation: args.installation_id,
        browser,                                 // browser
        files_roots,                             // storage
        commands: std::sync::Arc::new(commands), // command and SSH
        // webhook guards
        trusted_proxies,
        webhook_sign_ins: openduct_studio::hook_guard::SignInLimits {
            failures: args.webhook_sign_in_failures,
            window: std::time::Duration::from_secs(args.webhook_sign_in_window_secs),
            cool_off: std::time::Duration::from_secs(args.webhook_cool_off_secs),
        },
        keep_values: keep_values_given(args.keep_values),
        trim_every: std::time::Duration::from_secs(args.trim_every_secs),
        installation_token, // installation
        runtimes,
        setup_token,
        // Set up as it starts, and what it allows.
        install: args.unattended.install(),
        scripts: args.unattended.scripts(),
        fastest_schedule: args
            .unattended
            .fastest_schedule_secs
            .map(std::time::Duration::from_secs),
        // a run's file shared by link
        file_links: openduct_studio::FileLinkSettings {
            on: args.file_links,
            url: args.file_links_url,
            listen: args.file_links_address,
            disk_mib: args.file_links_disk_mib,
        },
        test_copy: test_copy.as_ref().map(|(shown, _)| shown.clone()),
        sign_in_file: args.sign_in_file, // signing in through an identity provider
    })
    .await;
    let studio = match studio {
        Ok(s) => s,
        Err(e) => {
            let _ = stop.send(true);
            let _ = broker.await;
            return Err(e);
        }
    };
    let page = studio.addr();
    let built = studio.has_page();
    let scheme = if studio.serves_https() { "https" } else { "http" };
    say("OpenDuct is running.");
    say(&format!(
        "  Studio:  {scheme}://{}{}",
        reachable(page),
        if built { "" } else { "   (built without its page)" }
    ));
    if let Some(links) = studio.links_addr() {
        say(&format!("  Links:   {links}   (file links only)"));
    }
    say(&format!("  Broker:  {listening}   (Kafka clients connect here)"));
    say(&format!("  {place:<8} {data}"));
    if let Some((_, words)) = &test_copy {
        say(&format!("  Test copy: {words}"));
    }
    // A studio other machines reach, with no account yet: its first account needs the token, said here only.
    match studio.setup_token().await {
        Some(_) if setup_token_given => {
            say("  Setup:   the studio's first account needs the setup token (--studio-setup-token-file).");
        }
        Some(token) => {
            say("  Setup:   the studio has no account yet. Its first account needs this token:");
            say(&format!("  Setup token: {token}"));
        }
        None => {}
    }
    if unconfined {
        say(&format!("  Warning: {}", openduct_script::runtimes::UNCONFINED));
    }
    say("Open the studio in a browser. Stop with Ctrl-C.");
    // The studio stops first, while the broker still answers: its workflows commit how far they got and leave their
    // groups, then the broker stops.
    let (stop_studio, studio_stopping) = watch::channel(false);
    let mut serving = tokio::spawn(studio.serve(stopped(studio_stopping)));
    let outcome = tokio::select! {
        () = serve::stopped() => Ok(()),
        ended = &mut broker => match ended {
            Ok(r) => r.and(Err("the broker stopped".to_owned())),
            Err(e) => Err(format!("the broker failed: {e}")),
        },
        _ = &mut serving => Err("the studio stopped".to_owned()),
    };
    let _ = stop_studio.send(true);
    if !serving.is_finished()
        && tokio::time::timeout(std::time::Duration::from_secs(20), &mut serving)
            .await
            .is_err()
    {
        serving.abort();
    }
    let _ = stop.send(true);
    if !broker.is_finished() {
        let _ = broker.await;
    }
    outcome
}

/// The studio's certificate and key, when both are given; refused, saying why, when only one is or they cannot be
/// read.
fn studio_tls(
    cert: Option<&std::path::Path>,
    key: Option<&std::path::Path>,
) -> Result<Option<openduct_studio::Tls>, String> {
    match (cert, key) {
        (None, None) => Ok(None),
        (Some(_), None) => {
            Err("--studio-tls-cert needs --studio-tls-key, the certificate's private key: give both, or neither"
                .to_owned())
        }
        (None, Some(_)) => {
            Err("--studio-tls-key needs --studio-tls-cert, the certificate it is the key of: give both, or neither"
                .to_owned())
        }
        (Some(cert), Some(key)) => {
            let tls = openduct_studio::Tls::from_pem_files(cert, key)?;
            tracing::info!(
                certificate = %cert.display(),
                "the studio serves HTTPS only (TLS 1.3)"
            );
            Ok(Some(tls))
        }
    }
}

/// Resolves once `stop` says so.
async fn stopped(mut stop: watch::Receiver<bool>) {
    while !*stop.borrow() {
        if stop.changed().await.is_err() {
            return;
        }
    }
}

/// An address to connect to: a listen address of every interface (0.0.0.0) is reached on this machine's own.
/// What runs the studio's pipelines: the program's own run loop, against this node's broker - following each
/// partition's leader round a cluster.
#[cfg(feature = "pipelines")]
#[derive(Debug)]
struct PipelineRunner {
    broker: String,
}

#[cfg(feature = "pipelines")]
impl openduct_studio::PipelineRunner for PipelineRunner {
    fn run(
        &self,
        run: openduct_studio::PipelineRun,
        stop: watch::Receiver<bool>,
        progress: std::sync::Arc<dyn Fn(u64, u64, u64) + Send + Sync>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send>> {
        // On a thread of its own: some connectors' clients cannot move between threads mid-run.
        let broker = self.broker.clone();
        let (done, outcome) = tokio::sync::oneshot::channel();
        let spawned = std::thread::Builder::new()
            .name("openduct-pipeline".to_owned())
            .spawn(move || {
                let result = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(|e| format!("cannot start the pipeline's runtime: {e}"))
                    .and_then(|rt| {
                        rt.block_on(crate::pipeline::run_inside(
                            crate::pipeline::Inside {
                                source: run.source,
                                topic_prefix: run.topic_prefix,
                                group: run.group,
                                named: run.secrets,
                                private_network: run.private_network,
                            },
                            &broker,
                            stop,
                            progress,
                        ))
                    });
                let _ = done.send(result);
            });
        Box::pin(async move {
            spawned.map_err(|e| format!("cannot start the pipeline: {e}"))?;
            outcome
                .await
                .unwrap_or_else(|_| Err("the pipeline's thread ended".to_owned()))
        })
    }
}

#[cfg(feature = "pipelines")]
fn pipeline_runner(broker: &str) -> Option<std::sync::Arc<dyn openduct_studio::PipelineRunner>> {
    Some(std::sync::Arc::new(PipelineRunner {
        broker: broker.to_owned(),
    }))
}

#[cfg(not(feature = "pipelines"))]
fn pipeline_runner(_: &str) -> Option<std::sync::Arc<dyn openduct_studio::PipelineRunner>> {
    None
}

fn reachable(addr: SocketAddr) -> SocketAddr {
    match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), addr.port())
        }
        IpAddr::V6(ip) if ip.is_unspecified() => {
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), addr.port())
        }
        _ => addr,
    }
}
