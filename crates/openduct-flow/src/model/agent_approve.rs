// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's `approve`: the tools each of whose calls a person says yes to first, how long a run waits for it, the
//! approval's page, where it is asked (`via`) and what its message shows of the call (`show`).

use std::time::Duration;

use serde_json::{Map, Value as Json, json};

use super::super::{Kind, duration, text};
use super::tool_names;
use crate::agent::{ToolDef, ToolKind};

/// `approve`: the tools each of whose calls a person approves before it runs - a list of them, or the list as
/// `tools` beside how long a run waits for the answer (`timeout`: 7 days unless it says, at most 90), the approval
/// page's `title`, `description` and `approvers`, and `via`: a messenger or e-mail each call is asked in too
/// ([`crate::agent::park`], [`crate::messenger_wait`]).
pub(super) fn approve(
    source: Option<&Json>,
    tools: &[ToolDef],
    at: &str,
    how: (&str, crate::template::Format),
) -> Result<(Vec<String>, Option<crate::agent::park::ApproveWait>), String> {
    const SETTINGS: &[&str] = &[
        "tools",
        "timeout",
        "title",
        "description",
        "approvers",
        "via",
        "show",
    ];
    let at = format!("{at}.approve");
    let Some(Json::Object(s)) = source else {
        let names = approved(source, tools, &at)?;
        return Ok((
            names.clone(),
            (!names.is_empty())
                .then(|| approve_wait(&Map::new(), &at, how))
                .transpose()?,
        ));
    };
    if let Some(k) = s.keys().find(|k| !SETTINGS.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of approve ({})",
            SETTINGS.join(", ")
        ));
    }
    let names = approved(s.get("tools"), tools, &format!("{at}.tools"))?;
    if names.is_empty() {
        return Err(format!(
            "{at}.tools: the tools whose calls a person approves first"
        ));
    }
    Ok((names, Some(approve_wait(s, &at, how)?)))
}

/// How a run waits for a person to approve an agent's call: `approve`'s timeout and its page.
fn approve_wait(
    s: &Map<String, Json>,
    at: &str,
    how: (&str, crate::template::Format),
) -> Result<crate::agent::park::ApproveWait, String> {
    let timeout = match text(s.get("timeout")) {
        None => crate::agent::park::WAIT,
        Some(t) => duration(t)
            .filter(|d| *d >= Duration::from_secs(1) && *d <= crate::forms::MAX_TIMEOUT)
            .ok_or_else(|| {
                format!("{at}.timeout: how long a run waits for the answer, as 2h or 3d, at most 90d")
            })?,
    };
    let mut page: Map<String, Json> = ["title", "description", "approvers"]
        .into_iter()
        .filter_map(|k| Some((k.to_owned(), s.get(k)?.clone())))
        .collect();
    let titled = page.contains_key("title");
    if !titled {
        page.insert("title".to_owned(), json!("Approve a call?")); // named after the tool when shown (park.rs)
    }
    let form = crate::forms::FormSpec::read(&page, at, how, crate::forms::Use::Approval)?;
    // send and wait in a messenger: each call asked there too.
    let via = s
        .get("via")
        .map(|v| crate::messenger_wait::read(v, &format!("{at}.via"), how))
        .transpose()?
        .map(Box::new);
    if via.as_ref().is_some_and(|v| !v.files.is_empty()) {
        return Err(format!(
            "{at}.via.files: an agent's call carries no file - an approval step sends the files it is about"
        ));
    }
    // The arguments its message shows, by name.
    let show = crate::messenger_wait::show::read(s.get("show"), &format!("{at}.show"), how)?;
    Ok(crate::agent::park::ApproveWait {
        timeout,
        form,
        titled,
        via,
        show,
    })
}

/// The tools each of whose calls a person approves before it runs. Not the notepad, which changes nothing; not a
/// command or SSH tool, whose calls a person approves already.
fn approved(source: Option<&Json>, tools: &[ToolDef], at: &str) -> Result<Vec<String>, String> {
    let names = tool_names(
        source,
        tools,
        at,
        "the tools whose calls a person approves first",
        true,
    )?
    .unwrap_or_default();
    for (i, name) in names.iter().enumerate() {
        match tools.iter().find(|t| &t.spec.name == name).map(|t| &t.does) {
            Some(ToolKind::Think) => {
                return Err(format!(
                    "{at}[{i}]: the notepad changes nothing - it needs nobody's approval"
                ));
            }
            Some(ToolKind::Step { step, .. }) if matches!(step.kind, Kind::Shell(_)) => {
                return Err(format!(
                    "{at}[{i}]: a person approves each call of {name:?} already"
                ));
            }
            _ => {}
        }
    }
    Ok(names)
}
