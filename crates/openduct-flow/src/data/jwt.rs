// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! JSON Web Tokens (RFC 7519): signed with a key a credential holds, checked against it, or only read. HMAC with
//! SHA-256, -384 or -512 on a shared secret; RSA (PKCS #1 v1.5 or PSS), ECDSA on P-256 or P-384, and Ed25519 on a
//! private key (PEM, PKCS #8) to sign and its public key (PEM) to check - all on `ring`. A token whose header names
//! another algorithm than the step's, or none, is never taken.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use chrono::Utc;
use openduct_expr::{Record, Value};
use ring::signature::{self, KeyPair as _};
use ring::{hmac, rand::SystemRandom};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{PrivatePkcs1KeyDer, PrivatePkcs8KeyDer, SubjectPublicKeyInfoDer};
use serde_json::{Map, Value as Json};

use crate::apps::{Credential, MASK};

/// The longest token read, and the most a token's claims and header made into JSON may be.
pub(crate) const MAX_TOKEN: usize = 16 * 1024;
/// The most a check allows for clocks that differ.
pub(crate) const MAX_LEEWAY: std::time::Duration = std::time::Duration::from_secs(600);

/// What a JWT step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtAction {
    Sign,
    Verify,
    Decode,
}

/// A signature algorithm, as a token's header names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Algorithm {
    Hs256,
    Hs384,
    Hs512,
    Rs256,
    Rs384,
    Rs512,
    Ps256,
    Ps384,
    Ps512,
    Es256,
    Es384,
    EdDsa,
}

pub(crate) const ALGORITHMS: &str =
    "HS256, HS384, HS512, RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 or EdDSA";

impl Algorithm {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "HS256" => Self::Hs256,
            "HS384" => Self::Hs384,
            "HS512" => Self::Hs512,
            "RS256" => Self::Rs256,
            "RS384" => Self::Rs384,
            "RS512" => Self::Rs512,
            "PS256" => Self::Ps256,
            "PS384" => Self::Ps384,
            "PS512" => Self::Ps512,
            "ES256" => Self::Es256,
            "ES384" => Self::Es384,
            "EdDSA" => Self::EdDsa,
            _ => return None,
        })
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Hs256 => "HS256",
            Self::Hs384 => "HS384",
            Self::Hs512 => "HS512",
            Self::Rs256 => "RS256",
            Self::Rs384 => "RS384",
            Self::Rs512 => "RS512",
            Self::Ps256 => "PS256",
            Self::Ps384 => "PS384",
            Self::Ps512 => "PS512",
            Self::Es256 => "ES256",
            Self::Es384 => "ES384",
            Self::EdDsa => "EdDSA",
        }
    }

    fn hmac(self) -> Option<hmac::Algorithm> {
        match self {
            Self::Hs256 => Some(hmac::HMAC_SHA256),
            Self::Hs384 => Some(hmac::HMAC_SHA384),
            Self::Hs512 => Some(hmac::HMAC_SHA512),
            _ => None,
        }
    }

    fn rsa_signing(self) -> Option<&'static dyn signature::RsaEncoding> {
        match self {
            Self::Rs256 => Some(&signature::RSA_PKCS1_SHA256),
            Self::Rs384 => Some(&signature::RSA_PKCS1_SHA384),
            Self::Rs512 => Some(&signature::RSA_PKCS1_SHA512),
            Self::Ps256 => Some(&signature::RSA_PSS_SHA256),
            Self::Ps384 => Some(&signature::RSA_PSS_SHA384),
            Self::Ps512 => Some(&signature::RSA_PSS_SHA512),
            _ => None,
        }
    }

    fn checking(self) -> Option<&'static dyn signature::VerificationAlgorithm> {
        Some(match self {
            Self::Rs256 => &signature::RSA_PKCS1_2048_8192_SHA256,
            Self::Rs384 => &signature::RSA_PKCS1_2048_8192_SHA384,
            Self::Rs512 => &signature::RSA_PKCS1_2048_8192_SHA512,
            Self::Ps256 => &signature::RSA_PSS_2048_8192_SHA256,
            Self::Ps384 => &signature::RSA_PSS_2048_8192_SHA384,
            Self::Ps512 => &signature::RSA_PSS_2048_8192_SHA512,
            Self::Es256 => &signature::ECDSA_P256_SHA256_FIXED,
            Self::Es384 => &signature::ECDSA_P384_SHA384_FIXED,
            Self::EdDsa => &signature::ED25519,
            _ => return None,
        })
    }

    fn ecdsa(self) -> Option<&'static signature::EcdsaSigningAlgorithm> {
        match self {
            Self::Es256 => Some(&signature::ECDSA_P256_SHA256_FIXED_SIGNING),
            Self::Es384 => Some(&signature::ECDSA_P384_SHA384_FIXED_SIGNING),
            _ => None,
        }
    }
}

