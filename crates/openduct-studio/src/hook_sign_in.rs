// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Webhook sign-ins: a webhook trigger's `credential:` says how its callers sign in - a user name and password
//! (`basic`), a bearer token (`bearer`), a header of its own (`header`), or a JWT (`jwt`): signed with a shared secret
//! (HS256, HS384, HS512) or with the key its issuer published (RS, PS, ES256, ES384, EdDSA), within its time, and of
//! the issuer and audience the credential names. Never a token signed with `none`, and never the public key taken as
//! a shared secret. A JWT's claims are given to the run (`trigger.jwt`).

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use hyper::StatusCode;
use hyper::header::{HeaderValue, WWW_AUTHENTICATE};
use openduct_flow::Credential;
use ring::{hmac, signature};
use serde_json::Value;

use crate::hooks::same;
use crate::http::{Answer, problem};

/// The longest sign-in read: a JWT, a password, a public key.
const MAX_TEXT: usize = 16 * 1024;
/// How far clocks may disagree on a JWT's times, in seconds.
const LEEWAY: i64 = 60;

/// Why a caller is not let in: 401 for the caller's sign-in, 503 for a credential that cannot check any.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Refused {
    status: StatusCode,
    why: String,
    /// The `WWW-Authenticate` a 401 answers with.
    challenge: &'static str,
}

impl Refused {
    fn caller(why: impl Into<String>, challenge: &'static str) -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            why: why.into(),
            challenge,
        }
    }

    fn credential(why: impl Into<String>) -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            why: format!("the workflow's credential: {}", why.into()),
            challenge: "",
        }
    }

    /// Whether it is the caller's sign-in that was wrong (and not the credential that cannot check any).
    pub(crate) fn is_callers(&self) -> bool {
        self.status == StatusCode::UNAUTHORIZED
    }

    pub(crate) fn answer(&self) -> Answer {
        let mut answer = problem(self.status, &self.why);
        if !self.challenge.is_empty() {
            answer
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static(self.challenge));
        }
        answer
    }
}

/// A credential's field as it was kept; empty when it is not there (or, as a test run's, hidden).
fn field(credential: &Credential, name: &str) -> String {
    credential
        .fields
        .get(name)
        .filter(|v| v.as_str() != openduct_flow::MASK)
        .cloned()
        .unwrap_or_default()
}

/// The header a `header` credential's callers send its value in, as headers are named here (small letters): kept
/// from the run's record, as the authorization header is.
pub(crate) fn hidden_header(credential: &Credential) -> Option<String> {
    (credential.kind == "header").then(|| field(credential, "name").trim().to_ascii_lowercase())
}

