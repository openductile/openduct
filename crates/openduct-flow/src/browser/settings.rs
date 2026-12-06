// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `browser` step's settings, read and checked when the workflow is: each action one of those a step takes, with
//! only its own settings, every number within its limits.

use std::time::Duration;

use serde_json::{Map, Value as Json};

use super::page::KEYS;
use super::{
    Action, BrowserStep, MAX_ACTIONS, MOST_PAGES, MOST_TIME, MOST_WAIT, PAGES, TIME, Target, VIEW, WAIT,
};
use crate::template::Template;

type Templates<'a> = &'a dyn Fn(&Json, &str) -> Result<Template, String>;

const SETTINGS: &[&str] = &[
    "url",
    "actions",
    "timeout",
    "max_pages",
    "width",
    "height",
    "sample",
];
pub(crate) const ACTIONS: &[&str] = &[
    "open",
    "click",
    "type",
    "select",
    "press",
    "scroll",
    "wait_for",
    "wait",
    "read",
    "text",
    "fields",
    "screenshot",
    "pdf",
    "download",
    "back",
];

fn only(s: &Map<String, Json>, allowed: &[&str], at: &str) -> Result<(), String> {
    match s.keys().find(|k| !allowed.contains(&k.as_str())) {
        Some(k) => Err(format!("{at}.{k}: not a setting here ({})", allowed.join(", "))),
        None => Ok(()),
    }
}

/// A name a result is kept under: letters, digits and `_`.
fn name(v: Option<&Json>, at: &str) -> Result<String, String> {
    match v.and_then(Json::as_str) {
        Some(n)
            if !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') =>
        {
            Ok(n.to_owned())
        }
        _ => Err(format!(
            "{at}: a name of letters, digits and '_' its result is kept under"
        )),
    }
}

fn wait(v: Option<&Json>, at: &str, default: Duration, most: Duration) -> Result<Duration, String> {
    match v {
        None | Some(Json::Null) => Ok(default),
        Some(t) => t
            .as_str()
            .and_then(crate::model::duration)
            .filter(|d| !d.is_zero() && *d <= most)
            .ok_or_else(|| format!("{at}: how long, as 10s - at most {}s", most.as_secs())),
    }
}

fn number(v: Option<&Json>, at: &str, default: u64, (least, most): (u64, u64)) -> Result<u64, String> {
    match v {
        None | Some(Json::Null) => Ok(default),
        Some(n) => n
            .as_u64()
            .filter(|n| (least..=most).contains(n))
            .ok_or_else(|| format!("{at}: {least} to {most}")),
    }
}

/// An element: a selector as text, or `{selector: ...}` or `{text: ...}`.
fn target(v: &Json, at: &str, template: Templates<'_>) -> Result<Target, String> {
    match v {
        Json::String(_) => Ok(Target::Selector(template(v, at)?)),
        Json::Object(o) => match (o.get("selector"), o.get("text")) {
            (Some(s), None) => Ok(Target::Selector(template(s, &format!("{at}.selector"))?)),
            (None, Some(t)) => Ok(Target::Text(template(t, &format!("{at}.text"))?)),
            _ => Err(format!(
                "{at}: selector (a CSS selector) or text (what the element says), one of them"
            )),
        },
        _ => Err(format!(
            "{at}: a CSS selector, or {{text: what the element says}}"
        )),
    }
}

