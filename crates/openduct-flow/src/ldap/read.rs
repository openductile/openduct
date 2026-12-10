// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading an `ldap` step: each setting checked, and only the settings its action takes allowed.

use serde_json::{Map, Value as Json};

use super::filter::{Goes, Pieces};
use super::{Change, Given, LIMIT, LdapAction, LdapStep, MAX_LIMIT, Scope, attribute_ok};
use crate::template::Template;

type ReadTemplate<'a> = &'a dyn Fn(&Json, &str) -> Result<Template, String>;

/// The most attributes a step names.
const MAX_ATTRIBUTES: usize = 200;

fn names(s: &Map<String, Json>, at: &str) -> Result<Vec<String>, String> {
    let list = match s.get("attributes") {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Array(items)) => items,
        Some(_) => {
            return Err(format!(
                "{at}.attributes: a list of attributes' names, as [cn, mail]"
            ));
        }
    };
    if list.len() > MAX_ATTRIBUTES {
        return Err(format!("{at}.attributes: at most {MAX_ATTRIBUTES}"));
    }
    list.iter()
        .map(|n| match n.as_str().map(str::trim) {
            Some(n) if attribute_ok(n) || matches!(n, "*" | "+" | "1.1") => Ok(n.to_owned()),
            _ => Err(format!("{at}.attributes: {n} is not an attribute's name")),
        })
        .collect()
}

fn given(v: &Json, at: &str, template: ReadTemplate<'_>, empty_is_all: bool) -> Result<Given, String> {
    Ok(match v {
        Json::Null => Given::All,
        Json::Array(items) if items.is_empty() && empty_is_all => Given::All,
        Json::Array(items) => Given::Many(
            items
                .iter()
                .enumerate()
                .map(|(i, x)| match x {
                    Json::String(_) | Json::Number(_) | Json::Bool(_) => template(x, &format!("{at}[{i}]")),
                    _ => Err(format!("{at}[{i}]: a text, a number or true/false")),
                })
                .collect::<Result<_, _>>()?,
        ),
        Json::String(_) | Json::Number(_) | Json::Bool(_) => Given::One(template(v, at)?),
        Json::Object(_) => return Err(format!("{at}: a value, or a list of values")),
    })
}

fn attributes(
    v: Option<&Json>,
    at: &str,
    template: ReadTemplate<'_>,
    empty_is_all: bool,
) -> Result<Vec<(String, Given)>, String> {
    let fields = match v {
        None | Some(Json::Null) => return Ok(Vec::new()),
        Some(Json::Object(f)) => f,
        Some(_) => {
            return Err(format!(
                "{at}: each attribute's name and its value, as {{mail: ann@example.com}}"
            ));
        }
    };
    if fields.len() > MAX_ATTRIBUTES {
        return Err(format!("{at}: at most {MAX_ATTRIBUTES} attributes"));
    }
    fields
        .iter()
        .map(|(name, v)| {
            if !attribute_ok(name) {
                return Err(format!("{at}.{name}: not an attribute's name"));
            }
            let g = given(v, &format!("{at}.{name}"), template, empty_is_all)?;
            if matches!(g, Given::All) && !empty_is_all {
                return Err(format!("{at}.{name}: a value, or a list of values"));
            }
            Ok((name.clone(), g))
        })
        .collect()
}

/// Reads the settings of an `ldap` step at `at`.
pub(crate) fn parse(body: &Json, at: &str, template: ReadTemplate<'_>) -> Result<LdapStep, String> {
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: a set of settings"))?;
    let text = |name: &str| s.get(name).and_then(Json::as_str).map(str::trim);
    let named = text("action").ok_or_else(|| format!("{at}.action: {}", LdapAction::ALL.join(", ")))?;
    let action = LdapAction::parse(named)
        .ok_or_else(|| format!("{at}.action: {} - not {named:?}", LdapAction::ALL.join(", ")))?;
    let own: &[&str] = match action {
        LdapAction::Search => &["base", "scope", "filter", "attributes", "limit"],
        LdapAction::Add => &["dn", "attributes"],
        LdapAction::Change => &["dn", "replace", "add", "remove"],
        LdapAction::Delete => &["dn"],
    };
    let mut allowed = vec!["action", "credential"];
    allowed.extend_from_slice(own);
    if let Some(k) = s.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of ldap's {named} ({})",
            allowed.join(", ")
        ));
    }
    let credential = text("credential")
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("{at}.credential: the ldap credential"))?
        .to_owned();
    let pieces = |name: &str, goes: Goes, what: &str| -> Result<Option<Pieces>, String> {
        match s.get(name) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::String(t)) if !t.trim().is_empty() => {
                Pieces::read(t.trim(), goes, &format!("{at}.{name}"), template).map(Some)
            }
            Some(_) => Err(format!("{at}.{name}: {what}")),
        }
    };
    let mut step = LdapStep {
        credential,
        action,
        base: None,
        scope: Scope::Sub,
        filter: None,
        wanted: Vec::new(),
        limit: LIMIT,
        dn: None,
        attributes: Vec::new(),
        changes: Vec::new(),
    };
    match action {
        LdapAction::Search => {
            step.base = pieces(
                "base",
                Goes::Dn,
                "where to search, as ou=people,dc=example,dc=com",
            )?;
            if step.base.is_none() {
                return Err(format!(
                    "{at}.base: where to search, as ou=people,dc=example,dc=com"
                ));
            }
            step.scope = match text("scope") {
                None | Some("sub") => Scope::Sub,
                Some("one") => Scope::One,
                Some("base") => Scope::Base,
                Some(other) => {
                    return Err(format!(
                        "{at}.scope: sub (all under base), one (just under it) or base (it alone) - not {other:?}"
                    ));
                }
            };
            step.filter = pieces(
                "filter",
                Goes::Filter,
                "a filter, as (&(objectClass=person)(mail={{ value.email }}))",
            )?;
            step.wanted = names(s, at)?;
            step.limit = match s.get("limit") {
                None | Some(Json::Null) => LIMIT,
                Some(n) => n
                    .as_u64()
                    .and_then(|n| usize::try_from(n).ok())
                    .filter(|n| (1..=MAX_LIMIT).contains(n))
                    .ok_or_else(|| format!("{at}.limit: a whole number, 1 to {MAX_LIMIT}"))?,
            };
        }
        LdapAction::Add | LdapAction::Change | LdapAction::Delete => {
            step.dn = pieces(
                "dn",
                Goes::Dn,
                "the entry's name, as uid={{ value.uid }},ou=people,dc=example,dc=com",
            )?;
            if step.dn.is_none() {
                return Err(format!(
                    "{at}.dn: the entry's name, as uid={{{{ value.uid }}}},ou=people,dc=example,dc=com"
                ));
            }
        }
    }
    if action == LdapAction::Add {
        step.attributes = attributes(s.get("attributes"), &format!("{at}.attributes"), template, false)?;
        if step.attributes.is_empty() {
            return Err(format!(
                "{at}.attributes: the new entry's attributes, as {{objectClass: [inetOrgPerson], cn: Ann, sn: Lee}}"
            ));
        }
    }
    if action == LdapAction::Change {
        for (op, name) in [(0, "add"), (1, "remove"), (2, "replace")] {
            for (attribute, values) in attributes(s.get(name), &format!("{at}.{name}"), template, op != 0)? {
                step.changes.push(Change {
                    op,
                    attribute,
                    values,
                });
            }
        }
        if step.changes.is_empty() {
            return Err(format!(
                "{at}: what to change - replace, add or remove, each attribute's name and values"
            ));
        }
    }
    Ok(step)
}
