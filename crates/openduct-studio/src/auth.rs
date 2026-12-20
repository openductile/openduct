// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signing in: passwords kept as PBKDF2-HMAC-SHA256 hashes (600,000 rounds, a salt each), sessions as signed cookies
//! (so any node of a cluster can check one), and a token for every change, so that another site a person has open
//! cannot act for them.

use std::collections::HashMap;
use std::net::IpAddr;
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use ring::rand::{SecureRandom, SystemRandom};
use ring::{hmac, pbkdf2};

/// PBKDF2 rounds, as OWASP advises for HMAC-SHA256.
const ROUNDS: u32 = 600_000;
/// How long a session lasts.
pub(crate) const SESSION: Duration = Duration::from_secs(7 * 24 * 3600);
/// The shortest password taken.
pub(crate) const MIN_PASSWORD: usize = 10;
/// The longest password taken (hashing has a cost: no one may send megabytes of it).
pub(crate) const MAX_PASSWORD: usize = 256;
/// Failed sign-ins from one address in a minute before it waits.
const FAILURES: u32 = 10;

/// What a session cookie says: whose, at which generation, bound to which proxy identity, and how it was signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Session {
    pub email: String,
    pub generation: u64,
    pub bound: Option<String>,
    /// `password`, `code` or `sso` (two_factor.rs).
    pub how: String,
}

/// The key sessions are signed with.
#[derive(Debug)]
pub(crate) struct Keys {
    session: hmac::Key,
}

impl Keys {
    /// The key kept in `dir` (made the first time), or one for this run alone.
    pub(crate) fn load(dir: Option<&Path>) -> Result<Self, String> {
        Ok(Self::from_key(&key(dir, "session.key")?))
    }

    /// Sessions signed with `bytes`: a cluster's shared key.
    pub(crate) fn from_key(bytes: &[u8]) -> Self {
        Self {
            session: hmac::Key::new(hmac::HMAC_SHA256, bytes),
        }
    }

    /// A session cookie's value for `email`, at the account's session generation `generation`, signed in with a
    /// password.
    #[cfg(test)]
    pub(crate) fn session(&self, email: &str, generation: u64) -> String {
        self.session_for(email, generation, SESSION, "password")
    }

    /// As [`Keys::session`], lasting `lasts` (a session made through an identity provider lasts as it says), signed
    /// in `how` (`password`, `code`, `sso`: two_factor.rs).
    pub(crate) fn session_for(&self, email: &str, generation: u64, lasts: Duration, how: &str) -> String {
        self.session_bound(email, generation, lasts, "", how)
    }

    /// As [`Keys::session_for`], made for the identity a proxy passed on, as `bound` (letters, digits, `-` and `_`)
    /// says it: good only on requests that carry that identity (sign_in/proxy). Empty: bound to none.
    pub(crate) fn session_bound(
        &self,
        email: &str,
        generation: u64,
        lasts: Duration,
        bound: &str,
        how: &str,
    ) -> String {
        self.signed_session(format!(
            "{}|{}|{generation}|{bound}|{how}",
            B64.encode(email),
            now().saturating_add(lasts.as_secs())
        ))
    }

    fn signed_session(&self, payload: String) -> String {
        let tag = hmac::sign(&self.session, payload.as_bytes());
        format!("{payload}|{}", B64.encode(tag.as_ref()))
    }

    /// The account and generation a cookie's value was made for, if it is ours and has not expired.
    pub(crate) fn check(&self, value: &str) -> Option<(String, u64)> {
        self.check_bound(value)
            .map(|(email, generation, _)| (email, generation))
    }

    /// As [`Keys::check`], and the identity the session is bound to, if it was made for a proxy's.
    pub(crate) fn check_bound(&self, value: &str) -> Option<(String, u64, Option<String>)> {
        self.read(value).map(|s| (s.email, s.generation, s.bound))
    }

