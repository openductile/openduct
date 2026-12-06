// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook's `signature:` as an app's definition writes it, read into the [`Signature`] a delivery is checked
//! against: its algorithm, where the signature comes, what is signed, and how the secret is written.

use std::time::Duration;

use openduct_expr::Compiled;
use serde::Deserialize;

use super::triggers::{
    Algorithm, MOST_TOLERANCE, SecretEncoding, Signature, Signed, TOLERANCE, TimeUnit, duration_of, optional,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SignatureFile {
    #[serde(default)] // messaging: a secret carried in the body comes in no header
    header: String,
    #[serde(default)]
    algorithm: Option<String>,
    #[serde(default)]
    encoding: Option<String>,
    #[serde(default)]
    prefix: String,
    #[serde(default)]
    pairs: Option<PairsFile>,
    #[serde(default)]
    time_header: Option<String>,
    #[serde(default)]
    time_unit: Option<String>,
    #[serde(default)]
    signed: Option<String>,
    #[serde(default)]
    tolerance: Option<String>,
    /// messaging: where in the body the secret is, for `algorithm: body_token`.
    #[serde(default)]
    token: Option<String>,
    /// How the secret is written, when it is the key of an HMAC: as it is (the default), or `hex`.
    #[serde(default)]
    key_encoding: Option<String>,
    /// Where in the body the signature is, when it comes there and not in a header.
    #[serde(default)]
    signature_field: Option<String>,
    /// What separates several signatures in the header, or its names and values.
    #[serde(default)]
    separator: Option<String>,
    /// How the secret is written, when the key is the bytes it stands for; and what comes before them.
    #[serde(default)]
    secret_encoding: Option<String>,
    #[serde(default)]
    secret_prefix: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PairsFile {
    signature: String,
    #[serde(default)]
    time: Option<String>,
}

fn header_name(name: &str, at: &str) -> Result<String, String> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.is_empty() || lower.len() > 100 || !lower.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(format!("{at}: {name:?} is not a header's name"));
    }
    Ok(lower)
}

