// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where a conversation's record is kept between runs, and one turn of it.
//!
//! The record is kept as an agent's memory is ([`crate::agent::stores`]): in a data table unless the step says (the
//! columns `key`, `turns` - the record, as JSON - and `forget_at`), or in a PostgreSQL table, Redis, a MongoDB
//! collection or on the broker, under `<workflow>/<step>/<key>` with the workspace's prefix before it, until
//! `expires` after its last turn. A test run reads nothing and keeps nothing; a preview reads, and keeps nothing.
//!
//! One turn at a time for each key: two runs of one conversation at once on a node go one after the other, the
//! second reading what the first kept - so neither's values are lost. Across a cluster, a trigger that knows its
//! sender (a messaging app's, or `key:`) runs one sender's messages in order, and `one_at_a_time` holds the sender
//! through waits too.
//!
//! A kept case that plays a conversation - and the studio's preview of one - holds the records in a [`Held`] of its
//! own instead: read and kept there, never in the store.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError, Weak};

use openduct_expr::Value;
use serde_json::{Map, Value as Json, json};

use super::ask::{self, Asking};
use super::rules::{self, Fresh, Given, Read};
use super::{IntakeStep, words};
use crate::run::Effects;

/// The longest key, in characters.
const MAX_KEY: usize = 200;
/// The most a record kept may be, as JSON: a data table's row holds 64 KiB, so the oldest turns of its history are
/// let go to keep within this.
const MAX_KEPT: usize = 60 * 1024;

/// Records held for a played conversation - a kept case's, or the studio's preview - in place of the step's store;
/// and how many recorded model answers each step has used so far.
#[derive(Debug, Default)]
pub struct Held {
    records: Mutex<HashMap<String, Json>>,
    answers: Mutex<HashMap<String, usize>>,
}

impl Held {
    fn record(&self, key: &str) -> Option<Json> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    fn keep(&self, key: &str, record: Json) {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key.to_owned(), record);
    }

    /// The place of the next recorded answer for `step`, counted from 0.
    fn next_answer(&self, step: &str) -> usize {
        let mut answers = self.answers.lock().unwrap_or_else(PoisonError::into_inner);
        let n = answers.entry(step.to_owned()).or_default();
        let this = *n;
        *n += 1;
        this
    }
}

/// Whose record a turn is of.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    /// The key as the step worked it out, and as it is kept (`<workflow>/<step>/<key>`).
    key: String,
    kept_as: String,
}

impl Place {
    /// The record of `key`, for the step `asked_by.1` of the workflow `asked_by.0`.
    pub(crate) fn of(asked_by: (&str, &str), key: &str) -> Result<Self, String> {
        if key.is_empty() {
            return Err("key: it is empty in this run - whose conversation is it?".to_owned());
        }
        if key.chars().count() > MAX_KEY {
            return Err(format!("key: at most {MAX_KEY} characters"));
        }
        Ok(Self {
            key: key.to_owned(),
            kept_as: format!("{}/{}/{key}", asked_by.0, asked_by.1),
        })
    }

    /// A record held only while a conversation is played.
    pub(crate) fn held(key: &str) -> Self {
        Self {
            key: key.to_owned(),
            kept_as: key.to_owned(),
        }
    }
}

/// One turn at a time for each key, on this node: the turns of a key wait for each other.
static TURNS: LazyLock<Mutex<HashMap<String, Weak<tokio::sync::Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

