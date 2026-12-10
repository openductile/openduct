// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The state an app sign-in carries to the vendor and back:
//!
//! `o1.<installation>.<expires>.<sealed>.<signature>`
//!
//! - **installation**: which OpenDuct started it, in the clear - so a return address shared by several installations
//!   could send each person back to their own - and signed, so it cannot be changed on the way;
//! - **expires**: when it stops being taken (ten minutes after it was made);
//! - **sealed**: who started it, for which workspace and credential, the PKCE verifier and the return address, sealed
//!   with the installation's credentials key (AES-256-GCM), so neither the vendor nor anyone between reads them;
//! - **signature**: HMAC-SHA256 of everything before it, with a key of the installation's own, derived from the key
//!   sessions are signed with (every node of a cluster holds the same).
//!
//! A state is taken once: a node remembers the states it took until they expire, and refuses one it took before.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD as B64};
use ring::hmac;

use crate::credentials::Vault;

/// How long a sign-in at the vendor may take, in seconds.
pub(crate) const LASTS: u64 = 600;
/// What a state starts with: its format.
const FORMAT: &str = "o1";
/// The most states a node remembers having taken; past it, a sign-in waits for older ones to expire.
const REMEMBERED: usize = 100_000;

/// Why a state is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refused {
    /// Not a state any OpenDuct made.
    NotOne,
    /// Made by another installation.
    OtherInstallation,
    /// Changed on the way.
    Changed,
    /// Older than [`LASTS`].
    Expired,
    /// Taken before.
    Used,
    /// Started by another person.
    SomeoneElse,
    /// Too many sign-ins at once.
    Busy,
}

impl Refused {
    /// What the person is told.
    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::NotOne => "that sign-in was not started here: connect again",
            Self::OtherInstallation => {
                "that sign-in was started at another OpenDuct installation: connect again from this one"
            }
            Self::Changed => "that sign-in came back changed on the way, so it was refused: connect again",
            Self::Expired => "that sign-in took too long: connect again",
            Self::Used => "that sign-in was already used: connect again",
            Self::SomeoneElse => "that sign-in was started by someone else",
            Self::Busy => "too many sign-ins at once: connect again in a few minutes",
        }
    }
}

/// Makes and takes the states of this installation's app sign-ins.
pub(crate) struct States {
    installation: String,
    key: hmac::Key,
    /// The signatures of states taken, with when each expires.
    taken: Mutex<HashMap<String, u64>>,
}

impl std::fmt::Debug for States {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("States")
            .field("installation", &self.installation)
            .finish_non_exhaustive()
    }
}

