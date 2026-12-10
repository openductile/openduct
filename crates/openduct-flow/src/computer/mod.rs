// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Computer use: a model works a whole desktop from pictures of it - it looks, clicks, types, presses keys, scrolls,
//! drags and waits, until the task is done.
//!
//! **The desktop is another machine.** It is a desktop the installation's admin runs for this - a Linux desktop in
//! a container, a Windows VM with a VNC server - and names when OpenDuct starts (`--desktop office=10.0.0.12:5900`).
//! A step names a desktop by that name and can reach no other: never the machine OpenDuct itself runs on. It is
//! seen and worked over VNC with a client of OpenDuct's own ([`rfb`]).
//!
//! **Any model that offers computer use**, in its provider's own form ([`wire`]): the credential's API says which.
//!
//! **Bounded and seen.** A step has a count of actions, a time, and tokens; every action is in its record with the
//! picture that followed it, kept as the run's files; a person can stop a session from the studio; and, when the
//! step asks (`approve: all`), a person approves each action that changes anything before it happens. A check the
//! model's provider wants acknowledged always waits for a person.
//!
//! **Runs that only look.** A test run and a preview connect to nothing: the step gives its `sample`, or says what
//! it would do.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use openduct_expr::{Env, Value};
use serde_json::{Map, Value as Json, json};

use crate::approval::{APPROVAL_TIME, Ask};
use crate::files::RunFiles;
use crate::run::Effects;
use crate::template::Template;

mod des;
mod png;
mod rfb;
pub mod wire;

use rfb::Desktop;
use wire::{Action, Call, Format, Outcome, Talk};

const ACTIONS: u64 = 30;
const MOST_ACTIONS: u64 = 200;
const TIME: Duration = Duration::from_secs(600);
const MOST_TIME: Duration = Duration::from_secs(1800);
const TOKENS: u64 = 2048;
const TOTAL_TOKENS: u64 = 500_000;
/// How long the desktop is left to settle after an action before it is looked at, by default and at most.
const SETTLE: Duration = Duration::from_millis(800);
const MOST_SETTLE: Duration = Duration::from_secs(10);
/// The largest picture a model is sent, in pixels: larger desktops are shown smaller.
const SHOWN: (u32, u32) = (1280, 800);
/// The most characters one action types.
const MAX_TYPED: usize = 10_000;
/// The most sessions running at once on one node.
const MAX_SESSIONS: usize = 20;

/// A session that runs: what it is, and whether a person asked it to stop.
#[derive(Debug)]
struct Running {
    workspace: String,
    workflow: String,
    step: String,
    desktop: String,
    actions: u64,
    stop: bool,
}

/// The desktops the installation's admin gave, and the sessions running on them.
#[derive(Debug, Default)]
pub struct Desktops {
    named: Vec<(String, String, u16)>,
    sessions: Mutex<(u64, BTreeMap<u64, Running>)>,
}

impl Desktops {
    /// The desktops given as `name=host:port` (`--desktop`): each a name of letters, digits, `-` and `_`.
    pub fn parse(given: &[String]) -> Result<Self, String> {
        let mut named: Vec<(String, String, u16)> = Vec::new();
        for one in given.iter().map(|g| g.trim()).filter(|g| !g.is_empty()) {
            let said = || format!("--desktop {one:?}: name=host:port, as office=10.0.0.12:5900");
            let (name, address) = one.split_once('=').ok_or_else(said)?;
            let (host, port) = address.trim().rsplit_once(':').ok_or_else(said)?;
            let port = port.parse::<u16>().map_err(|_| said())?;
            let name = name.trim();
            let fine = !name.is_empty()
                && name.len() <= 64
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            if !fine || crate::storage::net::host_ok(host).is_err() {
                return Err(said());
            }
            if named.iter().any(|(n, _, _)| n == name) {
                return Err(format!("--desktop: {name} is given twice"));
            }
            named.push((name.to_owned(), host.to_owned(), port));
        }
        Ok(Self {
            named,
            sessions: Mutex::default(),
        })
    }

    /// The desktops' names.
    pub fn names(&self) -> Vec<&str> {
        self.named.iter().map(|(n, _, _)| n.as_str()).collect()
    }

