// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `mongodb` step: each setting checked, and only the settings its action takes allowed.

use serde_json::{Map, Value as Json};

use super::{LIMIT, MAX_LIMIT, MongoAction, MongoStep, Shape, collection};
use crate::template::Template;

/// The most documents a find skips.
const MAX_SKIP: i64 = 1_000_000;

type ReadTemplate<'a> = &'a dyn Fn(&Json, &str) -> Result<Template, String>;

fn whole(s: &Map<String, Json>, name: &str, at: &str, default: i64, most: i64) -> Result<i64, String> {
    match s.get(name) {
        None | Some(Json::Null) => Ok(default),
        Some(n) => n
            .as_i64()
            .filter(|n| (0..=most).contains(n))
            .ok_or_else(|| format!("{at}.{name}: a whole number, 0 to {most}")),
    }
}

fn flag(s: &Map<String, Json>, name: &str, at: &str) -> Result<bool, String> {
    match s.get(name) {
        None | Some(Json::Null) => Ok(false),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{at}.{name}: true or false")),
    }
}

/// Reads the settings of a `mongodb` step at `at`.
pub(crate) fn parse(body: &Json, at: &str, template: ReadTemplate<'_>) -> Result<MongoStep, String> {
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: a set of settings"))?;
    let text = |name: &str| s.get(name).and_then(Json::as_str).map(str::trim);
    let named = text("action").ok_or_else(|| format!("{at}.action: {}", MongoAction::ALL.join(", ")))?;
    let action = MongoAction::parse(named)
        .ok_or_else(|| format!("{at}.action: {} - not {named:?}", MongoAction::ALL.join(", ")))?;
    let own: &[&str] = match action {
        MongoAction::Find => &["filter", "projection", "sort", "limit", "skip"],
        MongoAction::Aggregate => &["pipeline", "limit"],
        MongoAction::Insert => &["document", "documents"],
        MongoAction::Update => &["filter", "update", "many", "upsert", "all"],
        MongoAction::Delete => &["filter", "many", "all"],
    };
    let mut allowed = vec!["action", "credential", "collection"];
    allowed.extend_from_slice(own);
    if let Some(k) = s.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!(
            "{at}.{k}: not a setting of mongodb's {named} ({})",
            allowed.join(", ")
        ));
    }
    let credential = text("credential")
        .filter(|c| !c.is_empty())
        .ok_or_else(|| format!("{at}.credential: the mongodb credential"))?
        .to_owned();
    let (database, coll) = collection(
        text("collection").ok_or_else(|| format!("{at}.collection: database.collection, as shop.orders"))?,
        &format!("{at}.collection"),
    )?;
    let shape = |name: &str| {
        s.get(name)
            .filter(|v| !v.is_null())
            .map(|v| Shape::read(v, &format!("{at}.{name}"), template))
            .transpose()
    };
    let document = |name: &str, example: &str| -> Result<Option<Shape>, String> {
        match shape(name)? {
            Some(d) if !d.is_document() => Err(format!("{at}.{name}: a document, as {example}")),
            other => Ok(other),
        }
    };
    let needed = |name: &str, what: &str| -> Result<(), String> {
        match s.get(name) {
            None | Some(Json::Null) => Err(format!("{at}.{name}: {what}")),
            Some(_) => Ok(()),
        }
    };
    let mut step = MongoStep {
        credential,
        database,
        collection: coll,
        action,
        filter: document("filter", "{status: open}")?,
        projection: document("projection", "{_id: 0, number: 1}")?,
        sort: document("sort", "{total: -1}")?,
        limit: whole(s, "limit", at, LIMIT, MAX_LIMIT)?.max(1),
        skip: whole(s, "skip", at, 0, MAX_SKIP)?,
        documents: None,
        one_document: false,
        update: None,
        pipeline: None,
        many: flag(s, "many", at)?,
        upsert: flag(s, "upsert", at)?,
        all: flag(s, "all", at)?,
    };
    match action {
        MongoAction::Find => {}
        MongoAction::Aggregate => {
            needed(
                "pipeline",
                "the stages, as [{$match: {status: open}}, {$group: {...}}]",
            )?;
            let p = shape("pipeline")?;
            // Its stages are operators: written in the step, never worked out in the run.
            if !matches!(p, Some(Shape::List(_))) {
                return Err(format!("{at}.pipeline: a list of stages, written in the step"));
            }
            step.pipeline = p;
        }
        MongoAction::Insert => {
            step.one_document = s.contains_key("document");
            if step.one_document == s.contains_key("documents") {
                return Err(format!(
                    "{at}.document: one document to insert, or documents: a list of them - one of the two"
                ));
            }
            step.documents = if step.one_document {
                document("document", "{number: 7, total: 20}")?
            } else {
                let d = shape("documents")?;
                if !matches!(d, Some(Shape::List(_) | Shape::Formula(_))) {
                    return Err(format!(
                        "{at}.documents: a list of documents, or {{{{ }}}} that gives one"
                    ));
                }
                d
            };
        }
        MongoAction::Update | MongoAction::Delete => {
            needed(
                "filter",
                "which documents, as {_id: {$oid: \"{{ value.id }}\"}} - {} for any",
            )?;
            if action == MongoAction::Update {
                needed("update", "the change, as {$set: {status: paid}}")?;
                step.update = shape("update")?;
                if matches!(step.update, Some(Shape::Literal(_) | Shape::Formula(_))) {
                    return Err(format!("{at}.update: the change, as {{$set: {{status: paid}}}}"));
                }
            }
            if step.all && !step.many {
                return Err(format!(
                    "{at}.all: every document is changed only with many: true"
                ));
            }
        }
    }
    Ok(step)
}