    /// Everything a cookie's value says, if it is ours and has not expired. A cookie made before sessions said how
    /// they were signed in (`email|expires|generation`, a proxy's with `|bound`) was signed in with a password: it
    /// opens no workspace that asks for two-factor sign-in.
    pub(crate) fn read(&self, value: &str) -> Option<Session> {
        let (payload, tag) = value.rsplit_once('|')?;
        let tag = B64.decode(tag).ok()?;
        hmac::verify(&self.session, payload.as_bytes(), &tag).ok()?;
        let mut parts = payload.split('|');
        let email = String::from_utf8(B64.decode(parts.next()?).ok()?).ok()?;
        let expires: u64 = parts.next()?.parse().ok()?;
        let generation: u64 = parts.next()?.parse().ok()?;
        let rest: Vec<&str> = parts.collect();
        let (bound, how) = match rest.as_slice() {
            [] => (None, "password"),
            [bound] => (Some(*bound), "password"),
            [bound, how] => (Some(*bound).filter(|b| !b.is_empty()), *how),
            _ => return None,
        };
        (expires > now()).then(|| Session {
            email,
            generation,
            bound: bound.map(str::to_owned),
            how: how.to_owned(),
        })
    }

    /// The token a session's changes carry (`x-openduct-csrf`).
    pub(crate) fn csrf(&self, session: &str) -> String {
        let tag = hmac::sign(&self.session, format!("csrf|{session}").as_bytes());
        B64.encode(tag.as_ref())
    }

    /// Whether `token` is the session's.
    pub(crate) fn csrf_ok(&self, session: &str, token: &str) -> bool {
        B64.decode(token)
            .is_ok_and(|t| hmac::verify(&self.session, format!("csrf|{session}").as_bytes(), &t).is_ok())
    }

    /// A signature of `text`: a form's page token, which any node can check.
    pub(crate) fn sign(&self, text: &str) -> String {
        B64.encode(hmac::sign(&self.session, format!("sign|{text}").as_bytes()).as_ref())
    }

    /// Whether `signature` is [`Keys::sign`]'s of `text`.
    pub(crate) fn signed(&self, text: &str, signature: &str) -> bool {
        B64.decode(signature)
            .is_ok_and(|t| hmac::verify(&self.session, format!("sign|{text}").as_bytes(), &t).is_ok())
    }

    /// A key of its own for `purpose`, derived from this one: what signs one thing never signs another. Every node
    /// of a cluster derives the same.
    pub(crate) fn derived(&self, purpose: &str) -> hmac::Key {
        let bytes = hmac::sign(&self.session, format!("derived key|{purpose}").as_bytes());
        hmac::Key::new(hmac::HMAC_SHA256, bytes.as_ref())
    }

    /// A name for this installation when it is given none: sixteen hex digits derived from its key, the same after a
    /// restart and on every node of a cluster, and saying nothing of the key.
    pub(crate) fn installation(&self) -> String {
        hmac::sign(&self.session, b"installation name")
            .as_ref()
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect()
    }
}

/// The 32-byte key kept as `name` in `dir` (made the first time, readable by this user only), or one for this run
/// alone when there is no directory.
pub(crate) fn key(dir: Option<&Path>, name: &str) -> Result<Vec<u8>, String> {
    match dir {
        Some(dir) => key_file(dir, name),
        None => Ok(random::<32>()?.to_vec()),
    }
}

