// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's memory: the conversation kept under a key between runs, and where it is kept.
//!
//! It is kept on the broker, in one compacted topic ([`LogMemory`]) - what OpenDuct already has, and what its
//! studio keeps everything else in: durable (written to disk before it is acknowledged), the same on every node of a
//! cluster, and nothing more to run. The newest record of a key is its conversation, a record with no value forgets
//! it, and compaction removes what was replaced. A node keeps in memory only where each key's newest record is (an
//! offset and a time), read from the topic as it grows, and reads a conversation when a run asks for it - so a node
//! that has many conversations does not hold them.

use std::collections::HashMap;
use std::time::Duration;

use bytes::Bytes;
use kafka_protocol::records::RecordBatchDecoder;
use openduct_broker::client::{ClientError, Outgoing, Routed, records};
use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};
use tokio::sync::Mutex;

use super::{Agent, Pending, REMEMBERED, cut};
use crate::run::Effects;

/// The topic agents' memories are kept in.
pub const MEMORY_TOPIC: &str = "__openduct.memory";
/// The largest conversation kept, in bytes as JSON: the oldest turns are let go to keep under it.
const MAX_KEPT: usize = 256 * 1024;
/// The longest key, in characters.
pub(super) const MAX_KEY: usize = 200;
/// The header a record's forgetting time is in (milliseconds since 1970).
const FORGET_AT: &str = "openduct-forget-at";
/// The most bytes one read asks for.
const READ_BYTES: i32 = 4 * 1024 * 1024;
/// How many conversations past their time one write forgets on the way.
const SWEEP: usize = 16;
/// The most conversations kept, every workspace's together: what each node holds of them is their key and two
/// numbers, so this is about 30 MB of a node's memory at most.
pub const MAX_CONVERSATIONS: usize = 100_000;

/// The most characters of one tool's result a memory keeps: enough to answer the next question from, far less than
/// the result may have been.
const TOOL_REMEMBERED: usize = 2_000;

