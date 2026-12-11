// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `mongodb` step: documents of a MongoDB collection found, inserted, updated, deleted, or put through an
//! aggregation pipeline - over OpenDuct's own MongoDB client (the one its vector store and agents' memory use:
//! SCRAM-SHA-256, TLS, `mongodb+srv://` checked to stay in the cluster's domain), with a `mongodb` credential.
//!
//! ```yaml
//! - name: open_orders
//!   mongodb:
//!     credential: shop-mongo
//!     collection: shop.orders                    # database.collection
//!     action: find                               # find, insert, update, delete or aggregate
//!     filter: { status: open, total: { $gt: "{{ value.min }}" } }
//!     projection: { _id: 0, number: 1, total: 1 }
//!     sort: { total: -1 }
//!     limit: 50                                  # 100 unless said, at most 10,000
//! - name: paid
//!   mongodb:
//!     credential: shop-mongo
//!     collection: shop.orders
//!     action: update
//!     filter: { _id: { $oid: "{{ value.id }}" } }
//!     update: { $set: { status: paid, paid_at: { $date: "{{ value.at }}" } } }
//! ```
//!
//! Operators are written in the step and values worked out in `{{ }}`; a value that holds an operator is refused
//! ([`shape`]). A test run sends nothing and shows the command it would send; a preview reads (find, aggregate) and
//! writes nothing. An update or delete of every document (`filter: {}` with `many: true`) is said with `all: true`.

mod read;
pub(crate) mod shape;

use bson::{Bson, Document, doc, oid::ObjectId};
use openduct_expr::{Env, Value};
use serde_json::json;

use crate::retrieval::vectors::mongo::wire::Conn;
use crate::run::Effects;
pub(crate) use read::parse;
pub use shape::Shape;

/// The most documents a find or an aggregation gives, unless said, and at most.
pub(crate) const LIMIT: i64 = 100;
pub(crate) const MAX_LIMIT: i64 = 10_000;
/// The most documents one insert sends.
pub(crate) const MAX_INSERT: usize = 1_000;
/// How long MongoDB may work on one command, in milliseconds: less than the client waits.
const MAX_TIME_MS: i64 = 55_000;

/// What a `mongodb` step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MongoAction {
    Find,
    Insert,
    Update,
    Delete,
    Aggregate,
}

impl MongoAction {
    pub(crate) const ALL: &'static [&'static str] = &["find", "insert", "update", "delete", "aggregate"];

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "find" => Self::Find,
            "insert" => Self::Insert,
            "update" => Self::Update,
            "delete" => Self::Delete,
            "aggregate" => Self::Aggregate,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Find => "find",
            Self::Insert => "insert",
            Self::Update => "update",
            Self::Delete => "delete",
            Self::Aggregate => "aggregate",
        }
    }
}

/// A `mongodb` step, as read.
#[derive(Debug, Clone)]
pub struct MongoStep {
    pub credential: String,
    pub database: String,
    pub collection: String,
    pub action: MongoAction,
    pub filter: Option<Shape>,
    pub projection: Option<Shape>,
    pub sort: Option<Shape>,
    pub limit: i64,
    pub skip: i64,
    /// An insert's documents: one, or a list (a formula may give the list).
    pub documents: Option<Shape>,
    pub one_document: bool,
    pub update: Option<Shape>,
    pub pipeline: Option<Shape>,
    pub many: bool,
    pub upsert: bool,
    pub all: bool,
}

impl MongoStep {
    /// Whether it writes: an insert, update or delete, or a pipeline with `$out` or `$merge`.
    pub(crate) fn writes(&self) -> bool {
        match self.action {
            MongoAction::Find => false,
            MongoAction::Aggregate => self
                .pipeline
                .as_ref()
                .is_some_and(|p| p.has_stage("$out") || p.has_stage("$merge")),
            _ => true,
        }
    }
}