/// Checks a delivery's headers (names in small letters) against the credential: Ok with a JWT's claims (None for
/// the other kinds), or why the caller is not let in.
pub(crate) fn check(
    credential: &Credential,
    headers: &[(String, String)],
    now: SystemTime,
) -> Result<Option<Value>, Refused> {
    let header = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .filter(|v| v.len() <= MAX_TEXT)
    };
    // `Basic abc` or `bearer abc`: the scheme in any case.
    let authorization = |scheme: &str| {
        header("authorization").and_then(|a| {
            let (given, rest) = a.trim().split_once(' ')?;
            given.eq_ignore_ascii_case(scheme).then(|| rest.trim())
        })
    };
    let wanted = |name: &str| {
        let value = field(credential, name);
        if value.is_empty() {
            Err(Refused::credential(format!("it has no {name}")))
        } else {
            Ok(value)
        }
    };
    match credential.kind.as_str() {
        "basic" => {
            const CHALLENGE: &str = "Basic realm=\"webhook\", charset=\"UTF-8\"";
            let (username, password) = (wanted("username")?, wanted("password")?);
            let pair = authorization("basic")
                .and_then(|b| STANDARD.decode(b).ok())
                .and_then(|b| String::from_utf8(b).ok())
                .ok_or_else(|| {
                    Refused::caller("sign in with the webhook's user name and password", CHALLENGE)
                })?;
            let (user, pass) = pair.split_once(':').unwrap_or((&pair, ""));
            // Both compared, whichever is wrong.
            let right =
                same(user.as_bytes(), username.as_bytes()) & same(pass.as_bytes(), password.as_bytes());
            if right {
                Ok(None)
            } else {
                Err(Refused::caller("the user name or password is wrong", CHALLENGE))
            }
        }
        "bearer" => {
            let token = wanted("token")?;
            match authorization("bearer") {
                Some(given) if same(given.as_bytes(), token.as_bytes()) => Ok(None),
                _ => Err(Refused::caller("the bearer token is missing or wrong", "Bearer")),
            }
        }
        "header" => {
            let name = hidden_header(credential).filter(|n| !n.is_empty());
            let name = name.ok_or_else(|| Refused::credential("it names no header"))?;
            let value = wanted("value")?;
            match header(&name) {
                Some(given) if same(given.as_bytes(), value.as_bytes()) => Ok(None),
                _ => Err(Refused::caller(
                    format!("the {name} header is missing or wrong"),
                    "",
                )),
            }
        }
        "jwt" => {
            let token = authorization("bearer").ok_or_else(|| {
                Refused::caller("sign in with a JWT, as Authorization: Bearer <token>", "Bearer")
            })?;
            jwt(credential, token, now).map(Some)
        }
        other => Err(Refused::credential(format!(
            "a {other} credential does not sign in a webhook's callers - name a basic, bearer, header or jwt one"
        ))),
    }
}

/// A JWT's claims, when its signature, its times, its issuer and its audience are right.
fn jwt(credential: &Credential, token: &str, now: SystemTime) -> Result<Value, Refused> {
    let wrong = |why: &str| Refused::caller(format!("the JWT {why}"), "Bearer error=\"invalid_token\"");
    let mut parts = token.split('.');
    let (Some(head), Some(body), Some(sig), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(wrong("is not one: three parts with dots between"));
    };
    let decoded = |part: &str| -> Option<Value> {
        URL_SAFE_NO_PAD
            .decode(part)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
            .filter(Value::is_object)
    };
    let header = decoded(head).ok_or_else(|| wrong("has no header to read"))?;
    let alg = header.get("alg").and_then(Value::as_str).unwrap_or_default();
    let sig = URL_SAFE_NO_PAD
        .decode(sig)
        .map_err(|_| wrong("has no signature to read"))?;
    let signed = format!("{head}.{body}");
    verify(credential, alg, signed.as_bytes(), &sig).map_err(|e| match e {
        Bad::Caller(why) => wrong(&why),
        Bad::Credential(why) => Refused::credential(why),
    })?;
    let claims = decoded(body).ok_or_else(|| wrong("has no claims to read"))?;
    let at = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
    let time = |name: &str| claims.get(name).and_then(Value::as_f64).map(|t| t as i64);
    if time("exp").is_some_and(|exp| at > exp.saturating_add(LEEWAY)) {
        return Err(wrong("has expired"));
    }
    if time("nbf").is_some_and(|nbf| at.saturating_add(LEEWAY) < nbf) {
        return Err(wrong("is not valid yet"));
    }
    let issuer = field(credential, "issuer");
    if !issuer.trim().is_empty() && claims.get("iss").and_then(Value::as_str) != Some(issuer.trim()) {
        return Err(wrong("is from another issuer"));
    }
    let audience = field(credential, "audience");
    let audience = audience.trim();
    if !audience.is_empty() {
        let ours = match claims.get("aud") {
            Some(Value::String(a)) => a == audience,
            Some(Value::Array(all)) => all.iter().any(|a| a.as_str() == Some(audience)),
            _ => false,
        };
        if !ours {
            return Err(wrong("is for another audience"));
        }
    }
    Ok(claims)
}

/// What is wrong with a signature: the caller's token, or the credential.
enum Bad {
    Caller(String),
    Credential(String),
}