    fn address(&self, name: &str) -> Result<(&str, u16), String> {
        self.named
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, host, port)| (host.as_str(), *port))
            .ok_or_else(|| {
                if self.named.is_empty() {
                    format!(
                        "there is no desktop {name:?}: this installation has none (its admin runs one and starts \
                         OpenDuct with --desktop {name}=host:5900)"
                    )
                } else {
                    format!("there is no desktop {name:?}: this installation has {}", self.names().join(", "))
                }
            })
    }

    /// The sessions of `workspace` that run now.
    pub fn sessions(&self, workspace: &str) -> Vec<Json> {
        let Ok(held) = self.sessions.lock() else {
            return Vec::new();
        };
        held.1
            .iter()
            .filter(|(_, r)| r.workspace == workspace)
            .map(|(id, r)| {
                json!({ "id": id.to_string(), "workflow": r.workflow, "step": r.step, "desktop": r.desktop,
                        "actions": r.actions, "stopping": r.stop })
            })
            .collect()
    }

    /// Asks the session `id` of `workspace` to stop; false when there is none.
    pub fn stop(&self, workspace: &str, id: u64) -> bool {
        let Ok(mut held) = self.sessions.lock() else {
            return false;
        };
        match held.1.get_mut(&id).filter(|r| r.workspace == workspace) {
            Some(running) => {
                running.stop = true;
                true
            }
            None => false,
        }
    }

    fn begin(&self, running: Running) -> Result<u64, String> {
        let mut held = self
            .sessions
            .lock()
            .map_err(|_| "sessions cannot be kept".to_owned())?;
        if held.1.len() >= MAX_SESSIONS {
            return Err(format!(
                "{MAX_SESSIONS} desktop sessions run already: try again when one has ended"
            ));
        }
        if held.1.values().any(|r| r.desktop == running.desktop) {
            return Err(format!(
                "the desktop {} is in use by another run",
                running.desktop
            ));
        }
        held.0 += 1;
        let id = held.0;
        held.1.insert(id, running);
        Ok(id)
    }

    /// Notes an action of session `id`; true when a person asked it to stop.
    fn tick(&self, id: u64, actions: u64) -> bool {
        self.sessions.lock().is_ok_and(|mut held| {
            held.1.get_mut(&id).is_some_and(|r| {
                r.actions = actions;
                r.stop
            })
        })
    }
}

/// A session leaves the list when its run is over, however it ends.
struct Listed<'a>(&'a Desktops, u64);

impl Drop for Listed<'_> {
    fn drop(&mut self) {
        if let Ok(mut held) = self.0.sessions.lock() {
            held.1.remove(&self.1);
        }
    }
}

/// What a run's `computer` steps may do.
#[derive(Debug, Clone, Copy)]
pub enum Reach<'a> {
    /// A test run or a preview: nothing is connected to.
    Shown,
    /// A real run: the admin's desktops, and the workspace the run is of.
    Live(&'a Desktops, &'a str),
}

/// A `computer` step, as read.
#[derive(Debug, Clone)]
pub struct ComputerStep {
    /// The model's credential (an `ai` one).
    pub credential: String,
    pub model: Option<Template>,
    /// The desktop, by the admin's name for it; and the credential that holds its VNC password, when it has one.
    pub desktop: String,
    pub desktop_credential: Option<String>,
    pub instructions: Option<Template>,
    pub input: Template,
    /// The computer tool the model takes, when not the newest.
    pub tool: Option<String>,
    pub max_actions: u64,
    pub timeout: Duration,
    pub max_tokens: u64,
    pub max_total_tokens: u64,
    /// A person approves each action that changes anything.
    pub approve_all: bool,
    pub settle: Duration,
    pub sample: Option<Json>,
}