/// `database.collection`: the database's name of letters, digits, `_` and `-`; the collection's of those and `.`,
/// never `$` and never MongoDB's own (`system.`).
pub(crate) fn collection(written: &str, at: &str) -> Result<(String, String), String> {
    let wrong = || format!("{at}: database.collection, as shop.orders - letters, digits, _, - and .");
    let (db, c) = written.trim().split_once('.').ok_or_else(wrong)?;
    let fine = |n: &str, dots: bool, most: usize| {
        !n.is_empty()
            && n.len() <= most
            && n.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' || (dots && ch == '.'))
    };
    if !fine(db, false, 64) || !fine(c, true, 120) || c.starts_with("system.") || c.starts_with('.') {
        return Err(wrong());
    }
    Ok((db.to_owned(), c.to_owned()))
}

/// The command the step sends, worked out; and the ids of an insert's documents, given each one that has none.
fn command(m: &MongoStep, env: &Env<'_>) -> Result<(Document, Vec<Bson>), String> {
    let c = m.collection.as_str();
    let doc_of = |s: &Option<Shape>, at: &str| s.as_ref().map(|s| s.document(env, at)).transpose();
    let filter = doc_of(&m.filter, "filter")?.unwrap_or_default();
    let mut ids = Vec::new();
    let mut command = match m.action {
        MongoAction::Find => {
            // One more than the limit, to know whether there were more.
            let asked = m.limit + 1;
            let mut d =
                doc! { "find": c, "filter": filter, "limit": asked, "singleBatch": true, "batchSize": asked };
            if let Some(p) = doc_of(&m.projection, "projection")? {
                d.insert("projection", p);
            }
            if let Some(s) = doc_of(&m.sort, "sort")? {
                d.insert("sort", s);
            }
            if m.skip > 0 {
                d.insert("skip", m.skip);
            }
            d
        }
        MongoAction::Aggregate => {
            let pipeline = match m
                .pipeline
                .as_ref()
                .map(|p| p.render(env, "pipeline"))
                .transpose()?
            {
                Some(Bson::Array(stages)) if stages.iter().all(|s| matches!(s, Bson::Document(_))) => stages,
                _ => {
                    return Err(
                        "pipeline: a list of stages, as [{$match: {...}}, {$group: {...}}]".to_owned(),
                    );
                }
            };
            doc! { "aggregate": c, "pipeline": pipeline, "cursor": { "batchSize": m.limit } }
        }
        MongoAction::Insert => {
            let given = m
                .documents
                .as_ref()
                .ok_or("documents: what to insert")?
                .render(env, if m.one_document { "document" } else { "documents" })?;
            let list = match (given, m.one_document) {
                (Bson::Document(d), true) => vec![d],
                (Bson::Array(items), false) => items
                    .into_iter()
                    .map(|i| match i {
                        Bson::Document(d) => Ok(d),
                        _ => Err("documents: a list of documents".to_owned()),
                    })
                    .collect::<Result<_, _>>()?,
                _ if m.one_document => {
                    return Err("document: a document, as {number: 7, total: 20}".to_owned());
                }
                _ => return Err("documents: a list of documents".to_owned()),
            };
            if list.is_empty() || list.len() > MAX_INSERT {
                return Err(format!("documents: 1 to {MAX_INSERT} at once"));
            }
            let list: Vec<Document> = list
                .into_iter()
                .map(|mut d| {
                    if !d.contains_key("_id") {
                        d.insert("_id", ObjectId::new());
                    }
                    ids.push(d.get("_id").cloned().unwrap_or(Bson::Null));
                    d
                })
                .collect();
            doc! { "insert": c, "documents": list, "ordered": true }
        }
        MongoAction::Update => {
            let change = match m.update.as_ref().map(|u| u.render(env, "update")).transpose()? {
                Some(Bson::Document(d)) if !d.is_empty() && d.keys().all(|k| k.starts_with('$')) => {
                    Bson::Document(d)
                }
                Some(Bson::Array(stages)) if !stages.is_empty() => Bson::Array(stages),
                _ => {
                    return Err(
                        "update: the change, as {$set: {status: paid}} - operators, or a pipeline".to_owned(),
                    );
                }
            };
            whole(m, &filter)?;
            doc! { "update": c, "updates": [{ "q": filter, "u": change, "multi": m.many, "upsert": m.upsert }] }
        }
        MongoAction::Delete => {
            whole(m, &filter)?;
            doc! { "delete": c, "deletes": [{ "q": filter, "limit": i32::from(!m.many) }] }
        }
    };
    command.insert("maxTimeMS", MAX_TIME_MS);
    Ok((command, ids))
}

