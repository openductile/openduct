// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An `ldap` step: entries of a directory - OpenLDAP, Active Directory, FreeIPA, 389 Directory Server - searched,
//! added, changed and deleted, over OpenDuct's own LDAP client ([`conn`]: TLS or StartTLS, a simple bind), with an
//! `ldap` credential.
//!
//! ```yaml
//! - name: person
//!   ldap:
//!     credential: directory
//!     action: search
//!     base: ou=people,dc=example,dc=com
//!     filter: (&(objectClass=person)(mail={{ value.email }}))
//!     attributes: [cn, mail, memberOf]
//! - name: moved
//!   ldap:
//!     credential: directory
//!     action: change
//!     dn: uid={{ value.uid }},ou=people,dc=example,dc=com
//!     replace: { department: "{{ value.department }}" }
//! ```
//!
//! A value worked out in the run is escaped where it goes - in a filter as RFC 4515 says, in a name as RFC 4514
//! says ([`filter`]) - so it is only ever a value. A test run sends nothing and shows the request; a preview
//! searches and writes nothing.

pub(crate) mod ber;
mod conn;
pub mod directory; // signing in to the studio with a directory
pub(crate) mod filter;
mod read;

use base64::Engine as _;
use openduct_expr::{Env, Value};
use serde_json::{Value as Json, json};

use crate::run::Effects;
use crate::template::Template;
use ber::Ber;
pub use filter::Pieces;
pub(crate) use read::parse;

/// The most entries a search gives unless it says, and at most.
pub(crate) const LIMIT: usize = 100;
pub(crate) const MAX_LIMIT: usize = 10_000;
/// The most values an attribute is given, the longest of them, and the most bytes one request sends.
const MAX_VALUES: usize = 1_000;
const MAX_VALUE: usize = 1024 * 1024;
const MAX_REQUEST: usize = 4 * 1024 * 1024;
/// How long the server may search, in seconds.
const SEARCH_TIME: i64 = 50;

/// What an `ldap` step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LdapAction {
    Search,
    Add,
    Change,
    Delete,
}

impl LdapAction {
    pub(crate) const ALL: &'static [&'static str] = &["search", "add", "change", "delete"];

    pub(crate) fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "search" => Self::Search,
            "add" => Self::Add,
            "change" => Self::Change,
            "delete" => Self::Delete,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Add => "add",
            Self::Change => "change",
            Self::Delete => "delete",
        }
    }
}

/// Where a search looks: the base entry alone, the entries just under it, or all under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Base,
    One,
    Sub,
}

/// An attribute's values as written: one formula (that may give a list), or a list.
#[derive(Debug, Clone)]
pub enum Given {
    One(Template),
    Many(Vec<Template>),
    /// Nothing: in `remove`, every value.
    All,
}

/// A change to an entry: add values, remove them (or all), or replace them.
#[derive(Debug, Clone)]
pub struct Change {
    pub op: i64,
    pub attribute: String,
    pub values: Given,
}

/// An `ldap` step, as read.
#[derive(Debug, Clone)]
pub struct LdapStep {
    pub credential: String,
    pub action: LdapAction,
    pub base: Option<Pieces>,
    pub scope: Scope,
    pub filter: Option<Pieces>,
    /// A search's attributes to give; empty: all of the entry's own.
    pub wanted: Vec<String>,
    pub limit: usize,
    pub dn: Option<Pieces>,
    /// An add's attributes.
    pub attributes: Vec<(String, Given)>,
    pub changes: Vec<Change>,
}

/// Whether `name` is an attribute's name as LDAP writes one: `mail`, `userPassword;binary`, or an OID `2.5.4.3`.
pub(crate) fn attribute_ok(name: &str) -> bool {
    let (base, options) = match name.split_once(';') {
        Some((b, o)) => (b, Some(o)),
        None => (name, None),
    };
    let word = |w: &str| w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let named = base.bytes().next().is_some_and(|b| b.is_ascii_alphabetic()) && word(base);
    let oid = !base.is_empty()
        && base
            .split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    name.len() <= 128
        && (named || oid)
        && options.is_none_or(|o| o.split(';').all(|o| !o.is_empty() && word(o)))
}

