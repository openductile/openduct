// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's word that its service honours the key OpenDuct sends with a request that changes something
//! (`idempotency_key:`): in which header, for which of its actions, and where the service says so. A step of such an
//! action whose request may have arrived is tried again as its `retry` says - the service does a repeat of the same
//! key once ([`crate::delivery`]) - and its key goes in that header.
//!
//! ```yaml
//! idempotency_key:
//!   header: Idempotency-Key
//!   docs: https://docs.example.com/api/idempotent-requests
//!   actions: [send_email]      # left out: every action, and an HTTP step signed in with the app's credential
//! ```
//!
//! It is written only where the service's own documentation says so: `docs` names the page.

use serde::Deserialize;
use serde_json::Value as Json;

use super::definition::Action;

/// The longest header name it takes.
const MOST_HEADER: usize = 64;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyFile {
    header: String,
    docs: String,
    #[serde(default)]
    actions: Vec<String>,
}

/// The header a service takes a request's key in, and for what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyHeader {
    /// The header the key goes in: `Idempotency-Key`, `PayPal-Request-Id`.
    pub header: String,
    /// The service's page that says it honours it.
    pub docs: String,
    /// The actions it holds for; empty: every action of the app's, and an HTTP step signed in with its credential.
    pub actions: Vec<String>,
}

impl KeyHeader {
    /// `idempotency_key` of an app's definition, checked against its `actions`.
    pub(super) fn read(
        json: Option<&Json>,
        at: &str,
        actions: &[(String, Action)],
    ) -> Result<Option<Self>, String> {
        let Some(json) = json.filter(|j| !j.is_null()) else {
            return Ok(None);
        };
        let at = format!("{at}idempotency_key");
        let file: KeyFile = serde_json::from_value(json.clone()).map_err(|e| {
            format!(
                "{at}: {{header, docs, actions}} - the header the service takes a key in, and its page that says \
                 so ({e})"
            )
        })?;
        let header = file.header.trim().to_owned();
        if header.is_empty()
            || header.len() > MOST_HEADER
            || !header.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        {
            return Err(format!(
                "{at}.header: a header's name, of letters, digits and '-' (Idempotency-Key)"
            ));
        }
        if header.eq_ignore_ascii_case("authorization") || header.eq_ignore_ascii_case("cookie") {
            return Err(format!("{at}.header: {header} carries a sign-in, not a key"));
        }
        let docs = file.docs.trim().to_owned();
        if !reqwest::Url::parse(&docs).is_ok_and(|u| u.scheme() == "https" && u.host_str().is_some()) {
            return Err(format!(
                "{at}.docs: the https address of the service's page that says it honours the key"
            ));
        }
        for name in &file.actions {
            match actions.iter().find(|(n, _)| n == name) {
                None => return Err(format!("{at}.actions: there is no action {name}")),
                Some((_, action)) if !action.write => {
                    return Err(format!(
                        "{at}.actions: {name} only reads - a repeat of it is safe already"
                    ));
                }
                Some(_) => {}
            }
        }
        Ok(Some(Self {
            header,
            docs,
            actions: file.actions,
        }))
    }

    /// Whether a request of the action called `action` carries a key the service honours.
    #[must_use]
    pub fn covers(&self, action: &str) -> bool {
        self.actions.is_empty() || self.actions.iter().any(|a| a == action)
    }

    /// Whether every request to the app does: an HTTP step signed in with its credential may name any endpoint.
    #[must_use]
    pub fn covers_all(&self) -> bool {
        self.actions.is_empty()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use crate::app_files::AppDef;

    const APP: &str = r#"
format: 2
app: keyed
name: Keyed
hosts: [api.keyed.example]
base_url: https://api.keyed.example
sign_in:
  - id: keyed
    label: A key
    fields: [{ name: key, label: The key, secret: true }]
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  send: { label: Send, write: true, method: POST, path: /send }
  list: { label: List, method: GET, path: /list }
KEYS
"#;

    fn read(keys: &str) -> Result<AppDef, String> {
        AppDef::parse(&APP.replace("KEYS", keys), "keyed.yaml")
    }

    #[test]
    fn an_app_says_which_header_its_service_takes_a_key_in_and_where_it_says_so() {
        let app =
            read("idempotency_key: { header: Idempotency-Key, docs: 'https://docs.keyed.example/keys' }")
                .unwrap();
        let keys = app.idempotency.unwrap();
        assert_eq!(keys.header, "Idempotency-Key");
        assert!(keys.covers("send") && keys.covers_all());
        let app = read(
            "idempotency_key: { header: X-Request-Id, docs: 'https://docs.keyed.example/keys', actions: [send] }",
        )
        .unwrap();
        let keys = app.idempotency.unwrap();
        assert!(keys.covers("send") && !keys.covers("other") && !keys.covers_all());
        assert!(read("").unwrap().idempotency.is_none());
    }

    #[test]
    fn a_key_header_without_its_page_or_for_an_action_that_reads_is_refused() {
        for (keys, said) in [
            ("idempotency_key: { header: Idempotency-Key }", "docs"),
            (
                "idempotency_key: { header: Idempotency-Key, docs: 'http://docs.keyed.example' }",
                "https address",
            ),
            (
                "idempotency_key: { header: 'Bad Header', docs: 'https://docs.keyed.example' }",
                "a header's name",
            ),
            (
                "idempotency_key: { header: Authorization, docs: 'https://docs.keyed.example' }",
                "carries a sign-in",
            ),
            (
                "idempotency_key: { header: Idempotency-Key, docs: 'https://docs.keyed.example', actions: [nope] }",
                "there is no action nope",
            ),
            (
                "idempotency_key: { header: Idempotency-Key, docs: 'https://docs.keyed.example', actions: [list] }",
                "only reads",
            ),
        ] {
            let e = read(keys).unwrap_err();
            assert!(e.contains(said), "{keys}: {e}");
            assert!(e.contains("keyed.yaml: idempotency_key"), "{e}");
        }
    }
}
