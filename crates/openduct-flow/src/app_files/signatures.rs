// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The ways a delivery is signed beside a shared secret's HMAC: with the app's private key, checked with the public
//! key the credential holds (ECDSA on P-256, RSA), and as a signed token (a JWT, HS256). All with `ring`; a key is
//! read from PEM or Base64, whichever the app hands out.

use base64::Engine as _;
use ring::{hmac, signature};

use super::hook::{Refused, refused};

const NOT_FROM_THE_APP: &str =
    "the delivery's signature does not match: it was not sent by the app, or the key is another";

/// One piece of DER: its tag, what it holds, and what follows it.
fn piece(der: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = der.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > 4 {
            return None;
        }
        let digits = rest.get(..count)?;
        let length = digits.iter().fold(0usize, |n, b| (n << 8) | usize::from(*b));
        (length, rest.get(count..)?)
    };
    Some((tag, rest.get(..length)?, rest.get(length..)?))
}

/// A public key as an app hands it out - PEM, or Base64 alone - as DER.
fn der_of(key: &str) -> Option<Vec<u8>> {
    let body: String = key
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("-----"))
        .collect();
    if body.is_empty() || body.len() > 8192 {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(body).ok()
}

/// The key inside a SubjectPublicKeyInfo: what its bit string holds.
fn inside_spki(der: &[u8]) -> Option<&[u8]> {
    let (0x30, inner, _) = piece(der)? else {
        return None;
    };
    let (0x30, _algorithm, rest) = piece(inner)? else {
        return None;
    };
    let (0x03, bits, _) = piece(rest)? else {
        return None;
    };
    match bits.split_first() {
        Some((0, key)) => Some(key),
        _ => None,
    }
}

fn no_key() -> Refused {
    refused(
        500,
        "the credential's public key does not read: PEM, or Base64, as the app gives it",
    )
}

/// ECDSA on P-256 with SHA-256, the signature in ASN.1 (as SendGrid signs): the key a SubjectPublicKeyInfo.
pub(super) fn ecdsa_p256(public_key: &str, message: &[u8], signatures: &[Vec<u8>]) -> Result<(), Refused> {
    let der = der_of(public_key).ok_or_else(no_key)?;
    let point = inside_spki(&der).filter(|p| p.len() == 65).ok_or_else(no_key)?;
    let key = signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, point);
    if signatures.iter().any(|s| key.verify(message, s).is_ok()) {
        Ok(())
    } else {
        Err(refused(401, NOT_FROM_THE_APP))
    }
}

/// RSA (PKCS#1 v1.5) with SHA-256, or SHA-1 where an app still signs with it: the key a SubjectPublicKeyInfo
/// (`BEGIN PUBLIC KEY`) or the RSA key alone (`BEGIN RSA PUBLIC KEY`), of 2048 bits or more.
pub(super) fn rsa(
    public_key: &str,
    sha1: bool,
    message: &[u8],
    signatures: &[Vec<u8>],
) -> Result<(), Refused> {
    let der = der_of(public_key).ok_or_else(no_key)?;
    // The RSA key alone is a sequence of two numbers; inside a SubjectPublicKeyInfo it is what the bit string holds.
    let alone = matches!(piece(&der), Some((0x30, inner, _)) if matches!(piece(inner), Some((0x02, _, _))));
    let key = if alone {
        der.as_slice()
    } else {
        inside_spki(&der).ok_or_else(no_key)?
    };
    let algorithm: &dyn signature::VerificationAlgorithm = if sha1 {
        &signature::RSA_PKCS1_2048_8192_SHA1_FOR_LEGACY_USE_ONLY
    } else {
        &signature::RSA_PKCS1_2048_8192_SHA256
    };
    let key = signature::UnparsedPublicKey::new(algorithm, key);
    if signatures.iter().any(|s| key.verify(message, s).is_ok()) {
        Ok(())
    } else {
        Err(refused(401, NOT_FROM_THE_APP))
    }
}

/// A JWT signed with the shared secret (HS256), as an app sends one for its deliveries: its signature, that it
/// names HS256 and no other way of signing, and - when it carries them - that it has begun and has not run out,
/// give or take `tolerance_ms`. What its claims say is the trigger's own to read.
pub(super) fn jwt_hs256(key: &[u8], token: &str, now_ms: i64, tolerance_ms: i64) -> Result<(), Refused> {
    let not_a_token = || refused(401, "the delivery's token is not a signed token (a JWT)");
    let mut parts = token.trim().split('.');
    let (Some(head), Some(claims), Some(signed), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(not_a_token());
    };
    if token.len() > 16 * 1024 {
        return Err(not_a_token());
    }
    let decode =
        |part: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(part.trim_end_matches('='));
    let head_json: serde_json::Value = decode(head)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(not_a_token)?;
    if head_json.get("alg").and_then(serde_json::Value::as_str) != Some("HS256") {
        return Err(refused(
            401,
            "the delivery's token is not signed the way the app signs (HS256)",
        ));
    }
    let signature = decode(signed).map_err(|_| not_a_token())?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let message = format!("{head}.{claims}");
    if hmac::verify(&key, message.as_bytes(), &signature).is_err() {
        return Err(refused(401, NOT_FROM_THE_APP));
    }
    let claims: serde_json::Value = decode(claims)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(not_a_token)?;
    let seconds = |name: &str| claims.get(name).and_then(serde_json::Value::as_f64);
    #[allow(clippy::cast_possible_truncation)] // a time in seconds
    let ms = |s: f64| (s * 1000.0) as i64;
    if seconds("exp").is_some_and(|exp| now_ms > ms(exp).saturating_add(tolerance_ms)) {
        return Err(refused(401, "the delivery's token has run out: it is not run"));
    }
    if seconds("nbf").is_some_and(|nbf| now_ms < ms(nbf).saturating_sub(tolerance_ms)) {
        return Err(refused(
            401,
            "the delivery's token is not yet good: it is not run",
        ));
    }
    Ok(())
}