/// Reads a `computer` step's settings.
pub(crate) fn parse(
    body: &Json,
    at: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<ComputerStep, String> {
    const SETTINGS: &[&str] = &[
        "credential",
        "model",
        "desktop",
        "desktop_credential",
        "instructions",
        "input",
        "tool",
        "max_actions",
        "timeout",
        "max_tokens",
        "max_total_tokens",
        "approve",
        "settle",
        "sample",
    ];
    let s: &Map<String, Json> = body
        .as_object()
        .ok_or_else(|| format!("{at}: a set of settings"))?;
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of computer ({})",
            SETTINGS.join(", ")
        ));
    }
    let named = |name: &str, what: &str| {
        s.get(name)
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty() && !v.contains("{{"))
            .map(str::to_owned)
            .ok_or_else(|| format!("{at}.{name}: {what}"))
    };
    let optional = |name: &str| {
        s.get(name)
            .filter(|v| !v.is_null())
            .map(|v| template(v, &format!("{at}.{name}")))
            .transpose()
    };
    let count = |name: &str, default: u64, most: u64| match s.get(name) {
        None | Some(Json::Null) => Ok(default),
        Some(n) => n
            .as_u64()
            .filter(|n| (1..=most).contains(n))
            .ok_or_else(|| format!("{at}.{name}: 1 to {most}")),
    };
    let time = |name: &str, default: Duration, least: Duration, most: Duration| match s.get(name) {
        None | Some(Json::Null) => Ok(default),
        Some(t) => t
            .as_str()
            .and_then(crate::model::duration)
            .filter(|d| *d >= least && *d <= most)
            .ok_or_else(|| {
                format!(
                    "{at}.{name}: how long, from {}ms to {}s",
                    least.as_millis(),
                    most.as_secs()
                )
            }),
    };
    let tool = match s.get("tool") {
        None | Some(Json::Null) => None,
        Some(Json::String(t)) if !t.trim().is_empty() => Some(t.trim().to_owned()),
        Some(_) => {
            return Err(format!(
                "{at}.tool: the computer tool the model takes, as {}",
                wire::TOOLSET
            ));
        }
    };
    if let Some(named) = &tool
        && named != "computer"
    {
        Format::of(true, Some(named)).map_err(|e| format!("{at}.{e}"))?;
    }
    Ok(ComputerStep {
        credential: named(
            "credential",
            "the model's credential (an ai one whose model offers computer use)",
        )?,
        model: optional("model")?,
        desktop: named(
            "desktop",
            "the desktop, by the name the installation's admin gave it (--desktop name=host:port)",
        )?,
        desktop_credential: s
            .get("desktop_credential")
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
        instructions: optional("instructions")?,
        input: optional("input")?.ok_or_else(|| format!("{at}.input: the task, in full"))?,
        tool,
        max_actions: count("max_actions", ACTIONS, MOST_ACTIONS)?,
        timeout: time("timeout", TIME, Duration::from_secs(10), MOST_TIME)?,
        max_tokens: count("max_tokens", TOKENS, 16_000)?,
        max_total_tokens: count("max_total_tokens", TOTAL_TOKENS, 5_000_000)?,
        approve_all: match s.get("approve").and_then(Json::as_str) {
            None if s.get("approve").is_none_or(Json::is_null) => false,
            Some("none") => false,
            Some("all") => true,
            _ => {
                return Err(format!(
                    "{at}.approve: none, or all (a person approves each action first)"
                ));
            }
        },
        settle: time("settle", SETTLE, Duration::from_millis(100), MOST_SETTLE)?,
        sample: s.get("sample").filter(|v| !v.is_null()).cloned(),
    })
}

/// The keys of a combination (`ctrl+s`), as keysyms.
fn combination(keys: &str) -> Result<Vec<u32>, String> {
    let named: Vec<&str> = if keys == "+" {
        vec!["+"]
    } else {
        keys.split('+').map(str::trim).collect()
    };
    if named.is_empty() || named.len() > 6 {
        return Err(format!("{keys:?} is not a key or a combination of keys"));
    }
    named
        .iter()
        .map(|name| rfb::keysym_named(name).ok_or_else(|| format!("{name:?} is not a key OpenDuct knows")))
        .collect()
}

async fn press(desktop: &mut Desktop, keys: &[u32], held: Duration) -> Result<(), String> {
    for key in keys {
        desktop.key(*key, true).await?;
    }
    tokio::time::sleep(held).await;
    for key in keys.iter().rev() {
        desktop.key(*key, false).await?;
    }
    Ok(())
}