/// Checks a JWT's signature by its `alg`: HS with the credential's secret, the others with its public key.
fn verify(credential: &Credential, alg: &str, signed: &[u8], sig: &[u8]) -> Result<(), Bad> {
    let secret = field(credential, "secret");
    let public = field(credential, "public_key");
    if secret.trim().is_empty() && public.trim().is_empty() {
        return Err(Bad::Credential("it has no secret or public_key".to_owned()));
    }
    let bad_signature = || Bad::Caller("has a wrong signature".to_owned());
    if let Some(algorithm) = match alg {
        "HS256" => Some(hmac::HMAC_SHA256),
        "HS384" => Some(hmac::HMAC_SHA384),
        "HS512" => Some(hmac::HMAC_SHA512),
        _ => None,
    } {
        if secret.is_empty() {
            return Err(Bad::Caller(format!(
                "is signed with {alg}, a shared secret: this webhook checks a key's signature (RS, PS, ES or EdDSA)"
            )));
        }
        return hmac::verify(&hmac::Key::new(algorithm, secret.as_bytes()), signed, sig)
            .map_err(|_| bad_signature());
    }
    if !matches!(
        alg,
        "RS256" | "RS384" | "RS512" | "PS256" | "PS384" | "PS512" | "ES256" | "ES384" | "EdDSA"
    ) {
        return Err(Bad::Caller(format!(
            "is signed with {alg:?}: HS256, HS384, HS512, RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 or \
             EdDSA are taken"
        )));
    }
    if public.trim().is_empty() {
        return Err(Bad::Caller(format!(
            "is signed with {alg}: this webhook checks a shared secret's signature (HS256, HS384 or HS512)"
        )));
    }
    let (kind, key) = public_key(&public).map_err(|e| Bad::Credential(format!("public_key: {e}")))?;
    let algorithm: &dyn signature::VerificationAlgorithm = match (kind, alg) {
        (Key::Rsa, "RS256") => &signature::RSA_PKCS1_2048_8192_SHA256,
        (Key::Rsa, "RS384") => &signature::RSA_PKCS1_2048_8192_SHA384,
        (Key::Rsa, "RS512") => &signature::RSA_PKCS1_2048_8192_SHA512,
        (Key::Rsa, "PS256") => &signature::RSA_PSS_2048_8192_SHA256,
        (Key::Rsa, "PS384") => &signature::RSA_PSS_2048_8192_SHA384,
        (Key::Rsa, "PS512") => &signature::RSA_PSS_2048_8192_SHA512,
        (Key::P256, "ES256") => &signature::ECDSA_P256_SHA256_FIXED,
        (Key::P384, "ES384") => &signature::ECDSA_P384_SHA384_FIXED,
        (Key::Ed25519, "EdDSA") => &signature::ED25519,
        _ => {
            return Err(Bad::Caller(format!(
                "is signed with {alg}, which the webhook's key does not check"
            )));
        }
    };
    signature::UnparsedPublicKey::new(algorithm, key)
        .verify(signed, sig)
        .map_err(|_| bad_signature())
}

/// The kinds of public key a JWT is checked with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Key {
    Rsa,
    P256,
    P384,
    Ed25519,
}

/// `1.2.840.113549.1.1.1`, `1.2.840.10045.2.1`, `1.3.101.112`, and the curves P-256 and P-384.
const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];
const EC: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const ED25519: &[u8] = &[0x2b, 0x65, 0x70];
const P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const P384: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x22];

