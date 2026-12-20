// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Signed tokens (JWTs), as OpenID Connect's ID tokens and the tokens a proxy passes on are checked: signed with a
//! key of the issuer's published set (never HMAC, never none), by the algorithm the key is for; issued by the issuer
//! named, for an audience named, and within their times, with a minute's leeway for clocks. And the issuer's key set,
//! kept for a day, read again when a token names a key not held yet (keys rotate) - at most once a minute.

use std::sync::{Arc, Mutex};

use jsonwebtoken::jwk::{Jwk, PublicKeyUse};
use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde_json::{Map, Value};

use super::web::{Web, host_of};

/// How long a key set is kept before it is read again, in seconds.
const KEPT: u64 = 24 * 3600;
/// The shortest time between two readings of a key set, in seconds: for a token naming a key not held, and after a
/// reading that failed.
const AGAIN: u64 = 60;
/// The clocks' leeway, in seconds.
pub(crate) const LEEWAY: u64 = 60;
/// The algorithms a token may be signed with.
pub(crate) const ALGORITHMS: &[Algorithm] = &[
    Algorithm::RS256,
    Algorithm::RS384,
    Algorithm::RS512,
    Algorithm::PS256,
    Algorithm::PS384,
    Algorithm::PS512,
    Algorithm::ES256,
    Algorithm::ES384,
    Algorithm::EdDSA,
];

fn now() -> u64 {
    crate::model::now()
}

/// Why a token was not taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Checked {
    /// Signed with a key the issuer's set does not hold (yet).
    UnknownKey,
    Invalid(String),
}

impl std::fmt::Display for Checked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnknownKey => f.write_str("the ID token is signed with a key the provider does not list"),
            Self::Invalid(why) => write!(f, "the ID token was refused: {why}"),
        }
    }
}

/// What a token must say.
#[derive(Debug, Clone)]
pub(crate) struct Verify<'a> {
    /// Its issuer; `None`: checked by the caller instead.
    pub issuer: Option<&'a str>,
    /// The audiences it may be for: one of them.
    pub audiences: &'a [&'a str],
    /// The claims it must have.
    pub required: &'a [&'a str],
}

/// The claims of `token`, if it is signed by one of `keys` and says what `verify` says.
pub(crate) fn verify(token: &str, keys: &[Jwk], verify: &Verify<'_>) -> Result<Map<String, Value>, Checked> {
    let invalid = |why: &str| Checked::Invalid(why.to_owned());
    let header = jsonwebtoken::decode_header(token).map_err(|_| invalid("it is not a signed token"))?;
    if !ALGORITHMS.contains(&header.alg) {
        return Err(Checked::Invalid(format!(
            "it is signed with {:?}, which is not taken",
            header.alg
        )));
    }
    let fits = |k: &&Jwk| {
        k.common
            .key_algorithm
            .is_none_or(|a| Algorithm::try_from(a).is_ok_and(|a| a == header.alg))
    };
    let key = match &header.kid {
        Some(kid) => keys
            .iter()
            .filter(fits)
            .find(|k| k.common.key_id.as_deref() == Some(kid.as_str())),
        None => match keys.iter().filter(fits).collect::<Vec<_>>().as_slice() {
            [one] => Some(*one),
            _ => return Err(invalid("it names no key, and the provider has several")),
        },
    }
    .ok_or(Checked::UnknownKey)?;
    let key = DecodingKey::from_jwk(key).map_err(|_| invalid("the provider's key cannot be read"))?;
    let mut validation = Validation::new(header.alg);
    validation.leeway = LEEWAY;
    validation.validate_exp = true;
    validation.validate_nbf = true;
    validation.set_audience(verify.audiences);
    if let Some(issuer) = verify.issuer {
        validation.set_issuer(&[issuer]);
    }
    validation.set_required_spec_claims(verify.required);
    let data = jsonwebtoken::decode::<Map<String, Value>>(token, &key, &validation).map_err(|e| {
        use jsonwebtoken::errors::ErrorKind as K;
        let why = match e.kind() {
            K::InvalidSignature => "its signature is not the provider's".to_owned(),
            K::ExpiredSignature => "it has expired".to_owned(),
            K::ImmatureSignature => "it is not valid yet".to_owned(),
            K::InvalidIssuer => "it was issued by someone else".to_owned(),
            K::InvalidAudience => "it was issued for another audience".to_owned(),
            K::MissingRequiredClaim(c) => format!("it has no {c}"),
            other => format!("{other:?}"),
        };
        Checked::Invalid(why)
    })?;
    Ok(data.claims)
}