/// The credential's field, when it holds one a run may use: a test run's credential holds only `•••` for a secret.
fn field<'a>(credential: &'a Credential, name: &str) -> Option<&'a str> {
    credential
        .fields
        .get(name)
        .map(|v| v.trim())
        .filter(|v| !v.is_empty())
}

/// Whether a test run has only a stand-in for the field: its secret masked, or the credential not added yet.
fn stand_in(credential: &Credential, name: &str) -> bool {
    match field(credential, name) {
        Some(v) => v == MASK,
        None => credential.kind == "test",
    }
}

/// The field a key is read from for `alg`: `secret` for HMAC, `private_key` for the others.
fn key_field(alg: Algorithm) -> &'static str {
    if alg.hmac().is_some() {
        "secret"
    } else {
        "private_key"
    }
}

/// A PEM's DER: one item of the kind its label says, or why not.
fn private_der(pem: &str) -> Result<(Vec<u8>, bool), String> {
    if let Ok(der) = PrivatePkcs8KeyDer::from_pem_slice(pem.as_bytes()) {
        return Ok((der.secret_pkcs8_der().to_vec(), true));
    }
    if let Ok(der) = PrivatePkcs1KeyDer::from_pem_slice(pem.as_bytes()) {
        return Ok((der.secret_pkcs1_der().to_vec(), false));
    }
    Err("private_key: a PEM private key (BEGIN PRIVATE KEY, or BEGIN RSA PRIVATE KEY)".to_owned())
}

/// One DER item: its tag, what it holds, and what follows it.
fn der_item(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let tag = *bytes.first()?;
    let first = *bytes.get(1)?;
    let (length, head) = if first < 0x80 {
        (usize::from(first), 2)
    } else {
        let n = usize::from(first & 0x7f);
        if n == 0 || n > 4 {
            return None;
        }
        let mut length = 0usize;
        for b in bytes.get(2..2 + n)? {
            length = length.checked_mul(256)?.checked_add(usize::from(*b))?;
        }
        (length, 2 + n)
    };
    let end = head.checked_add(length)?;
    Some((tag, bytes.get(head..end)?, bytes.get(end..)?))
}

/// The key a SubjectPublicKeyInfo holds: what `ring` checks a signature with (an RSA key's PKCS #1, an EC point, an
/// Ed25519 key's 32 bytes).
fn public_of_spki(der: &[u8]) -> Option<Vec<u8>> {
    let (0x30, body, _) = der_item(der)? else {
        return None;
    };
    let (0x30, _, rest) = der_item(body)? else {
        return None;
    };
    let (0x03, bits, _) = der_item(rest)? else {
        return None;
    };
    bits.strip_prefix(&[0]).map(<[u8]>::to_vec)
}