const TAP: Duration = Duration::from_millis(30);

/// Does one action on the desktop. Places come as the model named them, in the picture of size `shown`.
async fn perform(
    desktop: &mut Desktop,
    action: &Action,
    shown: (u32, u32),
) -> Result<Option<String>, String> {
    let real = (u32::from(desktop.width), u32::from(desktop.height));
    let place = |at: (i64, i64)| png::to_desktop(at, shown, real);
    match action {
        Action::Screenshot | Action::Zoom(_) => {}
        Action::Click {
            at,
            button,
            times,
            held,
        } => {
            if let Some(at) = at {
                let (x, y) = place(*at);
                desktop.move_to(x, y).await?;
            }
            let held = held
                .iter()
                .map(|k| combination(k))
                .collect::<Result<Vec<_>, _>>()?
                .concat();
            for key in &held {
                desktop.key(*key, true).await?;
            }
            for _ in 0..(*times).clamp(1, 3) {
                desktop.button(*button, true).await?;
                tokio::time::sleep(TAP).await;
                desktop.button(*button, false).await?;
                tokio::time::sleep(TAP).await;
            }
            for key in held.iter().rev() {
                desktop.key(*key, false).await?;
            }
        }
        Action::Move(at) => {
            let (x, y) = place(*at);
            desktop.move_to(x, y).await?;
        }
        Action::Drag(path) => {
            for (i, at) in path.iter().enumerate() {
                let (x, y) = place(*at);
                desktop.move_to(x, y).await?;
                if i == 0 {
                    desktop.button(rfb::LEFT, true).await?;
                }
                tokio::time::sleep(TAP).await;
            }
            desktop.button(rfb::LEFT, false).await?;
        }
        Action::Button(down) => desktop.button(rfb::LEFT, *down).await?,
        Action::Type(text) => {
            if text.chars().count() > MAX_TYPED {
                return Err(format!("at most {MAX_TYPED} characters are typed at once"));
            }
            for c in text.chars() {
                let key = rfb::keysym_of(c);
                desktop.key(key, true).await?;
                desktop.key(key, false).await?;
            }
        }
        Action::Key(keys, times) => {
            let keys = combination(keys)?;
            for _ in 0..(*times).clamp(1, 100) {
                press(desktop, &keys, TAP).await?;
            }
        }
        Action::Hold(keys, seconds) => {
            let keys = combination(keys)?;
            press(desktop, &keys, Duration::from_secs_f64(seconds.clamp(0.0, 10.0))).await?;
        }
        Action::Scroll { at, right, down } => {
            if let Some(at) = at {
                let (x, y) = place(*at);
                desktop.move_to(x, y).await?;
            }
            for (clicks, forward, back) in [
                (*down, rfb::WHEEL_DOWN, rfb::WHEEL_UP),
                (*right, rfb::WHEEL_RIGHT, rfb::WHEEL_LEFT),
            ] {
                let button = if clicks >= 0 { forward } else { back };
                for _ in 0..clicks.unsigned_abs().min(50) {
                    desktop.button(button, true).await?;
                    desktop.button(button, false).await?;
                }
            }
        }
        Action::Wait(seconds) => tokio::time::sleep(Duration::from_secs_f64(seconds.clamp(0.0, 30.0))).await,
        Action::Cursor => {
            // Where the pointer is, in the picture the model sees.
            let x = u64::from(desktop.pointer.0) * u64::from(shown.0) / u64::from(real.0.max(1));
            let y = u64::from(desktop.pointer.1) * u64::from(shown.1) / u64::from(real.1.max(1));
            return Ok(Some(format!("X={x},Y={y}")));
        }
        Action::Unknown(name) => return Err(format!("{name}: not an action this desktop takes")),
    }
    Ok(None)
}

