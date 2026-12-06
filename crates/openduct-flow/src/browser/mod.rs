// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The browser: a real Chrome or Chromium driven over its DevTools protocol, for the sites that have no API - a
//! portal signed in to, a page clicked through, a file fetched, a picture or a PDF of a page.
//!
//! **The browser is the admin's, and somewhere else.** OpenDuct starts no browser. The installation's admin runs one
//! (a container, see docs/studio.md) and gives its DevTools address when OpenDuct starts (`--browser
//! ws://127.0.0.1:9222`); without it the step says so. OpenDuct speaks to it with a client of its own ([`socket`],
//! [`cdp`]).
//!
//! **A profile of its own each time.** Every step - and every agent's session - gets a browser context made for it
//! and thrown away after it: no cookie, sign-in or page of one run is there for the next.
//!
//! **Guarded.** Every request a page makes is held until OpenDuct lets it go: only http and https, and - unless the
//! installation allows its own network (`--allow-private-network`) - only addresses of the internet's, by the name's
//! look-up here and, for a page's own answer, by where the browser says it came from. A step has a time, a count of
//! pages, and sizes for what it reads and fetches.
//!
//! **Values never become script.** An element is found by a selector or its text and acted on with the browser's own
//! input events; the scripts that find and read are fixed text given their values as JSON.
//!
//! **Runs that only look.** A test run and a preview open nothing: the step says what it would do, or gives the
//! `sample` it was written with.

use std::time::{Duration, Instant};

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use crate::files::RunFiles;
use crate::run::Effects;
use crate::template::Template;

pub(crate) mod cdp;
mod page;
pub(crate) mod settings;
mod socket;
pub(crate) mod tool;

pub use socket::Address;

use cdp::{Cdp, Guard};
use page::Find;

/// How long a step runs, by default and at most.
pub(crate) const TIME: Duration = Duration::from_secs(60);
pub(crate) const MOST_TIME: Duration = Duration::from_secs(600);
/// How long a wait for an element lasts, by default and at most.
pub(crate) const WAIT: Duration = Duration::from_secs(10);
pub(crate) const MOST_WAIT: Duration = Duration::from_secs(120);
/// The pages a step opens, by default and at most; and the most actions it has.
pub(crate) const PAGES: u64 = 20;
pub(crate) const MOST_PAGES: u64 = 100;
pub(crate) const MAX_ACTIONS: usize = 100;
/// The page's size, in pixels.
pub(crate) const VIEW: (u32, u32) = (1280, 800);

const NO_BROWSER: &str = "no browser is set up on this installation: its admin runs a Chrome or Chromium and starts \
                          OpenDuct with --browser ws://host:9222 (its DevTools address)";

/// The browser the installation's admin gave, and whether its pages may be on this installation's own network.
#[derive(Debug, Clone, Default)]
pub struct Browser {
    pub address: Option<Address>,
    pub allow_private: bool,
}

/// What a run's browser steps may do.
#[derive(Debug, Clone, Copy)]
pub enum Reach<'a> {
    /// A test run or a preview: nothing is opened; each step says what it would do.
    Shown,
    /// A real run.
    Live(&'a Browser),
}

/// An element a step names: by a CSS selector, or by what it says.
#[derive(Debug, Clone)]
pub enum Target {
    Selector(Template),
    Text(Template),
}

impl Target {
    fn find(&self, env: &Env<'_>) -> Result<Find, String> {
        Ok(match self {
            Self::Selector(t) => Find::Selector(t.render(env)?),
            Self::Text(t) => Find::Text(t.render(env)?),
        })
    }
}

