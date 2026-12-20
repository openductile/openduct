// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Two-factor sign-in: a code from an authenticator app (RFC 6238, the codes `Totp` makes in formulas) after the
//! password, or one of ten one-time recovery codes when the phone is lost.
//!
//! - **Turning it on** takes the password again and the first code: until a code confirms it, nothing changes. Then
//!   every other session of the person ends, and ten recovery codes are shown once - kept only as their SHA-256.
//! - **The secret** is kept sealed with the credentials' key, bound to the person, and never shown again.
//! - **Signing in**: a right password answers a ticket (five minutes, signed) instead of a session; the ticket and a
//!   code make the session. A code is taken once (a code of a step already used is refused), compared in constant
//!   time, within one step either way for clocks. Wrong codes count against the address as wrong passwords do, and
//!   against the person: five wrong codes lock the account's code step for 15 minutes, doubling each time to a day.
//! - **Only after the studio's own password.** A person who signs in through the organisation's identity provider
//!   (OpenID Connect, Entra ID, SAML, a directory, a proxy: `sign_in`) is asked for a second factor there, as the
//!   organisation sets it; an account with no password of its own cannot turn the studio's on.
//! - **A workspace's admin can require it**: then the workspace is open only to sessions signed in with a code, or
//!   through an identity provider. The admin must meet it first. API tokens and the admin token are not sessions and
//!   are not asked.
//! - **The installation's admin can reset it** for someone who lost both phone and codes.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use hyper::{Method, StatusCode};
use ring::digest;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::State;
use crate::api::{changing, text};
use crate::http::{Answer, Call, json, problem};
use crate::model::{User, now};

/// Seconds a code lasts.
const PERIOD: u64 = 30;
/// Digits in a code.
const DIGITS: u32 = 6;
/// Recovery codes made at once.
const RECOVERY_CODES: usize = 10;
/// Letters in a recovery code (Base32: 5 bits each, 80 bits in all).
const RECOVERY_LETTERS: usize = 16;
/// How long a ticket (the password checked, the code to come) lasts.
const TICKET: u64 = 5 * 60;
/// How long a secret made to turn two-factor sign-in on waits for its first code.
const PENDING: u64 = 15 * 60;
/// Wrong codes for one person before the code step locks.
const CODE_FAILURES: u32 = 5;
/// The first lock; each next one is twice as long, up to [`LONGEST_LOCK`].
const FIRST_LOCK: Duration = Duration::from_secs(15 * 60);
const LONGEST_LOCK: Duration = Duration::from_secs(24 * 3600);
/// The longest code or recovery code read.
const MOST_CODE: usize = 64;
/// The longest ticket read.
const MOST_TICKET: usize = 1024;
/// The longest directory user name read, when an account with no password of the studio's confirms a change.
const MOST_USERNAME: usize = 256;

/// How a session was signed in, as its cookie says: the studio's password alone, the password and a code, through
/// an identity provider (sign_in: OpenID Connect, SAML, the sign-in proxy), which asks for a second factor as the
/// organisation sets it, or with a directory's (LDAP) user name and password alone, which is one factor.
pub(crate) const BY_PASSWORD: &str = "password";
pub(crate) const BY_CODE: &str = "code";
pub(crate) const BY_SSO: &str = "sso";
pub(crate) const BY_LDAP: &str = "ldap";

/// Whether a session signed in `how` meets a workspace's requirement of two-factor sign-in. A directory's password
/// alone does not: an LDAP sign-in meets it with the studio's code after it.
pub(crate) fn meets(how: &str) -> bool {
    matches!(how, BY_CODE | BY_SSO)
}

/// A person's two-factor sign-in, once on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct TwoFactor {
    /// The authenticator's secret, sealed.
    pub secret: String,
    /// The SHA-256 (hex) of each recovery code not used yet.
    pub recovery: Vec<String>,
    /// The time step of the last code taken: a code of that step or an earlier one is refused.
    pub last_step: u64,
    pub since: u64,
}

/// A secret made to turn two-factor sign-in on, waiting for its first code.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Pending {
    pub secret: String,
    pub started: u64,
}