/// What a run's memory began with, and how to keep the turn it adds.
pub(super) struct Recalled {
    /// The messages given back, oldest first: each turn's message, the tools the agent called to answer it with what
    /// each gave back, and its answer.
    pub history: Vec<Json>,
    /// The messages kept, with their meanings: what the run's turn is kept after. The last `window` turns, or -
    /// looked through by meaning - every turn kept.
    kept: Vec<Json>,
    /// The key as the step named it, and as it is kept (`<workflow>/<step>/<key>`); none when memory is off.
    key: Option<(String, String)>,
    cleared: bool,
    /// The run's message's meaning, kept with its turn; and what was found by it.
    meaning: Option<Json>,
    found: Option<Json>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// What the step's memory holds for this run: forgotten first, when its `clear` holds.
pub(super) async fn recall(
    effects: &dyn Effects,
    agent: &Agent,
    env: &Env<'_>,
    scope: &str,
    input: &str,
) -> Result<Recalled, String> {
    let Some(m) = &agent.memory else {
        return Ok(Recalled {
            history: Vec::new(),
            kept: Vec::new(),
            key: None,
            cleared: false,
            meaning: None,
            found: None,
        });
    };
    let key = m.key.render(env).map_err(|e| format!("memory.key: {e}"))?;
    let key = key.trim().to_owned();
    if key.is_empty() {
        return Err("memory.key: it is empty in this run - whose conversation is it?".to_owned());
    }
    if key.chars().count() > MAX_KEY {
        return Err(format!("memory.key: at most {MAX_KEY} characters"));
    }
    let kept_as = format!("{scope}/{key}");
    let cleared = match &m.clear {
        Some(c) => matches!(
            c.evaluate(env).map_err(|e| format!("memory.clear: {e}"))?,
            Value::Bool(true)
        ),
        None => false,
    };
    // Looked through by meaning: the message's vector, kept with its turn whatever is found by it.
    let meaning = match &m.by_meaning {
        Some(by) => super::meaning::of(effects, by, env, input).await?,
        None => None,
    };
    let (mut history, mut kept, mut found) = (Vec::new(), Vec::new(), None);
    // vector stores: kept on the broker, or in the store the step names.
    if cleared {
        super::stores::keep_in(effects, &m.store, &kept_as, None, m.forget_after).await?;
    } else {
        let read = super::stores::recall_in(effects, &m.store, &kept_as).await?;
        if let Json::Array(list) = serde_json::from_str::<Json>(&read.to_json()).unwrap_or(Json::Null) {
            let mut turns = turns_of(list);
            if turns.len() > m.kept_turns() {
                turns.drain(..turns.len() - m.kept_turns());
            }
            kept = turns.iter().flatten().cloned().collect();
            let older = turns.len().saturating_sub(m.window);
            let (before, last) = turns.split_at(older);
            let mut given: Vec<&Vec<Json>> = Vec::new();
            if let (Some(by), Some(meaning)) = (&m.by_meaning, &meaning) {
                let near = super::meaning::nearest(before, meaning, by.top_k);
                given.extend(near.iter().filter_map(|(i, _)| before.get(*i)));
                let nearness: Vec<Json> = near
                    .iter()
                    .map(|(_, n)| json!((n * 1000.0).round() / 1000.0))
                    .collect();
                found = Some(
                    json!({ "looked_through": before.len(), "given": near.len(), "nearness": nearness }),
                );
            }
            given.extend(last);
            history = super::meaning::plain(given.into_iter().flatten().cloned());
        }
    }
    Ok(Recalled {
        history,
        kept,
        key: Some((key, kept_as)),
        cleared,
        meaning,
        found,
    })
}

impl Recalled {
    /// Keeps the run's turn - its input, the tools it called with what each gave back (cut short), and the agent's
    /// answer - after what was there, the last turns of it; what the record says of it. `said` is what the run added
    /// to the conversation after its input. A memory that cannot be written does not fail the step (its tools have
    /// run): it is said.
    ///
    /// The calls are kept because an answer remembered with nothing behind it reads, to a model, as a guess: it
    /// looked the same order up again and apologised for "answering without checking" (found 2026-11-30, and a
    /// word in its instructions did not stop it).
    pub(super) async fn keep(
        &self,
        effects: &dyn Effects,
        agent: &Agent,
        input: &str,
        said: &[Json],
        answer: &str,
    ) -> Option<Json> {
        let ((key, kept_as), m) = (self.key.as_ref()?, agent.memory.as_ref()?);
        let mut messages = self.kept.clone();
        messages.push(super::meaning::asked(
            &cut(input, REMEMBERED),
            self.meaning.as_ref(),
        ));
        messages.extend(calls_in(said));
        messages.push(json!({ "role": "assistant", "content": cut(answer, REMEMBERED) }));
        let mut turns = fit(messages, m.kept_turns());
        // What is kept holds no more than the model was shown: masked as its requests are, unless the step says
        // `masked: false`. What was kept masked before stays so; nothing is put back.
        let mut masked = None;
        if m.masked && effects.model_calls_masked() {
            let mut masker = crate::masking::Masker::new();
            turns = super::meaning::masked(turns, &mut masker);
            masked = (!masker.is_empty()).then(|| masker.counts());
        }
        let count = turns.len();
        let mut said = json!({
            "key": key, "recalled": self.history.len(), "kept": count, "cleared": self.cleared,
        });
        if let Some(counts) = masked {
            crate::apps::put(&mut said, "masked", json!(counts));
        }
        if let Some(found) = &self.found {
            crate::apps::put(&mut said, "by_meaning", found.clone());
        }
        // vector stores: kept on the broker, or in the store the step names.
        let turns = Some(Value::from_json(&Json::Array(turns)));
        let written = super::stores::keep_in(effects, &m.store, kept_as, turns, m.forget_after).await;
        match written {
            Ok(v) if matches!(&v, Value::Record(r) if r.get("test").is_some()) => {
                crate::apps::put(&mut said, "test", json!("not kept"));
            }
            Ok(_) => {}
            Err(e) => {
                tracing::warn!(error = e, "an agent's memory could not be kept");
                crate::apps::put(&mut said, "kept", json!(0));
                crate::apps::put(&mut said, "error", json!(e));
            }
        }
        Some(said)
    }
}

/// A conversation's messages as they are kept: its whole turns, the last `window` of them, the oldest let go to keep
/// within [`MAX_KEPT`].
pub(super) fn fit(messages: Vec<Json>, window: usize) -> Vec<Json> {
    let mut turns = turns_of(messages);
    if turns.len() > window {
        turns.drain(..turns.len() - window);
    }
    let size = |turns: &[Vec<Json>]| {
        turns
            .iter()
            .flatten()
            .map(|message| message.to_string().len() + 1)
            .sum::<usize>()
    };
    while turns.len() > 1 && size(&turns) > MAX_KEPT {
        turns.remove(0);
    }
    turns.into_iter().flatten().collect()
}

/// Of what a run added to its conversation, the calls it made and what each gave back: the model's messages that
/// call tools, and each tool's answer, cut short. Its other messages - an answer it was asked to put right, the
/// asking - are the run's own business, not the conversation's.
fn calls_in(said: &[Json]) -> Vec<Json> {
    let mut kept = Vec::new();
    for message in said {
        match message.get("role").and_then(Json::as_str) {
            Some("assistant") if message.get("tool_calls").is_some_and(Json::is_array) => {
                kept.push(message.clone());
            }
            Some("tool") => {
                let mut result = message.clone();
                if let Some(content) = message.get("content").and_then(Json::as_str) {
                    crate::apps::put(&mut result, "content", json!(cut(content, TOOL_REMEMBERED)));
                }
                kept.push(result);
            }
            _ => {}
        }
    }
    kept
}

/// A kept conversation as its turns, oldest first: each a message, the calls made to answer it, and the answer.
/// Whatever was kept, a turn given back is one a model's service will take: every call is followed by its result
/// and nothing else, and it ends with an answer in words. A turn whose calls do not pair up is given back without
/// them (as memories kept before 2026-11-30 are: a message and its answer); one with no answer is left out.
pub(super) fn turns_of(messages: Vec<Json>) -> Vec<Vec<Json>> {
    let mut turns: Vec<Vec<Json>> = Vec::new();
    for message in messages {
        let role = message.get("role").and_then(Json::as_str).unwrap_or_default();
        let text = message.get("content").and_then(Json::as_str);
        match role {
            // A message keeps its meaning, when it was kept by meaning.
            "user" if text.is_some() => turns.push(vec![super::meaning::asked(
                text.unwrap_or_default(),
                message.get(super::meaning::MEANING),
            )]),
            "assistant" | "tool" => {
                if let Some(turn) = turns.last_mut() {
                    turn.push(message);
                }
            }
            _ => {}
        }
    }
    turns.into_iter().filter_map(whole_turn).collect()
}

/// One turn as it is given back, or nothing when it has no answer.
fn whole_turn(turn: Vec<Json>) -> Option<Vec<Json>> {
    let answer = turn.iter().rev().find_map(|m| {
        let said = m.get("role").and_then(Json::as_str) == Some("assistant") && m.get("tool_calls").is_none();
        m.get("content").and_then(Json::as_str).filter(|_| said)
    })?;
    let answer = json!({ "role": "assistant", "content": answer });
    let asked = turn.first()?.clone();
    let plain = vec![asked.clone(), answer.clone()];
    let mut whole = vec![asked];
    let mut between = turn.get(1..turn.len().saturating_sub(1))?.iter().peekable();
    while let Some(message) = between.next() {
        // A message that calls tools, then one result for each call, in any order, and no other message.
        let Some(calls) = message.get("tool_calls").and_then(Json::as_array) else {
            return Some(plain);
        };
        let mut waiting: Vec<&str> = calls
            .iter()
            .filter_map(|c| c.get("id").and_then(Json::as_str))
            .collect();
        if waiting.is_empty() || waiting.len() != calls.len() {
            return Some(plain);
        }
        let content = message
            .get("content")
            .filter(|c| c.is_string())
            .cloned()
            .unwrap_or(Json::Null);
        whole.push(json!({ "role": "assistant", "content": content, "tool_calls": calls }));
        while !waiting.is_empty() {
            let Some(result) = between.next() else {
                return Some(plain);
            };
            let id = result.get("tool_call_id").and_then(Json::as_str);
            let (Some("tool"), Some(id), Some(text)) = (
                result.get("role").and_then(Json::as_str),
                id,
                result.get("content").and_then(Json::as_str),
            ) else {
                return Some(plain);
            };
            let Some(at) = waiting.iter().position(|w| *w == id) else {
                return Some(plain);
            };
            waiting.swap_remove(at);
            let mut kept = json!({ "role": "tool", "tool_call_id": id, "content": text });
            if result.get("is_error") == Some(&Json::Bool(true)) {
                crate::apps::put(&mut kept, "is_error", Json::Bool(true));
            }
            whole.push(kept);
        }
    }
    whole.push(answer);
    Some(whole)
}

/// Agents' memories on the broker at an address: see the module's description.
#[derive(Debug)]
pub struct LogMemory {
    broker: String,
    topic: String,
    /// The most conversations kept, every workspace's together.
    most: usize,
    inner: Mutex<Inner>,
}

#[derive(Debug, Default)]
struct Inner {
    client: Option<Routed>,
    made: bool,
    /// Each key's newest record: its offset, and when it is to be forgotten.
    index: HashMap<String, (i64, i64)>,
    next: i64,
}

impl LogMemory {
    /// Forgets where every conversation is: their records were taken from the topic (keeping turned off).
    pub async fn forget_all(&self) {
        self.inner.lock().await.index.clear();
    }

