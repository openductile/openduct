// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `browse`: the browser as an agent's tool. The agent is shown the page as text - its address, its title, what it
//! says, and everything that can be acted on, each numbered - and acts by number: open an address, click [3], type
//! into [5], choose, press a key, scroll, go back. One browser session, with a profile of its own, lasts the agent's
//! step and is thrown away after it.
//!
//! Bounded: a count of actions, a time and a count of pages for the session, and - when the tool names them - the
//! hosts its pages may be on. A credential's field is typed by its name (`secrets`), so the model never reads it.
//! When the tool asks for it (`approve: submit`, or `all`), a person approves a click that sends a form, or every
//! action that changes the page, before it happens.

use std::time::{Duration, Instant};

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::cdp::{Cdp, Guard};
use super::page::{Find, KEYS};
use super::{MOST_PAGES, PAGES, Reach, VIEW};
use crate::agent::{Pending, Tool, ToolSpec};
use crate::approval::{APPROVAL_TIME, Ask};
use crate::run::Effects;
use crate::template::Template;

/// The actions one session takes, by default and at most.
const ACTIONS: u64 = 30;
const MOST_ACTIONS: u64 = 200;
/// How long one session lasts, by default and at most.
const SESSION: Duration = Duration::from_secs(600);
const MOST_SESSION: Duration = Duration::from_secs(1800);
/// How much of a page the model is shown: characters of its text, and elements.
const SHOWN_TEXT: usize = 6_000;
const SHOWN_ELEMENTS: usize = 120;
const MAX_HOSTS: usize = 50;

/// When a person approves before the browser acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approve {
    /// Never.
    None,
    /// Before a click that sends a form, and before Enter.
    Submit,
    /// Before every action that changes the page (open, click, type, select, press).
    All,
}

/// The `browse` tool of an agent, as read.
#[derive(Debug, Clone)]
pub struct BrowseDef {
    /// The page the session starts on.
    pub start: Option<Template>,
    /// The hosts its pages may be on (each, and the names under it); none: any.
    pub hosts: Option<Vec<String>>,
    pub max_actions: usize,
    pub max_pages: usize,
    pub timeout: Duration,
    pub approve: Approve,
    /// What the model may have typed without reading it: a name, the credential, the field.
    pub secrets: Vec<(String, String, String)>,
}

/// Reads the tool's settings.
pub(crate) fn parse(
    body: &Json,
    at: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
) -> Result<BrowseDef, String> {
    let empty = Map::new();
    let s = match body {
        Json::Null => &empty,
        Json::Object(s) => s,
        _ => {
            return Err(format!(
                "{at}: a set of settings (start, hosts, max_actions, approve, secrets)"
            ));
        }
    };
    const SETTINGS: &[&str] = &[
        "start",
        "hosts",
        "max_actions",
        "max_pages",
        "timeout",
        "approve",
        "secrets",
    ];
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of browse ({})",
            SETTINGS.join(", ")
        ));
    }
    let hosts = match s.get("hosts") {
        None | Some(Json::Null) => None,
        Some(Json::Array(list)) if !list.is_empty() && list.len() <= MAX_HOSTS => Some(
            list.iter()
                .map(|h| {
                    h.as_str()
                        .map(|h| h.trim().to_ascii_lowercase())
                        .filter(|h| {
                            !h.is_empty()
                                && h.len() <= 253
                                && h.bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
                        })
                        .ok_or_else(|| format!("{at}.hosts: host names, as portal.example.com"))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Some(_) => return Err(format!("{at}.hosts: a list of host names, at most {MAX_HOSTS}")),
    };
    let count = |name: &str, default: u64, most: u64| -> Result<usize, String> {
        match s.get(name) {
            None | Some(Json::Null) => Ok(usize::try_from(default).unwrap_or(1)),
            Some(n) => n
                .as_u64()
                .filter(|n| (1..=most).contains(n))
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| format!("{at}.{name}: 1 to {most}")),
        }
    };
    let approve = match s.get("approve").and_then(Json::as_str) {
        None if s.get("approve").is_none_or(Json::is_null) => Approve::None,
        Some("none") => Approve::None,
        Some("submit") => Approve::Submit,
        Some("all") => Approve::All,
        _ => {
            return Err(format!(
                "{at}.approve: none, submit (before a form is sent) or all"
            ));
        }
    };
    let mut secrets = Vec::new();
    match s.get("secrets") {
        None | Some(Json::Null) => {}
        Some(Json::Object(fields)) if fields.len() <= 20 => {
            for (name, v) in fields {
                let (credential, field) = v
                    .as_str()
                    .and_then(|t| t.rsplit_once('.'))
                    .filter(|(c, f)| !c.trim().is_empty() && !f.trim().is_empty())
                    .ok_or_else(|| {
                        format!("{at}.secrets.{name}: a credential's field, as portal.password")
                    })?;
                secrets.push((
                    name.clone(),
                    credential.trim().to_owned(),
                    field.trim().to_owned(),
                ));
            }
        }
        Some(_) => {
            return Err(format!(
                "{at}.secrets: names, each a credential's field (at most 20)"
            ));
        }
    }
    let timeout = match s.get("timeout") {
        None | Some(Json::Null) => SESSION,
        Some(t) => t
            .as_str()
            .and_then(crate::model::duration)
            .filter(|d| *d >= Duration::from_secs(10) && *d <= MOST_SESSION)
            .ok_or_else(|| format!("{at}.timeout: as 10m, from 10s to 30m"))?,
    };
    Ok(BrowseDef {
        start: s
            .get("start")
            .filter(|v| !v.is_null())
            .map(|v| template(v, &format!("{at}.start")))
            .transpose()?,
        hosts,
        max_actions: count("max_actions", ACTIONS, MOST_ACTIONS)?,
        max_pages: count("max_pages", PAGES, MOST_PAGES)?,
        timeout,
        approve,
        secrets,
    })
}

/// What the model fills to act.
pub(crate) fn parameters(def: &BrowseDef) -> Json {
    let keys: Vec<&str> = KEYS.iter().map(|(name, _, _)| *name).collect();
    let secrets: Vec<&str> = def.secrets.iter().map(|(name, _, _)| name.as_str()).collect();
    let mut properties = json!({
        "action": {
            "type": "string", "enum": ["read", "open", "click", "type", "select", "press", "scroll", "back"],
            "description": "read: show the page again. open: go to url. click, type, select: act on the element with \
                            that number. press: a key. scroll: down or up. back: the page before.",
        },
        "url": { "type": "string", "description": "For open: the whole address, https://..." },
        "element": { "type": "integer", "description": "For click, type and select: the element's number, as shown in [ ]" },
        "text": { "type": "string", "description": "For type: what to type (it replaces what the field holds). For select: the option." },
        "key": { "type": "string", "enum": keys, "description": "For press" },
        "direction": { "type": "string", "enum": ["down", "up"], "description": "For scroll" },
    });
    if let (false, Some(p)) = (secrets.is_empty(), properties.as_object_mut()) {
        p.insert(
            "secret".to_owned(),
            json!({ "type": "string", "enum": secrets,
                    "description": "For type, instead of text: a stored value typed for you by its name (you do not see it)" }),
        );
    }
    json!({ "type": "object", "properties": properties, "required": ["action"] })
}

#[derive(Debug, Default)]
struct Session {
    cdp: Option<Cdp>,
    used: usize,
}

/// The tool, for one agent step's turns: its session is opened at its first call and closed by [`BrowseTool::close`].
pub(crate) struct BrowseTool<'r> {
    pub effects: &'r dyn Effects,
    pub spec: &'r ToolSpec,
    pub def: &'r BrowseDef,
    /// The page the session starts on, worked out.
    pub start: Option<String>,
    pub workflow: &'r str,
    session: tokio::sync::Mutex<Session>,
}