/// The key a signature is checked with: the public key the credential holds, or the private key's own.
fn public_key(credential: &Credential, alg: Algorithm) -> Result<Vec<u8>, String> {
    if let Some(pem) = field(credential, "public_key") {
        if let Ok(der) = SubjectPublicKeyInfoDer::from_pem_slice(pem.as_bytes()) {
            return public_of_spki(der.as_ref()).ok_or_else(|| "public_key: not a public key".to_owned());
        }
        return Err("public_key: a PEM public key (BEGIN PUBLIC KEY)".to_owned());
    }
    let pem = field(credential, "private_key")
        .ok_or("the credential holds no public_key to check with (nor a private_key)")?;
    let (der, pkcs8) = private_der(pem)?;
    let rng = SystemRandom::new();
    let refused = || format!("private_key: not a key for {}", alg.name());
    Ok(match alg {
        Algorithm::Es256 | Algorithm::Es384 => {
            let ecdsa = alg.ecdsa().ok_or_else(refused)?;
            signature::EcdsaKeyPair::from_pkcs8(ecdsa, &der, &rng)
                .map_err(|_| refused())?
                .public_key()
                .as_ref()
                .to_vec()
        }
        Algorithm::EdDsa => signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der)
            .map_err(|_| refused())?
            .public_key()
            .as_ref()
            .to_vec(),
        _ => rsa_pair(&der, pkcs8)
            .map_err(|_| refused())?
            .public_key()
            .as_ref()
            .to_vec(),
    })
}

fn rsa_pair(der: &[u8], pkcs8: bool) -> Result<signature::RsaKeyPair, ring::error::KeyRejected> {
    if pkcs8 {
        signature::RsaKeyPair::from_pkcs8(der)
    } else {
        signature::RsaKeyPair::from_der(der)
    }
}

/// `data` signed with the credential's key, as `alg` signs.
fn signed(credential: &Credential, alg: Algorithm, data: &[u8]) -> Result<Vec<u8>, String> {
    if let Some(which) = alg.hmac() {
        let secret = field(credential, "secret").ok_or("the credential holds no secret to sign with")?;
        return Ok(hmac::sign(&hmac::Key::new(which, secret.as_bytes()), data)
            .as_ref()
            .to_vec());
    }
    let pem = field(credential, "private_key").ok_or("the credential holds no private_key to sign with")?;
    let (der, pkcs8) = private_der(pem)?;
    let rng = SystemRandom::new();
    let refused = || format!("private_key: not a key for {}", alg.name());
    if let Some(encoding) = alg.rsa_signing() {
        let pair = rsa_pair(&der, pkcs8).map_err(|_| refused())?;
        let mut out = vec![0u8; pair.public().modulus_len()];
        pair.sign(encoding, &rng, data, &mut out)
            .map_err(|_| "the key could not sign".to_owned())?;
        return Ok(out);
    }
    if let Some(ecdsa) = alg.ecdsa() {
        let pair = signature::EcdsaKeyPair::from_pkcs8(ecdsa, &der, &rng).map_err(|_| refused())?;
        return pair
            .sign(&rng, data)
            .map(|s| s.as_ref().to_vec())
            .map_err(|_| "the key could not sign".to_owned());
    }
    let pair = signature::Ed25519KeyPair::from_pkcs8_maybe_unchecked(&der).map_err(|_| refused())?;
    Ok(pair.sign(data).as_ref().to_vec())
}

fn checked(credential: &Credential, alg: Algorithm, data: &[u8], sig: &[u8]) -> Result<bool, String> {
    if let Some(which) = alg.hmac() {
        let secret = field(credential, "secret").ok_or("the credential holds no secret to check with")?;
        return Ok(hmac::verify(&hmac::Key::new(which, secret.as_bytes()), data, sig).is_ok());
    }
    let key = public_key(credential, alg)?;
    let checking = alg.checking().ok_or("not an algorithm with a public key")?;
    Ok(signature::UnparsedPublicKey::new(checking, key)
        .verify(data, sig)
        .is_ok())
}

