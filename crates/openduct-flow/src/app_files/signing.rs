// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A delivery's signature, checked as the trigger's definition says the app signs: which header it comes in (one
//! signature, several of them, or names and values), what was signed - the body, the time, the address, the method,
//! another header's value, a value of the query or of the body, a form's fields - and the key the secret is: a shared
//! secret's HMAC here, the app's own key or a signed token in `signatures`. A delivery with no
//! signature, one that matches none it carries, one that lacks a part of what is signed, and one older (or later)
//! than the trigger allows are refused.

use base64::Engine as _;
use ring::hmac;

use openduct_expr::Env;

use super::hook::{Delivery, Refused, header, refused, same};
use super::triggers::{Algorithm, Hook, SecretEncoding, Signature, Signed, TimeUnit};

/// The most signatures (or names and values) read from one header.
const MOST_ENTRIES: usize = 20;

/// When a delivery was signed, in milliseconds since 1970.
fn time_of(text: &str, unit: TimeUnit) -> Option<i64> {
    let text = text.trim();
    match unit {
        TimeUnit::Seconds => text.parse::<i64>().ok()?.checked_mul(1000),
        TimeUnit::Milliseconds => text.parse::<i64>().ok(),
        TimeUnit::Text => chrono::DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|t| t.timestamp_millis()),
    }
}