fn random(bytes: &mut [u8]) -> Result<(), String> {
    SystemRandom::new()
        .fill(bytes)
        .map_err(|_| "the system gave no random bytes".to_owned())
}

const BASE32: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// `bytes` in Base32, without padding: how an authenticator app takes a secret typed in.
fn base32(bytes: &[u8]) -> String {
    let (mut out, mut buffer, mut bits) = (String::new(), 0_u32, 0_u32);
    for b in bytes {
        buffer = (buffer << 8) | u32::from(*b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let index = usize::try_from((buffer >> bits) & 31).unwrap_or(0);
            out.push(char::from(BASE32.get(index).copied().unwrap_or(b'A')));
        }
        buffer &= (1 << bits) - 1;
    }
    if bits > 0 {
        let index = usize::try_from((buffer << (5 - bits)) & 31).unwrap_or(0);
        out.push(char::from(BASE32.get(index).copied().unwrap_or(b'A')));
    }
    out
}

fn sealed_for(user: &str) -> String {
    format!("__two-factor/{user}")
}

fn seal(state: &State, user: &str, secret: &[u8]) -> Result<String, String> {
    let fields: BTreeMap<String, String> = [("secret".to_owned(), base32(secret))].into();
    state.vault.seal(&sealed_for(user), &fields)
}

fn open(state: &State, user: &str, sealed: &str) -> Option<Vec<u8>> {
    let fields = state.vault.open(&sealed_for(user), sealed)?;
    openduct_expr::formula::base32(fields.get("secret")?).ok()
}

/// Whether two byte strings are the same, in a time that does not depend on where they differ.
pub(crate) fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The time step a code is of, if it is the secret's for a step within one of `at`'s and after `after`. Every
/// step in the window is compared, whichever matches, so the time taken does not say which.
pub(crate) fn code_step(secret: &[u8], code: &str, at: u64, after: u64) -> Option<u64> {
    let code = code.trim();
    if code.len() != usize::try_from(DIGITS).unwrap_or(6) || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let now = at / PERIOD;
    let mut found = None;
    for step in now.saturating_sub(1)..=now.saturating_add(1) {
        let Ok(expected) = openduct_expr::formula::authenticator_code(secret, step, DIGITS) else {
            continue;
        };
        if same(expected.as_bytes(), code.as_bytes()) && step > after {
            found = Some(step);
        }
    }
    found
}