/// One thing a step does on the page.
#[derive(Debug, Clone)]
pub enum Action {
    Open(Template),
    Click(Target),
    Type {
        into: Target,
        text: Option<Template>,
        /// A credential's field typed instead: the credential, the field. It is in no record.
        secret: Option<(String, String)>,
        clear: bool,
    },
    Select {
        from: Target,
        value: Template,
    },
    Press(&'static str),
    Scroll(Option<Target>, i64),
    WaitFor(Target, Duration),
    Wait(Duration),
    Read {
        name: String,
        selector: Template,
        attribute: Option<String>,
        all: bool,
    },
    Text(String),
    Fields(String),
    Screenshot(String, bool),
    Pdf(String),
    Download {
        name: String,
        link: Option<Template>,
        url: Option<Template>,
    },
    Back,
}

impl Action {
    fn kind(&self) -> &'static str {
        match self {
            Self::Open(_) => "open",
            Self::Click(_) => "click",
            Self::Type { .. } => "type",
            Self::Select { .. } => "select",
            Self::Press(_) => "press",
            Self::Scroll(..) => "scroll",
            Self::WaitFor(..) => "wait_for",
            Self::Wait(_) => "wait",
            Self::Read { .. } => "read",
            Self::Text(_) => "text",
            Self::Fields(_) => "fields",
            Self::Screenshot(..) => "screenshot",
            Self::Pdf(_) => "pdf",
            Self::Download { .. } => "download",
            Self::Back => "back",
        }
    }

    /// The name its result is kept under, when it has one.
    pub(crate) fn result_name(&self) -> Option<&str> {
        match self {
            Self::Read { name, .. }
            | Self::Text(name)
            | Self::Fields(name)
            | Self::Screenshot(name, _)
            | Self::Pdf(name)
            | Self::Download { name, .. } => Some(name),
            _ => None,
        }
    }
}

/// A `browser` step, as read.
#[derive(Debug, Clone)]
pub struct BrowserStep {
    /// The page opened first.
    pub url: Option<Template>,
    pub actions: Vec<Action>,
    pub timeout: Duration,
    pub max_pages: usize,
    pub viewport: (u32, u32),
    /// What a test run gives instead of opening anything.
    pub sample: Option<Json>,
}

/// What the actions gave: what was read, by name, and the files made, by name.
#[derive(Debug, Default)]
struct Got {
    read: Map<String, Json>,
    files: Vec<(String, Value)>,
    done: usize,
}

async fn act(
    cdp: &mut Cdp,
    effects: &dyn Effects,
    files: &RunFiles,
    action: &Action,
    env: &Env<'_>,
    got: &mut Got,
) -> Result<(), String> {
    match action {
        Action::Open(url) => cdp.open_page(url.render(env)?.trim()).await?,
        Action::Click(target) => {
            let found = cdp.point(&target.find(env)?).await?;
            cdp.click(&found).await?;
        }
        Action::Type {
            into,
            text,
            secret,
            clear,
        } => {
            let typed = match (text, secret) {
                (Some(t), _) => t.render(env)?,
                (None, Some((credential, field))) => effects
                    .credential(credential)?
                    .fields
                    .get(field)
                    .cloned()
                    .ok_or_else(|| format!("the credential {credential} has no field {field}"))?,
                (None, None) => String::new(),
            };
            cdp.type_into(&into.find(env)?, &typed, *clear).await?;
        }
        Action::Select { from, value } => cdp.choose(&from.find(env)?, &value.render(env)?).await?,
        Action::Press(key) => cdp.press(key).await?,
        Action::Scroll(to, by) => {
            let to = to.as_ref().map(|t| t.find(env)).transpose()?;
            cdp.scroll(to.as_ref(), *by).await?;
        }
        Action::WaitFor(target, wait) => {
            let q = match target.find(env)? {
                Find::Text(t) => json!({ "text": t }),
                Find::Selector(s) => json!({ "selector": s }),
                Find::Number(_) => json!({}),
            };
            cdp.wait_for(&q, *wait).await?;
        }
        Action::Wait(wait) => cdp.idle(*wait).await?,
        Action::Read {
            name,
            selector,
            attribute,
            all,
        } => {
            let read = cdp
                .read(&selector.render(env)?, attribute.as_deref(), *all)
                .await?;
            got.read.insert(name.clone(), read);
        }
        Action::Text(name) => {
            let page = cdp.text(page::MAX_TEXT).await?;
            got.read
                .insert(name.clone(), page.get("text").cloned().unwrap_or(Json::Null));
        }
        Action::Fields(name) => {
            let fields = cdp.fields().await?;
            got.read.insert(name.clone(), fields);
        }
        Action::Screenshot(name, full) => {
            let bytes = cdp.screenshot(*full).await?;
            let file = files
                .make(effects, &format!("{name}.png"), "image/png", bytes)
                .await?;
            got.files.push((name.clone(), file));
        }
        Action::Pdf(name) => {
            let bytes = cdp.pdf().await?;
            let file = files
                .make(effects, &format!("{name}.pdf"), "application/pdf", bytes)
                .await?;
            got.files.push((name.clone(), file));
        }
        Action::Download { name, link, url } => {
            let link = link.as_ref().map(|l| l.render(env)).transpose()?;
            let url = url.as_ref().map(|u| u.render(env)).transpose()?;
            let (bytes, kind, file_name) = cdp.fetch(link.as_deref(), url.as_deref()).await?;
            let kind = if kind.is_empty() {
                "application/octet-stream"
            } else {
                kind.as_str()
            };
            let file = files.make(effects, &file_name, kind, bytes).await?;
            got.files.push((name.clone(), file));
        }
        Action::Back => cdp.back().await?,
    }
    got.done += 1;
    Ok(())
}