fn decode(text: &str, base64: bool) -> Option<Vec<u8>> {
    let text = text.trim();
    if base64 {
        base64::engine::general_purpose::STANDARD
            .decode(text)
            .ok()
            .or_else(|| base64::engine::general_purpose::URL_SAFE.decode(text).ok())
    } else {
        if !text.len().is_multiple_of(2) || text.len() > 2048 {
            return None;
        }
        (0..text.len())
            .step_by(2)
            .map(|i| text.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
            .collect()
    }
}

/// The names and values of a form or a query, decoded, in the order sent.
fn fields(text: &str) -> Vec<(String, String)> {
    reqwest::Url::parse(&format!("http://form/?{text}"))
        .map(|u| {
            u.query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// The key the HMAC is made with: the secret's own bytes, or - for an app that gives it written as hex or Base64 -
/// the bytes it stands for, what comes before them (`whsec_`) taken off.
fn key_of(s: &Signature, secret: &str) -> Result<Vec<u8>, Refused> {
    let secret = secret.trim();
    let bare = secret.strip_prefix(s.secret_prefix.as_str()).unwrap_or(secret);
    let (decoded, written) = match s.secret_encoding {
        SecretEncoding::Text => return Ok(bare.as_bytes().to_vec()),
        SecretEncoding::Hex => (decode(bare, false), "hexadecimal"),
        SecretEncoding::Base64 => (decode(bare, true), "Base64"),
    };
    decoded.filter(|k| !k.is_empty()).ok_or_else(|| {
        refused(
            500,
            format!("the credential's signing secret is not written as {written}"),
        )
    })
}

/// The signatures the header holds, and the time it gives when it holds names and values.
fn given<'a>(s: &Signature, held: &'a str) -> (Vec<&'a str>, Option<&'a str>) {
    let mut signatures: Vec<&str> = Vec::new();
    let mut time = None;
    match (&s.pairs, s.separator) {
        (Some((signature, time_name)), separator) => {
            for pair in held.split(separator.unwrap_or(',')).take(MOST_ENTRIES) {
                let Some((k, v)) = pair.trim().split_once('=') else {
                    continue;
                };
                if k == signature {
                    signatures.push(v);
                } else if time_name.as_deref() == Some(k) {
                    time = Some(v);
                }
            }
        }
        // Several signatures in one header (a secret being changed, a scheme's versions): each that is written as
        // the trigger's are - with what comes before one - is tried; the others are another scheme's.
        (None, Some(separator)) => signatures.extend(
            held.split(separator)
                .take(MOST_ENTRIES)
                .filter_map(|entry| entry.trim().strip_prefix(s.prefix.as_str()))
                .filter(|entry| !entry.is_empty()),
        ),
        (None, None) => signatures.extend(held.trim().strip_prefix(s.prefix.as_str())),
    }
    (signatures, time)
}

/// What was signed, part by part. A part the delivery does not carry is said: nothing was signed without it.
fn message(
    s: &Signature,
    d: &Delivery<'_>,
    time: Option<&str>,
    secret: &str,
    env: &Env<'_>,
) -> Result<Vec<u8>, Refused> {
    let mut message: Vec<u8> = Vec::with_capacity(d.body.len() + 64);
    for part in &s.signed {
        match part {
            Signed::Text(t) => message.extend_from_slice(t.as_bytes()),
            Signed::Body => message.extend_from_slice(d.body),
            Signed::BodyBase64 => {
                message.extend_from_slice(
                    base64::engine::general_purpose::STANDARD
                        .encode(d.body)
                        .as_bytes(),
                );
            }
            Signed::Secret => message.extend_from_slice(secret.trim().as_bytes()),
            Signed::Time => message.extend_from_slice(time.unwrap_or_default().trim().as_bytes()),
            Signed::Address => message.extend_from_slice(d.address.as_bytes()),
            Signed::Method => message.extend_from_slice(d.method.as_bytes()),
            Signed::Header(name) => {
                let value = header(d, name).ok_or_else(|| {
                    refused(
                        401,
                        format!("the delivery has no {name} header, which its signature covers"),
                    )
                })?;
                message.extend_from_slice(value.trim().as_bytes());
            }
            // A value the body carries (a time, an id the app signs beside its token).
            Signed::Field(at) => {
                let read = s.fields.get(*at).and_then(|f| f.evaluate(env).ok());
                message.extend_from_slice(
                    read.as_ref()
                        .map(crate::template::as_text)
                        .unwrap_or_default()
                        .as_bytes(),
                );
            }
            Signed::Query(name) => {
                let value = fields(d.query)
                    .into_iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v)
                    .ok_or_else(|| {
                        refused(
                            401,
                            format!("the delivery's address has no {name}, which its signature covers"),
                        )
                    })?;
                message.extend_from_slice(value.as_bytes());
            }
            // A form's fields by their names (those of one name in the order sent), each name then its value.
            Signed::Form => {
                if !d.content_type.starts_with("application/x-www-form-urlencoded") {
                    return Err(refused(
                        401,
                        "the delivery is not a form, whose fields its signature covers",
                    ));
                }
                let mut sent = fields(&String::from_utf8_lossy(d.body));
                sent.sort_by(|a, b| a.0.cmp(&b.0));
                for (k, v) in sent {
                    message.extend_from_slice(k.as_bytes());
                    message.extend_from_slice(v.as_bytes());
                }
            }
        }
    }
    Ok(message)
}

/// Checks a delivery's signature with `secret`: refused when there is none, it does not match, or (for a signature
/// that carries its time) it is older, or later, than the trigger allows.
pub(super) fn signed(
    hook: &Hook,
    secret: &str,
    d: &Delivery<'_>,
    now_ms: i64,
    env: &Env<'_>,
) -> Result<(), Refused> {
    let s = &hook.signature;
    // The signature: in its header, or - for an app that signs so - where the body carries it.
    let from_body = s.in_body.as_ref().map(|at| {
        at.evaluate(env)
            .map(|v| crate::template::as_text(&v))
            .unwrap_or_default()
    });
    let held = match &from_body {
        Some(carried) => Some(carried.as_str())
            .filter(|g| !g.trim().is_empty())
            .ok_or_else(|| {
                refused(
                    401,
                    "the delivery is not signed: its body carries no signature where the app puts it",
                )
            })?,
        None => header(d, &s.header)
            .filter(|g| !g.trim().is_empty())
            .ok_or_else(|| {
                refused(
                    401,
                    format!("the delivery is not signed: it has no {} header", s.header),
                )
            })?,
    };
    if s.algorithm == Algorithm::Token {
        return if same(held.trim().as_bytes(), secret.as_bytes()) {
            Ok(())
        } else {
            Err(refused(401, "the delivery's token is wrong"))
        };
    }
    let (signatures, paired_time) = given(s, held);
    let time = paired_time.or_else(|| s.time_header.as_deref().and_then(|h| header(d, h)));
    if signatures.is_empty() {
        return Err(refused(
            401,
            format!("the {} header holds no signature", s.header),
        ));
    }
    let carries_time = s.time_header.is_some() || s.pairs.as_ref().is_some_and(|(_, t)| t.is_some());
    if carries_time {
        let at = time
            .and_then(|t| time_of(t, s.time_unit))
            .ok_or_else(|| refused(401, "the delivery does not say when it was signed"))?;
        let tolerance = i64::try_from(s.tolerance.as_millis()).unwrap_or(i64::MAX);
        if (now_ms - at).abs() > tolerance {
            return Err(refused(
                401,
                "the delivery was signed too long ago (or is not yet due): it is not run",
            ));
        }
    }
    let message = message(s, d, time, secret, env)?;
    // messaging: Discord signs with Ed25519; the secret field holds its public key, in hex.
    if s.algorithm == Algorithm::Ed25519 {
        return ed25519(secret, &message, &signatures, s.base64);
    }
    // Signed with the app's own key, or as a token: checked by `signatures`.
    let decoded = || -> Vec<Vec<u8>> { signatures.iter().filter_map(|g| decode(g, s.base64)).collect() };
    match s.algorithm {
        Algorithm::EcdsaP256 => return super::signatures::ecdsa_p256(secret, &message, &decoded()),
        Algorithm::RsaSha256 | Algorithm::RsaSha1 => {
            return super::signatures::rsa(secret, s.algorithm == Algorithm::RsaSha1, &message, &decoded());
        }
        Algorithm::JwtHs256 => {
            let tolerance = i64::try_from(s.tolerance.as_millis()).unwrap_or(i64::MAX);
            let token = signatures.first().copied().unwrap_or_default();
            return super::signatures::jwt_hs256(&key_of(s, secret)?, token, now_ms, tolerance);
        }
        Algorithm::HmacMd5 | Algorithm::Sha1 | Algorithm::Sha256 => {
            return super::digests::check(s.algorithm, &key_of(s, secret)?, &message, &decoded());
        }
        _ => {}
    }
    let algorithm = match s.algorithm {
        Algorithm::HmacSha1 => hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
        Algorithm::HmacSha512 => hmac::HMAC_SHA512,
        _ => hmac::HMAC_SHA256,
    };
    let key = hmac::Key::new(algorithm, &key_of(s, secret)?);
    let matches = signatures
        .iter()
        .filter_map(|g| decode(g, s.base64))
        .any(|tag| hmac::verify(&key, &message, &tag).is_ok());
    if matches {
        Ok(())
    } else {
        Err(refused(
            401,
            "the delivery's signature does not match: it was not sent by the app, or the secret is another",
        ))
    }
}

// messaging
/// An Ed25519 signature (RFC 8032) of `message` by the key `public_key` (hex): one of `signatures` must be it.
fn ed25519(public_key: &str, message: &[u8], signatures: &[&str], base64: bool) -> Result<(), Refused> {
    let key = decode(public_key, false)
        .filter(|k| k.len() == 32)
        .ok_or_else(|| refused(500, "the credential's public key is not 64 hexadecimal digits"))?;
    let key = ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key);
    let matches = signatures
        .iter()
        .filter_map(|g| decode(g, base64))
        .any(|sig| key.verify(message, &sig).is_ok());
    if matches {
        Ok(())
    } else {
        Err(refused(
            401,
            "the delivery's signature does not match: it was not sent by the app, or the public key is another",
        ))
    }
}