/// Whether `name` may name an installation: what a host name's first label may be, in small letters.
pub(crate) fn valid_installation(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && !name.starts_with('-')
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

impl States {
    /// `installation`'s states, signed with `key`.
    pub(crate) fn new(installation: String, key: hmac::Key) -> Self {
        Self {
            installation,
            key,
            taken: Mutex::new(HashMap::new()),
        }
    }

    fn bound(&self) -> String {
        format!("oauth-state/{}", self.installation)
    }

    /// A state holding `held`, made at `now` (seconds).
    pub(crate) fn make(
        &self,
        vault: &Vault,
        held: &BTreeMap<String, String>,
        now: u64,
    ) -> Result<String, String> {
        let sealed = vault.seal(&self.bound(), held)?;
        let sealed = sealed
            .strip_prefix("v1:")
            .and_then(|s| STANDARD.decode(s).ok())
            .ok_or("cannot seal the sign-in's state")?;
        let signed = format!(
            "{FORMAT}.{}.{}.{}",
            self.installation,
            now.saturating_add(LASTS),
            B64.encode(sealed)
        );
        let signature = hmac::sign(&self.key, signed.as_bytes());
        Ok(format!("{signed}.{}", B64.encode(signature.as_ref())))
    }

    /// What `state` holds, if it is this installation's, unchanged, not expired at `now`, not taken before, and
    /// started by `user`; it is then taken, and never again. One started by someone else is not taken: the person
    /// who started it may still come back with it.
    pub(crate) fn take(
        &self,
        vault: &Vault,
        state: &str,
        user: &str,
        now: u64,
    ) -> Result<BTreeMap<String, String>, Refused> {
        let parts: Vec<&str> = state.split('.').collect();
        let [FORMAT, installation, expires, sealed, signature] = parts.as_slice() else {
            return Err(Refused::NotOne);
        };
        if *installation != self.installation {
            return Err(if valid_installation(installation) {
                Refused::OtherInstallation
            } else {
                Refused::NotOne
            });
        }
        let signed = state
            .rsplit_once('.')
            .map(|(signed, _)| signed)
            .ok_or(Refused::NotOne)?;
        let signature = B64.decode(signature).map_err(|_| Refused::Changed)?;
        hmac::verify(&self.key, signed.as_bytes(), &signature).map_err(|_| Refused::Changed)?;
        let expires: u64 = expires.parse().map_err(|_| Refused::Changed)?;
        if now > expires {
            return Err(Refused::Expired);
        }
        let sealed = B64.decode(sealed).map_err(|_| Refused::Changed)?;
        let held = vault
            .open(&self.bound(), &format!("v1:{}", STANDARD.encode(sealed)))
            .ok_or(Refused::Changed)?;
        if held.get("user").map(String::as_str) != Some(user) {
            return Err(Refused::SomeoneElse);
        }
        let mut taken = self.taken.lock().map_err(|_| Refused::Busy)?;
        if taken.contains_key(signed) {
            return Err(Refused::Used);
        }
        if taken.len() >= REMEMBERED {
            taken.retain(|_, until| *until >= now);
            if taken.len() >= REMEMBERED {
                return Err(Refused::Busy);
            }
        }
        taken.insert(signed.to_owned(), expires);
        Ok(held)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn states(installation: &str, key: u8) -> States {
        States::new(
            installation.to_owned(),
            hmac::Key::new(hmac::HMAC_SHA256, &[key; 32]),
        )
    }

    fn vault(key: u8) -> Vault {
        Vault::from_key(&[key; 32]).unwrap()
    }

    fn held(user: &str) -> BTreeMap<String, String> {
        BTreeMap::from([
            ("user".to_owned(), user.to_owned()),
            ("workspace".to_owned(), "ws-1".to_owned()),
            ("verifier".to_owned(), "the-pkce-verifier".to_owned()),
        ])
    }

    /// `state` with its `part`th part (dot-separated) given to `change`.
    fn with_part(state: &str, part: usize, change: impl Fn(&str) -> String) -> String {
        let mut parts: Vec<String> = state.split('.').map(str::to_owned).collect();
        parts[part] = change(&parts[part]);
        parts.join(".")
    }

    /// A base64 text with one character changed, still base64.
    fn flipped(text: &str) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        let i = chars.len() / 2;
        chars[i] = if chars[i] == 'A' { 'B' } else { 'A' };
        chars.into_iter().collect()
    }

    #[test]
    fn a_state_names_its_installation_and_keeps_what_it_holds_from_view() {
        let (s, v) = (states("acme-01", 1), vault(9));
        let state = s.make(&v, &held("u-1"), NOW).unwrap();
        let parts: Vec<&str> = state.split('.').collect();
        assert_eq!(parts.len(), 5, "{state}");
        assert_eq!((parts[0], parts[1]), ("o1", "acme-01"));
        assert_eq!(parts[2], (NOW + LASTS).to_string());
        // Nothing it holds is readable on the way, and it needs no escaping in an address.
        assert!(
            !state.contains("the-pkce-verifier") && !state.contains("ws-1"),
            "{state}"
        );
        assert!(
            state
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)),
            "{state}"
        );
        assert_eq!(s.take(&v, &state, "u-1", NOW + 5).unwrap(), held("u-1"));
    }

    #[test]
    fn a_state_is_taken_once() {
        let (s, v) = (states("acme-01", 1), vault(9));
        let state = s.make(&v, &held("u-1"), NOW).unwrap();
        assert!(s.take(&v, &state, "u-1", NOW).is_ok());
        assert_eq!(s.take(&v, &state, "u-1", NOW + 1), Err(Refused::Used));
        // Another one, made after, is its own.
        let next = s.make(&v, &held("u-1"), NOW + 2).unwrap();
        assert!(s.take(&v, &next, "u-1", NOW + 3).is_ok());
    }

    #[test]
    fn a_state_past_ten_minutes_is_refused() {
        let (s, v) = (states("acme-01", 1), vault(9));
        let state = s.make(&v, &held("u-1"), NOW).unwrap();
        assert_eq!(s.take(&v, &state, "u-1", NOW + LASTS + 1), Err(Refused::Expired));
        // Refused for being late, it was not taken: in time, it still is (a clock that went back).
        assert!(s.take(&v, &state, "u-1", NOW + LASTS).is_ok());
    }

    #[test]
    fn a_state_changed_anywhere_is_refused() {
        let (s, v) = (states("acme-01", 1), vault(9));
        let state = s.make(&v, &held("u-1"), NOW).unwrap();
        let later = with_part(&state, 2, |_| (NOW + 100 * LASTS).to_string());
        assert_eq!(s.take(&v, &later, "u-1", NOW), Err(Refused::Changed));
        let body = with_part(&state, 3, flipped);
        assert_eq!(s.take(&v, &body, "u-1", NOW), Err(Refused::Changed));
        let signature = with_part(&state, 4, flipped);
        assert_eq!(s.take(&v, &signature, "u-1", NOW), Err(Refused::Changed));
        let not_base64 = with_part(&state, 4, |_| "!!".to_owned());
        assert_eq!(s.take(&v, &not_base64, "u-1", NOW), Err(Refused::Changed));
        let format = with_part(&state, 0, |_| "o2".to_owned());
        assert_eq!(s.take(&v, &format, "u-1", NOW), Err(Refused::NotOne));
        for nothing in ["", "v1:abc", "o1.acme-01", "o1.acme-01.1.2.3.4"] {
            assert_eq!(s.take(&v, nothing, "u-1", NOW), Err(Refused::NotOne), "{nothing}");
        }
        // The one made is still good: none of these took it.
        assert!(s.take(&v, &state, "u-1", NOW).is_ok());
    }

    #[test]
    fn a_state_started_by_someone_else_is_refused_and_left_for_them() {
        let (s, v) = (states("acme-01", 1), vault(9));
        let state = s.make(&v, &held("u-1"), NOW).unwrap();
        assert_eq!(s.take(&v, &state, "u-2", NOW), Err(Refused::SomeoneElse));
        assert!(s.take(&v, &state, "u-1", NOW).is_ok());
    }

    #[test]
    fn two_installations_are_told_apart_by_the_state() {
        let (a, b) = (states("acme-01", 1), states("bravo-02", 2));
        let (va, vb) = (vault(9), vault(8));
        let from_a = a.make(&va, &held("u-1"), NOW).unwrap();
        // At B, A's state is A's.
        assert_eq!(b.take(&vb, &from_a, "u-1", NOW), Err(Refused::OtherInstallation));
        // Renamed for B on the way, B's signature does not match.
        let renamed = with_part(&from_a, 1, |_| "bravo-02".to_owned());
        assert_eq!(b.take(&vb, &renamed, "u-1", NOW), Err(Refused::Changed));
        // Under one name with another key (two installations given the same name): still refused.
        let twin = states("acme-01", 3);
        assert_eq!(twin.take(&va, &from_a, "u-1", NOW), Err(Refused::Changed));
        // At A, it is taken.
        assert!(a.take(&va, &from_a, "u-1", NOW).is_ok());
        // A name that could be no installation's is no state at all.
        let odd = with_part(&from_a, 1, |_| "Not_A_Name".to_owned());
        assert_eq!(a.take(&va, &odd, "u-1", NOW), Err(Refused::NotOne));
    }

    #[test]
    fn installation_names_are_a_host_name_label() {
        for ok in ["a", "acme-01", "0f3a9c2b11d4e5f6", &"x".repeat(63)] {
            assert!(valid_installation(ok), "{ok}");
        }
        for bad in ["", "-a", "a-", "Acme", "a.b", "a_b", "a b", &"x".repeat(64)] {
            assert!(!valid_installation(bad), "{bad}");
        }
    }

    #[test]
    fn every_refusal_is_said_in_plain_words() {
        for r in [
            Refused::NotOne,
            Refused::OtherInstallation,
            Refused::Changed,
            Refused::Expired,
            Refused::Used,
            Refused::SomeoneElse,
            Refused::Busy,
        ] {
            let words = r.words();
            assert!(
                words.starts_with("that sign-in") || words.starts_with("too many"),
                "{words}"
            );
        }
    }
}