fn action(kind: &str, v: &Json, at: &str, template: Templates<'_>) -> Result<Action, String> {
    let settings = || v.as_object().ok_or_else(|| format!("{at}: a set of settings"));
    Ok(match kind {
        "open" => Action::Open(template(v, at)?),
        "click" => {
            if let Some(o) = v.as_object() {
                only(o, &["selector", "text"], at)?;
            }
            Action::Click(target(v, at, template)?)
        }
        "type" => {
            let s = settings()?;
            only(s, &["into", "text", "secret", "clear"], at)?;
            let into = target(
                s.get("into")
                    .ok_or_else(|| format!("{at}.into: the field typed into, as a CSS selector"))?,
                &format!("{at}.into"),
                template,
            )?;
            let secret = match s.get("secret") {
                None | Some(Json::Null) => None,
                Some(v) => Some(
                    v.as_str()
                        .and_then(|t| t.rsplit_once('.'))
                        .filter(|(c, f)| !c.trim().is_empty() && !f.trim().is_empty() && !c.contains("{{"))
                        .map(|(c, f)| (c.trim().to_owned(), f.trim().to_owned()))
                        .ok_or_else(|| format!("{at}.secret: a credential's field, as portal.password"))?,
                ),
            };
            let text = s
                .get("text")
                .map(|t| template(t, &format!("{at}.text")))
                .transpose()?;
            if text.is_some() == secret.is_some() {
                return Err(format!(
                    "{at}: text (what is typed) or secret (a credential's field), one of them"
                ));
            }
            Action::Type {
                into,
                text,
                secret,
                clear: s.get("clear").and_then(Json::as_bool).unwrap_or(true),
            }
        }
        "select" => {
            let s = settings()?;
            only(s, &["from", "value"], at)?;
            Action::Select {
                from: target(
                    s.get("from")
                        .ok_or_else(|| format!("{at}.from: the choice, as a CSS selector"))?,
                    &format!("{at}.from"),
                    template,
                )?,
                value: template(
                    s.get("value")
                        .ok_or_else(|| format!("{at}.value: the option's value or text"))?,
                    &format!("{at}.value"),
                )?,
            }
        }
        "press" => {
            let key = v.as_str().unwrap_or_default();
            let known = KEYS
                .iter()
                .find(|(name, _, _)| name.eq_ignore_ascii_case(key))
                .ok_or_else(|| {
                    format!(
                        "{at}: a key - {}",
                        KEYS.iter().map(|(n, _, _)| *n).collect::<Vec<_>>().join(", ")
                    )
                })?;
            Action::Press(known.0)
        }
        "scroll" => {
            let s = settings()?;
            only(s, &["to", "by"], at)?;
            match (s.get("to"), s.get("by")) {
                (Some(to), None) => Action::Scroll(Some(target(to, &format!("{at}.to"), template)?), 0),
                (None, Some(by)) => Action::Scroll(
                    None,
                    by.as_i64()
                        .filter(|n| n.abs() <= 100_000)
                        .ok_or_else(|| format!("{at}.by: pixels down (up, when less than 0)"))?,
                ),
                _ => return Err(format!("{at}: to (an element) or by (pixels), one of them")),
            }
        }
        "wait_for" => {
            let (what, timeout) = match v {
                Json::Object(o) => {
                    only(o, &["selector", "text", "timeout"], at)?;
                    let mut what = o.clone();
                    what.remove("timeout");
                    (Json::Object(what), o.get("timeout"))
                }
                other => (other.clone(), None),
            };
            Action::WaitFor(
                target(&what, at, template)?,
                wait(timeout, &format!("{at}.timeout"), WAIT, MOST_WAIT)?,
            )
        }
        "wait" => Action::Wait(wait(Some(v), at, WAIT, Duration::from_secs(30))?),
        "read" => {
            let s = settings()?;
            only(s, &["name", "selector", "attribute", "all"], at)?;
            Action::Read {
                name: name(s.get("name"), &format!("{at}.name"))?,
                selector: template(
                    s.get("selector")
                        .ok_or_else(|| format!("{at}.selector: what to read, as a CSS selector"))?,
                    &format!("{at}.selector"),
                )?,
                attribute: match s.get("attribute") {
                    None | Some(Json::Null) => None,
                    Some(Json::String(a)) if !a.is_empty() && a.len() <= 64 => Some(a.clone()),
                    Some(_) => return Err(format!("{at}.attribute: an attribute's name, as href")),
                },
                all: s.get("all").and_then(Json::as_bool).unwrap_or(false),
            }
        }
        "text" => Action::Text(name(Some(v), at)?),
        "fields" => Action::Fields(name(Some(v), at)?),
        "screenshot" => match v {
            Json::Object(o) => {
                only(o, &["name", "full_page"], at)?;
                Action::Screenshot(
                    name(o.get("name"), &format!("{at}.name"))?,
                    o.get("full_page").and_then(Json::as_bool).unwrap_or(false),
                )
            }
            other => Action::Screenshot(name(Some(other), at)?, false),
        },
        "pdf" => Action::Pdf(name(Some(v), at)?),
        "download" => {
            let s = settings()?;
            only(s, &["name", "link", "url"], at)?;
            let link = s
                .get("link")
                .map(|l| template(l, &format!("{at}.link")))
                .transpose()?;
            let url = s
                .get("url")
                .map(|u| template(u, &format!("{at}.url")))
                .transpose()?;
            if link.is_some() == url.is_some() {
                return Err(format!(
                    "{at}: link (a CSS selector of a link on the page) or url, one of them"
                ));
            }
            Action::Download {
                name: name(s.get("name"), &format!("{at}.name"))?,
                link,
                url,
            }
        }
        "back" => Action::Back,
        _ => return Err(format!("{at}: not an action ({})", ACTIONS.join(", "))),
    })
}