/// A JWT made: its header (with `alg` and `typ`, and the fields given) and claims, signed. With a test run's
/// credential (its secret only `•••`) it is signed with that stand-in, and says so.
pub(crate) fn sign(
    credential: &Credential,
    alg: Algorithm,
    extra_header: &Map<String, Json>,
    mut claims: Map<String, Json>,
    expires_in: Option<std::time::Duration>,
) -> Result<(Value, Option<String>), String> {
    let now = Utc::now().timestamp();
    claims.entry("iat").or_insert_with(|| Json::from(now));
    if let Some(span) = expires_in {
        let seconds = i64::try_from(span.as_secs()).map_err(|_| "expires_in: too long")?;
        claims.insert("exp".to_owned(), Json::from(now.saturating_add(seconds)));
    }
    let mut header = Map::new();
    header.insert("alg".to_owned(), Json::from(alg.name()));
    header.insert("typ".to_owned(), Json::from("JWT"));
    for (k, v) in extra_header {
        if k == "alg" {
            return Err("header.alg: the step's algorithm says it".to_owned());
        }
        header.insert(k.clone(), v.clone());
    }
    let (header, claims) = (Json::Object(header), Json::Object(claims));
    let (h, c) = (header.to_string(), claims.to_string());
    if h.len() + c.len() > MAX_TOKEN {
        return Err(format!("a token of more than {} KiB", MAX_TOKEN / 1024));
    }
    let data = format!("{}.{}", B64URL.encode(h), B64URL.encode(c));
    // A test run reads no secret: its token has a stand-in signature, and says so.
    let test_run = stand_in(credential, key_field(alg));
    let signature = if test_run {
        b"stand-in signature".to_vec()
    } else {
        signed(credential, alg, data.as_bytes())?
    };
    let token = format!("{data}.{}", B64URL.encode(signature));
    let note = test_run.then(|| "a stand-in signature: a test run reads no secret".to_owned());
    let mut out = Record::new();
    out.insert("token".to_owned(), Value::text(token));
    out.insert("header".to_owned(), Value::from_json(&header));
    out.insert("claims".to_owned(), Value::from_json(&claims));
    Ok((Value::record(out), note))
}

/// A token's three parts: its header and claims read, the signed text, and the signature's bytes.
struct Parts {
    header: Json,
    claims: Json,
    data: String,
    signature: Vec<u8>,
}

fn parts(token: &str) -> Result<Parts, String> {
    let token = token.trim();
    let token = token
        .get(..7)
        .filter(|p| p.eq_ignore_ascii_case("bearer "))
        .map_or(token, |_| token.get(7..).unwrap_or_default().trim());
    if token.len() > MAX_TOKEN {
        return Err(format!("a token of more than {} KiB", MAX_TOKEN / 1024));
    }
    let pieces: Vec<&str> = token.split('.').collect();
    let [h, c, s] = pieces[..] else {
        return Err("not a JWT: three parts, separated by dots".to_owned());
    };
    let read = |part: &str, what: &str| -> Result<Json, String> {
        let bytes = B64URL
            .decode(part.trim_end_matches('='))
            .map_err(|_| format!("not a JWT: its {what} is not Base64url"))?;
        match serde_json::from_slice::<Json>(&bytes) {
            Ok(j @ Json::Object(_)) => Ok(j),
            _ => Err(format!("not a JWT: its {what} is not a JSON object")),
        }
    };
    Ok(Parts {
        header: read(h, "header")?,
        claims: read(c, "claims")?,
        data: format!("{h}.{c}"),
        signature: B64URL
            .decode(s.trim_end_matches('='))
            .map_err(|_| "not a JWT: its signature is not Base64url".to_owned())?,
    })
}

/// A token's header and claims, read and not checked.
pub(crate) fn decode(token: &str) -> Result<Value, String> {
    let p = parts(token)?;
    let mut out = Record::new();
    out.insert("header".to_owned(), Value::from_json(&p.header));
    out.insert("claims".to_owned(), Value::from_json(&p.claims));
    Ok(Value::record(out))
}

/// What a check asks of a token beside its signature.
#[derive(Debug, Clone, Default)]
pub(crate) struct Expected {
    pub issuer: Option<String>,
    pub audience: Option<String>,
    pub leeway: std::time::Duration,
}

