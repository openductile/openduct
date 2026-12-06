// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a `guard` step, and an agent's `guard` (see [`crate::guard`]): what is masked, what refuses a text, the
//! model that judges topics - every list bounded and every pattern compiled when the workflow is read.

use serde_json::{Map, Value as Json};

use super::{Kind, Reader, text};
use crate::guard::{GuardDef, GuardStep, MAX_LISTED, MAX_PATTERNS, Sensitive};

const KINDS_SAID: &str = "personal, all, or a list of email, phone, card, iban, ip, national_id, secret";

/// `personal`, `all`, or a list of kinds.
fn kinds(value: &Json, at: &str) -> Result<Vec<Sensitive>, String> {
    match value {
        Json::String(s) if s == "personal" => Ok(Sensitive::PERSONAL.to_vec()),
        Json::String(s) if s == "all" => Ok(Sensitive::ALL.to_vec()),
        Json::String(s) => Sensitive::named(s)
            .map(|k| vec![k])
            .ok_or_else(|| format!("{at}: {KINDS_SAID}, not {s:?}")),
        Json::Array(list) => list
            .iter()
            .map(|k| {
                k.as_str()
                    .and_then(Sensitive::named)
                    .ok_or_else(|| format!("{at}: {KINDS_SAID}, not {k}"))
            })
            .collect(),
        _ => Err(format!("{at}: {KINDS_SAID}")),
    }
}

/// A list of texts, each 1 to `longest` characters, at most [`MAX_LISTED`].
fn texts(value: &Json, at: &str, longest: usize) -> Result<Vec<String>, String> {
    let list = value
        .as_array()
        .ok_or_else(|| format!("{at}: a list, as [one, two]"))?;
    if list.len() > MAX_LISTED {
        return Err(format!("{at}: at most {MAX_LISTED}"));
    }
    list.iter()
        .map(|v| match v {
            Json::String(s) if !s.trim().is_empty() && s.chars().count() <= longest => {
                Ok(s.trim().to_owned())
            }
            _ => Err(format!("{at}: each a text of 1 to {longest} characters")),
        })
        .collect()
}

/// Words or phrases, any case, as one pattern: whole words where they begin or end with a letter or a digit.
fn words(list: Vec<String>, at: &str) -> Result<(regex::Regex, Vec<String>), String> {
    let each: Vec<String> = list
        .iter()
        .map(|w| {
            let edge = |c: Option<char>| {
                if c.is_some_and(char::is_alphanumeric) {
                    r"\b"
                } else {
                    ""
                }
            };
            format!(
                "{}{}{}",
                edge(w.chars().next()),
                regex::escape(w),
                edge(w.chars().last())
            )
        })
        .collect();
    let re = regex::RegexBuilder::new(&format!("(?i)(?:{})", each.join("|")))
        .size_limit(4 << 20)
        .build()
        .map_err(|e| format!("{at}: {e}"))?;
    Ok((re, list))
}

impl Reader {
    /// A `guard` step.
    pub(super) fn guard(&self, body: &Json, at: &str) -> Result<Kind, String> {
        let at = format!("{at}.guard");
        let s = body
            .as_object()
            .ok_or_else(|| format!("{at}: {{text: ..., mask: personal}} - and what refuses it"))?;
        let text = s
            .get("text")
            .ok_or_else(|| format!("{at}.text: the text to check, as {{{{ value.message }}}}"))?;
        let text = self.tree(text, &format!("{at}.text"))?;
        let def = self.guard_def(s, &at, &["text", "stop"])?;
        Ok(Kind::Guard(Box::new(GuardStep { text, def })))
    }