/// A recovery code as it is compared: letters and digits only, in capitals.
fn normal(code: &str) -> String {
    code.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

fn digest_hex(text: &str) -> String {
    digest::digest(&digest::SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// New recovery codes: as shown once (`ABCD-EFGH-JKLM-NPQR`), and as kept (their hashes).
fn recovery_codes() -> Result<(Vec<String>, Vec<String>), String> {
    let mut shown = Vec::with_capacity(RECOVERY_CODES);
    let mut kept = Vec::with_capacity(RECOVERY_CODES);
    for _ in 0..RECOVERY_CODES {
        let mut bytes = [0_u8; 10];
        random(&mut bytes)?;
        let letters = base32(&bytes);
        let grouped: Vec<String> = letters
            .as_bytes()
            .chunks(4)
            .map(|c| String::from_utf8_lossy(c).into_owned())
            .collect();
        kept.push(digest_hex(&letters));
        shown.push(grouped.join("-"));
    }
    Ok((shown, kept))
}

/// Which kept recovery code `given` is, if any: every one is compared.
fn recovery_index(kept: &[String], given: &str) -> Option<usize> {
    let given = normal(given);
    if given.len() != RECOVERY_LETTERS {
        return None;
    }
    let hash = digest_hex(&given);
    let mut found = None;
    for (i, k) in kept.iter().enumerate() {
        if same(k.as_bytes(), hash.as_bytes()) {
            found = Some(i);
        }
    }
    found
}

/// A ticket: the password checked for `email` at `generation`, the code to come. `lasts` is how long the session
/// after the code lasts when it is not the studio's own length: a directory's (LDAP) sign-in keeps its provider's.
pub(crate) fn ticket(state: &State, email: &str, generation: u64, lasts: Option<Duration>) -> String {
    let expires = now().saturating_add(TICKET);
    let mut payload = format!("2fa|{}|{generation}|{expires}", B64.encode(email));
    if let Some(lasts) = lasts {
        payload.push_str(&format!("|{}", lasts.as_secs()));
    }
    format!("{payload}|{}", state.keys.sign(&payload))
}

/// The person a ticket is for, its generation and the session's length if it says one; `None` if it is not ours or
/// expired.
fn ticket_of(state: &State, ticket: &str) -> Option<(String, u64, Option<Duration>)> {
    if ticket.len() > MOST_TICKET {
        return None;
    }
    let (payload, signature) = ticket.rsplit_once('|')?;
    if !state.keys.signed(payload, signature) {
        return None;
    }
    let mut parts = payload.split('|');
    if parts.next()? != "2fa" {
        return None;
    }
    let email = String::from_utf8(B64.decode(parts.next()?).ok()?).ok()?;
    let generation: u64 = parts.next()?.parse().ok()?;
    let expires: u64 = parts.next()?.parse().ok()?;
    let lasts = match parts.next() {
        Some(secs) => Some(Duration::from_secs(secs.parse().ok()?)),
        None => None,
    };
    (expires > now() && parts.next().is_none()).then_some((email, generation, lasts))
}

/// The address a sign-in's code step is for: what its audit entry names.
pub(crate) fn ticket_email(state: &State, body: &Value) -> Option<String> {
    ticket_of(state, text(body, "ticket")).map(|(email, ..)| email)
}

/// Wrong codes by person: after [`CODE_FAILURES`], the code step waits, longer each time.
#[derive(Debug, Default)]
pub(crate) struct Locks {
    seen: Mutex<HashMap<String, Lock>>,
}

#[derive(Debug, Clone, Copy)]
struct Lock {
    since: Instant,
    count: u32,
    locks: u32,
    until: Option<Instant>,
}

impl Locks {
    /// How long `who` must still wait, if it must.
    pub(crate) fn waiting(&self, who: &str) -> Option<Duration> {
        let seen = self.seen.lock().ok()?;
        let until = seen.get(who)?.until?;
        until.checked_duration_since(Instant::now())
    }

    pub(crate) fn failed(&self, who: &str) {
        let Ok(mut seen) = self.seen.lock() else { return };
        if seen.len() > 100_000 {
            seen.retain(|_, l| l.since.elapsed() < LONGEST_LOCK);
        }
        let lock = seen.entry(who.to_owned()).or_insert(Lock {
            since: Instant::now(),
            count: 0,
            locks: 0,
            until: None,
        });
        if lock.since.elapsed() > FIRST_LOCK && lock.until.is_none_or(|u| u <= Instant::now()) {
            lock.since = Instant::now();
            lock.count = 0;
        }
        lock.count = lock.count.saturating_add(1);
        if lock.count >= CODE_FAILURES {
            let wait = FIRST_LOCK
                .saturating_mul(2_u32.saturating_pow(lock.locks.min(10)))
                .min(LONGEST_LOCK);
            lock.until = Some(Instant::now() + wait);
            lock.locks = lock.locks.saturating_add(1);
            lock.count = 0;
            lock.since = Instant::now();
        }
    }

    pub(crate) fn succeeded(&self, who: &str) {
        if let Ok(mut seen) = self.seen.lock() {
            seen.remove(who);
        }
    }
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let segments: Vec<&str> = call.path.trim_matches('/').split('/').collect();
    Some(match (&call.method, segments.as_slice()) {
        (&Method::POST, ["api", "sign-in", "code"]) => sign_in_code(state, call).await,
        (&Method::POST, ["api", "two-factor", "start"]) => start(state, call).await,
        (&Method::POST, ["api", "two-factor", "confirm"]) => confirm(state, call).await,
        (&Method::POST, ["api", "two-factor", "recovery-codes"]) => new_codes(state, call).await,
        (&Method::POST, ["api", "two-factor", "off"]) => off(state, call).await,
        (&Method::POST, ["api", "two-factor", "reset"]) => reset(state, call).await,
        (&Method::PUT, ["api", "workspaces", id, "two-factor"]) => require(state, call, id).await,
        _ => return None,
    })
}

fn wrong_code() -> Answer {
    problem(StatusCode::UNAUTHORIZED, "the code is wrong or was used already")
}

/// `POST /api/sign-in/code`: a ticket and a code (or a recovery code) make the session.
async fn sign_in_code(state: &State, call: &Call) -> Answer {
    if !state.failures.may_try(call.peer) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed sign-ins: wait a minute",
        );
    }
    let Some((email, generation, lasts)) = ticket_of(state, text(&call.body, "ticket")) else {
        state.failures.failed(call.peer);
        return problem(StatusCode::UNAUTHORIZED, "the sign-in took too long: start again");
    };
    if let Some(wait) = state.two_factor_locks.waiting(&email) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            &format!(
                "too many wrong codes: try again in {} minutes",
                wait.as_secs() / 60 + 1
            ),
        );
    }
    let _ = state.model.users.refresh().await;
    let Some(mut user) = state
        .model
        .users
        .get(&email)
        .await
        .filter(|u| u.deleted.is_none() && u.generation == generation)
    else {
        state.failures.failed(call.peer);
        return problem(StatusCode::UNAUTHORIZED, "the sign-in took too long: start again");
    };
    let Some(mut held) = user.two_factor.clone() else {
        return problem(
            StatusCode::CONFLICT,
            "two-factor sign-in is off for this account: sign in again",
        );
    };
    let code = text(&call.body, "code");
    let recovery = text(&call.body, "recovery_code");
    let taken = if code.len() > MOST_CODE || recovery.len() > MOST_CODE {
        false
    } else if !recovery.is_empty() {
        match recovery_index(&held.recovery, recovery) {
            Some(i) => {
                held.recovery.remove(i);
                true
            }
            None => false,
        }
    } else {
        match open(state, &user.id, &held.secret)
            .and_then(|secret| code_step(&secret, code, now(), held.last_step))
        {
            Some(step) => {
                held.last_step = step;
                true
            }
            None => false,
        }
    };
    if !taken {
        state.failures.failed(call.peer);
        state.two_factor_locks.failed(&email);
        return wrong_code();
    }
    state.failures.succeeded(call.peer);
    state.two_factor_locks.succeeded(&email);
    user.two_factor = Some(held);
    user.updated = now();
    if let Err(e) = state.model.users.put(&email, &user).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    match lasts {
        Some(lasts) => crate::api::with_session_for(state, StatusCode::OK, &user, lasts, BY_CODE).await,
        None => crate::api::with_session(state, StatusCode::OK, &user, BY_CODE).await,
    }
}

