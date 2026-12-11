// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An agent's memory looked through by meaning: each turn kept with its message's vector, made by an AI credential's
//! embedding model, and the older turns nearest a run's message given back beside the last ones.
//!
//! ```yaml
//! memory:
//!   key: "{{ value.chat_id }}"
//!   window: 6                          # the last 6 turns, always
//!   by_meaning:
//!     embed_with: openai               # an AI credential
//!     embedding_model: text-embedding-3-small
//!     top_k: 3                         # and the 3 older turns nearest the message
//!     keep: 100                        # how many turns are kept to look through
//! ```
//!
//! The vectors are kept with the conversation - in the store that keeps it, under the same key - so they are scoped
//! as it is (the workspace, the workflow, the step and the key), forgotten with it (`forget_after`, `clear`, a memory
//! step's `clear`), and kept only where it may be kept (a workspace that keeps nothing refuses a memory OpenDuct
//! keeps, and so its vectors). A message is embedded as every model request is sent: masked. A vector is kept as one
//! byte a number, scaled so the largest is 127, in Base64: about 2 KB for 1,536 numbers, enough to tell near from
//! far. Turns are compared only with vectors of the same model and length, so a
//! changed model finds nothing older until turns of its own are kept.

use base64::Engine;
use openduct_expr::Env;
use serde_json::{Value as Json, json};

use crate::retrieval::{Embedder, Vectors};
use crate::run::Effects;

/// The field of a turn's message its meaning is kept in.
pub(super) const MEANING: &str = "meaning";
/// The most characters of a message embedded.
const EMBEDDED: usize = 8_000;

/// A memory looked through by meaning.
#[derive(Debug, Clone)]
pub struct ByMeaning {
    /// The AI credential whose embedding model makes each message a vector, and the model (its own when none).
    pub embedder: Embedder,
    /// How many of the older turns nearest the message are given back, beside the last `window`.
    pub top_k: usize,
    /// How many turns are kept to look through, the last `window` among them.
    pub keep: usize,
}

/// The meaning of `text`, as it is kept with its turn: none in a test run, which asks no model.
pub(super) async fn of(
    effects: &dyn Effects,
    by: &ByMeaning,
    env: &Env<'_>,
    text: &str,
) -> Result<Option<Json>, String> {
    let at = "memory.by_meaning";
    let credential = crate::retrieval::credential_of(effects, &by.embedder.credential, "ai", "by_meaning")
        .map_err(|e| format!("{at}.embed_with: {e}"))?;
    let model = match &by.embedder.model {
        Some(m) => m.render(env).map_err(|e| format!("{at}.embedding_model: {e}"))?,
        None => String::new(),
    };
    let text = super::cut(text, EMBEDDED);
    let (made, _) = crate::retrieval::embed(
        effects,
        &by.embedder,
        &credential,
        env,
        std::slice::from_ref(&text),
    )
    .await
    .map_err(|e| format!("{at}: {e}"))?;
    Ok(match made {
        Vectors::Made(mut v) => v.pop().filter(|v| !v.is_empty()).map(|v| kept(model.trim(), &v)),
        Vectors::Shown(_) => None,
    })
}

/// A vector as it is kept: each number a byte, scaled so the largest is 127 (how near two vectors point does not
/// change with their length), in Base64, with the model that made it.
fn kept(model: &str, vector: &[f64]) -> Json {
    let largest = vector.iter().fold(0.0_f64, |most, n| most.max(n.abs()));
    let bytes: Vec<u8> = vector
        .iter()
        .map(|n| {
            let scaled = if largest > 0.0 { n / largest * 127.0 } else { 0.0 };
            // In -127..=127 after the clamp, so the cast keeps it whole; its two's-complement byte is kept.
            #[allow(clippy::cast_possible_truncation)]
            let byte = scaled.round().clamp(-127.0, 127.0) as i8;
            byte.to_ne_bytes()[0]
        })
        .collect();
    json!({ "model": model, "vector": base64::engine::general_purpose::STANDARD.encode(bytes) })
}

/// A kept meaning's model and numbers.
fn read(meaning: &Json) -> Option<(&str, Vec<f64>)> {
    let model = meaning.get("model")?.as_str()?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(meaning.get("vector")?.as_str()?)
        .ok()?;
    Some((
        model,
        bytes
            .into_iter()
            .map(|b| f64::from(i8::from_ne_bytes([b])))
            .collect(),
    ))
}

/// How near two vectors point, from -1 to 1; none when they cannot be compared.
fn nearness(a: &[f64], b: &[f64]) -> Option<f64> {
    if a.len() != b.len() || a.is_empty() {
        return None;
    }
    let dot: f64 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let length = |v: &[f64]| v.iter().map(|n| n * n).sum::<f64>().sqrt();
    let lengths = length(a) * length(b);
    (lengths > 0.0).then(|| dot / lengths)
}