/// The desktop's picture as the model is sent it: whole, or the part a zoom asks for.
fn picture(desktop: &Desktop, shown: (u32, u32), zoom: Option<[i64; 4]>) -> Result<Vec<u8>, String> {
    let (frame, w, h) = desktop.frame();
    let real = (u32::from(w), u32::from(h));
    let Some([x0, y0, x1, y1]) = zoom else {
        return png::encode(&png::scaled(frame, real, shown), shown.0, shown.1);
    };
    let (a, b) = (
        png::to_desktop((x0, y0), shown, real),
        png::to_desktop((x1, y1), shown, real),
    );
    let (left, top) = (usize::from(a.0.min(b.0)), usize::from(a.1.min(b.1)));
    let (width, height) = (
        usize::from(a.0.abs_diff(b.0)).max(1),
        usize::from(a.1.abs_diff(b.1)).max(1),
    );
    let mut part = Vec::with_capacity(width * height * 3);
    for row in top..top + height {
        let start = (row * usize::from(w) + left) * 3;
        part.extend_from_slice(
            frame
                .get(start..start + width * 3)
                .ok_or("a zoom outside the screen")?,
        );
    }
    let size = (
        u32::try_from(width).unwrap_or(1),
        u32::try_from(height).unwrap_or(1),
    );
    let to = png::shown_size(size.0, size.1, SHOWN);
    png::encode(&png::scaled(&part, size, to), to.0, to.1)
}

/// What a session came to, for the step's result.
#[derive(Debug, Default)]
struct Record {
    actions: Vec<Json>,
    pictures: Vec<Value>,
    turns: u64,
    tokens: (u64, u64),
}

struct Session<'a> {
    effects: &'a dyn Effects,
    files: &'a RunFiles,
    step: &'a ComputerStep,
    desktops: &'a Desktops,
    id: u64,
    workflow: &'a str,
    name: &'a str,
    shown: (u32, u32),
    done: u64,
    record: Record,
}

impl Session<'_> {
    /// A person's yes, where the step or the model's provider asks for one.
    async fn approved(&self, desktop: &mut Desktop, what: &str) -> Result<(), String> {
        let ask = Ask {
            workflow: self.workflow.to_owned(),
            tool: self.name.to_owned(),
            kind: "computer".to_owned(),
            what: what.to_owned(),
            place: format!("the desktop {}", self.step.desktop),
        };
        let asked = Instant::now();
        let answer = tokio::time::timeout(APPROVAL_TIME, self.effects.approve(ask)).await;
        // The wait for a person is not the session's time.
        desktop.until += asked.elapsed();
        match answer {
            Ok(Ok(Value::Bool(true))) => Ok(()),
            Ok(Ok(_)) => Err("a person refused this action: it was not done".to_owned()),
            Ok(Err(e)) => Err(format!("this action needs a person's approval first: {e}")),
            Err(_) => Err("nobody approved this action in time: it was not done".to_owned()),
        }
    }

    /// Does one call's actions; what the model is told of it. `last`: the turn's last call, answered with a picture.
    async fn call(&mut self, desktop: &mut Desktop, call: &Call, last: bool) -> Result<Outcome, String> {
        if self.desktops.tick(self.id, self.done) {
            return Err("a person stopped this session".to_owned());
        }
        let mut said = None;
        let mut zoom = None;
        let mut looked = false;
        for action in &call.actions {
            let started = Instant::now();
            let mut entry = json!({ "n": self.record.actions.len() + 1, "did": action.shown() });
            let outcome = if self.done >= self.step.max_actions && action.acts() {
                Err(format!(
                    "the step has done its {} actions: say what was done, and what is left",
                    self.step.max_actions
                ))
            } else {
                let needs = action.acts() && (self.step.approve_all || !call.safety.is_empty());
                let allowed = if needs {
                    self.approved(desktop, &action.shown()).await
                } else {
                    Ok(())
                };
                match allowed {
                    Ok(()) => perform(desktop, action, self.shown).await,
                    Err(refused) => Err(refused),
                }
            };
            if action.acts() {
                self.done += 1;
            }
            match action {
                Action::Zoom(region) => zoom = Some(*region),
                Action::Screenshot => looked = true,
                _ => {}
            }
            if let Some(fields) = entry.as_object_mut() {
                fields.insert(
                    "ms".to_owned(),
                    json!(u64::try_from(started.elapsed().as_millis()).unwrap_or(0)),
                );
                if let Err(why) = &outcome {
                    fields.insert("error".to_owned(), json!(why));
                }
            }
            self.record.actions.push(entry);
            tracing::info!(
                target: "openduct::audit",
                workflow = self.workflow, step = self.name, desktop = self.step.desktop.as_str(),
                did = action.shown().as_str(), failed = outcome.is_err(), "an action on a desktop"
            );
            match outcome {
                Ok(text) => said = text.or(said),
                Err(why) => return Ok(Outcome::Failed(why)),
            }
        }
        if self.desktops.tick(self.id, self.done) {
            return Err("a person stopped this session".to_owned());
        }
        if !(last || looked || zoom.is_some()) {
            return Ok(Outcome::Text(said.unwrap_or_else(|| "OK".to_owned())));
        }
        tokio::time::sleep(self.step.settle).await;
        desktop.refresh().await?;
        let png = picture(desktop, self.shown, zoom)?;
        // Every picture the model was sent is kept with the run, as far as the run's room for files goes.
        let name = format!("{}-{:03}.png", self.name, self.record.pictures.len() + 1);
        if let Ok(file) = self
            .files
            .make(self.effects, &name, "image/png", png.clone())
            .await
        {
            if let Some(Json::Object(entry)) = self.record.actions.last_mut() {
                entry.insert("picture".to_owned(), json!(name));
            }
            self.record.pictures.push(file);
        }
        Ok(Outcome::Picture(png))
    }
}