/// A public key from PEM (`PUBLIC KEY`, or an RSA one's `RSA PUBLIC KEY`): its kind and the key as the check takes it.
fn public_key(pem: &str) -> Result<(Key, Vec<u8>), String> {
    let not =
        || "an RSA, EC (P-256, P-384) or Ed25519 public key, as PEM (-----BEGIN PUBLIC KEY-----)".to_owned();
    if pem.len() > MAX_TEXT || !pem.contains("-----BEGIN ") {
        return Err(not());
    }
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("-----"))
        .collect();
    let der = STANDARD.decode(body).map_err(|_| not())?;
    if pem.contains("BEGIN RSA PUBLIC KEY") {
        return Ok((Key::Rsa, der));
    }
    // SubjectPublicKeyInfo: SEQUENCE { SEQUENCE { algorithm, parameters }, BIT STRING key }.
    let (0x30, info, _) = tlv(&der).ok_or_else(not)? else {
        return Err(not());
    };
    let (0x30, algorithm, rest) = tlv(info).ok_or_else(not)? else {
        return Err(not());
    };
    let (0x03, bits, _) = tlv(rest).ok_or_else(not)? else {
        return Err(not());
    };
    let (0x06, oid, parameters) = tlv(algorithm).ok_or_else(not)? else {
        return Err(not());
    };
    let Some((0, key)) = bits.split_first() else {
        return Err(not());
    };
    let kind = match oid {
        RSA => Key::Rsa,
        ED25519 => Key::Ed25519,
        EC => match tlv(parameters) {
            Some((0x06, P256, _)) => Key::P256,
            Some((0x06, P384, _)) => Key::P384,
            _ => return Err("an EC key on P-256 or P-384".to_owned()),
        },
        _ => return Err(not()),
    };
    Ok((kind, key.to_vec()))
}