/// Of `turns`, the `top_k` whose message is nearest `meaning`, oldest first, each with how near it is: only turns
/// whose meaning the same model made.
pub(super) fn nearest(turns: &[Vec<Json>], meaning: &Json, top_k: usize) -> Vec<(usize, f64)> {
    let Some((model, vector)) = read(meaning) else {
        return Vec::new();
    };
    let mut scored: Vec<(usize, f64)> = turns
        .iter()
        .enumerate()
        .filter_map(|(i, turn)| {
            let (their_model, theirs) = read(turn.first()?.get(MEANING)?)?;
            (their_model == model).then_some(())?;
            Some((i, nearness(&vector, &theirs)?))
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored.truncate(top_k);
    scored.sort_by_key(|(i, _)| *i);
    scored
}

/// Messages as a model is given them: without their meanings.
pub(super) fn plain(messages: impl IntoIterator<Item = Json>) -> Vec<Json> {
    messages
        .into_iter()
        .map(|mut m| {
            if let Some(fields) = m.as_object_mut() {
                fields.remove(MEANING);
            }
            m
        })
        .collect()
}

/// `messages` masked as they are kept, their meanings left as they are: a meaning is numbers, not words.
pub(super) fn masked(mut messages: Vec<Json>, masker: &mut crate::masking::Masker) -> Vec<Json> {
    let meanings: Vec<Option<Json>> = messages
        .iter_mut()
        .map(|m| m.as_object_mut().and_then(|fields| fields.remove(MEANING)))
        .collect();
    let mut all = Json::Array(messages);
    masker.mask_kept(&mut all);
    let Json::Array(mut messages) = all else {
        return Vec::new();
    };
    for (message, meaning) in messages.iter_mut().zip(meanings) {
        if let (Some(fields), Some(meaning)) = (message.as_object_mut(), meaning) {
            fields.insert(MEANING.to_owned(), meaning);
        }
    }
    messages
}

/// A message, with its meaning when it has one.
pub(super) fn asked(text: &str, meaning: Option<&Json>) -> Json {
    let mut message = json!({ "role": "user", "content": text });
    if let (Some(fields), Some(meaning)) = (message.as_object_mut(), meaning) {
        fields.insert(MEANING.to_owned(), meaning.clone());
    }
    message
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn turn(text: &str, meaning: Option<Json>) -> Vec<Json> {
        vec![
            asked(text, meaning.as_ref()),
            json!({ "role": "assistant", "content": "ok" }),
        ]
    }

    #[test]
    fn a_vector_is_kept_small_and_read_back_pointing_the_same_way() {
        // As a model's are: small numbers, either side of nought.
        let v: Vec<f64> = (0..1536).map(|i| (f64::from(i % 97) - 48.0) / 1900.0).collect();
        let k = kept("small-embed", &v);
        assert!(
            k["vector"].as_str().unwrap().len() <= 2_048,
            "about 2 KB for 1,536 numbers"
        );
        let (model, back) = read(&k).unwrap();
        assert_eq!(model, "small-embed");
        assert!(nearness(&v, &back).unwrap() > 0.999);
    }

    #[test]
    fn the_nearest_older_turns_are_found_by_the_same_model_s_vectors_oldest_first() {
        let m = |model: &str, v: [f64; 3]| Some(kept(model, &v));
        let turns = vec![
            turn("refund my order", m("e", [1.0, 0.0, 0.0])),
            turn("where is my parcel", m("e", [0.0, 1.0, 0.0])),
            turn("refund it again", m("e", [0.9, 0.1, 0.0])),
            turn("another model's", m("other", [1.0, 0.0, 0.0])),
            turn("kept before meanings", None),
        ];
        let found = nearest(&turns, &kept("e", &[1.0, 0.05, 0.0]), 2);
        assert_eq!(found.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [0, 2]);
        assert!(found.iter().all(|(_, s)| *s > 0.9), "{found:?}");
        assert!(
            nearest(&turns, &kept("e", &[1.0, 0.0]), 2).is_empty(),
            "another length"
        );
    }

    #[test]
    fn a_model_is_given_messages_without_their_meanings_and_masking_leaves_meanings_alone() {
        let meaning = kept("e", &[0.5, -0.5, 0.25]);
        let messages = turn("mail me at ann@example.com", Some(meaning.clone()));
        let shown = plain(messages.clone());
        assert!(shown.iter().all(|m| m.get(MEANING).is_none()));
        let mut masker = crate::masking::Masker::new();
        let kept = masked(messages, &mut masker);
        assert_eq!(kept[0][MEANING], meaning);
        assert!(
            !kept[0]["content"].as_str().unwrap().contains("ann@example.com"),
            "{kept:?}"
        );
    }
}