    /// Memories kept on the broker at `broker` (`host:port`), in [`MEMORY_TOPIC`]; nothing is reached until a run
    /// asks.
    pub fn new(broker: &str) -> Self {
        Self::in_topic(broker, MEMORY_TOPIC)
    }

    /// Memories kept in another topic.
    pub fn in_topic(broker: &str, topic: &str) -> Self {
        Self {
            broker: broker.to_owned(),
            topic: topic.to_owned(),
            most: MAX_CONVERSATIONS,
            inner: Mutex::new(Inner::default()),
        }
    }

    /// These memories, keeping at most `most` conversations ([`MAX_CONVERSATIONS`] unless said): past it, a new one
    /// lets go of the one nearest to being forgotten.
    #[must_use]
    pub fn keeping_at_most(mut self, most: usize) -> Self {
        self.most = most.max(1);
        self
    }

    async fn client<'a>(&self, inner: &'a mut Inner) -> Result<&'a mut Routed, String> {
        if inner.client.is_none() {
            let client = Routed::connect(&self.broker, Duration::from_secs(10))
                .await
                .map_err(|e| format!("cannot reach the broker for memory: {e}"))?;
            inner.client = Some(client);
        }
        inner
            .client
            .as_mut()
            .ok_or_else(|| "no connection to the broker".to_owned())
    }

    /// The topic, made the first time (compacted: only each key's newest record stays).
    async fn make(&self, inner: &mut Inner) -> Result<(), String> {
        if inner.made {
            return Ok(());
        }
        let topic = self.topic.clone();
        let client = self.client(inner).await?;
        let have = client
            .topics()
            .await
            .map_err(|e| format!("cannot list the broker's topics: {e}"))?;
        if !have.iter().any(|t| t.name == topic) {
            match client
                .create_topic_with(&topic, 1, None, &[("cleanup.policy", "compact")])
                .await
            {
                Ok(()) | Err(ClientError::Refused { code: 36, .. }) => {}
                Err(e) => return Err(format!("cannot make the topic {topic}: {e}")),
            }
        }
        inner.made = true;
        Ok(())
    }

    /// Reads what was written since the last read, into the index.
    async fn catch_up(&self, inner: &mut Inner) -> Result<(), String> {
        loop {
            let from = inner.next;
            let topic = self.topic.clone();
            let client = self.client(inner).await?;
            let fetched = client
                .fetch(&topic, &[(0, from)], 0, READ_BYTES)
                .await
                .map_err(|e| format!("cannot read {topic}: {e}"))?;
            let Some(answer) = fetched.into_iter().next() else {
                return Ok(());
            };
            match answer.error_code {
                0 => {}
                1 if from < answer.log_start => {
                    inner.next = answer.log_start;
                    continue;
                }
                code => return Err(format!("cannot read {topic} (error code {code})")),
            }
            let moved = index(inner, answer.batches)?;
            if !moved || inner.next >= answer.high_watermark {
                return Ok(());
            }
        }
    }

    /// The conversation under `key`: its turns, or null.
    async fn read(&self, key: &str) -> Result<Value, String> {
        let mut inner = self.inner.lock().await;
        let outcome = self.read_locked(&mut inner, key).await;
        if outcome.is_err() {
            inner.client = None;
        }
        outcome
    }

    async fn read_locked(&self, inner: &mut Inner, key: &str) -> Result<Value, String> {
        self.make(inner).await?;
        self.catch_up(inner).await?;
        let Some(&(offset, forget_at)) = inner.index.get(key) else {
            return Ok(Value::Null);
        };
        if forget_at <= now_ms() {
            return Ok(Value::Null);
        }
        let topic = self.topic.clone();
        let client = self.client(inner).await?;
        let fetched = client
            .fetch(&topic, &[(0, offset)], 0, READ_BYTES)
            .await
            .map_err(|e| format!("cannot read {topic}: {e}"))?;
        let Some(mut batches) = fetched.into_iter().next().map(|f| f.batches) else {
            return Ok(Value::Null);
        };
        while !batches.is_empty() {
            let Ok(set) =
                RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            else {
                break;
            };
            for record in set.records {
                if record.offset == offset && record.key.as_deref() == Some(key.as_bytes()) {
                    let kept: Json = record
                        .value
                        .as_ref()
                        .and_then(|v| serde_json::from_slice(v).ok())
                        .unwrap_or(Json::Null);
                    return Ok(Value::from_json(kept.get("turns").unwrap_or(&Json::Null)));
                }
            }
        }
        Ok(Value::Null)
    }

    /// Keeps `turns` under `key` until `keep` from now; with none, forgets it.
    async fn write(&self, key: &str, turns: Option<Value>, keep: Duration) -> Result<Value, String> {
        let now = now_ms();
        let value = match &turns {
            Some(t) => {
                let turns: Json = serde_json::from_str(&t.to_json()).unwrap_or(Json::Null);
                let bytes = json!({ "schema": 1, "turns": turns, "updated": now })
                    .to_string()
                    .into_bytes();
                if bytes.len() > MAX_KEPT + 1024 {
                    return Err(format!("a memory of more than {} KiB", MAX_KEPT / 1024));
                }
                Some(Bytes::from(bytes))
            }
            None => None,
        };
        let forget_at = now.saturating_add(i64::try_from(keep.as_millis()).unwrap_or(i64::MAX));
        let headers = if value.is_some() {
            vec![(FORGET_AT.to_owned(), Bytes::from(forget_at.to_string()))]
        } else {
            Vec::new()
        };
        let message = Outgoing {
            key: Some(Bytes::from(key.as_bytes().to_vec())),
            value,
            headers,
        };
        let mut inner = self.inner.lock().await;
        let outcome = self.write_locked(&mut inner, vec![message]).await;
        if outcome.is_err() {
            inner.client = None;
        }
        outcome?;
        Ok(Value::from_json(&json!({ "kept": turns.is_some() })))
    }

    async fn write_locked(&self, inner: &mut Inner, mut messages: Vec<Outgoing>) -> Result<(), String> {
        self.make(inner).await?;
        self.catch_up(inner).await?;
        // Conversations past their time are forgotten on the way: compaction then removes them from the disk.
        let now = now_ms();
        let expired: Vec<String> = inner
            .index
            .iter()
            .filter(|(_, (_, forget_at))| *forget_at <= now)
            .map(|(k, _)| k.clone())
            .take(SWEEP)
            .collect();
        let mut forgotten = expired;
        // At the most conversations, a new one lets go of the one nearest to being forgotten.
        let new = messages
            .iter()
            .filter(|m| m.value.is_some())
            .filter_map(|m| m.key.as_deref())
            .filter(|k| !inner.index.contains_key(String::from_utf8_lossy(k).as_ref()))
            .count();
        let over = (inner.index.len() + new)
            .saturating_sub(forgotten.len())
            .saturating_sub(self.most);
        if over > 0 {
            let mut oldest: Vec<(&String, i64)> = inner
                .index
                .iter()
                .filter(|(k, _)| !forgotten.contains(k))
                .map(|(k, (_, forget_at))| (k, *forget_at))
                .collect();
            oldest.sort_by_key(|(_, forget_at)| *forget_at);
            forgotten.extend(oldest.into_iter().take(over).map(|(k, _)| k.clone()));
        }
        for key in forgotten {
            if messages.iter().all(|m| m.key.as_deref() != Some(key.as_bytes())) {
                messages.insert(
                    0,
                    Outgoing {
                        key: Some(Bytes::from(key.into_bytes())),
                        value: None,
                        headers: Vec::new(),
                    },
                );
            }
        }
        let topic = self.topic.clone();
        let client = self.client(inner).await?;
        client
            .produce(&topic, 0, &messages, now)
            .await
            .map_err(|e| format!("cannot keep the memory: {e}"))?;
        self.catch_up(inner).await
    }
}