async fn one_at_a_time(key: &str) -> tokio::sync::OwnedMutexGuard<()> {
    let turn = {
        let mut turns = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
        if turns.len() > 4_096 {
            turns.retain(|_, t| t.strong_count() > 0);
        }
        match turns.get(key).and_then(Weak::upgrade) {
            Some(turn) => turn,
            None => {
                let turn = Arc::new(tokio::sync::Mutex::new(()));
                turns.insert(key.to_owned(), Arc::downgrade(&turn));
                turn
            }
        }
    };
    turn.lock_owned().await
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The record kept for `place`: none when there is none, or a test run read nothing.
async fn load(
    effects: &dyn Effects,
    step: &IntakeStep,
    place: &Place,
    held: Option<&Held>,
) -> Result<Option<Json>, String> {
    if let Some(held) = held {
        return Ok(held.record(&place.kept_as));
    }
    let found = crate::agent::stores::recall_in(effects, &step.store, &place.kept_as).await?;
    Ok(match crate::ai_steps::as_json(&found) {
        Json::Object(o) if !o.contains_key("test") => Some(Json::Object(o)),
        _ => None,
    })
}

/// The record as it is kept: within [`MAX_KEPT`], the oldest turns of its history let go first.
fn fitting(mut record: Json) -> Json {
    while record.to_string().len() > MAX_KEPT {
        let Some(history) = record.get_mut("history").and_then(Json::as_array_mut) else {
            break;
        };
        if history.is_empty() {
            break;
        }
        history.remove(0);
    }
    record
}

/// Keeps the record for `place`: whether it was (a test run's and a preview's are only shown). A record that cannot
/// be kept fails the step: its reply would ask what the next run does not know was asked.
async fn keep(
    effects: &dyn Effects,
    step: &IntakeStep,
    place: &Place,
    held: Option<&Held>,
    record: Json,
) -> Result<bool, String> {
    if let Some(held) = held {
        held.keep(&place.kept_as, record);
        return Ok(true);
    }
    let kept = Some(Value::from_json(&fitting(record)));
    let answer = crate::agent::stores::keep_in(effects, &step.store, &place.kept_as, kept, step.expires)
        .await
        .map_err(|e| format!("the conversation's record could not be kept: {e}"))?;
    Ok(crate::ai_steps::as_json(&answer).get("test").is_none())
}

/// One turn: the record loaded (or begun), the message read - plainly, or for what its words give - what happens next
/// decided by the rules, the reply worded when the step says, the record kept; the step's result.
pub(crate) async fn turn(
    step: &IntakeStep,
    effects: &dyn Effects,
    place: &Place,
    held: Option<&Held>,
    step_name: &str,
    given: Given,
    asking: Asking,
) -> Result<Json, String> {
    let _turn = match held {
        Some(_) => None,
        None => Some(one_at_a_time(&format!("{}{}", effects.memory_prefix(), place.kept_as)).await),
    };
    if held.is_none() && step.kept_by_openduct() && !effects.samples() {
        crate::keep_values::needed_for("a conversation's record")?; // Keep nothing
    }
    let kept = load(effects, step, place, held).await?;
    let now = now_ms();
    let (record, fresh) = rules::begin(step, kept.as_ref(), now);
    let plain = rules::read_plainly(step, &record, &given);
    let found = if plain.read == Read::Words {
        let recorded = effects
            .recorded_turns(step_name)
            .map(|turns| (turns, held.map_or(0, |h| h.next_answer(step_name))));
        Some(ask::found(step, effects, &record, &given.message, recorded, asking).await?)
    } else {
        None
    };
    let mut outcome = rules::turn(
        step,
        record,
        fresh,
        plain,
        found.as_ref().map(|f| f.values.clone()),
        now,
    );
    rules::note_message(&mut outcome.record, &given);
    let mut out = Map::new();
    let mut reply = outcome.reply.clone();
    if !reply.pieces.is_empty() {
        match ask::worded(step, effects, &reply, &given.message, asking).await {
            Ok(Some((worded, call))) => {
                reply = worded;
                out.insert("worded".to_owned(), call);
            }
            Ok(None) => {}
            // The reply as the step wrote it goes out: a wording that failed does not stop the conversation.
            Err(e) => {
                out.insert("worded".to_owned(), json!({ "error": e }));
            }
        }
    }
    if let (Some(found), Some(Json::Object(entry))) = (&found, outcome.record.history.last_mut()) {
        entry.insert("read".to_owned(), json!(found.by));
    }
    let kept = keep(effects, step, place, held, outcome.record.to_json()).await?;
    out.insert("kept".to_owned(), Json::Bool(kept));
    Ok(result(step, place, &outcome, &reply, fresh, found.as_ref(), out))
}

/// The step's result: where the conversation stands, what to send, and the record.
fn result(
    step: &IntakeStep,
    place: &Place,
    outcome: &rules::Outcome,
    reply: &words::Reply,
    fresh: Fresh,
    found: Option<&ask::Found>,
    mut out: Map<String, Json>,
) -> Json {
    let record = &outcome.record;
    let text = reply.text();
    let fields: Map<String, Json> = step
        .fields
        .iter()
        .map(|f| {
            (
                f.name.clone(),
                record.fields.get(&f.name).cloned().unwrap_or(Json::Null),
            )
        })
        .collect();
    let missing: Vec<&str> = step
        .fields
        .iter()
        .filter(|f| f.required && fields.get(&f.name).is_none_or(Json::is_null))
        .map(|f| f.name.as_str())
        .collect();
    out.insert("stage".to_owned(), json!(outcome.stage));
    out.insert(
        "reply_with_choices".to_owned(),
        json!(words::with_choices(&text, &outcome.buttons)),
    );
    out.insert("reply".to_owned(), json!(text));
    out.insert("buttons".to_owned(), json!(outcome.buttons));
    out.insert("asked".to_owned(), json!(record.asked));
    if let Some(asked) = &record.asked {
        out.insert(
            "attempts".to_owned(),
            json!(record.attempts.get(asked).copied().unwrap_or(0)),
        );
    }
    out.insert("record".to_owned(), Json::Object(fields.clone()));
    out.insert("found".to_owned(), Json::Object(outcome.found.clone()));
    if !outcome.refused.is_empty() {
        out.insert("refused".to_owned(), Json::Object(outcome.refused.clone()));
    }
    out.insert("missing".to_owned(), json!(missing));
    if matches!(outcome.stage, "confirm" | "done") {
        out.insert("summary".to_owned(), json!(words::lines(step, &record.fields)));
    }
    out.insert("turn".to_owned(), json!(record.turn));
    out.insert("key".to_owned(), json!(place.key));
    if fresh != Fresh::No {
        out.insert("new".to_owned(), Json::Bool(true));
    }
    if fresh == Fresh::Expired {
        out.insert("expired".to_owned(), Json::Bool(true));
    }
    if let Some(found) = found {
        out.insert("read".to_owned(), json!(found.by));
        if let Some(Json::Object(call)) = &found.call {
            out.extend(call.clone());
        }
    }
    // What a test run says in place of what a real one does: how the message was read, and that nothing is kept.
    let mut tests: Vec<&str> = found.and_then(|f| f.test.as_deref()).into_iter().collect();
    if out.get("kept") == Some(&Json::Bool(false)) {
        tests.push("the record is not kept");
    }
    if !tests.is_empty() {
        out.insert("test".to_owned(), json!(tests.join("; ")));
    }
    Json::Object(out)
}
