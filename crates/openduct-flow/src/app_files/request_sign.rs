// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A sign-in that signs each request: `sign:` puts an HMAC of the request's query - as it is sent, name by name -
//! in a header, made with a key the credential holds (Unleashed's `api-auth-signature`). The key is never sent.

use base64::Engine as _;
use openduct_expr::Value;
use serde::Deserialize;

use crate::apps::MASK;
use crate::template::Template;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SignFile {
    over: String,
    #[serde(default)]
    algorithm: Option<String>,
    key: String,
    #[serde(default)]
    encoding: Option<String>,
    header: String,
}

/// A signature of each request's query, put in a header.
#[derive(Debug)]
pub struct QuerySign {
    key: Template,
    base64: bool,
    header: String,
}

/// Reads a sign-in's `sign:`; `at` is where it is, for messages.
pub(super) fn read(file: SignFile, at: &str, format: crate::template::Format) -> Result<QuerySign, String> {
    if file.over != "query" {
        return Err(format!(
            "{at}.over: query (the request's query, as it is sent), not {:?}",
            file.over
        ));
    }
    if !matches!(file.algorithm.as_deref(), None | Some("hmac_sha256")) {
        return Err(format!("{at}.algorithm: hmac_sha256"));
    }
    let base64 = match file.encoding.as_deref() {
        None | Some("base64") => true,
        Some("hex") => false,
        Some(other) => return Err(format!("{at}.encoding: base64 or hex, not {other:?}")),
    };
    let header = file.header.trim().to_ascii_lowercase();
    if header.is_empty()
        || header.len() > 100
        || !header.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(format!("{at}.header: {:?} is not a header's name", file.header));
    }
    let key = Template::read(&file.key, "cel", format).map_err(|e| format!("{at}.key: {e}"))?;
    super::reads::template(&key, &format!("{at}.key"), super::reads::SIGN_IN)?;
    Ok(QuerySign { key, base64, header })
}

impl QuerySign {
    /// The header and its value for a request to `url` with `query`: the HMAC-SHA256 of the query as it goes on the
    /// wire (what the address has already, then each name and value, encoded as a form's are). A test run's key,
    /// which it did not read, signs nothing: the value is •••.
    pub(super) fn header(
        &self,
        names: &[(String, Value)],
        url: &str,
        query: &[(String, String)],
    ) -> Result<(String, String), String> {
        let key = super::engine::render(&self.key, names)?;
        if key.contains(MASK) {
            return Ok((self.header.clone(), MASK.to_owned()));
        }
        if key.is_empty() {
            return Err("its sign-in's key is empty: check the credential".to_owned());
        }
        // A stand-in's address, or one a test run could not read, has no query of its own.
        let mut wire = reqwest::Url::parse(url)
            .or_else(|_| reqwest::Url::parse("https://unread.invalid/"))
            .map_err(|e| e.to_string())?;
        if !query.is_empty() {
            wire.query_pairs_mut()
                .extend_pairs(query.iter().map(|(k, v)| (k.as_str(), v.as_str())));
        }
        let signed = wire.query().unwrap_or_default();
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key.as_bytes());
        let tag = ring::hmac::sign(&key, signed.as_bytes());
        let value = if self.base64 {
            base64::engine::general_purpose::STANDARD.encode(tag.as_ref())
        } else {
            tag.as_ref().iter().map(|b| format!("{b:02x}")).collect()
        };
        Ok((self.header.clone(), value))
    }
}
