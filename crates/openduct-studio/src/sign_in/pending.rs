// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A sign-in under way, held by the browser that started it - so the provider's answer is taken only from that
//! browser, and any node of a cluster can finish it:
//!
//! - **`openduct_sso`**: made when the person leaves for the provider - which provider, OpenID Connect's `state`,
//!   `nonce` and PKCE verifier, or SAML's request id - sealed with the installation's credentials key (AES-256-GCM),
//!   `HttpOnly`, `SameSite=Lax` (the browser sends it back when the provider sends the person back), for `/sso/`
//!   alone, ten minutes. It is taken once: its answer clears it, and a node remembers what it took.
//! - **`openduct_sso_done`**: SAML's answer comes as a form another site posts, which no `SameSite` cookie comes with.
//!   What it said, once checked, is sealed into this cookie for a minute, and the person is sent on to the same
//!   address, where both cookies come back: only then is the answer matched to the request this browser made.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::rand::{SecureRandom, SystemRandom};

use crate::credentials::Vault;

/// The cookie of a sign-in under way.
pub(crate) const PENDING: &str = "openduct_sso";
/// The cookie of a SAML answer, checked, on its way to being matched.
pub(crate) const DONE: &str = "openduct_sso_done";
/// How long a sign-in at the provider may take, in seconds.
pub(crate) const LASTS: u64 = 600;
/// How long a checked SAML answer waits for its browser, in seconds.
pub(crate) const DONE_LASTS: u64 = 60;
/// The most things a node remembers having taken.
const REMEMBERED: usize = 100_000;

/// What the browser holds while it is at the provider.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Pending {
    pub provider: String,
    /// OpenID Connect: the state, the nonce and the PKCE verifier.
    pub state: String,
    pub nonce: String,
    pub verifier: String,
    /// SAML: the id of the request sent.
    pub request: String,
    /// When it was made, in seconds.
    pub made: u64,
}

/// `n` random bytes, in URL-safe Base64.
pub(crate) fn random(n: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; n];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "the system gave no random bytes".to_owned())?;
    Ok(B64.encode(bytes))
}

impl Pending {
    fn fields(&self) -> BTreeMap<String, String> {
        [
            ("provider", &self.provider),
            ("state", &self.state),
            ("nonce", &self.nonce),
            ("verifier", &self.verifier),
            ("request", &self.request),
            ("made", &self.made.to_string()),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.clone()))
        .collect()
    }

    /// The cookie's value: sealed, bound to its purpose.
    pub(crate) fn seal(&self, vault: &Vault) -> Result<String, String> {
        vault.seal("sign-in pending", &self.fields())
    }

    /// What `value` holds, if it is this installation's, unchanged, and younger than [`LASTS`] at `now`.
    pub(crate) fn open(vault: &Vault, value: &str, now: u64) -> Option<Self> {
        let f = vault.open("sign-in pending", value)?;
        let get = |k: &str| f.get(k).cloned().unwrap_or_default();
        let made: u64 = get("made").parse().ok()?;
        if now > made.saturating_add(LASTS) || made > now.saturating_add(60) {
            return None;
        }
        Some(Self {
            provider: get("provider"),
            state: get("state"),
            nonce: get("nonce"),
            verifier: get("verifier"),
            request: get("request"),
            made,
        })
    }
}

/// A checked SAML answer, sealed for [`DONE_LASTS`] seconds.
pub(crate) fn seal_done(vault: &Vault, held: &BTreeMap<String, String>, now: u64) -> Result<String, String> {
    let mut held = held.clone();
    held.insert("made".to_owned(), now.to_string());
    vault.seal("sign-in done", &held)
}

/// What a sealed SAML answer holds, while it is young enough.
pub(crate) fn open_done(vault: &Vault, value: &str, now: u64) -> Option<BTreeMap<String, String>> {
    let held = vault.open("sign-in done", value)?;
    let made: u64 = held.get("made")?.parse().ok()?;
    (now <= made.saturating_add(DONE_LASTS) && made <= now.saturating_add(60)).then_some(held)
}

/// The value of cookie `name` in a request's `Cookie` headers.
pub(crate) fn cookie<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .filter(|(k, _)| k == "cookie")
        .flat_map(|(_, v)| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v)
}