fn text_of<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    args.get(name).and_then(Json::as_str)
}

impl<'r> BrowseTool<'r> {
    pub(crate) fn new(
        effects: &'r dyn Effects,
        spec: &'r ToolSpec,
        def: &'r BrowseDef,
        start: Option<String>,
        workflow: &'r str,
    ) -> Self {
        Self {
            effects,
            spec,
            def,
            start,
            workflow,
            session: tokio::sync::Mutex::default(),
        }
    }

    /// Ends the session: its profile is thrown away.
    pub(crate) async fn close(&self) {
        if let Some(cdp) = self.session.lock().await.cdp.take() {
            cdp.close().await;
        }
    }

    /// Asks a person, when the tool says this action needs one's yes.
    async fn approved(&self, cdp: &mut Cdp, what: String, submits: bool) -> Result<(), String> {
        let needed = match self.def.approve {
            Approve::None => false,
            Approve::Submit => submits,
            Approve::All => true,
        };
        if !needed {
            return Ok(());
        }
        let place = cdp
            .text(0)
            .await
            .ok()
            .and_then(|p| p.get("url").and_then(Json::as_str).map(str::to_owned))
            .unwrap_or_default();
        let ask = Ask {
            workflow: self.workflow.to_owned(),
            tool: self.spec.name.clone(),
            kind: "browse".to_owned(),
            what,
            place,
        };
        let asked = Instant::now();
        let answer = tokio::time::timeout(APPROVAL_TIME, self.effects.approve(ask)).await;
        // The wait for a person is not the browser's time.
        cdp.until += asked.elapsed();
        match answer {
            Ok(Ok(Value::Bool(true))) => Ok(()),
            Ok(Ok(_)) => Err("a person refused this action: it was not done".to_owned()),
            Ok(Err(e)) => Err(format!("this action needs a person's approval first: {e}")),
            Err(_) => Err("nobody approved this action in time: it was not done".to_owned()),
        }
    }