/// The password again, for a change to the account's own sign-in. An account with no password of its own signs in
/// through an identity provider, which asks for its own second factor: it has none of the studio's to change.
async fn password_again(state: &State, call: &Call, user: &User) -> Result<(), Answer> {
    if user.password.is_empty() {
        // A directory's (LDAP) account: its user name and password there, checked by the directory, for this person.
        let (username, password) = (text(&call.body, "username"), text(&call.body, "password"));
        let checked =
            if password.chars().count() > crate::auth::MAX_PASSWORD || username.len() > MOST_USERNAME {
                Some(false)
            } else {
                crate::sign_in::directory_password_ok(state, user, username, password).await
            };
        return match checked {
            Some(true) => Ok(()),
            Some(false) => {
                state.failures.failed(call.peer);
                Err(problem(
                    StatusCode::UNAUTHORIZED,
                    "the user name or password is wrong",
                ))
            }
            None => Err(problem(
                StatusCode::CONFLICT,
                "this account signs in through your organisation's identity provider, which asks for its own second factor",
            )),
        };
    }
    let stored = user.password.clone();
    let given = text(&call.body, "password").to_owned();
    if given.chars().count() > crate::auth::MAX_PASSWORD {
        return Err(problem(StatusCode::UNAUTHORIZED, "the password is wrong"));
    }
    let ok = tokio::task::spawn_blocking(move || crate::auth::password_ok(&stored, &given))
        .await
        .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        state.failures.failed(call.peer);
        Err(problem(StatusCode::UNAUTHORIZED, "the password is wrong"))
    }
}

