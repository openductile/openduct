// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The secrets a run was handed, never said by it: each is taken out of what the run says when something fails - a
//! step's error, the run's error and everything made of them: `trigger.error`, a kept run, CatchErr's record, the log
//! streams - by its value, whatever put it there: an address, or a service that says a request back.
//!
//! A run is told its secrets as it is given them: a credential's secret fields when it is read, a token when it is
//! fetched or renewed, and what a request was signed with when it is sent. They are found as they are, as an address,
//! a form and JSON write them, in Base64 (a user name and password signed together too), and cut short where a
//! service's words were cut. A secret of fewer than 4 characters is not looked for: it would be found in ordinary
//! words.
//!
//! An address OpenDuct says itself is said without its query ([`address`]), where a key often stands that is no
//! credential; one a service says keeps it, but for the values of fields named as a key is.
//!
//! What a step that ended well gave back is left as it is: a sign-in step's token is there to be used.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use base64::Engine;
use openduct_expr::Value;
use serde_json::Value as Json;

use crate::apps::{Credential, MASK, credential_kind};

/// The shortest secret looked for, in characters: as a test run's.
const LEAST: usize = 4;
/// The shortest one looked for in Base64: a shorter one's would be found by chance.
const LEAST_BASE64: usize = 6;
/// The start of a secret at the end of a text this long was cut there: a service's words are cut at 200 and more.
const CUT_AT: usize = 200;
/// The start of a secret this long, at the end of any text, is one cut short.
const CUT_LEAST: usize = 8;

/// One value that is not said, and what stands in its place.
#[derive(PartialEq)]
struct Unsaid {
    value: String,
    says: String,
}

/// The secrets handed out so far.
#[derive(Default)]
pub struct Handed(Mutex<Vec<Unsaid>>);

impl std::fmt::Debug for Handed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        write!(f, "Handed({} value(s))", held.len())
    }
}

impl Handed {
    /// The secrets of a credential handed out: its kind's secret fields, and what was kept in it under a secret's name.
    pub fn credential(&self, credential: &Credential) {
        let kind = credential_kind(&credential.kind);
        for (field, value) in &credential.fields {
            let declared = kind.is_some_and(|k| k.fields.iter().any(|f| f.trim_end_matches('?') == field));
            let secret = match kind {
                Some(k) if declared => k.secrets.contains(&field.as_str()),
                Some(_) => named_secret(field),
                None => true,
            };
            if secret {
                self.value(value, credential.kind == "custom");
            } else if let Some(password) = password_in(value) {
                self.one(password.to_owned(), MASK);
            }
        }
    }

    /// One secret.
    pub fn secret(&self, value: &str) {
        self.value(value, false);
    }

    /// A secret field's value, and the secrets inside it: JSON's (`every` value, or those named as a secret is), a key
    /// file's lines, and the path and password of an address.
    fn value(&self, value: &str, every: bool) {
        let value = value.trim();
        if let Some((says, path)) = address_parts(value) {
            // An address that is a secret (a chat's incoming webhook): its host is still said.
            self.one(value.to_owned(), &says);
            self.one(path, &format!("/{MASK}"));
            if let Some(password) = password_in(value) {
                self.one(password.to_owned(), MASK);
            }
            return;
        }
        if let Ok(Json::Object(fields)) = serde_json::from_str::<Json>(value) {
            for (name, inner) in &fields {
                match inner {
                    Json::String(text) if every || named_secret(name) => self.value(text, false),
                    Json::Number(_) if every => self.one(inner.to_string(), MASK),
                    _ => {}
                }
            }
        } else if value.contains('\n') {
            // A key file: a line of it is as much a secret as the whole.
            for line in value.lines().map(str::trim) {
                if line.len() >= 20 && !line.starts_with('-') {
                    self.one(line.to_owned(), MASK);
                }
            }
        }
        self.one(value.to_owned(), MASK);
    }