/// Runs a `computer` step of `workflow`'s, or says what it would do.
pub(crate) async fn run(
    effects: &dyn Effects,
    files: &RunFiles,
    step: &ComputerStep,
    workflow: &str,
    name: &str,
    env: &Env<'_>,
) -> Result<Value, String> {
    let task = step.input.render(env).map_err(|e| format!("input: {e}"))?;
    let instructions = step
        .instructions
        .as_ref()
        .map(|t| t.render(env))
        .transpose()?
        .unwrap_or_default();
    let Reach::Live(desktops, workspace) = effects.computer() else {
        if let Some(sample) = &step.sample {
            return Ok(Value::from_json(sample));
        }
        return Ok(Value::from_json(
            &json!({ "test": "not run", "desktop": step.desktop, "task": task }),
        ));
    };
    let credential = effects.credential(&step.credential)?;
    let messages_api = credential
        .fields
        .get("api")
        .is_some_and(|a| a.trim() == "messages");
    let format = Format::of(messages_api, step.tool.as_deref())?;
    let model = match &step.model {
        Some(m) => m.render(env)?,
        None => credential.fields.get("model").cloned().unwrap_or_default(),
    };
    if model.trim().is_empty() {
        return Err("model: which model works the desktop (the step's, or the credential's)".to_owned());
    }
    let (host, port) = desktops.address(&step.desktop)?;
    let password = match &step.desktop_credential {
        Some(named) => {
            let held = effects.credential(named)?;
            if held.kind != "vnc" {
                return Err(format!(
                    "{named} is a {} credential: a desktop takes a vnc one",
                    held.kind
                ));
            }
            held.fields.get("password").cloned()
        }
        None => None,
    };
    let id = desktops.begin(Running {
        workspace: workspace.to_owned(),
        workflow: workflow.to_owned(),
        step: name.to_owned(),
        desktop: step.desktop.clone(),
        actions: 0,
        stop: false,
    })?;
    let _listed = Listed(desktops, id);
    let until = Instant::now() + step.timeout;
    let at = format!("the desktop {}", step.desktop);
    let stream = tokio::time::timeout(
        Duration::from_secs(15),
        tokio::net::TcpStream::connect((host, port)),
    )
    .await
    .map_err(|_| format!("{at} did not answer in time"))?
    .map_err(|e| format!("{at} cannot be reached: {e}"))?;
    let _ = stream.set_nodelay(true);
    let mut desktop = Desktop::start(stream, &at, password.as_deref(), until).await?;
    let shown = png::shown_size(u32::from(desktop.width), u32::from(desktop.height), SHOWN);
    let mut session = Session {
        effects,
        files,
        step,
        desktops,
        id,
        workflow,
        name,
        shown,
        done: 0,
        record: Record::default(),
    };
    let mut talk = Talk::new(format, &model, &instructions, &task, step.max_tokens, shown);
    let outcome = converse(&mut session, &mut desktop, &mut talk, &credential).await;
    let about = json!({ "name": desktop.name, "width": desktop.width, "height": desktop.height });
    desktop.close().await;
    let record = session.record;
    let mut result = Value::from_json(&json!({
        "text": outcome.as_ref().ok(), "actions": record.actions, "turns": record.turns,
        "tokens": { "input": record.tokens.0, "output": record.tokens.1 }, "desktop": about,
    }));
    if let Value::Record(fields) = &mut result {
        std::sync::Arc::make_mut(fields).insert("pictures".to_owned(), Value::list(record.pictures));
    }
    match outcome {
        Ok(_) => Ok(result),
        // What was done before it failed is in the log and in the failed step's record; the step's failure says how
        // far it got.
        Err(why) => {
            let mut did: Json = serde_json::from_str(&result.to_json()).unwrap_or(Json::Null);
            if let Some(fields) = did.as_object_mut() {
                fields.remove("text");
            }
            crate::agent::partial::keep(Some(did));
            Err(format!("{why} (after {} action(s) on {at})", session.done))
        }
    }
}