/// A `Set-Cookie` value for `name` under `/sso/`: `value` for `max_age` seconds (0: cleared).
pub(crate) fn set_cookie(name: &str, value: &str, max_age: u64, secure: bool) -> String {
    let secure = if secure { "; Secure" } else { "" };
    format!("{name}={value}; HttpOnly; SameSite=Lax; Path=/sso/; Max-Age={max_age}{secure}")
}

/// What a node has taken - states, SAML requests and assertions - each until it would have expired anyway.
#[derive(Debug, Default)]
pub(crate) struct Taken {
    seen: Mutex<HashMap<String, u64>>,
}

impl Taken {
    /// Takes `what` until `until` (seconds): `false` when it was taken before, or the node remembers too many.
    pub(crate) fn take(&self, what: &str, until: u64, now: u64) -> bool {
        let Ok(mut seen) = self.seen.lock() else {
            return false;
        };
        if seen.get(what).is_some_and(|until| *until >= now) {
            return false;
        }
        if seen.len() >= REMEMBERED {
            seen.retain(|_, until| *until >= now);
            if seen.len() >= REMEMBERED {
                return false;
            }
        }
        seen.insert(what.to_owned(), until.max(now));
        true
    }
}

/// Whether `a` and `b` are the same, in a time that does not depend on where they differ.
pub(crate) fn same(a: &str, b: &str) -> bool {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"openduct sign-in comparison");
    let tag = ring::hmac::sign(&key, a.as_bytes());
    !a.is_empty() && ring::hmac::verify(&key, b.as_bytes(), tag.as_ref()).is_ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn a_pending_sign_in_is_sealed_and_lasts_ten_minutes() {
        let vault = Vault::from_key(&[3; 32]).unwrap();
        let pending = Pending {
            provider: "okta".to_owned(),
            state: random(32).unwrap(),
            nonce: random(32).unwrap(),
            verifier: random(32).unwrap(),
            request: String::new(),
            made: NOW,
        };
        let value = pending.seal(&vault).unwrap();
        assert!(!value.contains(&pending.state) && !value.contains(&pending.verifier));
        assert!(
            !value.contains([';', ',', ' ', '"', '\\']),
            "a cookie's value: {value}"
        );
        assert_eq!(Pending::open(&vault, &value, NOW + 10), Some(pending.clone()));
        assert_eq!(Pending::open(&vault, &value, NOW + LASTS + 1), None, "too late");
        let other = Vault::from_key(&[4; 32]).unwrap();
        assert_eq!(Pending::open(&other, &value, NOW), None, "another installation's");
        let changed = format!("{}A", value);
        assert_eq!(Pending::open(&vault, &changed, NOW), None, "changed");
        // A sealed answer is not a pending sign-in, nor the other way round.
        let done = seal_done(&vault, &BTreeMap::new(), NOW).unwrap();
        assert_eq!(Pending::open(&vault, &done, NOW), None);
        assert!(open_done(&vault, &value, NOW).is_none());
        assert!(open_done(&vault, &done, NOW + 30).is_some());
        assert!(open_done(&vault, &done, NOW + DONE_LASTS + 1).is_none());
    }

    #[test]
    fn what_is_taken_is_taken_once() {
        let taken = Taken::default();
        assert!(taken.take("_a1", NOW + 300, NOW));
        assert!(!taken.take("_a1", NOW + 300, NOW + 10), "again");
        assert!(taken.take("_a2", NOW + 300, NOW));
        assert!(
            taken.take("_a1", NOW + 900, NOW + 301),
            "after it would have expired"
        );
    }

    #[test]
    fn cookies_are_read_and_written_for_sign_ins_alone() {
        let headers = vec![(
            "cookie".to_owned(),
            "openduct_session=x; openduct_sso=v1:abc==; other=1".to_owned(),
        )];
        assert_eq!(cookie(&headers, PENDING), Some("v1:abc=="));
        assert_eq!(cookie(&headers, DONE), None);
        assert_eq!(
            set_cookie(PENDING, "v", 600, true),
            "openduct_sso=v; HttpOnly; SameSite=Lax; Path=/sso/; Max-Age=600; Secure"
        );
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("", ""));
    }
}