    fn one(&self, value: String, says: &str) {
        if value.chars().count() < LEAST || value.contains(MASK) {
            return;
        }
        let one = Unsaid {
            value,
            says: says.to_owned(),
        };
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if !held.contains(&one) {
            // The longest first: a secret inside another is part of it.
            let at = held.partition_point(|h| h.value.len() >= one.value.len());
            held.insert(at, one);
        }
    }

    /// `text` with each secret taken out.
    pub fn hidden(&self, text: &str) -> String {
        let held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        held.iter().fold(text.to_owned(), |text, one| one.out_of(text))
    }

    /// `text`, said when something failed: each secret taken out, and the values of an address's fields named as a key.
    pub fn said(&self, text: &str) -> String {
        let hidden = self.hidden(text);
        match KEY_IN_ADDRESS.as_ref() {
            Some(found) => found.replace_all(&hidden, format!("${{1}}{MASK}")).into_owned(),
            None => hidden,
        }
    }

    /// `value` with each text in it said ([`Handed::said`]).
    fn said_in(&self, value: Value) -> Value {
        match value {
            Value::Text(text) => Value::text(self.said(&text)),
            Value::List(list) => Value::list(list.iter().map(|v| self.said_in(v.clone())).collect()),
            Value::Record(record) => Value::record(
                record
                    .iter()
                    .map(|(k, v)| (k.clone(), self.said_in(v.clone())))
                    .collect(),
            ),
            other => other,
        }
    }
}

/// Whether a field of this name holds a secret, where nothing else says so.
fn named_secret(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "secret",
        "token",
        "password",
        "private_key",
        "api_key",
        "apikey",
        "api-key",
        "cookie",
        "session",
    ]
    .iter()
    .any(|w| name.contains(w))
        && !["url", "uri"].iter().any(|w| name.ends_with(w))
}