/// The key kept as `name` in `dir`, if there is one.
pub(crate) fn existing_key(dir: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    let file = dir.join(name);
    match std::fs::read(&file) {
        Ok(bytes) if bytes.len() == 32 => Ok(Some(bytes)),
        Ok(_) => Err(format!("{} is not a key OpenDuct made", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("cannot read {}: {e}", file.display())),
    }
}

fn key_file(dir: &Path, name: &str) -> Result<Vec<u8>, String> {
    let file = dir.join(name);
    match std::fs::read(&file) {
        Ok(bytes) if bytes.len() == 32 => return Ok(bytes),
        Ok(_) => return Err(format!("{} is not a key OpenDuct made", file.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("cannot read {}: {e}", file.display())),
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let bytes = random::<32>()?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut out = options
        .open(&file)
        .map_err(|e| format!("cannot make {}: {e}", file.display()))?;
    std::io::Write::write_all(&mut out, &bytes)
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    out.sync_all()
        .map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    Ok(bytes.to_vec())
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "the system gave no random bytes".to_owned())?;
    Ok(bytes)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A password as it is kept: `pbkdf2-sha256$<rounds>$<salt>$<hash>`.
pub(crate) fn hash_password(password: &str) -> Result<String, String> {
    let salt = random::<16>()?;
    let mut hash = [0u8; 32];
    let rounds = NonZeroU32::new(ROUNDS).ok_or("no rounds")?;
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        &salt,
        password.as_bytes(),
        &mut hash,
    );
    Ok(format!(
        "pbkdf2-sha256${ROUNDS}${}${}",
        B64.encode(salt),
        B64.encode(hash)
    ))
}

/// Whether `password` is the one kept as `stored`.
pub(crate) fn password_ok(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some("pbkdf2-sha256"), Some(rounds), Some(salt), Some(hash)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let (Some(rounds), Ok(salt), Ok(hash)) = (
        rounds.parse::<u32>().ok().and_then(NonZeroU32::new),
        B64.decode(salt),
        B64.decode(hash),
    ) else {
        return false;
    };
    pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        &salt,
        password.as_bytes(),
        &hash,
    )
    .is_ok()
}

/// Failed sign-ins by address: after [`FAILURES`] in a minute, an address waits out the minute.
#[derive(Debug, Default)]
pub(crate) struct Failures {
    seen: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

impl Failures {
    /// Whether `ip` may try now.
    pub(crate) fn may_try(&self, ip: IpAddr) -> bool {
        let Ok(seen) = self.seen.lock() else { return false };
        seen.get(&ip)
            .is_none_or(|(since, count)| since.elapsed() > Duration::from_secs(60) || *count < FAILURES)
    }

    pub(crate) fn failed(&self, ip: IpAddr) {
        let Ok(mut seen) = self.seen.lock() else { return };
        if seen.len() > 100_000 {
            seen.retain(|_, (since, _)| since.elapsed() <= Duration::from_secs(60));
        }
        let entry = seen.entry(ip).or_insert((Instant::now(), 0));
        if entry.0.elapsed() > Duration::from_secs(60) {
            *entry = (Instant::now(), 0);
        }
        entry.1 = entry.1.saturating_add(1);
    }

    pub(crate) fn succeeded(&self, ip: IpAddr) {
        if let Ok(mut seen) = self.seen.lock() {
            seen.remove(&ip);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_kept_as_a_salted_hash_and_checked() {
        let kept = hash_password("correct horse battery").unwrap();
        assert!(kept.starts_with("pbkdf2-sha256$600000$"));
        assert!(!kept.contains("correct"));
        assert!(password_ok(&kept, "correct horse battery"));
        assert!(!password_ok(&kept, "correct horse batterz"));
        assert_ne!(
            kept,
            hash_password("correct horse battery").unwrap(),
            "a salt each"
        );
        assert!(!password_ok("anything else", "x"));
    }

    #[test]
    fn an_installation_s_name_and_derived_keys_follow_its_key() {
        let keys = Keys::from_key(&[7; 32]);
        let name = keys.installation();
        assert_eq!(name.len(), 16);
        assert!(
            name.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
            "{name}"
        );
        // The same key, the same name and keys (after a restart, on another node).
        let again = Keys::from_key(&[7; 32]);
        assert_eq!(again.installation(), name);
        let tag = hmac::sign(&keys.derived("oauth state"), b"x");
        assert!(hmac::verify(&again.derived("oauth state"), b"x", tag.as_ref()).is_ok());
        // Another purpose, another key; another installation, another name.
        assert!(hmac::verify(&keys.derived("something else"), b"x", tag.as_ref()).is_err());
        assert!(hmac::verify(&keys.session, b"x", tag.as_ref()).is_err());
        assert_ne!(Keys::from_key(&[8; 32]).installation(), name);
    }

    #[test]
    fn a_session_is_ours_only_untouched_and_unexpired() {
        let keys = Keys::load(None).unwrap();
        let value = keys.session("ada@example.com", 3);
        assert_eq!(keys.check(&value), Some(("ada@example.com".to_owned(), 3)));
        let other = Keys::load(None).unwrap();
        assert_eq!(other.check(&value), None, "another key's");
        let forged = value.replacen("|3|", "|4|", 1);
        assert_eq!(keys.check(&forged), None, "changed");
        let csrf = keys.csrf(&value);
        assert!(keys.csrf_ok(&value, &csrf));
        assert!(!keys.csrf_ok(&keys.session("grace@example.com", 1), &csrf));
        assert_eq!(
            keys.check_bound(&value),
            Some(("ada@example.com".to_owned(), 3, None)),
            "a password's session is bound to no proxy"
        );
    }

    #[test]
    fn a_session_made_for_a_proxy_s_identity_says_which() {
        let keys = Keys::load(None).unwrap();
        let value = keys.session_bound("ada@example.com", 3, SESSION, "b1nd-ing_A", "sso");
        assert_eq!(
            keys.check_bound(&value),
            Some(("ada@example.com".to_owned(), 3, Some("b1nd-ing_A".to_owned())))
        );
        assert_eq!(keys.check(&value), Some(("ada@example.com".to_owned(), 3)));
        // The binding is under the signature: changed, or taken off, the session is not ours.
        let changed = value.replacen("b1nd-ing_A", "another-one", 1);
        assert_eq!(keys.check_bound(&changed), None);
        let (payload, tag) = value.rsplit_once('|').unwrap();
        let (unbound, _) = payload.rsplit_once("|b1nd").unwrap();
        assert_eq!(keys.check_bound(&format!("{unbound}|sso|{tag}")), None);
        // Expired.
        let gone = keys.session_bound("ada@example.com", 3, Duration::ZERO, "b", "sso");
        assert_eq!(keys.check_bound(&gone), None);
    }

    #[test]
    fn a_session_says_how_it_was_signed_in_and_that_cannot_be_changed() {
        let keys = Keys::load(None).unwrap();
        let value = keys.session_for("ada@example.com", 3, SESSION, "code");
        let read = keys.read(&value).unwrap();
        assert_eq!((read.how.as_str(), read.bound), ("code", None));
        assert_eq!(keys.check(&value), Some(("ada@example.com".to_owned(), 3)));
        let upgraded = keys
            .session("ada@example.com", 3)
            .replacen("|password|", "|code|", 1);
        assert_eq!(
            keys.read(&upgraded),
            None,
            "the way it was signed in is under the signature"
        );
        // A cookie of before: no way written down, so a password's.
        let old = keys.signed_session(format!("{}|{}|3", B64.encode("ada@example.com"), now() + 60));
        assert_eq!(keys.read(&old).unwrap().how, "password");
        let old_bound =
            keys.signed_session(format!("{}|{}|3|b1nd", B64.encode("ada@example.com"), now() + 60));
        let read = keys.read(&old_bound).unwrap();
        assert_eq!(
            (read.how.as_str(), read.bound.as_deref()),
            ("password", Some("b1nd"))
        );
        let longer = keys.signed_session(format!(
            "{}|{}|3||code|more",
            B64.encode("ada@example.com"),
            now() + 60
        ));
        assert_eq!(keys.read(&longer), None, "more parts than a session has");
    }

    #[test]
    fn an_address_that_keeps_failing_waits() {
        let failures = Failures::default();
        let ip: IpAddr = "192.0.2.7".parse().unwrap();
        for _ in 0..FAILURES {
            assert!(failures.may_try(ip));
            failures.failed(ip);
        }
        assert!(!failures.may_try(ip));
        assert!(
            failures.may_try("192.0.2.8".parse().unwrap()),
            "only that address"
        );
        failures.succeeded(ip);
        assert!(failures.may_try(ip));
    }
}
