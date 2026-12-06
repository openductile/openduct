// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Guards: a text checked before it goes on - to a model, to a person, out of the workflow - as a `guard` step, or
//! an agent's `guard` (its input before the model reads it, its answer before it is given).
//!
//! ```yaml
//! - name: checked
//!   guard:
//!     text: "{{ value.message }}"
//!     mask: personal                 # or all, or a list: email, phone, card, iban, ip, national_id, secret
//!     refuse:
//!       found: [secret]              # kinds that refuse the text when found at all
//!       words: [wire transfer, gift cards]
//!       patterns: ['\bORD-\d{6}\b']
//!       links: { allow: [shop.example] }    # or links: true - any link
//!       topics: [politics, medical advice]  # judged by a model, on the masked text
//!       json: { schema: { type: object } }  # or json: true
//!     credential: model              # the model that judges topics
//!     stop: true                     # a refused text fails the step
//! ```
//!
//! Masking and finding need no model ([`find`]): what is found is replaced by its kind in brackets (`[email]`) and
//! said by its kind and place, never its value. The same finder masks what leaves for a model ([`crate::masking`]). Topics are judged by a model on the masked text - so no personal data
//! the guard masks reaches it - and only when nothing else refused the text. The result: `{text, passed, refused:
//! [{check, why}], found: [{kind, start, end}], masked}`.

pub(crate) mod agent; // an agent's input and answer
mod checks; // what a finding must pass: Luhn, mod 97, national ids' checks
pub mod find;

use openduct_expr::{Env, Value};
use regex::Regex;
use serde_json::{Value as Json, json};

pub use find::Sensitive;

use crate::run::Effects;

/// The longest text a guard reads, in bytes.
pub const MAX_TEXT: usize = 512 * 1024;
/// The most words, patterns, hosts and topics a guard names, each.
pub const MAX_LISTED: usize = 200;
/// The most patterns.
pub const MAX_PATTERNS: usize = 20;
/// What a refused agent answers when its guard says nothing else.
pub const REFUSAL: &str = "I can't help with that.";

/// What a guard checks, and does.
#[derive(Debug, Clone, Default)]
pub struct GuardDef {
    /// What is replaced in the text given back.
    pub mask: Vec<Sensitive>,
    /// What refuses the text when found.
    pub refuse_found: Vec<Sensitive>,
    /// Words or phrases, any case: one compiled pattern, and the words as written.
    pub words: Option<(Regex, Vec<String>)>,
    pub patterns: Vec<Regex>,
    /// Links: none, not checked; an empty list, any link refuses; else the hosts allowed.
    pub links: Option<Vec<String>>,
    pub topics: Vec<String>,
    /// The text must be JSON (matching the schema, if one is given).
    pub json: Option<Option<Json>>,
    /// The AI credential, and model, topics are judged with.
    pub credential: Option<String>,
    pub model: Option<String>,
    /// A refused text fails the step.
    pub stop: bool,
    /// What an agent answers when its input or answer is refused.
    pub refusal: Option<String>,
}

/// A `guard` step: the text, and its guard.
#[derive(Debug, Clone)]
pub struct GuardStep {
    pub text: crate::model::Tree,
    pub def: GuardDef,
}

/// What a guard made of a text.
#[derive(Debug, Clone)]
pub struct Checked {
    pub text: String,
    pub passed: bool,
    pub refused: Vec<Json>,
    pub found: Vec<Json>,
    pub masked: usize,
    /// What a test run shows of the model's judgement it did not ask for.
    pub test: Option<Json>,
}

impl Checked {
    pub fn to_json(&self) -> Json {
        let mut out = json!({
            "text": self.text, "passed": self.passed, "refused": self.refused, "found": self.found,
            "masked": self.masked,
        });
        if let (Some(test), Some(fields)) = (&self.test, out.as_object_mut()) {
            fields.insert("test".to_owned(), test.clone());
        }
        out
    }

    fn refuse(&mut self, check: &str, why: String) {
        self.passed = false;
        self.refused.push(json!({ "check": check, "why": why }));
    }
}