    /// What a guard does: the settings both a `guard` step and an agent's `guard` take, and `own` beside them.
    pub(crate) fn guard_def(
        &self,
        s: &Map<String, Json>,
        at: &str,
        own: &[&str],
    ) -> Result<GuardDef, String> {
        const SHARED: &[&str] = &["mask", "refuse", "credential", "model"];
        if let Some(k) = s
            .keys()
            .find(|k| !SHARED.contains(&k.as_str()) && !own.contains(&k.as_str()))
        {
            let mut all: Vec<&str> = own.to_vec();
            all.extend(SHARED);
            return Err(format!("{at}.{k}: not a setting of a guard ({})", all.join(", ")));
        }
        let mut def = GuardDef::default();
        if let Some(m) = s.get("mask") {
            def.mask = kinds(m, &format!("{at}.mask"))?;
        }
        if let Some(r) = s.get("refuse") {
            let r = r.as_object().ok_or_else(|| {
                format!("{at}.refuse: what refuses the text, as {{found: [secret], words: [...]}}")
            })?;
            let at = format!("{at}.refuse");
            const REFUSE: &[&str] = &["found", "words", "patterns", "links", "topics", "json"];
            if let Some(k) = r.keys().find(|k| !REFUSE.contains(&k.as_str())) {
                return Err(format!("{at}.{k}: not a check ({})", REFUSE.join(", ")));
            }
            if let Some(f) = r.get("found") {
                def.refuse_found = kinds(f, &format!("{at}.found"))?;
            }
            if let Some(w) = r.get("words") {
                def.words = Some(words(
                    texts(w, &format!("{at}.words"), 100)?,
                    &format!("{at}.words"),
                )?);
            }
            if let Some(p) = r.get("patterns") {
                let list = texts(p, &format!("{at}.patterns"), 500)?;
                if list.len() > MAX_PATTERNS {
                    return Err(format!("{at}.patterns: at most {MAX_PATTERNS}"));
                }
                for (i, p) in list.iter().enumerate() {
                    let re = regex::RegexBuilder::new(p)
                        .size_limit(1 << 20)
                        .build()
                        .map_err(|e| format!("{at}.patterns[{i}]: {e}"))?;
                    def.patterns.push(re);
                }
            }
            def.links = match r.get("links") {
                None | Some(Json::Null | Json::Bool(false)) => None,
                Some(Json::Bool(true)) => Some(Vec::new()),
                Some(Json::Object(l)) if l.keys().all(|k| k == "allow") => {
                    let hosts = texts(
                        l.get("allow").unwrap_or(&Json::Array(Vec::new())),
                        &format!("{at}.links.allow"),
                        253,
                    )?;
                    Some(hosts.into_iter().map(|h| h.to_ascii_lowercase()).collect())
                }
                Some(_) => {
                    return Err(format!(
                        "{at}.links: true (any link), or {{allow: [shop.example]}}"
                    ));
                }
            };
            if let Some(t) = r.get("topics") {
                def.topics = texts(t, &format!("{at}.topics"), 200)?;
                if def.topics.iter().any(|t| t.eq_ignore_ascii_case("other")) {
                    return Err(format!(
                        "{at}.topics: \"other\" is not a topic a guard can refuse"
                    ));
                }
            }
            def.json = match r.get("json") {
                None | Some(Json::Null | Json::Bool(false)) => None,
                Some(Json::Bool(true)) => Some(None),
                Some(Json::Object(j)) if j.keys().all(|k| k == "schema") => {
                    let schema = j.get("schema").cloned().unwrap_or(Json::Null);
                    crate::schema::check(&schema).map_err(|e| format!("{at}.json.schema: {e}"))?;
                    Some(Some(schema))
                }
                Some(_) => return Err(format!("{at}.json: true, or {{schema: ...}}")),
            };
        }
        def.credential = text(s.get("credential")).map(str::to_owned);
        def.model = text(s.get("model")).map(str::to_owned);
        if !def.topics.is_empty() && def.credential.is_none() && !own.contains(&"refusal") {
            return Err(format!(
                "{at}.credential: the AI credential the topics are judged with"
            ));
        }
        def.stop = match s.get("stop") {
            None | Some(Json::Null) => false,
            Some(Json::Bool(b)) => *b,
            Some(_) => return Err(format!("{at}.stop: true or false")),
        };
        def.refusal = text(s.get("refusal")).map(str::to_owned);
        if def.mask.is_empty()
            && def.refuse_found.is_empty()
            && def.words.is_none()
            && def.patterns.is_empty()
            && def.links.is_none()
            && def.topics.is_empty()
            && def.json.is_none()
        {
            return Err(format!("{at}: nothing to do - mask, or refuse on something"));
        }
        Ok(def)
    }
}