/// A time in seconds that has a fraction, as whole seconds (within the times a token can hold).
fn whole_seconds(f: f64) -> Option<i64> {
    // Within ±2^53, where an f64 holds every whole number: the cast is exact.
    #[allow(clippy::cast_possible_truncation)]
    (f.is_finite() && f.abs() < 9_007_199_254_740_992.0).then(|| f.trunc() as i64)
}

/// Why a token is not to be taken, or none: its algorithm, signature, times, issuer and audience.
fn problem(
    p: &Parts,
    credential: &Credential,
    alg: Algorithm,
    expected: &Expected,
    now: i64,
) -> Result<Option<String>, String> {
    let named = p.header.get("alg").and_then(Json::as_str).unwrap_or("none");
    if named != alg.name() {
        return Ok(Some(format!("it is signed with {named}, not {}", alg.name())));
    }
    if !checked(credential, alg, p.data.as_bytes(), &p.signature)? {
        return Ok(Some("its signature does not match the key".to_owned()));
    }
    let leeway = i64::try_from(expected.leeway.as_secs()).unwrap_or(0);
    let time = |name: &str| -> Result<Option<i64>, String> {
        match p.claims.get(name) {
            None | Some(Json::Null) => Ok(None),
            Some(Json::Number(n)) => Ok(n.as_i64().or_else(|| n.as_f64().and_then(whole_seconds))),
            Some(_) => Err(format!("its {name} is not a time in seconds")),
        }
    };
    match time("exp") {
        Ok(Some(exp)) if now > exp.saturating_add(leeway) => return Ok(Some("it has expired".to_owned())),
        Err(e) => return Ok(Some(e)),
        _ => {}
    }
    match time("nbf") {
        Ok(Some(nbf)) if now < nbf.saturating_sub(leeway) => {
            return Ok(Some("it is not valid yet".to_owned()));
        }
        Err(e) => return Ok(Some(e)),
        _ => {}
    }
    if let Some(issuer) = &expected.issuer
        && p.claims.get("iss").and_then(Json::as_str) != Some(issuer.as_str())
    {
        return Ok(Some(format!("its issuer is not {issuer}")));
    }
    if let Some(audience) = &expected.audience {
        let ok = match p.claims.get("aud") {
            Some(Json::String(a)) => a == audience,
            Some(Json::Array(all)) => all.iter().any(|a| a.as_str() == Some(audience.as_str())),
            _ => false,
        };
        if !ok {
            return Ok(Some(format!("its audience is not {audience}")));
        }
    }
    Ok(None)
}

/// A token checked: `{valid, reason, header, claims}` - a token that is not to be taken is `valid: false` with the
/// reason, not a failed step. A test run's credential (its secret only `•••`) cannot check: the token is read, and
/// `valid` is blank.
pub(crate) fn verify(
    token: &str,
    credential: &Credential,
    alg: Algorithm,
    expected: &Expected,
) -> Result<(Value, Option<String>), String> {
    let mut out = Record::new();
    let p = match parts(token) {
        Ok(p) => p,
        Err(why) => {
            out.insert("valid".to_owned(), Value::Bool(false));
            out.insert("reason".to_owned(), Value::text(why));
            return Ok((Value::record(out), None));
        }
    };
    let cannot = if alg.hmac().is_some() {
        stand_in(credential, "secret")
    } else {
        field(credential, "public_key").is_none() && stand_in(credential, "private_key")
    };
    let mut note = None;
    if cannot {
        out.insert("valid".to_owned(), Value::Null);
        note = Some("not checked: a test run reads no secret".to_owned());
    } else {
        let why = problem(&p, credential, alg, expected, Utc::now().timestamp())?;
        out.insert("valid".to_owned(), Value::Bool(why.is_none()));
        if let Some(why) = why {
            out.insert("reason".to_owned(), Value::text(why));
        }
    }
    out.insert("header".to_owned(), Value::from_json(&p.header));
    out.insert("claims".to_owned(), Value::from_json(&p.claims));
    Ok((Value::record(out), note))
}

#[cfg(test)]
#[path = "jwt_tests.rs"]
mod tests;
