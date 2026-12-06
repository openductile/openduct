// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A signed token (a JWT) an app's sign-in makes itself, from a key the credential holds: `jwt:` in the sign-in.
//! With a shared secret (HS256: Ghost's Admin API), or a private key (RS256, ES256: Vonage, Snowflake, a Google
//! service account). It is made as each request is built - nothing is asked of the vendor - and read by the
//! sign-in's own text as `credential.jwt`; or, for `oauth2: {grant: jwt_bearer}`, traded for an access token.
//!
//! The header's `alg` and `typ`, and the claims `iat` and `exp`, are the kit's; the rest is the definition's. The
//! key never leaves this module but as a signature: a key that does not read says so without showing it.

use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64URL;
use openduct_expr::Value;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::{ECDSA_P256_SHA256_FIXED_SIGNING, EcdsaKeyPair, RSA_PKCS1_SHA256, RsaKeyPair};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{PrivatePkcs1KeyDer, PrivatePkcs8KeyDer};
use serde::Deserialize;
use serde_json::{Map, Value as Json, json};

use crate::apps::MASK;
use crate::model::Tree;
use crate::template::Template;

/// How long a token lasts unless the sign-in says.
const LASTS: Duration = Duration::from_secs(300);
/// The longest a token may last.
const MOST_LASTS: Duration = Duration::from_secs(3600);
/// The most header fields and claims a definition gives.
const MOST_FIELDS: usize = 20;
/// The longest key read, as text.
const MOST_KEY: usize = 16 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct JwtFile {
    algorithm: String,
    key: String,
    #[serde(default)]
    key_encoding: Option<String>,
    #[serde(default)]
    header: BTreeMap<String, String>,
    #[serde(default)]
    claims: Option<Json>,
    #[serde(default)]
    lasts: Option<String>,
    #[serde(default)]
    jti: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Algorithm {
    Hs256,
    Rs256,
    Es256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyEncoding {
    Text,
    Hex,
    Base64,
}

/// A token a sign-in makes: how it is signed, with which key, and what it says.
#[derive(Debug)]
pub struct Jwt {
    algorithm: Algorithm,
    key: Template,
    encoding: KeyEncoding,
    header: Vec<(String, Template)>,
    claims: Option<Tree>,
    lasts: Duration,
    /// A `jti` of its own on each token (Vonage asks for one).
    jti: bool,
}

/// Reads a sign-in's `jwt:`; `at` is where it is, for messages.
pub(super) fn read(file: JwtFile, at: &str, format: crate::template::Format) -> Result<Jwt, String> {
    let algorithm = match file.algorithm.as_str() {
        "HS256" => Algorithm::Hs256,
        "RS256" => Algorithm::Rs256,
        "ES256" => Algorithm::Es256,
        other => return Err(format!("{at}.algorithm: HS256, RS256 or ES256, not {other:?}")),
    };
    let encoding = match (file.key_encoding.as_deref(), algorithm) {
        (None | Some("text"), _) => KeyEncoding::Text,
        (Some("hex"), Algorithm::Hs256) => KeyEncoding::Hex,
        (Some("base64"), Algorithm::Hs256) => KeyEncoding::Base64,
        (Some("hex" | "base64"), _) => {
            return Err(format!(
                "{at}.key_encoding: how a shared secret is written (HS256): a private key is PEM"
            ));
        }
        (Some(other), _) => return Err(format!("{at}.key_encoding: text, hex or base64, not {other:?}")),
    };
    let compile = |source: &str, here: &str| -> Result<Template, String> {
        let t = Template::read(source, "cel", format).map_err(|e| format!("{here}: {e}"))?;
        super::reads::template(&t, here, super::reads::SIGN_IN)?;
        Ok(t)
    };
    if file.key.trim().is_empty() {
        return Err(format!("{at}.key: the credential field the key is in"));
    }
    let key = compile(&file.key, &format!("{at}.key"))?;
    if file.header.len() > MOST_FIELDS {
        return Err(format!("{at}.header: at most {MOST_FIELDS} fields"));
    }
    let mut header = Vec::new();
    for (name, source) in &file.header {
        if name == "alg" || name == "typ" {
            return Err(format!("{at}.header.{name}: the kit's own to write"));
        }
        header.push((name.clone(), compile(source, &format!("{at}.header.{name}"))?));
    }
    let claims = match &file.claims {
        None => None,
        Some(Json::Object(fields)) => {
            if fields.len() > MOST_FIELDS {
                return Err(format!("{at}.claims: at most {MOST_FIELDS} claims"));
            }
            if let Some(own) = ["iat", "exp"].iter().find(|c| fields.contains_key(**c)) {
                return Err(format!("{at}.claims.{own}: the kit's own to write (see lasts)"));
            }
            let tree =
                super::definition::tree(&Json::Object(fields.clone()), &format!("{at}.claims"), format)?;
            super::reads::tree(&tree, &format!("{at}.claims"), super::reads::SIGN_IN)?;
            Some(tree)
        }
        Some(_) => return Err(format!("{at}.claims: a record of the token's claims")),
    };
    let lasts = match &file.lasts {
        None => LASTS,
        Some(text) => crate::model::duration(text)
            .filter(|d| *d >= Duration::from_secs(1) && *d <= MOST_LASTS)
            .ok_or_else(|| format!("{at}.lasts: {text:?} is not a time from 1s to 1h, as 5m"))?,
    };
    Ok(Jwt {
        algorithm,
        key,
        encoding,
        header,
        claims,
        lasts,
        jti: file.jti,
    })
}

fn hex(text: &str) -> Option<Vec<u8>> {
    let text = text.trim();
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| text.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok()))
        .collect()
}