pub(super) fn signature_of(s: SignatureFile, at: &str) -> Result<Signature, String> {
    let algorithm = match s.algorithm.as_deref() {
        None | Some("hmac_sha256") => Algorithm::HmacSha256,
        Some("hmac_sha1") => Algorithm::HmacSha1,
        Some("token") => Algorithm::Token,
        Some("ed25519") => Algorithm::Ed25519,      // messaging
        Some("body_token") => Algorithm::BodyToken, // messaging
        Some("hmac_sha512") => Algorithm::HmacSha512,
        Some("ecdsa_p256_sha256") => Algorithm::EcdsaP256,
        Some("rsa_sha256") => Algorithm::RsaSha256,
        Some("rsa_sha1") => Algorithm::RsaSha1,
        Some("jwt_hs256") => Algorithm::JwtHs256,
        Some("hmac_md5") => Algorithm::HmacMd5,
        Some("sha1") => Algorithm::Sha1,
        Some("sha256") => Algorithm::Sha256,
        Some(other) => {
            return Err(format!(
                "{at}.algorithm: hmac_sha256, hmac_sha1, hmac_sha512, hmac_md5, sha256, sha1, ed25519, \
                 ecdsa_p256_sha256, rsa_sha256, rsa_sha1, jwt_hs256, token or body_token, not {other:?}"
            ));
        }
    };
    // messaging: a secret in the body is found by an expression, and comes in no header.
    let token = optional(s.token.as_ref(), &format!("{at}.token"))?;
    if (algorithm == Algorithm::BodyToken) != token.is_some() {
        return Err(format!(
            "{at}.token: where the body carries the secret, for body_token (and only for it)"
        ));
    }
    let (separator, secret_encoding) = (separator_of(&s, at)?, secret_encoding_of(&s, algorithm, at)?);
    if algorithm == Algorithm::BodyToken {
        if !s.header.is_empty()
            || s.pairs.is_some()
            || s.time_header.is_some()
            || s.signed.is_some()
            || separator.is_some()
        {
            return Err(format!("{at}: a body_token signature is the token alone"));
        }
        return Ok(Signature {
            header: String::new(),
            algorithm,
            base64: false,
            prefix: String::new(),
            pairs: None,
            time_header: None,
            time_unit: TimeUnit::Seconds,
            signed: Vec::new(),
            tolerance: TOLERANCE,
            token,
            in_body: None,
            fields: Vec::new(),
            separator: None,
            secret_encoding,
            secret_prefix: String::new(),
        });
    }
    let in_body = optional(s.signature_field.as_ref(), &format!("{at}.signature_field"))?;
    if in_body.is_some() && (!s.header.is_empty() || s.pairs.is_some() || algorithm == Algorithm::Token) {
        return Err(format!(
            "{at}.signature_field: the signature comes in the body or in a header, not both"
        ));
    }
    let base64 = match s.encoding.as_deref() {
        None | Some("hex") => false,
        Some("base64") => true,
        Some(other) => return Err(format!("{at}.encoding: hex or base64, not {other:?}")),
    };
    let time_unit = match s.time_unit.as_deref() {
        None | Some("seconds") => TimeUnit::Seconds,
        Some("milliseconds") => TimeUnit::Milliseconds,
        Some("text") => TimeUnit::Text,
        Some(other) => {
            return Err(format!(
                "{at}.time_unit: seconds, milliseconds or text, not {other:?}"
            ));
        }
    };
    let pairs = s.pairs.map(|p| (p.signature, p.time));
    let has_time = s.time_header.is_some() || pairs.as_ref().is_some_and(|(_, t)| t.is_some());
    let (signed, fields) = signed_parts(s.signed.as_deref().unwrap_or("{body}"), &format!("{at}.signed"))?;
    if algorithm == Algorithm::JwtHs256 && s.signed.is_some() {
        return Err(format!("{at}.signed: a signed token signs itself"));
    }
    if signed.contains(&Signed::Time) && !has_time {
        return Err(format!("{at}.signed: names {{time}}, and no header gives one"));
    }
    // A plain digest proves nothing unless the secret is in what it digests; nothing else puts the secret there.
    let digest = matches!(algorithm, Algorithm::Sha1 | Algorithm::Sha256);
    if digest != signed.contains(&Signed::Secret) {
        return Err(format!(
            "{at}.signed: {{secret}} is in what a sha1 or sha256 digest is of, and only there"
        ));
    }
    if algorithm == Algorithm::Token
        && (pairs.is_some() || has_time || s.signed.is_some() || separator.is_some())
    {
        return Err(format!("{at}: a token signature is the header alone"));
    }
    Ok(Signature {
        header: if in_body.is_some() {
            String::new()
        } else {
            header_name(&s.header, &format!("{at}.header"))?
        },
        algorithm,
        base64,
        prefix: s.prefix,
        pairs,
        time_header: s
            .time_header
            .map(|t| header_name(&t, &format!("{at}.time_header")))
            .transpose()?,
        time_unit,
        signed,
        tolerance: match s.tolerance {
            Some(t) => duration_of(
                &t,
                &format!("{at}.tolerance"),
                Duration::from_secs(1),
                MOST_TOLERANCE,
            )?,
            None => TOLERANCE,
        },
        token: None, // messaging
        in_body,
        fields,
        separator,
        secret_encoding,
        secret_prefix: s.secret_prefix,
    })
}

/// Whether `name` may be a query parameter's: letters, digits and `. _ - [ ]`, at most 100.
fn query_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '[' | ']'))
}

/// What separates the header's signatures: a comma, a semicolon or a space.
fn separator_of(s: &SignatureFile, at: &str) -> Result<Option<char>, String> {
    match s.separator.as_deref() {
        None => Ok(None),
        Some(",") => Ok(Some(',')),
        Some(";") => Ok(Some(';')),
        Some(" ") => Ok(Some(' ')),
        Some(other) => Err(format!(
            "{at}.separator: \",\", \";\" or \" \" (a space), not {other:?}"
        )),
    }
}