/// Applies the records in `batches` to the index; whether any was read.
fn index(inner: &mut Inner, mut batches: Bytes) -> Result<bool, String> {
    let mut moved = false;
    while !batches.is_empty() {
        let set =
            match RecordBatchDecoder::decode_with_custom_compression(&mut batches, Some(records::decompress))
            {
                Ok(set) => set,
                // A batch cut short at the end of an answer is read whole next time.
                Err(_) if moved => break,
                Err(e) => return Err(format!("cannot read a record batch: {e}")),
            };
        for record in set.records {
            if record.offset < inner.next || record.control {
                continue;
            }
            inner.next = record.offset + 1;
            moved = true;
            let Some(key) = record
                .key
                .as_ref()
                .map(|k| String::from_utf8_lossy(k).into_owned())
            else {
                continue;
            };
            if record.value.is_none() {
                inner.index.remove(&key);
                continue;
            }
            let forget_at = record
                .headers
                .iter()
                .find(|(k, _)| k.as_str() == FORGET_AT)
                .and_then(|(_, v)| v.as_ref())
                .and_then(|v| std::str::from_utf8(v).ok()?.parse().ok())
                .unwrap_or(i64::MAX);
            inner.index.insert(key, (record.offset, forget_at));
        }
    }
    Ok(moved)
}