/// Runs a `browser` step, or says what it would do.
pub(crate) async fn run(
    effects: &dyn Effects,
    files: &RunFiles,
    step: &BrowserStep,
    env: &Env<'_>,
) -> Result<Value, String> {
    let first = step.url.as_ref().map(|u| u.render(env)).transpose()?;
    let Reach::Live(browser) = effects.browser() else {
        // A test run or a preview: nothing is opened. The step gives its sample, or says what it would do; the
        // files it would make are there as empty stand-ins of their names, so the steps after it can be tried.
        let kinds: Vec<&str> = step.actions.iter().map(Action::kind).collect();
        let shown = match &step.sample {
            Some(sample) => sample.clone(),
            None => json!({ "test": "not opened", "url": first, "actions": kinds }),
        };
        let mut value = Value::from_json(&shown);
        let mut made = openduct_expr::Record::new();
        for action in &step.actions {
            let (name, file, kind) = match action {
                Action::Screenshot(name, _) => (name, format!("{name}.png"), "image/png"),
                Action::Pdf(name) => (name, format!("{name}.pdf"), "application/pdf"),
                Action::Download { name, .. } => (name, name.clone(), "application/octet-stream"),
                _ => continue,
            };
            made.insert(name.clone(), files.make(effects, &file, kind, Vec::new()).await?);
        }
        if let (false, Value::Record(record)) = (made.is_empty(), &mut value) {
            let record = std::sync::Arc::make_mut(record);
            if !record.contains_key("files") {
                record.insert("files".to_owned(), Value::record(made));
            }
        }
        return Ok(value);
    };
    let address = browser.address.as_ref().ok_or(NO_BROWSER)?;
    let until = Instant::now() + step.timeout;
    let guard = Guard::new(browser.allow_private, None);
    let mut cdp = Cdp::open(address, guard, until, step.max_pages, step.viewport).await?;
    let mut got = Got::default();
    let mut outcome = Ok(());
    if let Some(url) = &first {
        outcome = cdp.open_page(url.trim()).await.map_err(|e| format!("url: {e}"));
    }
    if outcome.is_ok() {
        for (i, action) in step.actions.iter().enumerate() {
            if let Err(why) = act(&mut cdp, effects, files, action, env, &mut got).await {
                outcome = Err(format!("actions[{i}] ({}): {why}", action.kind()));
                break;
            }
        }
    }
    // Where it ended, for the result: the page's address and title.
    let ended = match &outcome {
        Ok(()) => cdp.text(0).await,
        Err(_) => Ok(Json::Null),
    };
    let (blocked, dialogs, pages) = (cdp.blocked, cdp.dialogs.clone(), cdp.pages);
    cdp.close().await;
    outcome?;
    let ended = ended?;
    let mut result = json!({
        "url": ended.get("url"), "title": ended.get("title"), "read": got.read,
        "pages": pages, "actions": got.done, "blocked_requests": blocked, "dialogs": dialogs,
    });
    let mut value = Value::from_json(&result.take());
    if let Value::Record(record) = &mut value {
        let made = got.files.into_iter().collect::<openduct_expr::Record>();
        std::sync::Arc::make_mut(record).insert("files".to_owned(), Value::record(made));
    }
    Ok(value)
}