/// The turns: the model asked, its calls done, their outcomes given back, until it answers in words.
async fn converse(
    session: &mut Session<'_>,
    desktop: &mut Desktop,
    talk: &mut Talk,
    credential: &crate::apps::Credential,
) -> Result<String, String> {
    // Whether the model has used the computer tool at all - to look at the screen, if nothing else.
    let mut used = false;
    loop {
        if session.desktops.tick(session.id, session.done) {
            return Err("a person stopped this session".to_owned());
        }
        let left = desktop.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(format!(
                "the session ran for more than {}s",
                session.step.timeout.as_secs()
            ));
        }
        // A turn past the last action lets the model say what it did; one more than that ends the step.
        if session.record.turns > session.step.max_actions + 5 {
            return Err(format!(
                "the model went on past its {} actions",
                session.step.max_actions
            ));
        }
        let request = talk.request(credential, left.min(Duration::from_secs(300)))?;
        // Personal data and secrets masked on the way, and put back in what the model says to type or do.
        let answer = crate::masking::send(session.effects, request).await?;
        let Value::Record(answer) = answer else {
            return Err("the model's API gave no answer".to_owned());
        };
        let body = answer.get("body").map(Value::to_json).unwrap_or_default();
        let body: Json = serde_json::from_str(&body).unwrap_or(Json::Null);
        let turn = talk.answer(&body)?;
        session.record.turns += 1;
        session.record.tokens.0 += turn.tokens_in;
        session.record.tokens.1 += turn.tokens_out;
        if session.record.tokens.0 + session.record.tokens.1 > session.step.max_total_tokens {
            return Err(format!(
                "the session used more than {} tokens",
                session.step.max_total_tokens
            ));
        }
        if turn.calls.is_empty() {
            // Words alone, from a model that never looked: it did not do the task, whatever it says. A model with
            // no computer tool of its own answers so - it is not one for this step.
            if !used {
                let said: String = turn.text.chars().take(300).collect();
                return Err(format!(
                    "the model answered in words without once looking at the desktop or acting on it: a computer \
                     step takes a model that uses the computer tool it is offered - check the model, and the step's \
                     `tool`. It said: {said}"
                ));
            }
            return Ok(turn.text);
        }
        used = true;
        let mut outcomes = Vec::with_capacity(turn.calls.len());
        let count = turn.calls.len();
        let mut failed = false;
        for (i, call) in turn.calls.into_iter().enumerate() {
            let outcome = if failed {
                Outcome::Failed("Not executed: an earlier computer action in this turn failed.".to_owned())
            } else {
                session.call(desktop, &call, i + 1 == count).await?
            };
            failed |= matches!(outcome, Outcome::Failed(_));
            outcomes.push((call, outcome));
        }
        talk.results(&outcomes);
    }
}