impl crate::effects::Memory for LogMemory {
    fn recall<'a>(&'a self, key: &'a str) -> Pending<'a> {
        Box::pin(async move {
            crate::keep_values::needed_for("an agent's memory")?; // Keep nothing
            self.read(key).await
        })
    }

    fn remember<'a>(&'a self, key: &'a str, turns: Option<Value>, keep: Duration) -> Pending<'a> {
        Box::pin(async move {
            crate::keep_values::needed_for("an agent's memory")?; // Keep nothing
            self.write(key, turns, keep).await
        })
    }
}

/// What a test run or a preview shows for a memory it does not keep.
pub(crate) fn not_kept(key: &str, turns: Option<&Value>) -> Value {
    Value::from_json(&json!({
        "test": "not kept",
        "key": key,
        "turns": turns.map_or(Json::Null, super::as_json),
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod turn_tests {
    use super::*;

    fn user(text: &str) -> Json {
        json!({ "role": "user", "content": text })
    }
    fn answer(text: &str) -> Json {
        json!({ "role": "assistant", "content": text })
    }
    fn calling(ids: &[&str]) -> Json {
        let calls: Vec<Json> = ids
            .iter()
            .map(|id| json!({ "id": id, "type": "function", "function": { "name": "lookup", "arguments": "{}" } }))
            .collect();
        json!({ "role": "assistant", "content": null, "tool_calls": calls })
    }
    fn gave(id: &str, text: &str) -> Json {
        json!({ "role": "tool", "tool_call_id": id, "content": text })
    }
    fn roles(turn: &[Json]) -> Vec<&str> {
        turn.iter().map(|m| m["role"].as_str().unwrap()).collect()
    }

    #[test]
    fn a_turn_is_a_message_its_calls_with_their_results_and_an_answer() {
        let turns = turns_of(vec![
            user("Where is A-1?"),
            calling(&["c1", "c2"]),
            gave("c2", "sent Friday"),
            gave("c1", "shipped"),
            calling(&["c3"]),
            gave("c3", "arrives Tuesday"),
            answer("It arrives Tuesday."),
            user("Thanks"),
            answer("You are welcome."),
        ]);
        assert_eq!(turns.len(), 2);
        assert_eq!(
            roles(&turns[0]),
            [
                "user",
                "assistant",
                "tool",
                "tool",
                "assistant",
                "tool",
                "assistant"
            ]
        );
        assert_eq!(roles(&turns[1]), ["user", "assistant"]);
    }

    #[test]
    fn a_turn_whose_calls_do_not_pair_up_is_given_back_as_a_message_and_its_answer() {
        let broken: Vec<Vec<Json>> = vec![
            // a result missing
            vec![user("q"), calling(&["c1", "c2"]), gave("c1", "x"), answer("a")],
            // a result for a call that was not made
            vec![user("q"), calling(&["c1"]), gave("c9", "x"), answer("a")],
            // a result with no call before it
            vec![user("q"), gave("c1", "x"), answer("a")],
            // a call with no id
            vec![
                user("q"),
                json!({ "role": "assistant", "tool_calls": [{ "type": "function" }] }),
                answer("a"),
            ],
            // a result that is not text
            vec![
                user("q"),
                calling(&["c1"]),
                json!({ "role": "tool", "tool_call_id": "c1", "content": 5 }),
                answer("a"),
            ],
        ];
        for turn in broken {
            let turns = turns_of(turn.clone());
            assert_eq!(turns.len(), 1, "{turn:?}");
            assert_eq!(turns[0], vec![user("q"), answer("a")], "{turn:?}");
        }
    }

    #[test]
    fn a_turn_with_no_answer_and_what_comes_before_the_first_message_are_left_out() {
        let turns = turns_of(vec![
            answer("an answer to nothing"),
            gave("c0", "a result of nothing"),
            user("one"),
            answer("answer one"),
            user("two, never answered"),
            calling(&["c1"]),
            gave("c1", "x"),
            json!({ "role": "system", "content": "not a turn's" }),
            json!({ "role": "user", "content": 7 }),
        ]);
        assert_eq!(turns, vec![vec![user("one"), answer("answer one")]]);
    }

    #[test]
    fn a_memory_kept_before_calls_were_reads_as_it_did() {
        let old = vec![user("one"), answer("answer 1"), user("two"), answer("answer 2")];
        let turns = turns_of(old.clone());
        assert_eq!(turns.into_iter().flatten().collect::<Vec<_>>(), old);
    }

    #[test]
    fn a_run_s_calls_are_kept_with_their_results_cut_short_and_nothing_else_of_it() {
        let long = "x".repeat(TOOL_REMEMBERED + 500);
        let said = vec![
            calling(&["c1"]),
            gave("c1", &long),
            // An answer it was asked to put right, and the asking: the run's own business.
            answer("{not json"),
            user("That is not JSON: give it again."),
        ];
        let kept = calls_in(&said);
        assert_eq!(roles(&kept), ["assistant", "tool"]);
        let result = kept[1]["content"].as_str().unwrap();
        assert!(result.chars().count() < TOOL_REMEMBERED + 50, "{}", result.len());
        assert_eq!(kept[1]["tool_call_id"], "c1");
    }
}