/// One value as LDAP keeps it: text; `TRUE` or `FALSE`; a number as its digits.
fn text_of(v: &Value, what: &str) -> Result<Option<String>, String> {
    let json: Json = serde_json::from_str(&v.to_json()).unwrap_or(Json::Null);
    Ok(match json {
        Json::Null => None,
        Json::Bool(b) => Some(if b { "TRUE" } else { "FALSE" }.to_owned()),
        Json::String(s) => Some(s),
        Json::Number(n) => Some(n.to_string()),
        Json::Array(_) | Json::Object(_) => {
            return Err(format!(
                "{what}: a text, a number or true/false - not a list or a record"
            ));
        }
    })
}

fn values(given: &Given, env: &Env<'_>, what: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    match given {
        Given::All => {}
        Given::One(t) => {
            let v = t.value(env).map_err(|e| format!("{what}: {e}"))?;
            match &v {
                Value::List(items) => {
                    for item in items.iter() {
                        out.extend(text_of(item, what)?);
                    }
                }
                other => out.extend(text_of(other, what)?),
            }
        }
        Given::Many(ts) => {
            for t in ts {
                out.extend(text_of(&t.value(env).map_err(|e| format!("{what}: {e}"))?, what)?);
            }
        }
    }
    if out.len() > MAX_VALUES || out.iter().any(|v| v.len() > MAX_VALUE) {
        return Err(format!("{what}: at most {MAX_VALUES} values, each at most 1 MiB"));
    }
    Ok(out)
}

fn attribute_ber(name: &str, vals: &[String]) -> Ber {
    Ber::sequence(vec![
        Ber::octets(name),
        Ber::Constructed(ber::SET, vals.iter().map(|v| Ber::octets(v.as_str())).collect()),
    ])
}

/// The request the step sends, and what a test run shows of it.
fn request(s: &LdapStep, env: &Env<'_>) -> Result<(Ber, Json), String> {
    let dn = |at: &str| -> Result<String, String> {
        let d =
            s.dn.as_ref()
                .ok_or("dn: the entry's name")?
                .render(env)
                .map_err(|e| format!("{at}: {e}"))?;
        if d.trim().is_empty() {
            return Err(format!(
                "{at}: the entry's name, as uid=ann,ou=people,dc=example,dc=com"
            ));
        }
        Ok(d)
    };
    let (op, shown) = match s.action {
        LdapAction::Search => {
            let base = s
                .base
                .as_ref()
                .map(|b| b.render(env))
                .transpose()?
                .unwrap_or_default();
            let text = s
                .filter
                .as_ref()
                .map(|f| f.render(env))
                .transpose()?
                .unwrap_or_else(|| "(objectClass=*)".to_owned());
            let filter = filter::parse(&text).map_err(|e| format!("filter: {e}"))?;
            let scope = match s.scope {
                Scope::Base => 0,
                Scope::One => 1,
                Scope::Sub => 2,
            };
            let op = Ber::Constructed(
                0x63,
                vec![
                    Ber::octets(base.as_str()),
                    Ber::enumerated(scope),
                    Ber::enumerated(0), // aliases never followed
                    Ber::integer(i64::try_from(s.limit).unwrap_or(0)),
                    Ber::integer(SEARCH_TIME),
                    Ber::boolean(false),
                    filter,
                    Ber::sequence(s.wanted.iter().map(|a| Ber::octets(a.as_str())).collect()),
                ],
            );
            (
                op,
                json!({ "base": base, "filter": text, "attributes": s.wanted, "limit": s.limit }),
            )
        }
        LdapAction::Add => {
            let dn = dn("dn")?;
            let mut attrs = Vec::new();
            let mut shown = serde_json::Map::new();
            for (name, given) in &s.attributes {
                let vals = values(given, env, &format!("attributes.{name}"))?;
                if vals.is_empty() {
                    continue;
                }
                attrs.push(attribute_ber(name, &vals));
                shown.insert(name.clone(), json!(vals));
            }
            if attrs.is_empty() {
                return Err("attributes: the new entry's attributes, its objectClass among them".to_owned());
            }
            (
                Ber::Constructed(0x68, vec![Ber::octets(dn.as_str()), Ber::sequence(attrs)]),
                json!({ "dn": dn, "attributes": shown }),
            )
        }
        LdapAction::Change => {
            let dn = dn("dn")?;
            let mut changes = Vec::new();
            let mut shown = Vec::new();
            for c in &s.changes {
                let vals = values(&c.values, env, &c.attribute)?;
                if vals.is_empty() && !matches!(c.values, Given::All) {
                    // A value that is missing in this run never removes what the entry has.
                    return Err(format!(
                        "{}: worked out to nothing - to remove its values, write remove: {{{}: []}}",
                        c.attribute, c.attribute
                    ));
                }
                let word = ["add", "remove", "replace"]
                    .get(usize::try_from(c.op).unwrap_or(0))
                    .copied()
                    .unwrap_or("replace");
                shown.push(json!({ word: c.attribute, "values": vals }));
                changes.push(Ber::sequence(vec![
                    Ber::enumerated(c.op),
                    attribute_ber(&c.attribute, &vals),
                ]));
            }
            (
                Ber::Constructed(0x66, vec![Ber::octets(dn.as_str()), Ber::sequence(changes)]),
                json!({ "dn": dn, "changes": shown }),
            )
        }
        LdapAction::Delete => {
            let dn = dn("dn")?;
            (Ber::Primitive(0x4a, dn.clone().into_bytes()), json!({ "dn": dn }))
        }
    };
    if op.encode().len() > MAX_REQUEST {
        return Err(format!("a request of at most {} MiB", MAX_REQUEST / 1024 / 1024));
    }
    Ok((op, shown))
}