/// A private key as PEM, with line ends a form or a JSON file may have written as `\n`.
fn pem(key: &str) -> String {
    key.trim().replace("\\n", "\n")
}

impl Jwt {
    /// The token for `credential` (its fields, as the sign-in's text reads them), issued at `now` (seconds since
    /// 1970). A key a test run did not read (•••) signs nothing: the token is ••• too.
    pub(super) fn make(&self, credential: &Value, now: u64) -> Result<String, String> {
        let names = [("credential".to_owned(), credential.clone())];
        let key = super::engine::render(&self.key, &names)?;
        if key.contains(MASK) {
            return Ok(MASK.to_owned());
        }
        if key.trim().is_empty() || key.len() > MOST_KEY {
            return Err("its sign-in's key is empty, or too long to be one: check the credential".to_owned());
        }
        let mut header = Map::new();
        header.insert(
            "alg".to_owned(),
            json!(match self.algorithm {
                Algorithm::Hs256 => "HS256",
                Algorithm::Rs256 => "RS256",
                Algorithm::Es256 => "ES256",
            }),
        );
        header.insert("typ".to_owned(), json!("JWT"));
        for (name, t) in &self.header {
            let v = super::engine::render(t, &names)?;
            if !v.is_empty() {
                header.insert(name.clone(), Json::String(v));
            }
        }
        let mut claims = match &self.claims {
            Some(tree) => match serde_json::from_str(&super::engine::tree_value(tree, &names)?.to_json()) {
                Ok(Json::Object(fields)) => fields,
                _ => Map::new(),
            },
            None => Map::new(),
        };
        claims.retain(|_, v| !v.is_null());
        claims.insert("iat".to_owned(), json!(now));
        claims.insert("exp".to_owned(), json!(now + self.lasts.as_secs()));
        if self.jti {
            let mut random = [0u8; 16];
            SystemRandom::new()
                .fill(&mut random)
                .map_err(|_| "the system gave no random bytes".to_owned())?;
            let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
            claims.insert("jti".to_owned(), Json::String(id));
        }
        let input = format!(
            "{}.{}",
            B64URL.encode(Json::Object(header).to_string()),
            B64URL.encode(Json::Object(claims).to_string())
        );
        let signature = self.sign(&key, input.as_bytes())?;
        Ok(format!("{input}.{}", B64URL.encode(signature)))
    }

    fn sign(&self, key: &str, text: &[u8]) -> Result<Vec<u8>, String> {
        let unread = |what: &str| {
            format!("its sign-in's key is not {what}: check the credential (the key is not shown)")
        };
        match self.algorithm {
            Algorithm::Hs256 => {
                let bytes = match self.encoding {
                    KeyEncoding::Text => Some(key.as_bytes().to_vec()),
                    KeyEncoding::Hex => hex(key),
                    KeyEncoding::Base64 => base64::engine::general_purpose::STANDARD.decode(key.trim()).ok(),
                }
                .filter(|b| !b.is_empty())
                .ok_or_else(|| unread("written as the app gives it (hexadecimal, or Base64)"))?;
                let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, &bytes);
                Ok(ring::hmac::sign(&key, text).as_ref().to_vec())
            }
            Algorithm::Rs256 => {
                let pem = pem(key);
                // PKCS #8 (BEGIN PRIVATE KEY), or the RSA key alone (BEGIN RSA PRIVATE KEY).
                let pair = match PrivatePkcs8KeyDer::from_pem_slice(pem.as_bytes()) {
                    Ok(der) => RsaKeyPair::from_pkcs8(der.secret_pkcs8_der()),
                    Err(_) => PrivatePkcs1KeyDer::from_pem_slice(pem.as_bytes())
                        .map(|der| RsaKeyPair::from_der(der.secret_pkcs1_der()))
                        .map_err(|_| unread("a PEM private key"))?,
                }
                .map_err(|_| unread("an RSA private key of 2048 bits or more"))?;
                let mut signature = vec![0u8; pair.public().modulus_len()];
                pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), text, &mut signature)
                    .map_err(|_| "the key could not sign".to_owned())?;
                Ok(signature)
            }
            Algorithm::Es256 => {
                let pem = pem(key);
                let der = PrivatePkcs8KeyDer::from_pem_slice(pem.as_bytes())
                    .map_err(|_| unread("a PEM private key (PKCS #8: BEGIN PRIVATE KEY)"))?;
                let rng = SystemRandom::new();
                let pair =
                    EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der.secret_pkcs8_der(), &rng)
                        .map_err(|_| unread("a P-256 private key"))?;
                pair.sign(&rng, text)
                    .map(|s| s.as_ref().to_vec())
                    .map_err(|_| "the key could not sign".to_owned())
            }
        }
    }
}

/// Seconds since 1970.
pub(super) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