/// The scheme, what stands before the host, the host, and the rest of an address (none: not one).
fn split(address: &str) -> Option<(&str, Option<&str>, &str, &str)> {
    let (scheme, rest) = address.split_once("://")?;
    if scheme.is_empty()
        || !scheme
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    {
        return None;
    }
    let (authority, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let (user, host) = match authority.rsplit_once('@') {
        Some((user, host)) => (Some(user), host),
        None => (None, authority),
    };
    Some((scheme, user, host, path))
}

/// The password in an address, before its host.
fn password_in(address: &str) -> Option<&str> {
    let (_, user, _, _) = split(address)?;
    user?.split_once(':').map(|(_, password)| password)
}

/// A secret that is an address with a path: what is said in its place, and its path and query.
fn address_parts(value: &str) -> Option<(String, String)> {
    let (scheme, _, host, path) = split(value)?;
    let long = path.trim_matches('/').len() >= CUT_LEAST;
    (long && !host.is_empty() && !value.contains(char::is_whitespace))
        .then(|| (format!("{scheme}://{host}/{MASK}"), path.to_owned()))
}

/// An address as an error says it: its host and path, without its query and what stands before the host, where a key
/// often is.
pub(crate) fn address(url: &str) -> String {
    let url = url
        .get(..url.find(['?', '#']).unwrap_or(url.len()))
        .unwrap_or(url);
    match split(url) {
        Some((scheme, _, host, path)) => format!("{scheme}://{host}{path}"),
        None => url.to_owned(),
    }
}

/// A field of an address's query named as a key is, and its value.
static KEY_IN_ADDRESS: LazyLock<Option<regex::Regex>> = LazyLock::new(|| {
    regex::Regex::new(concat!(
        r"(?i)((?:[?&]|\\u0026)(?:password|passwd|pwd|pass|secret|client_secret|token|access_token|refresh_token",
        r"|id_token|auth|auth_token|api_key|apikey|api-key|key|appid|sig|signature|x-amz-signature)=)",
        r"[^&#\s'<>\x22\\]{4,}"
    ))
    .ok()
});

/// The ways each letter of a text may be written, one after another.
type Letters = Vec<Vec<String>>;

/// How far `letters` read in a text from a place.
enum Read {
    No,
    /// All of them, to here.
    Whole(usize),
    /// So many of them, and there the text ends.
    Cut(usize),
}

fn read(text: &str, at: usize, letters: &Letters) -> Read {
    let mut places = vec![at];
    for (n, ways) in letters.iter().enumerate() {
        let mut next = Vec::new();
        let mut ended = false;
        for place in &places {
            let rest = text.get(*place..).unwrap_or_default();
            for way in ways {
                if rest.starts_with(way.as_str()) {
                    let to = place + way.len();
                    if !next.contains(&to) {
                        next.push(to);
                    }
                } else if way.starts_with(rest) {
                    ended = true;
                }
            }
        }
        if next.is_empty() {
            return if ended { Read::Cut(n) } else { Read::No };
        }
        places = next;
    }
    Read::Whole(places.into_iter().max().unwrap_or(at))
}

/// How an address, a form and JSON write `value`, letter by letter: a service may write some of them one way and some
/// another.
fn letters(value: &str) -> Letters {
    value
        .chars()
        .map(|c| {
            let mut ways = vec![c.to_string()];
            if c.is_ascii_alphanumeric() {
                return ways;
            }
            let mut bytes = [0; 4];
            let hex: String = c
                .encode_utf8(&mut bytes)
                .bytes()
                .map(|b| format!("%{b:02X}"))
                .collect();
            ways.push(hex.to_ascii_lowercase());
            ways.push(hex);
            let mut units = [0; 2];
            for lower in [true, false] {
                ways.push(
                    c.encode_utf16(&mut units)
                        .iter()
                        .map(|u| {
                            if lower {
                                format!("\\u{u:04x}")
                            } else {
                                format!("\\u{u:04X}")
                            }
                        })
                        .collect(),
                );
            }
            match c {
                ' ' => ways.push("+".to_owned()),
                '+' => ways.push(" ".to_owned()),
                '\n' => ways.extend(["\\n", "\r\n", "\\r\\n"].map(str::to_owned)),
                '\r' => ways.push("\\r".to_owned()),
                '\t' => ways.push("\\t".to_owned()),
                '&' => ways.push("&amp;".to_owned()),
                '"' | '\\' | '/' => ways.push(format!("\\{c}")),
                _ => {}
            }
            ways
        })
        .collect()
}

/// `value` in Base64 where `before` bytes stand before it in a group of three: the letters that are its own, and
/// whether one more on each side holds a part of it.
fn base64_letters(value: &str, before: usize) -> (Letters, bool, bool) {
    let mut bytes = vec![0; before];
    bytes.extend_from_slice(value.as_bytes());
    let bits = bytes.len() * 8;
    let text = base64::engine::general_purpose::STANDARD_NO_PAD.encode(&bytes);
    let own = text.get((before * 8).div_ceil(6)..bits / 6).unwrap_or_default();
    let ways = own
        .chars()
        .map(|c| {
            let ways: &[&str] = match c {
                '+' => &["+", "-", "%2B", "%2b"],
                '/' => &["/", "_", "\\/", "%2F", "%2f"],
                _ => return vec![c.to_string()],
            };
            ways.iter().map(|w| (*w).to_owned()).collect()
        })
        .collect();
    (ways, before != 0, !bits.is_multiple_of(6))
}

impl Unsaid {
    /// `text` without this value.
    fn out_of(&self, text: String) -> String {
        let mut text = replaced(text, &letters(&self.value), &self.says, false, false);
        if self.value.len() >= LEAST_BASE64 {
            for before in 0..3 {
                let (letters, one_before, one_after) = base64_letters(&self.value, before);
                text = replaced(text, &letters, MASK, one_before, one_after);
            }
        }
        text
    }
}

/// `text` with `says` wherever `letters` are read - whole, or cut short by the text's end - and with the letter of
/// Base64 before and after them, when a part of them is in it.
fn replaced(text: String, letters: &Letters, says: &str, one_before: bool, one_after: bool) -> String {
    let Some(first) = letters.first() else {
        return text;
    };
    let of_base64 = |c: char| c.is_ascii_alphanumeric() || "+/-_".contains(c);
    // What a cut text is closed with is not a part of it.
    let end = text.trim_end_matches(['.', '…', '"', '\'', ')', ' ']).len();
    let least = if text.len() >= CUT_AT { LEAST } else { CUT_LEAST };
    let mut out = String::new();
    let mut kept = 0;
    let mut at = 0;
    while let Some(rest) = text.get(at..).filter(|r| !r.is_empty()) {
        let step = rest.chars().next().map_or(1, char::len_utf8);
        let to = if first.iter().any(|way| rest.starts_with(way.as_str())) {
            match read(&text, at, letters) {
                Read::Whole(to) => Some(to),
                Read::Cut(n) if n >= least => Some(text.len()),
                _ => match text.get(..end).map(|cut| read(cut, at.min(end), letters)) {
                    Some(Read::Cut(n)) if n >= least => Some(end),
                    _ => None,
                },
            }
        } else {
            None
        };
        let Some(to) = to else {
            at += step;
            continue;
        };
        let before = text.get(kept..at).unwrap_or_default();
        out.push_str(if one_before {
            before.strip_suffix(of_base64).unwrap_or(before)
        } else {
            before
        });
        out.push_str(says);
        at = to;
        if one_after
            && let Some(c) = text
                .get(at..)
                .and_then(|r| r.chars().next())
                .filter(|c| of_base64(*c))
        {
            at += c.len_utf8();
        }
        kept = at;
    }
    if kept == 0 {
        return text;
    }
    out.push_str(text.get(kept..).unwrap_or_default());
    out
}

tokio::task_local! {
    static HANDED: Arc<Handed>;
}

/// Runs `work` - a run, a trigger's poll - with the secrets it is handed known. A run another run started knows them
/// together with it.
pub(crate) async fn within<F: Future>(work: F) -> F::Output {
    if HANDED.try_with(|_| ()).is_ok() {
        return work.await;
    }
    HANDED.scope(Arc::default(), work).await
}

/// A credential was handed to what is going on on this task.
pub(crate) fn handed(credential: &Credential) {
    let _ = HANDED.try_with(|h| h.credential(credential));
}

/// A token was fetched or renewed on the way.
pub(crate) fn token(value: &str) {
    let _ = HANDED.try_with(|h| h.secret(value));
}

/// Fields are kept in a credential: those named as a secret is are secrets from now on.
pub(crate) fn kept(fields: &BTreeMap<String, String>) {
    let _ = HANDED.try_with(|h| {
        for (_, value) in fields.iter().filter(|(name, _)| named_secret(name)) {
            h.secret(value);
        }
    });
}

/// A request is sent with these headers: what signs it is not said, whoever wrote it there.
pub(crate) fn sent(headers: &[(String, String)]) {
    let _ = HANDED.try_with(|h| {
        for (name, value) in headers {
            let name = name.to_ascii_lowercase();
            let signs =
                name.ends_with("authorization") || (named_secret(&name) && !name.contains("idempotency"));
            if !signs || value.len() < CUT_LEAST {
                continue;
            }
            // "Bearer", "Basic": the way it signs is said.
            match value.split_once(' ') {
                Some((_, rest)) if name.ends_with("authorization") => h.secret(rest),
                _ => h.secret(value),
            }
        }
    });
}

/// An error, as it may leave its step: without a secret handed to what is going on on this task.
pub(crate) fn said(error: String) -> String {
    HANDED.try_with(|h| h.said(&error)).unwrap_or(error)
}

/// A failed step's result, as it may leave it.
pub(crate) fn said_in(result: Value) -> Value {
    match HANDED.try_with(Arc::clone) {
        Ok(handed) => handed.said_in(result),
        Err(_) => result,
    }
}

#[cfg(test)]
#[path = "unsaid_tests.rs"]
mod tests;