/// The present code (or a recovery code) of someone with two-factor sign-in on, used up as at sign-in.
fn code_again(state: &State, call: &Call, user: &User, held: &mut TwoFactor) -> Result<(), Answer> {
    let (code, recovery) = (text(&call.body, "code"), text(&call.body, "recovery_code"));
    if code.len() <= MOST_CODE && recovery.len() <= MOST_CODE {
        if !recovery.is_empty() {
            if let Some(i) = recovery_index(&held.recovery, recovery) {
                held.recovery.remove(i);
                return Ok(());
            }
        } else if let Some(step) = open(state, &user.id, &held.secret)
            .and_then(|secret| code_step(&secret, code, now(), held.last_step))
        {
            held.last_step = step;
            return Ok(());
        }
    }
    state.failures.failed(call.peer);
    state.two_factor_locks.failed(&user.email);
    Err(wrong_code())
}

/// `POST /api/two-factor/start` (the password): a new secret, to add to an authenticator app.
async fn start(state: &State, call: &Call) -> Answer {
    let (mut user, _) = match changing(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    if !state.failures.may_try(call.peer) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed tries: wait a minute",
        );
    }
    if user.two_factor.is_some() {
        return problem(StatusCode::CONFLICT, "two-factor sign-in is on already");
    }
    if let Err(answer) = password_again(state, call, &user).await {
        return answer;
    }
    let mut secret = [0_u8; 20];
    if let Err(e) = random(&mut secret) {
        return problem(StatusCode::INTERNAL_SERVER_ERROR, &e);
    }
    let sealed = match seal(state, &user.id, &secret) {
        Ok(s) => s,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    user.two_factor_pending = Some(Box::new(Pending {
        secret: sealed,
        started: now(),
    }));
    user.updated = now();
    if let Err(e) = state.model.users.put(&user.email.clone(), &user).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let key = base32(&secret);
    let label = percent(&format!("OpenDuct:{}", user.email));
    json(
        StatusCode::OK,
        &json!({
            "key": key,
            "uri": format!("otpauth://totp/{label}?secret={key}&issuer=OpenDuct&algorithm=SHA1&digits={DIGITS}&period={PERIOD}"),
        }),
    )
}

/// `text` for an address: letters, digits and `-._~` as they are, everything else as `%XX`.
fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// `POST /api/two-factor/confirm` (the first code): on, every other session ended, the recovery codes shown once.
async fn confirm(state: &State, call: &Call) -> Answer {
    let (mut user, _) = match changing(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    if !state.failures.may_try(call.peer) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed tries: wait a minute",
        );
    }
    let Some(pending) = user
        .two_factor_pending
        .clone()
        .filter(|p| p.started.saturating_add(PENDING) > now())
    else {
        return problem(
            StatusCode::CONFLICT,
            "start again: the key was not confirmed in time",
        );
    };
    let Some(step) = open(state, &user.id, &pending.secret)
        .and_then(|secret| code_step(&secret, text(&call.body, "code"), now(), 0))
    else {
        state.failures.failed(call.peer);
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "the code is wrong: check the authenticator app's clock, and that the key was typed as shown",
        );
    };
    let (shown, kept) = match recovery_codes() {
        Ok(codes) => codes,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    user.two_factor = Some(Box::new(TwoFactor {
        secret: pending.secret,
        recovery: kept,
        last_step: step,
        since: now(),
    }));
    user.two_factor_pending = None;
    // Every other session ends: they were signed in without the code.
    user.generation += 1;
    user.updated = now();
    if let Err(e) = state.model.users.put(&user.email.clone(), &user).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    with_codes(state, &user, BY_CODE, shown).await
}