/// An update or delete of every document only when said.
fn whole(m: &MongoStep, filter: &Document) -> Result<(), String> {
    if filter.is_empty() && m.many && !m.all {
        return Err(format!(
            "filter: {{}} matches every document of {}: to {} every one, say all: true",
            m.collection,
            m.action.name()
        ));
    }
    Ok(())
}

/// What MongoDB answered, as the step's result.
fn result(m: &MongoStep, answer: &Document, ids: Vec<Bson>) -> Value {
    let n = |k: &str| answer.get(k).map_or(json!(0), shape::answer_json);
    let found = |cursor: &Document| {
        let mut batch: Vec<serde_json::Value> = cursor
            .get_array("firstBatch")
            .map(|b| b.iter().map(shape::answer_json).collect())
            .unwrap_or_default();
        let limit = usize::try_from(m.limit).unwrap_or(usize::MAX);
        let more = batch.len() > limit || cursor.get_i64("id").is_ok_and(|id| id != 0);
        batch.truncate(limit);
        json!({ "count": batch.len(), "documents": batch, "more": more })
    };
    let out = match m.action {
        MongoAction::Find | MongoAction::Aggregate => answer
            .get_document("cursor")
            .map_or_else(|_| json!({ "count": 0, "documents": [] }), found),
        MongoAction::Insert => {
            json!({ "inserted": n("n"), "ids": ids.iter().map(shape::answer_json).collect::<Vec<_>>() })
        }
        MongoAction::Update => {
            let upserted = answer
                .get_array("upserted")
                .ok()
                .and_then(|u| u.first())
                .and_then(Bson::as_document)
                .and_then(|d| d.get("_id"))
                .map_or(serde_json::Value::Null, shape::answer_json);
            json!({ "matched": n("n"), "modified": n("nModified"), "upserted": upserted })
        }
        MongoAction::Delete => json!({ "deleted": n("n") }),
    };
    Value::from_json(&out)
}

/// Runs a `mongodb` step.
pub(crate) async fn run(effects: &dyn Effects, m: &MongoStep, env: &Env<'_>) -> Result<Value, String> {
    let credential = effects.credential(&m.credential)?;
    if !matches!(credential.kind.as_str(), "mongodb" | "test") {
        return Err(format!(
            "{} is a {} credential: a mongodb step takes a mongodb one",
            m.credential, credential.kind
        ));
    }
    let (command, ids) = command(m, env)?;
    let places = match (effects.storage().allows(m.writes()), credential.kind.as_str()) {
        (Ok(p), "mongodb") => p,
        (reach, _) => {
            // A test run (or a preview of a write): the command it would send, sent nowhere.
            let said = reach.err().unwrap_or("not sent");
            return Ok(Value::from_json(&json!({
                "test": said, "mongodb": m.action.name(), "collection": format!("{}.{}", m.database, m.collection),
                "command": shape::answer_json(&Bson::Document(command)),
            })));
        }
    };
    let mut conn = Conn::open(&credential, places).await?;
    let answer = conn
        .command(&m.database, command)
        .await
        .map_err(|e| format!("{} {}.{}: {e}", m.action.name(), m.database, m.collection))?;
    // A cursor left open on the server is closed: only its first batch is given.
    if let Ok(cursor) = answer.get_document("cursor")
        && let Ok(id) = cursor.get_i64("id")
        && id != 0
    {
        let _ = conn
            .command(
                &m.database,
                doc! { "killCursors": m.collection.as_str(), "cursors": [id] },
            )
            .await;
    }
    Ok(result(m, &answer, ids))
}

#[cfg(test)]
mod tests;
