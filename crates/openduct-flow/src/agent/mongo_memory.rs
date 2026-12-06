// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's memory kept in a MongoDB collection (`store: mongodb`), over the client the MongoDB vector store uses.
//!
//! ```yaml
//! memory:
//!   key: "{{ value.chat_id }}"
//!   store: mongodb
//!   credential: shop-mongo
//!   collection: support.agent_memory   # database.collection
//!   create: true                       # its time-to-live index made when it is not there
//! ```
//!
//! A conversation is one document `{_id: <key>, turns: [...], forget_at: <date>, updated_at: <date>}`, replaced
//! whole on each turn and deleted when it is forgotten. A document past its `forget_at` is not read; with
//! `create: true` the collection gets a time-to-live index on `forget_at`, so MongoDB deletes those itself. A test
//! run reads nothing and keeps nothing; a preview reads, and shows what it would keep.

use std::time::Duration;

use bson::{Bson, DateTime, doc};
use openduct_expr::Value;
use serde_json::{Value as Json, json};

use crate::apps::Credential;
use crate::retrieval::vectors::mongo::wire::{Conn, to_bson, to_json};
use crate::run::Effects;

/// The name of the time-to-live index `create: true` makes.
const TTL_INDEX: &str = "openduct_forget_at";

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// `database.collection`, each a name MongoDB takes: letters, digits, `_` and `-`.
pub(crate) fn collection(written: &str, at: &str) -> Result<(String, String), String> {
    let plain = |n: &str| {
        !n.is_empty()
            && n.len() <= 64
            && n.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    match written.trim().split_once('.') {
        Some((db, c)) if plain(db) && plain(c) => Ok((db.to_owned(), c.to_owned())),
        _ => Err(format!(
            "{at}: database.collection, as support.agent_memory - letters, digits, _ and -"
        )),
    }
}

fn credential(effects: &dyn Effects, name: &str) -> Result<Credential, String> {
    let c = effects.credential(name)?;
    if c.kind != "mongodb" && c.kind != "test" {
        return Err(format!(
            "{name} is a {} credential: a memory kept in MongoDB takes a mongodb one",
            c.kind
        ));
    }
    Ok(c)
}

/// Where a conversation is kept: the credential's name, the database and the collection, and whether to make the
/// time-to-live index.
pub(crate) struct Place<'a> {
    pub credential: &'a str,
    pub database: &'a str,
    pub collection: &'a str,
    pub create: bool,
}

/// The conversation under `key`: its turns, or null (a test run's too).
pub(crate) async fn recall(effects: &dyn Effects, place: &Place<'_>, key: &str) -> Result<Value, String> {
    let c = credential(effects, place.credential)?;
    let Ok(places) = effects.storage().allows(false) else {
        return Ok(Value::Null);
    };
    if c.kind != "mongodb" {
        return Ok(Value::Null);
    }
    let mut conn = Conn::open(&c, places).await?;
    let now = DateTime::from_millis(now_ms());
    let answer = conn
        .command(
            place.database,
            doc! {
                "find": place.collection,
                "filter": { "_id": key, "forget_at": { "$gt": now } },
                "limit": 1_i64,
                "singleBatch": true,
            },
        )
        .await
        .map_err(|e| format!("the memory could not be read: {e}"))?;
    let found = answer
        .get_document("cursor")
        .ok()
        .and_then(|c| c.get_array("firstBatch").ok())
        .and_then(|b| b.first())
        .and_then(Bson::as_document)
        .and_then(|d| d.get("turns"))
        .map_or(Json::Null, to_json);
    Ok(if found.is_array() {
        Value::from_json(&found)
    } else {
        Value::Null
    })
}

/// Keeps `turns` under `key` until `keep` from now, or forgets it; `None` when this run may not write (a test run, a
/// preview).
pub(crate) async fn remember(
    effects: &dyn Effects,
    place: &Place<'_>,
    key: &str,
    turns: Option<&Value>,
    keep: Duration,
) -> Result<Option<Value>, String> {
    let c = credential(effects, place.credential)?;
    let Ok(places) = effects.storage().allows(true) else {
        return Ok(None);
    };
    if c.kind != "mongodb" {
        return Ok(None);
    }
    let mut conn = Conn::open(&c, places).await?;
    if place.create {
        conn.command(
            place.database,
            doc! {
                "createIndexes": place.collection,
                "indexes": [{ "key": { "forget_at": 1_i32 }, "name": TTL_INDEX, "expireAfterSeconds": 0_i32 }],
            },
        )
        .await
        .map_err(|e| format!("the memory's index could not be made: {e}"))?;
    }
    let command = match turns {
        Some(t) => {
            let now = now_ms();
            let keep = i64::try_from(keep.as_millis()).unwrap_or(i64::MAX);
            let turns = to_bson(&serde_json::from_str::<Json>(&t.to_json()).unwrap_or(Json::Null));
            doc! {
                "update": place.collection,
                "updates": [{
                    "q": { "_id": key },
                    "u": {
                        "_id": key,
                        "turns": turns,
                        "forget_at": DateTime::from_millis(now.saturating_add(keep)),
                        "updated_at": DateTime::from_millis(now),
                    },
                    "upsert": true,
                }],
            }
        }
        None => doc! { "delete": place.collection, "deletes": [{ "q": { "_id": key }, "limit": 1_i32 }] },
    };
    conn.command(place.database, command)
        .await
        .map_err(|e| format!("the memory could not be kept: {e}"))?;
    Ok(Some(Value::from_json(&json!({ "kept": turns.is_some() }))))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_collection_is_a_database_and_a_collection_of_plain_names() {
        assert_eq!(
            collection("support.agent_memory", "c").unwrap(),
            ("support".to_owned(), "agent_memory".to_owned())
        );
        for wrong in ["agent_memory", "support.", ".x", "a.b$c", "a b.c", "a.b.c"] {
            assert!(
                collection(wrong, "memory.collection")
                    .unwrap_err()
                    .starts_with("memory.collection: database.collection"),
                "{wrong}"
            );
        }
    }
}