/// The signing keys of a key set: each RSA, EC or OKP key that reads as one and may sign (`use` absent or `sig`);
/// never a secret key.
pub(crate) fn read_keys(set: &Value) -> Vec<Jwk> {
    set.get("keys")
        .and_then(Value::as_array)
        .map(|keys| {
            keys.iter()
                .filter(|k| matches!(k.get("kty").and_then(Value::as_str), Some("RSA" | "EC" | "OKP")))
                .filter_map(|k| serde_json::from_value::<Jwk>(k.clone()).ok())
                .filter(|k| matches!(k.common.public_key_use, None | Some(PublicKeyUse::Signature)))
                .take(100)
                .collect()
        })
        .unwrap_or_default()
}

/// An issuer's key set, as it was last read.
#[derive(Debug, Default)]
pub(crate) struct KeySet {
    held: Mutex<Held>,
    /// One reading at a time: requests that come together wait for it, rather than each asking.
    reading: tokio::sync::Mutex<()>,
}

#[derive(Debug, Default)]
struct Held {
    keys: Option<(Arc<Vec<Jwk>>, u64)>,
    /// When the set was last read (or tried) out of turn: for a key not held, or after a failure.
    forced: u64,
}

impl KeySet {
    /// The keys at `url`: kept, or read again (`again`: a token names a key not held - at most once a minute). A set
    /// that cannot be read again is kept, and tried again a minute later.
    pub(crate) async fn get(&self, web: &Web, url: &str, again: bool) -> Result<Arc<Vec<Jwk>>, String> {
        if let Some(keys) = self.kept(again) {
            return Ok(keys);
        }
        let _one = self.reading.lock().await;
        // Another request may have read it meanwhile.
        if let Some(keys) = self.kept(again) {
            return Ok(keys);
        }
        let read = web.json(url, None).await.and_then(|set| {
            let keys = read_keys(&set);
            if keys.is_empty() {
                Err(format!(
                    "{} gives no key a token could be signed with",
                    host_of(url)
                ))
            } else {
                Ok(keys)
            }
        });
        let Ok(mut held) = self.held.lock() else {
            return Err("the key set cannot be kept".to_owned());
        };
        if again {
            held.forced = now();
        }
        match read {
            Ok(keys) => {
                let keys = Arc::new(keys);
                held.keys = Some((Arc::clone(&keys), now()));
                Ok(keys)
            }
            Err(e) => match held.keys.as_ref().map(|(keys, _)| Arc::clone(keys)) {
                Some(keys) => {
                    tracing::warn!(
                        why = e,
                        "a key set could not be read again: the keys read before are used, and it is tried again in \
                         a minute"
                    );
                    held.forced = now();
                    Ok(keys)
                }
                None => Err(e),
            },
        }
    }

    /// The keys held, if they need not be read now.
    fn kept(&self, again: bool) -> Option<Arc<Vec<Jwk>>> {
        let held = self.held.lock().ok()?;
        let (keys, at) = held.keys.as_ref()?;
        let recent = now() < held.forced.saturating_add(AGAIN);
        let young = now() < at.saturating_add(KEPT);
        // Not read again out of turn more than once a minute; nor, after a failure, before a minute has gone.
        ((young && !again) || recent).then(|| Arc::clone(keys))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    #[test]
    fn a_key_set_keeps_signing_keys_only() {
        let set = serde_json::json!({ "keys": [
            { "kty": "oct", "k": "c2VjcmV0", "kid": "h" },
            { "kty": "EC", "crv": "P-256", "use": "enc", "kid": "e",
              "x": "f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU", "y": "x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0" },
            { "kty": "EC", "crv": "P-256", "kid": "s",
              "x": "f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU", "y": "x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0" },
        ] });
        let keys = read_keys(&set);
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].common.key_id.as_deref(), Some("s"));
        assert!(read_keys(&serde_json::json!({ "nothing": [] })).is_empty());
    }
}