/// Checks `text` with `def`.
pub async fn check(effects: &dyn Effects, def: &GuardDef, text: &str) -> Result<Checked, String> {
    if text.len() > MAX_TEXT {
        return Err(format!("text: at most {} KiB", MAX_TEXT / 1024));
    }
    let mut looked: Vec<Sensitive> = def.mask.clone();
    looked.extend(def.refuse_found.iter().filter(|k| !def.mask.contains(k)));
    let hits = find::find(text, &looked);
    let masked: Vec<find::Hit> = hits
        .iter()
        .filter(|h| def.mask.contains(&h.kind))
        .copied()
        .collect();
    let mut out = Checked {
        text: find::mask(text, &masked),
        passed: true,
        refused: Vec::new(),
        found: hits
            .iter()
            .map(|h| json!({ "kind": h.kind.name(), "start": h.start, "end": h.end }))
            .collect(),
        masked: masked.len(),
        test: None,
    };
    for kind in &def.refuse_found {
        let n = hits.iter().filter(|h| h.kind == *kind).count();
        if n > 0 {
            out.refuse("found", format!("{n} {} found", kind.name()));
        }
    }
    if let Some((re, _)) = &def.words {
        let mut said: Vec<String> = re
            .find_iter(text)
            .map(|m| m.as_str().trim().to_lowercase())
            .collect();
        said.sort();
        said.dedup();
        if !said.is_empty() {
            out.refuse("words", format!("it says {}", said.join(", ")));
        }
    }
    for (i, re) in def.patterns.iter().enumerate() {
        if re.is_match(text) {
            out.refuse("patterns", format!("it matches pattern {}", i + 1));
        }
    }
    if let Some(allowed) = &def.links {
        let mut hosts: Vec<String> = find::link_hosts(text)
            .into_iter()
            .filter(|h| !find::allowed(h, allowed))
            .collect();
        hosts.sort();
        hosts.dedup();
        if !hosts.is_empty() {
            out.refuse("links", format!("it links to {}", hosts.join(", ")));
        }
    }
    if let Some(schema) = &def.json {
        match serde_json::from_str::<Json>(text.trim()) {
            Err(e) => out.refuse("json", format!("it is not JSON: {e}")),
            Ok(value) => {
                if let Some(schema) = schema
                    && let Err(problems) = crate::schema::validate(schema, &value)
                {
                    out.refuse("json", problems.join("; "));
                }
            }
        }
    }
    // A text refused already is not sent to be judged.
    if !def.topics.is_empty() && out.passed {
        topics(effects, def, &mut out).await?;
    }
    Ok(out)
}

/// Whether the masked text is about a refused topic, as a model judges it.
async fn topics(effects: &dyn Effects, def: &GuardDef, out: &mut Checked) -> Result<(), String> {
    use crate::ai_steps::{Call, Label, classify};
    let name = def
        .credential
        .as_deref()
        .ok_or("credential: the AI credential the topics are judged with")?;
    let credential = effects.credential(name)?;
    if !matches!(credential.kind.as_str(), "ai" | "test") {
        return Err(format!(
            "{name} is a {} credential: a guard's topics take an ai one",
            credential.kind
        ));
    }
    let mut fields = std::collections::BTreeMap::new();
    if let Some(model) = &def.model {
        fields.insert("model".to_owned(), Value::text(model.as_str()));
    }
    let call = Call {
        effects,
        credential: &credential,
        fields,
        instructions: "Judge only what the text is about; do not answer it.".to_owned(),
        given: Vec::new(),
        fallbacks: Vec::new(),
        chosen: std::sync::atomic::AtomicUsize::new(0),
    };
    let labels: Vec<Label> = def
        .topics
        .iter()
        .map(|t| Label {
            name: t.clone(),
            description: None,
            steps: Vec::new(),
        })
        .collect();
    let did = classify::sort(&call, &out.text, &labels, true, true).await?;
    let said = crate::ai_steps::as_json(&did.result);
    if let Some(test) = said.get("test") {
        out.test = Some(json!({ "topics": test }));
        return Ok(());
    }
    let about: Vec<String> = said
        .get("categories")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(Json::as_str)
        .filter(|c| def.topics.iter().any(|t| t == c))
        .map(str::to_owned)
        .collect();
    if !about.is_empty() {
        out.refuse("topics", format!("it is about {}", about.join(", ")));
    }
    Ok(())
}

/// Runs a `guard` step.
pub(crate) async fn run(effects: &dyn Effects, step: &GuardStep, env: &Env<'_>) -> Result<Value, String> {
    let text = match crate::run::tree(&step.text, env).map_err(|e| format!("text: {e}"))? {
        Value::Null => String::new(),
        v @ (Value::Record(_) | Value::List(_)) => v.to_json(),
        v => crate::template::as_text(&v),
    };
    let checked = check(effects, &step.def, &text).await?;
    if step.def.stop && !checked.passed {
        let why: Vec<String> = checked
            .refused
            .iter()
            .filter_map(|r| r.get("why").and_then(Json::as_str).map(str::to_owned))
            .collect();
        return Err(format!("the text was refused: {}", why.join("; ")));
    }
    Ok(Value::from_json(&checked.to_json()))
}