/// Reads a list of actions, each `{<action>: its settings}`.
pub(crate) fn actions(v: Option<&Json>, at: &str, template: Templates<'_>) -> Result<Vec<Action>, String> {
    let list = match v {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Array(list)) => list,
        Some(_) => return Err(format!("{at}: a list of actions, as - click: \"#sign-in\"")),
    };
    if list.len() > MAX_ACTIONS {
        return Err(format!("{at}: at most {MAX_ACTIONS} actions"));
    }
    let mut out = Vec::with_capacity(list.len());
    for (i, item) in list.iter().enumerate() {
        let place = format!("{at}[{i}]");
        let one = item
            .as_object()
            .filter(|o| o.len() == 1)
            .and_then(|o| o.iter().next())
            .ok_or_else(|| {
                format!(
                    "{place}: one action, as {{click: \"#sign-in\"}} ({})",
                    ACTIONS.join(", ")
                )
            })?;
        out.push(action(one.0, one.1, &format!("{place}.{}", one.0), template)?);
    }
    // Two results of one name would hide one of them.
    let mut names: Vec<&str> = out.iter().filter_map(Action::result_name).collect();
    names.sort_unstable();
    if let Some(twice) = names
        .windows(2)
        .find(|w| w.first() == w.get(1))
        .and_then(|w| w.first())
    {
        return Err(format!("{at}: two actions keep their result as {twice:?}"));
    }
    Ok(out)
}

/// Reads a `browser` step.
pub(crate) fn parse(body: &Json, at: &str, template: Templates<'_>) -> Result<BrowserStep, String> {
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: a set of settings"))?;
    only(s, SETTINGS, at)?;
    let url = s
        .get("url")
        .filter(|u| !u.is_null())
        .map(|u| template(u, &format!("{at}.url")))
        .transpose()?;
    let actions = actions(s.get("actions"), &format!("{at}.actions"), template)?;
    if url.is_none() && !matches!(actions.first(), Some(Action::Open(_))) {
        return Err(format!(
            "{at}.url: the page to open (or a first action that opens one)"
        ));
    }
    Ok(BrowserStep {
        url,
        actions,
        timeout: wait(s.get("timeout"), &format!("{at}.timeout"), TIME, MOST_TIME)?,
        max_pages: usize::try_from(number(
            s.get("max_pages"),
            &format!("{at}.max_pages"),
            PAGES,
            (1, MOST_PAGES),
        )?)
        .unwrap_or(20),
        viewport: (
            u32::try_from(number(
                s.get("width"),
                &format!("{at}.width"),
                u64::from(VIEW.0),
                (320, 3840),
            )?)
            .unwrap_or(VIEW.0),
            u32::try_from(number(
                s.get("height"),
                &format!("{at}.height"),
                u64::from(VIEW.1),
                (240, 2160),
            )?)
            .unwrap_or(VIEW.1),
        ),
        sample: s.get("sample").filter(|v| !v.is_null()).cloned(),
    })
}
