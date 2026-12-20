// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The names an app's templates and expressions may read, checked when its definition is read. A name that means
//! nothing where it is written makes the whole expression null for every run - a next page never asked for, a
//! parameter never sent - and nothing says so; so it is refused here, with where it is and what may be read there.

use openduct_expr::Compiled;

use super::definition::Action;
use crate::model::Tree;
use crate::template::Template;

/// What a request's own text reads (`path`, `query`, `headers`, `send`): the step's inputs, the credential's fields,
/// and what `next` gave for the page asked for.
pub(super) const REQUEST: &[&str] = &["input", "credential", "page"];
/// What a sign-in's text reads: the credential's fields alone.
pub(super) const SIGN_IN: &[&str] = &["credential"];
/// What an action's `refuse` reads: the step's inputs alone - never the credential, whose secrets its words would show.
const INPUT: &[&str] = &["input"];

fn said(may: &[&str]) -> String {
    match may {
        [one] => (*one).to_owned(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
        [] => "nothing".to_owned(),
    }
}

fn named(names: Vec<String>, at: &str, may: &[&str]) -> Result<(), String> {
    match names.iter().find(|n| !may.contains(&n.as_str())) {
        Some(other) => Err(format!(
            "{at}: reads {other}, which means nothing here: it may read {}",
            said(may)
        )),
        None => Ok(()),
    }
}

/// A template that reads only the names in `may`.
pub(super) fn template(t: &Template, at: &str, may: &[&str]) -> Result<(), String> {
    named(t.names(), at, may)
}

/// Each template of `templates`, by its name.
pub(super) fn templates(templates: &[(String, Template)], at: &str, may: &[&str]) -> Result<(), String> {
    templates
        .iter()
        .try_for_each(|(k, t)| template(t, &format!("{at}.{k}"), may))
}

/// Every template in `tree`, at any depth.
pub(super) fn tree(t: &Tree, at: &str, may: &[&str]) -> Result<(), String> {
    match t {
        Tree::Literal(_) => Ok(()),
        Tree::Template(t) => template(t, at, may),
        Tree::List(items) => items
            .iter()
            .enumerate()
            .try_for_each(|(i, t)| tree(t, &format!("{at}[{i}]"), may)),
        Tree::Record(fields) => fields
            .iter()
            .try_for_each(|(k, t)| tree(t, &format!("{at}.{k}"), may)),
    }
}

/// An expression that reads nothing but the names in `may` (one over no value: a poll's `cursor`).
pub(super) fn only(e: Option<&Compiled>, at: &str, may: &[&str]) -> Result<(), String> {
    e.map_or(Ok(()), |e| named(e.names(), at, may))
}

/// An expression over an answer (`result`, `items`, `next`, `error`, `none_found.when`): `value` and its fields by
/// their own names, `status`, `headers`, `links`, `page` and the step's `input` - never the credential, which no
/// answer is given.
pub(super) fn over_answer(e: Option<&Compiled>, at: &str) -> Result<(), String> {
    match e {
        Some(e) if e.names().iter().any(|n| n == "credential") => Err(format!(
            "{at}: reads credential, which means nothing here: it may read value, status, headers, links, page \
             and input (a field of the answer called credential is value.credential)"
        )),
        _ => Ok(()),
    }
}

/// An action's templates and expressions, each reading what it may where it is.
pub(super) fn action(a: &Action, at: &str) -> Result<(), String> {
    template(&a.path, &format!("{at}.path"), REQUEST)?;
    if let Some(base) = &a.base {
        template(base, &format!("{at}.base_url"), REQUEST)?;
    }
    templates(&a.query, &format!("{at}.query"), REQUEST)?;
    templates(&a.headers, &format!("{at}.headers"), REQUEST)?;
    if let Some(send) = &a.send {
        tree(send, &format!("{at}.send"), REQUEST)?;
    }
    for (name, e) in [
        ("result", &a.result),
        ("items", &a.items),
        ("next", &a.next),
        ("error", &a.error),
    ] {
        over_answer(e.as_ref(), &format!("{at}.{name}"))?;
    }
    only(a.refuse.as_ref(), &format!("{at}.refuse"), INPUT)?;
    for (id, o) in &a.by {
        let here = format!("{at}.by.{id}");
        for (name, t) in [("url", &o.url), ("path", &o.path)] {
            if let Some(t) = t {
                template(t, &format!("{here}.{name}"), REQUEST)?;
            }
        }
        templates(&o.headers, &format!("{here}.headers"), REQUEST)?;
        if let Some(send) = &o.send {
            tree(send, &format!("{here}.send"), REQUEST)?;
        }
        over_answer(o.result.as_ref(), &format!("{here}.result"))?;
        over_answer(o.error.as_ref(), &format!("{here}.error"))?;
        only(o.refuse.as_ref(), &format!("{here}.refuse"), INPUT)?;
    }
    Ok(())
}