/// One DER element: its tag, its contents, and what follows it.
fn tlv(der: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = der.split_first()?;
    let (length, rest) = match rest {
        [n @ 0..=0x7f, rest @ ..] => (usize::from(*n), rest),
        [0x81, n, rest @ ..] => (usize::from(*n), rest),
        [0x82, a, b, rest @ ..] => ((usize::from(*a) << 8) | usize::from(*b), rest),
        _ => return None,
    };
    let (contents, rest) = rest.split_at_checked(length)?;
    Some((tag, contents, rest))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use std::time::Duration;

    use ring::rand::SystemRandom;
    use ring::signature::{EcdsaKeyPair, Ed25519KeyPair, KeyPair};
    use serde_json::json;

    use super::*;

    fn credential(kind: &str, fields: &[(&str, &str)]) -> Credential {
        Credential {
            kind: kind.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        }
    }

    fn headers(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    /// 2026-12-04, as the tests' clock.
    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_796_400_000)
    }

    fn b64(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }

    /// A JWT's signed part, from its header and claims.
    fn signed(alg: &str, claims: &Value) -> String {
        format!(
            "{}.{}",
            b64(json!({ "alg": alg, "typ": "JWT" }).to_string().as_bytes()),
            b64(claims.to_string().as_bytes())
        )
    }

    fn hs256(secret: &str, claims: &Value) -> String {
        let signed = signed("HS256", claims);
        let tag = hmac::sign(
            &hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
            signed.as_bytes(),
        );
        format!("{signed}.{}", b64(tag.as_ref()))
    }

    fn pem(der: &[u8]) -> String {
        format!(
            "-----BEGIN PUBLIC KEY-----\n{}\n-----END PUBLIC KEY-----\n",
            STANDARD.encode(der)
        )
    }

    fn bearer(token: &str) -> Vec<(String, String)> {
        headers(&[("authorization", &format!("Bearer {token}"))])
    }

    fn refused(credential: &Credential, given: &[(String, String)]) -> Refused {
        check(credential, given, now()).unwrap_err()
    }

    #[test]
    fn basic_bearer_and_a_header_of_its_own() {
        let basic = credential("basic", &[("username", "shop"), ("password", "made-up pass")]);
        let right = format!("Basic {}", STANDARD.encode("shop:made-up pass"));
        assert_eq!(
            check(&basic, &headers(&[("authorization", &right)]), now()),
            Ok(None)
        );
        let lower = format!("basic {}", STANDARD.encode("shop:made-up pass"));
        assert_eq!(
            check(&basic, &headers(&[("authorization", &lower)]), now()),
            Ok(None)
        );
        for given in [
            headers(&[]),
            headers(&[(
                "authorization",
                &format!("Basic {}", STANDARD.encode("shop:wrong")),
            )]),
            headers(&[(
                "authorization",
                &format!("Basic {}", STANDARD.encode("other:made-up pass")),
            )]),
            headers(&[("authorization", "Basic not base64!")]),
            headers(&[("authorization", "Bearer made-up pass")]),
        ] {
            let r = refused(&basic, &given);
            assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{given:?}");
            assert!(r.challenge.starts_with("Basic realm="), "{r:?}");
        }

        let bearer_kind = credential("bearer", &[("token", "made-up-token")]);
        assert_eq!(check(&bearer_kind, &bearer("made-up-token"), now()), Ok(None));
        assert_eq!(
            refused(&bearer_kind, &bearer("made-up-toke")).status,
            StatusCode::UNAUTHORIZED
        );

        let header = credential("header", &[("name", "X-Shop-Key"), ("value", "made-up-key")]);
        assert_eq!(hidden_header(&header).as_deref(), Some("x-shop-key"));
        assert_eq!(
            check(&header, &headers(&[("x-shop-key", "made-up-key")]), now()),
            Ok(None)
        );
        let r = refused(&header, &headers(&[("x-shop-key", "made-up-kez")]));
        assert!(r.why.contains("x-shop-key header"), "{r:?}");
        assert_eq!(hidden_header(&basic), None);
    }

    #[test]
    fn a_credential_that_cannot_check_refuses_every_caller_and_says_so() {
        for (c, said) in [
            (credential("basic", &[("username", "shop")]), "no password"),
            (credential("header", &[("value", "v")]), "names no header"),
            (
                credential("jwt", &[("issuer", "https://id.example.com")]),
                "no secret or public_key",
            ),
            (
                credential("jwt", &[("public_key", "made-up")]),
                "public_key: an RSA, EC",
            ),
            (credential("oauth2", &[]), "basic, bearer, header or jwt"),
        ] {
            let token = hs256("s", &json!({}));
            let given = if c.kind == "basic" {
                headers(&[("authorization", &format!("Basic {}", STANDARD.encode("shop:x")))])
            } else if c.kind == "jwt" && c.fields.contains_key("public_key") {
                bearer(&format!("{}.{}", signed("ES256", &json!({})), b64(b"sig")))
            } else {
                bearer(&token)
            };
            let r = refused(&c, &given);
            assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE, "{r:?}");
            assert!(r.why.contains(said), "{said}: {r:?}");
        }
    }

    #[test]
    fn a_jwt_signed_with_the_shared_secret_within_its_time_and_audience() {
        let c = credential(
            "jwt",
            &[
                ("secret", "made-up secret"),
                ("issuer", "https://id.example.com"),
                ("audience", "orders-hook"),
            ],
        );
        let at = 1_796_400_000_i64;
        let claims = json!({ "iss": "https://id.example.com", "aud": ["other", "orders-hook"], "sub": "shop-7",
                             "exp": at + 300, "nbf": at - 10 });
        let got = check(&c, &bearer(&hs256("made-up secret", &claims)), now()).unwrap();
        assert_eq!(got, Some(claims.clone()));
        // A minute's leeway either way.
        let late = json!({ "iss": "https://id.example.com", "aud": "orders-hook", "exp": at - 30 });
        assert!(check(&c, &bearer(&hs256("made-up secret", &late)), now()).is_ok());

        for (token, said) in [
            (hs256("another secret", &claims), "wrong signature"),
            (
                hs256(
                    "made-up secret",
                    &json!({ "iss": "https://id.example.com", "aud": "orders-hook", "exp": at - 61 }),
                ),
                "expired",
            ),
            (
                hs256(
                    "made-up secret",
                    &json!({ "iss": "https://id.example.com", "aud": "orders-hook", "nbf": at + 61 }),
                ),
                "not valid yet",
            ),
            (
                hs256(
                    "made-up secret",
                    &json!({ "iss": "https://other.example.com", "aud": "orders-hook" }),
                ),
                "another issuer",
            ),
            (
                hs256(
                    "made-up secret",
                    &json!({ "iss": "https://id.example.com", "aud": "billing" }),
                ),
                "another audience",
            ),
            (
                hs256("made-up secret", &json!({ "iss": "https://id.example.com" })),
                "another audience",
            ),
            (format!("{}.", signed("none", &claims)), "\"none\""),
            ("not-a-jwt".to_owned(), "three parts"),
            ("a.b.c.d".to_owned(), "three parts"),
            (format!("{}.%%%", signed("HS256", &claims)), "no signature"),
        ] {
            let r = refused(&c, &bearer(&token));
            assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{said}");
            assert!(r.why.contains(said), "{said}: {r:?}");
        }
        let r = refused(&c, &headers(&[]));
        assert_eq!(r.challenge, "Bearer");
    }

    #[test]
    fn a_jwt_signed_with_the_issuer_s_key_ecdsa_and_ed25519() {
        let random = SystemRandom::new();
        let claims = json!({ "sub": "device-12" });

        let made =
            EcdsaKeyPair::generate_pkcs8(&signature::ECDSA_P256_SHA256_FIXED_SIGNING, &random).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            made.as_ref(),
            &random,
        )
        .unwrap();
        let mut spki = hex("3059301306072a8648ce3d020106082a8648ce3d030107034200");
        spki.extend_from_slice(pair.public_key().as_ref());
        let es = credential("jwt", &[("public_key", &pem(&spki))]);
        let signed_part = signed("ES256", &claims);
        let sig = pair.sign(&random, signed_part.as_bytes()).unwrap();
        let token = format!("{signed_part}.{}", b64(sig.as_ref()));
        assert_eq!(check(&es, &bearer(&token), now()), Ok(Some(claims.clone())));
        // The public key is never taken as a shared secret.
        let as_secret = hs256(&pem(&spki), &claims);
        assert!(
            refused(&es, &bearer(&as_secret))
                .why
                .contains("checks a key's signature")
        );

        let made = Ed25519KeyPair::generate_pkcs8(&random).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(made.as_ref()).unwrap();
        let mut spki = hex("302a300506032b6570032100");
        spki.extend_from_slice(pair.public_key().as_ref());
        let ed = credential("jwt", &[("public_key", &pem(&spki))]);
        let signed_part = signed("EdDSA", &claims);
        let token = format!(
            "{signed_part}.{}",
            b64(pair.sign(signed_part.as_bytes()).as_ref())
        );
        assert_eq!(check(&ed, &bearer(&token), now()), Ok(Some(claims.clone())));
        // A token said to be ES256, checked with an Ed25519 key: refused.
        let mixed = format!("{}.{}", signed("ES256", &claims), b64(b"x"));
        assert!(refused(&ed, &bearer(&mixed)).why.contains("does not check"));
    }

    /// Made with a key of the test's own (only its public half kept here), and openssl.
    const RSA_PUBLIC: &str = "-----BEGIN PUBLIC KEY-----
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAomphzRGthxNToWZqY4iJ
gaYkNaIPeANNsJKUnMeVdo2iqtCXwAonpow/L0fz2KyVtneIGtlLzgDOXsZXcTc0
5ZayfL6rRGpnjLdZf5PwU3x7ED2uKYy0Xz9LWif3VL9VIriNvbamvC6sx2lggdyz
yzL6ZUtt6dEBToVX5Z/4VmbjI57t3AxcrfB/nE/XWKMxXQPtdluAGcTKr57FmopF
J4KxONLYdD8fWThV9AZEpgCZ/ayfFqT4mIB7dc+mvRMKy6g/hS3Ioz98Ri8O3rah
ZjitB0znNK+QcInu8I0L0cZnYhN+Q6T9KD/hX1EUKaoW6ZiVOGxdlctqigSaE486
7wIDAQAB
-----END PUBLIC KEY-----";
    const RSA_TOKEN: &str = "eyJhbGciOiJSUzI1NiIsInR5cCI6IkpXVCJ9.eyJpc3MiOiJodHRwczovL2lkLmV4YW1wbGUuY29tIiwiYXVkIjoib3JkZXJzLWhvb2siLCJzdWIiOiJzaG9wLTciLCJleHAiOjQxMDI0NDQ4MDB9.CFtQ2ejFlbgEtIPFHgrrca_xg2Cx3UqT4g7yoYsGv2w0AWaGYErL261FLd1utj7b25c6n5dzs34uwre9iQAcckoL3svnJdlKF1nR0-Oiuwo37NMO7YzxeaXA4KYKBkUy_nSL15BLyOhPUYhpAeMubfWuUtv-7uoBflXJBpwPHtxatNehsS80TxdIpxIsUdeQgW35ZTnAkgPyy-SKaV3noRLIxujSRjI1QEycqOzN62tNzNkP9LvsHjUX9oEI2xmpuwcXWGgUp_qrZk7afTdfMzbq6VAdMQcaYgSrCpISzVmEMyQSRtCDCDGq09MhrjPOznq0Db6uzIDqV787SZYc1A";

    #[test]
    fn a_jwt_signed_with_the_issuer_s_rsa_key() {
        let c = credential("jwt", &[("public_key", RSA_PUBLIC), ("audience", "orders-hook")]);
        let got = check(&c, &bearer(RSA_TOKEN), now()).unwrap().unwrap();
        assert_eq!(got["sub"], "shop-7");
        // One letter of the claims changed: the signature no longer holds.
        let (head, rest) = RSA_TOKEN.split_once('.').unwrap();
        let (body, sig) = rest.split_once('.').unwrap();
        let forged = format!("{head}.{}.{sig}", body.replacen('3', "4", 1));
        assert!(refused(&c, &bearer(&forged)).why.contains("wrong signature"));
    }

    #[test]
    fn a_public_key_is_read_from_pem_and_others_are_refused() {
        assert_eq!(public_key(RSA_PUBLIC).unwrap().0, Key::Rsa);
        let spki = |algorithm: &[u8], key: &[u8]| {
            let mut bits = vec![0];
            bits.extend_from_slice(key);
            let mut inner = der(0x30, algorithm);
            inner.extend(der(0x03, &bits));
            pem(&der(0x30, &inner))
        };
        let ec = |curve: &[u8]| [der(0x06, EC), der(0x06, curve)].concat();
        let (kind, key) = public_key(&spki(&ec(P384), &[4; 97])).unwrap();
        assert_eq!((kind, key.len()), (Key::P384, 97));
        // P-521, a DSA key, a key with unused bits, and what is not one.
        let p521 = spki(&ec(&[0x2b, 0x81, 0x04, 0x00, 0x23]), &[4; 133]);
        assert!(public_key(&p521).unwrap_err().contains("P-256 or P-384"));
        let dsa = der(0x06, &[0x2a, 0x86, 0x48, 0xce, 0x38, 0x04, 0x01]);
        assert!(public_key(&spki(&dsa, &[1; 20])).is_err());
        let mut unused = der(0x30, &der(0x06, ED25519));
        unused.extend(der(0x03, &[1; 33]));
        assert!(public_key(&pem(&der(0x30, &unused))).is_err());
        assert!(public_key("made-up").is_err());
        assert!(public_key(&pem(b"\x30\x82\xff\xff")).is_err());
        assert!(public_key(&"x".repeat(MAX_TEXT + 1)).is_err());
        assert_eq!(tlv(&[0x30, 0x83, 1, 2, 3]), None);
    }

    /// A DER element (up to 255 bytes).
    fn der(tag: u8, contents: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        if contents.len() > 127 {
            out.push(0x81);
        }
        out.push(u8::try_from(contents.len()).unwrap());
        out.extend_from_slice(contents);
        out
    }

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }
}