    async fn act(&self, cdp: &mut Cdp, args: &Json) -> Result<(), String> {
        let action = text_of(args, "action").unwrap_or("read");
        let element = || {
            args.get("element")
                .and_then(Json::as_u64)
                .filter(|n| *n >= 1)
                .map(Find::Number)
                .ok_or_else(|| format!("{action} needs element: the number shown in [ ]"))
        };
        match action {
            "read" => Ok(()),
            "open" => {
                let url = text_of(args, "url")
                    .ok_or("open needs url: the whole address")?
                    .trim();
                self.approved(cdp, format!("open {url}"), false).await?;
                cdp.open_page(url).await
            }
            "click" => {
                let find = element()?;
                let found = cdp.point(&find).await?;
                let what = format!("click {} {} {:?}", find.shown(), found.tag, found.label);
                self.approved(cdp, what, found.submits).await?;
                cdp.click(&found).await
            }
            "type" => {
                let find = element()?;
                let (typed, shown) = match (text_of(args, "text"), text_of(args, "secret")) {
                    (Some(t), None) => (t.to_owned(), format!("{t:?}")),
                    (None, Some(name)) => {
                        let (_, credential, field) = self
                            .def
                            .secrets
                            .iter()
                            .find(|(n, _, _)| n == name)
                            .ok_or_else(|| format!("there is no stored value called {name:?}"))?;
                        let value = self
                            .effects
                            .credential(credential)?
                            .fields
                            .get(field)
                            .cloned()
                            .ok_or_else(|| format!("the credential {credential} has no field {field}"))?;
                        (value, format!("the stored value {name}"))
                    }
                    _ => {
                        return Err(
                            "type needs text, or secret (a stored value's name), one of them".to_owned()
                        );
                    }
                };
                self.approved(cdp, format!("type {shown} into {}", find.shown()), false)
                    .await?;
                cdp.type_into(&find, &typed, true).await.map(drop)
            }
            "select" => {
                let find = element()?;
                let option = text_of(args, "text").ok_or("select needs text: the option")?;
                self.approved(cdp, format!("choose {option:?} in {}", find.shown()), false)
                    .await?;
                cdp.choose(&find, option).await
            }
            "press" => {
                let key = text_of(args, "key").ok_or("press needs key")?;
                self.approved(cdp, format!("press {key}"), key.eq_ignore_ascii_case("enter"))
                    .await?;
                cdp.press(key).await
            }
            "scroll" => {
                let by = if text_of(args, "direction") == Some("up") {
                    -600
                } else {
                    600
                };
                cdp.scroll(None, by).await
            }
            "back" => cdp.back().await,
            other => Err(format!(
                "{other:?} is not an action: read, open, click, type, select, press, scroll, back"
            )),
        }
    }

    async fn turn(&self, args: Json) -> Result<Value, String> {
        let Reach::Live(browser) = self.effects.browser() else {
            return Ok(Value::from_json(
                &json!({ "test": "not opened", "action": args.get("action"), "start": self.start }),
            ));
        };
        let address = browser.address.as_ref().ok_or(super::NO_BROWSER)?;
        let mut session = self.session.lock().await;
        if session.used >= self.def.max_actions {
            return Err(format!(
                "this browser has done its {} actions: answer with what you have",
                self.def.max_actions
            ));
        }
        session.used += 1;
        let mut cdp = match session.cdp.take() {
            Some(cdp) => cdp,
            None => {
                let guard = Guard::new(browser.allow_private, self.def.hosts.clone());
                let until = Instant::now() + self.def.timeout;
                let mut cdp = Cdp::open(address, guard, until, self.def.max_pages, VIEW).await?;
                if let (Some(start), true) = (&self.start, text_of(&args, "action") != Some("open"))
                    && let Err(why) = cdp.open_page(start.trim()).await
                {
                    cdp.close().await;
                    return Err(format!("start: {why}"));
                }
                cdp
            }
        };
        let done = match self.act(&mut cdp, &args).await {
            Ok(()) => cdp.view(SHOWN_TEXT, SHOWN_ELEMENTS).await,
            Err(why) => Err(why),
        };
        match done {
            Ok(mut view) => {
                if let Some(fields) = view.as_object_mut() {
                    fields.insert(
                        "actions_left".to_owned(),
                        json!(self.def.max_actions.saturating_sub(session.used)),
                    );
                    if !cdp.dialogs.is_empty() {
                        fields.insert("dialogs".to_owned(), json!(std::mem::take(&mut cdp.dialogs)));
                    }
                }
                session.cdp = Some(cdp);
                Ok(Value::from_json(&view))
            }
            // What a person refused, or an element that is not there, leaves the page as it is: the agent goes on.
            Err(why) if cdp.usable() => {
                session.cdp = Some(cdp);
                Err(why)
            }
            // The session cannot go on (a refused page, its time): it is closed, and a later call starts anew.
            Err(why) => {
                cdp.close().await;
                Err(format!(
                    "{why} - the browser was closed, and what it was signed in to is gone"
                ))
            }
        }
    }
}

impl Tool for BrowseTool<'_> {
    /// A page action done twice is done twice: two scrolls go twice as far.
    fn repeats(&self) -> bool {
        true
    }

    fn spec(&self) -> &ToolSpec {
        self.spec
    }

    fn call<'a>(&'a self, args: Value) -> Pending<'a> {
        Box::pin(async move {
            let args = serde_json::from_str::<Json>(&args.to_json()).unwrap_or(Json::Null);
            self.turn(args).await
        })
    }
}