/// How the secret is written; only a key made of it (an HMAC's) can be the bytes it stands for.
fn secret_encoding_of(s: &SignatureFile, algorithm: Algorithm, at: &str) -> Result<SecretEncoding, String> {
    let keyed = matches!(
        algorithm,
        Algorithm::HmacSha256
            | Algorithm::HmacSha1
            | Algorithm::HmacSha512
            | Algorithm::HmacMd5
            | Algorithm::JwtHs256
    );
    // `key_encoding: hex` is another way of writing `secret_encoding: hex`.
    let written = match (s.secret_encoding.as_deref(), s.key_encoding.as_deref()) {
        (given, None | Some("text")) => given,
        (None | Some("hex"), Some("hex")) if keyed => Some("hex"),
        (None | Some("hex"), Some("hex")) => return Err(format!("{at}.key_encoding: for an HMAC's secret")),
        (Some(_), Some("hex")) => {
            return Err(format!(
                "{at}.key_encoding: says hex, and secret_encoding says otherwise"
            ));
        }
        (_, Some(other)) => return Err(format!("{at}.key_encoding: text or hex, not {other:?}")),
    };
    let encoding = match written {
        None | Some("text") => SecretEncoding::Text,
        Some("hex") => SecretEncoding::Hex,
        Some("base64") => SecretEncoding::Base64,
        Some(other) => {
            return Err(format!(
                "{at}.secret_encoding: text, hex or base64, not {other:?}"
            ));
        }
    };
    if !keyed && (encoding != SecretEncoding::Text || !s.secret_prefix.is_empty()) {
        return Err(format!(
            "{at}.secret_encoding: how an HMAC's key is written: this signature has no such key"
        ));
    }
    if s.secret_prefix.len() > 20 {
        return Err(format!("{at}.secret_prefix: at most 20 characters"));
    }
    Ok(encoding)
}

/// `{time}.{body}` as its parts: text, and the delivery's body, time, address and method.
fn signed_parts(source: &str, at: &str) -> Result<(Vec<Signed>, Vec<Compiled>), String> {
    let mut parts = Vec::new();
    let mut fields = Vec::new();
    let mut rest = source;
    while let Some(open) = rest.find('{') {
        if open > 0 {
            parts.push(Signed::Text(rest.get(..open).unwrap_or_default().to_owned()));
        }
        let after = rest.get(open + 1..).unwrap_or_default();
        let close = after
            .find('}')
            .ok_or_else(|| format!("{at}: a {{ with no }} after it"))?;
        parts.push(match after.get(..close).unwrap_or_default() {
            "body" => Signed::Body,
            "time" => Signed::Time,
            "address" => Signed::Address,
            "method" => Signed::Method,
            "form" => Signed::Form,
            "body_base64" => Signed::BodyBase64,
            "secret" => Signed::Secret,
            // A header is named `header.<name>` or `header:<name>`.
            other => match (
                other
                    .strip_prefix("header.")
                    .or_else(|| other.strip_prefix("header:")),
                other.strip_prefix("query."),
                other.strip_prefix("field:"),
            ) {
                (Some(name), _, _) => Signed::Header(header_name(name, at)?),
                (None, Some(name), _) if query_name(name) => Signed::Query(name.to_owned()),
                (None, None, Some(expression)) if fields.len() < 20 => {
                    fields.push(
                        openduct_expr::compile(openduct_expr::DEFAULT, expression)
                            .map_err(|e| format!("{at}: {{field:{expression}}}: {e}"))?,
                    );
                    Signed::Field(fields.len() - 1)
                }
                _ => {
                    return Err(format!(
                        "{at}: {{{other}}} is not body, body_base64, time, address, method, form, secret, \
                         header.<name>, query.<name> or field:<expression>"
                    ));
                }
            },
        });
        rest = after.get(close + 1..).unwrap_or_default();
    }
    if !rest.is_empty() {
        parts.push(Signed::Text(rest.to_owned()));
    }
    Ok((parts, fields))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn what_is_signed_reads_into_its_parts() {
        assert_eq!(
            signed_parts("v0:{time}:{body}", "s").unwrap().0,
            [
                Signed::Text("v0:".into()),
                Signed::Time,
                Signed::Text(":".into()),
                Signed::Body
            ]
        );
        assert_eq!(
            signed_parts("{address}{body}", "s").unwrap().0,
            [Signed::Address, Signed::Body]
        );
        let (parts, fields) =
            signed_parts("{header:X-Nonce}{field:value.signature.timestamp}{body}", "s").unwrap();
        assert_eq!(
            parts,
            [Signed::Header("x-nonce".into()), Signed::Field(0), Signed::Body]
        );
        assert_eq!(fields.len(), 1);
        assert!(signed_parts("{field:value.(}", "s").is_err());
        assert!(signed_parts("{bodyy}", "s").unwrap_err().contains("not body"));
        assert!(signed_parts("{body", "s").unwrap_err().contains("no }"));
    }
}