/// A session answer, with new recovery codes in it to show once.
/// How long a session made here lasts: the studio's length, or its directory's for an account that signs in
/// through one (it has no password of the studio's), as its sign-in would.
fn session_length(state: &State, user: &User) -> Duration {
    user.password
        .is_empty()
        .then(|| crate::sign_in::directory_session(state, user))
        .flatten()
        .unwrap_or(crate::auth::SESSION)
}

async fn with_codes(state: &State, user: &User, how: &str, codes: Vec<String>) -> Answer {
    crate::api::with_session_and(
        state,
        StatusCode::OK,
        user,
        (session_length(state, user), how),
        json!({ "recovery_codes": codes }),
    )
    .await
}

/// `POST /api/two-factor/recovery-codes` (the password and a code): ten new recovery codes; the old ones stop.
async fn new_codes(state: &State, call: &Call) -> Answer {
    let (mut user, cookie) = match changing(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    if !state.failures.may_try(call.peer) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed tries: wait a minute",
        );
    }
    let Some(mut held) = user.two_factor.clone() else {
        return problem(StatusCode::CONFLICT, "two-factor sign-in is off");
    };
    if let Err(answer) = password_again(state, call, &user).await {
        return answer;
    }
    if let Err(answer) = code_again(state, call, &user, &mut held) {
        return answer;
    }
    let (shown, kept) = match recovery_codes() {
        Ok(codes) => codes,
        Err(e) => return problem(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    held.recovery = kept;
    user.two_factor = Some(held);
    user.updated = now();
    if let Err(e) = state.model.users.put(&user.email.clone(), &user).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let how = crate::api::how_of(state, &cookie);
    with_codes(state, &user, &how, shown).await
}

/// `POST /api/two-factor/off` (the password and a code): off; every other session ends.
async fn off(state: &State, call: &Call) -> Answer {
    let (mut user, _) = match changing(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    if !state.failures.may_try(call.peer) {
        return problem(
            StatusCode::TOO_MANY_REQUESTS,
            "too many failed tries: wait a minute",
        );
    }
    let Some(mut held) = user.two_factor.clone() else {
        return problem(StatusCode::CONFLICT, "two-factor sign-in is off already");
    };
    if let Err(answer) = password_again(state, call, &user).await {
        return answer;
    }
    if let Err(answer) = code_again(state, call, &user, &mut held) {
        return answer;
    }
    user.two_factor = None;
    user.two_factor_pending = None;
    user.generation += 1;
    user.updated = now();
    if let Err(e) = state.model.users.put(&user.email.clone(), &user).await {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    // Signed in again with one factor: the studio's password, or a directory's.
    let how = if user.password.is_empty() {
        BY_LDAP
    } else {
        BY_PASSWORD
    };
    crate::api::with_session_for(state, StatusCode::OK, &user, session_length(state, &user), how).await
}

/// `POST /api/two-factor/reset` (`{"user": id}`): the installation's admin turns someone's two-factor sign-in off,
/// for a person who lost both the phone and the recovery codes. Their sessions end.
async fn reset(state: &State, call: &Call) -> Answer {
    let (admin, _) = match changing(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    if !admin.admin {
        return problem(
            StatusCode::FORBIDDEN,
            "only the installation's admin resets two-factor sign-in",
        );
    }
    let id = text(&call.body, "user");
    let _ = state.model.users.refresh().await;
    let Some((email, mut user)) = state
        .model
        .users
        .all()
        .await
        .into_iter()
        .find(|(_, u)| u.id == id && u.deleted.is_none())
    else {
        return problem(StatusCode::NOT_FOUND, "no such person");
    };
    user.two_factor = None;
    user.two_factor_pending = None;
    user.generation += 1;
    user.updated = now();
    state.two_factor_locks.succeeded(&email);
    match state.model.users.put(&email, &user).await {
        Ok(()) => json(StatusCode::OK, &json!({ "user": user.id, "two_factor": false })),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// `PUT /api/workspaces/<id>/two-factor` (`{"required": true}`): a workspace's admin requires two-factor sign-in of
/// everyone who opens it - having signed in with it themselves first, so as not to lock themselves out.
async fn require(state: &State, call: &Call, id: &str) -> Answer {
    let (user, cookie) = match changing(state, call).await {
        Ok(s) => s,
        Err(answer) => return answer,
    };
    let Some(required) = call.body.get("required").and_then(Value::as_bool) else {
        return problem(StatusCode::UNPROCESSABLE_ENTITY, "required: true or false");
    };
    let found = state
        .model
        .workspaces_of(&user)
        .await
        .into_iter()
        .find(|(w, _)| w.id == id);
    let mut workspace = match found {
        Some((w, role)) => {
            // custom roles: a role of the workspace's own that may manage its settings.
            let may = match crate::roles::custom_permissions(state, &user, id).await {
                Some(p) => p.contains(&crate::roles::Permission::ManageSettings),
                None => role == crate::model::Role::Admin,
            };
            if !may {
                return problem(
                    StatusCode::FORBIDDEN,
                    "this needs an admin's role in the workspace",
                );
            }
            w
        }
        None => return problem(StatusCode::NOT_FOUND, "no such workspace"),
    };
    // Turning it on, and turning it off once on, are for a session signed in with a second factor.
    if (required || workspace.two_factor_required) && !meets(&crate::api::how_of(state, &cookie)) {
        return problem(
            StatusCode::CONFLICT,
            "turn two-factor sign-in on for your own account and sign in with it first",
        );
    }
    workspace.two_factor_required = required;
    workspace.updated = now();
    match state.model.workspaces.put(id, &workspace).await {
        Ok(()) => json(
            StatusCode::OK,
            &json!({ "id": id, "two_factor_required": required }),
        ),
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    }
}

/// Whether the session of `cookie` may open `workspace`: not when it requires two-factor sign-in and the session was
/// signed in without it. No cookie at all is the admin token's (unattended setup): no person signs in with it.
pub(crate) fn open_to(
    state: &State,
    cookie: &str,
    workspace: &crate::model::Workspace,
) -> Result<(), Answer> {
    if workspace.two_factor_required && !cookie.is_empty() && !meets(&crate::api::how_of(state, cookie)) {
        return Err(refused_here());
    }
    Ok(())
}

/// The refusal of a workspace that requires two-factor sign-in to a session signed in without it.
pub(crate) fn refused_here() -> Answer {
    problem(
        StatusCode::FORBIDDEN,
        "this workspace asks for two-factor sign-in: turn it on under Settings, then sign in again with a code",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RFC 6238's secret, "12345678901234567890".
    const SECRET: &[u8] = b"12345678901234567890";

    #[test]
    fn a_code_is_taken_within_a_step_of_now_and_only_once() {
        // RFC 6238: at 59 seconds the 8-digit code is 94287082, so the 6-digit one is 287082 (step 1).
        assert_eq!(code_step(SECRET, "287082", 59, 0), Some(1));
        assert_eq!(code_step(SECRET, " 287082 ", 59, 0), Some(1), "spaces around");
        assert_eq!(code_step(SECRET, "287082", 59 + 30, 0), Some(1), "one step late");
        assert_eq!(code_step(SECRET, "287082", 59 + 60, 0), None, "two steps late");
        assert_eq!(
            code_step(SECRET, "287082", 59, 1),
            None,
            "the step was used already"
        );
        assert_eq!(code_step(SECRET, "287083", 59, 0), None, "wrong");
        assert_eq!(code_step(SECRET, "28708", 59, 0), None, "too short");
        assert_eq!(code_step(SECRET, "2870822", 59, 0), None, "too long");
        assert_eq!(code_step(SECRET, "28708a", 59, 0), None, "not digits");
        assert_eq!(code_step(SECRET, "", 59, 0), None);
    }

    #[test]
    fn rfc_6238_s_sha1_vectors() {
        // RFC 6238, appendix B: the time, and the 8-digit code of SHA-1; a 6-digit code is its last six digits.
        for (at, want) in [
            (59, "94287082"),
            (1_111_111_109, "07081804"),
            (1_111_111_111, "14050471"),
            (1_234_567_890, "89005924"),
            (2_000_000_000, "69279037"),
            (20_000_000_000, "65353130"),
        ] {
            let step = at / PERIOD;
            assert_eq!(
                openduct_expr::formula::authenticator_code(SECRET, step, 8).unwrap(),
                want,
                "at {at}"
            );
            let six = want.get(2..).unwrap();
            assert_eq!(code_step(SECRET, six, at, 0), Some(step), "at {at}");
            assert_eq!(
                code_step(SECRET, six, at, step),
                None,
                "at {at}: its step used already"
            );
        }
    }

    #[test]
    fn each_recovery_code_is_taken_once() {
        let (shown, mut kept) = recovery_codes().unwrap();
        for code in &shown {
            let i = recovery_index(&kept, code).unwrap();
            kept.remove(i);
            assert_eq!(recovery_index(&kept, code), None, "{code} again");
        }
        assert!(kept.is_empty());
    }

    #[test]
    fn the_lock_doubles_up_to_a_day() {
        let locks = Locks::default();
        for _ in 0..CODE_FAILURES * 12 {
            locks.failed("ada@example.com");
        }
        let wait = locks.waiting("ada@example.com").unwrap();
        assert!(
            wait > LONGEST_LOCK - Duration::from_secs(60) && wait <= LONGEST_LOCK,
            "{wait:?}"
        );
    }

    #[test]
    fn base32_is_what_authenticator_apps_and_totp_read() {
        assert_eq!(base32(SECRET), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(openduct_expr::formula::base32(&base32(SECRET)).unwrap(), SECRET);
        assert_eq!(base32(b"f"), "MY");
    }

    #[test]
    fn recovery_codes_are_random_kept_as_hashes_and_matched_whatever_their_case() {
        let (shown, kept) = recovery_codes().unwrap();
        assert_eq!(shown.len(), RECOVERY_CODES);
        let first = shown.first().unwrap();
        assert_eq!(first.len(), 19, "four groups of four: {first}");
        assert!(
            kept.iter()
                .all(|k| k.len() == 64 && !shown.iter().any(|s| s.contains(k.as_str())))
        );
        assert_eq!(recovery_index(&kept, first), Some(0));
        assert_eq!(
            recovery_index(&kept, &first.to_lowercase().replace('-', " ")),
            Some(0)
        );
        assert_eq!(recovery_index(&kept, "AAAA-AAAA-AAAA-AAAA"), None);
        assert_eq!(recovery_index(&kept, "short"), None);
        let (again, _) = recovery_codes().unwrap();
        assert_ne!(shown, again, "new each time");
    }

    #[test]
    fn five_wrong_codes_lock_the_person_and_the_lock_doubles() {
        let locks = Locks::default();
        for _ in 0..CODE_FAILURES - 1 {
            locks.failed("ada@example.com");
        }
        assert!(locks.waiting("ada@example.com").is_none());
        locks.failed("ada@example.com");
        let first = locks.waiting("ada@example.com").unwrap();
        assert!(first > Duration::from_secs(14 * 60) && first <= FIRST_LOCK);
        assert!(locks.waiting("grace@example.com").is_none(), "only that person");
        for _ in 0..CODE_FAILURES {
            locks.failed("ada@example.com");
        }
        assert!(
            locks.waiting("ada@example.com").unwrap() > FIRST_LOCK,
            "longer the second time"
        );
        locks.succeeded("ada@example.com");
        assert!(locks.waiting("ada@example.com").is_none());
    }

    #[test]
    fn constant_time_comparison_says_equal_only_for_equal() {
        assert!(same(b"287082", b"287082"));
        assert!(!same(b"287082", b"287083"));
        assert!(!same(b"287082", b"28708"));
        assert!(same(b"", b""));
    }

    #[test]
    fn only_a_code_or_an_identity_provider_meets_a_requirement() {
        assert!(meets(BY_CODE) && meets(BY_SSO));
        assert!(!meets(BY_PASSWORD) && !meets(BY_LDAP) && !meets("") && !meets("sso-mfa"));
    }

    #[test]
    fn an_address_is_written_for_an_authenticator_link() {
        assert_eq!(
            percent("OpenDuct:ada+1@example.com"),
            "OpenDuct%3Aada%2B1%40example.com"
        );
    }
}