/// A value as the step gives it: its text, or Base64 when it is not text (an `objectGUID`, a `jpegPhoto`).
fn shown_value(bytes: &[u8]) -> Json {
    match std::str::from_utf8(bytes) {
        Ok(t) => json!(t),
        Err(_) => json!(base64::engine::general_purpose::STANDARD.encode(bytes)),
    }
}

/// Runs an `ldap` step.
pub(crate) async fn run(effects: &dyn Effects, s: &LdapStep, env: &Env<'_>) -> Result<Value, String> {
    let credential = effects.credential(&s.credential)?;
    if !matches!(credential.kind.as_str(), "ldap" | "test") {
        return Err(format!(
            "{} is a {} credential: an ldap step takes an ldap one",
            s.credential, credential.kind
        ));
    }
    let (op, mut shown) = request(s, env)?;
    let writes = s.action != LdapAction::Search;
    let places = match (effects.storage().allows(writes), credential.kind.as_str()) {
        (Ok(p), "ldap") => p,
        (reach, _) => {
            if let Json::Object(o) = &mut shown {
                o.insert("test".to_owned(), json!(reach.err().unwrap_or("not sent")));
                o.insert("ldap".to_owned(), json!(s.action.name()));
            }
            return Ok(Value::from_json(&shown));
        }
    };
    let mut conn = conn::Conn::open(&credential, places).await?;
    let out = match s.action {
        LdapAction::Search => {
            let (entries, more, referrals) = conn.search(op, s.limit).await?;
            let entries: Vec<Json> = entries
                .iter()
                .map(|e| {
                    let attributes: serde_json::Map<String, Json> = e
                        .attributes
                        .iter()
                        .map(|(n, vs)| {
                            (
                                n.clone(),
                                Json::Array(vs.iter().map(|v| shown_value(v)).collect()),
                            )
                        })
                        .collect();
                    json!({ "dn": e.dn, "attributes": attributes })
                })
                .collect();
            if referrals.is_empty() {
                json!({ "count": entries.len(), "entries": entries, "more": more })
            } else {
                json!({ "count": entries.len(), "entries": entries, "more": more, "referrals": referrals })
            }
        }
        action => {
            let (answer, word) = match action {
                LdapAction::Add => (0x69, "added"),
                LdapAction::Change => (0x67, "changed"),
                _ => (0x6b, "deleted"),
            };
            let dn = shown.get("dn").and_then(Json::as_str).unwrap_or_default();
            let o = conn.change(op, answer).await?;
            if o.code != 0 {
                return Err(conn::refused(&format!("{} {dn}", action.name()), &o));
            }
            json!({ word: dn })
        }
    };
    conn.unbind().await;
    Ok(Value::from_json(&out))
}

#[cfg(test)]
mod tests;
