// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Production accounts: a credential that reaches the real business - a live payments key, the real calendar, the
//! real texting number. A person marks one as a production account; a few are known by what they hold, a short list
//! kept here and in the docs:
//!
//! - **Stripe**: a secret, restricted or publishable key that starts `sk_live_`, `rk_live_` or `pk_live_` is live;
//!   `sk_test_`, `rk_test_` and `pk_test_` are test keys.
//! - **Mollie**: an API key that starts `live_` is live; `test_` is a test key.
//! - **A sandbox sign-in apart**: an app with a sign-in for its sandbox (PayPal's `paypal_sandbox`, Square's
//!   `square_sandbox`) - a credential of that sign-in is a test account, one of its other sign-in is live.
//!
//! Anything else is told apart only by its mark (a Twilio account's test credentials look as its live ones do).
//!
//! A development or test workspace refuses to run a step with a credential that is a production account, marked or
//! known: the step fails, saying so, before anything is sent.

use crate::apps::Credential;

/// What a credential is known to be by what it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Known {
    /// A production account: what tells it, in words ("a live Stripe key").
    Live(&'static str),
    /// A test account: what tells it ("a Stripe test key").
    Test(&'static str),
}

impl Known {
    pub fn live(self) -> bool {
        matches!(self, Self::Live(_))
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Live(w) | Self::Test(w) => w,
        }
    }
}

/// What `credential` is known to be, by its keys and its sign-in; none when nothing tells.
pub fn known(credential: &Credential) -> Option<Known> {
    for value in credential.fields.values() {
        let v = value.trim();
        if ["sk_live_", "rk_live_", "pk_live_"]
            .iter()
            .any(|p| v.starts_with(p))
        {
            return Some(Known::Live("a live Stripe key"));
        }
        if ["sk_test_", "rk_test_", "pk_test_"]
            .iter()
            .any(|p| v.starts_with(p))
        {
            return Some(Known::Test("a Stripe test key"));
        }
    }
    let kind = credential.kind.as_str();
    if kind == "mollie" {
        let key = credential
            .fields
            .get("api_key")
            .map(|k| k.trim())
            .unwrap_or_default();
        if key.starts_with("live_") {
            return Some(Known::Live("a live Mollie key"));
        }
        if key.starts_with("test_") {
            return Some(Known::Test("a Mollie test key"));
        }
    }
    if kind.ends_with("_sandbox") && crate::app_files::by_credential(kind).is_some() {
        return Some(Known::Test("a sandbox sign-in"));
    }
    let sandbox = format!("{kind}_sandbox");
    if crate::app_files::by_credential(kind).is_some_and(|(app, _)| app.sign_in(&sandbox).is_some()) {
        return Some(Known::Live(
            "a live sign-in (its app has a sandbox sign-in apart)",
        ));
    }
    None
}

/// Whether a credential is a production account: marked so by a person, or known by what it holds.
pub fn production(credential: &Credential, marked: bool) -> bool {
    marked || known(credential).is_some_and(Known::live)
}

/// Why a step of a run in a workspace of `environment` may not use the credential called `name`: it is a production
/// account and the workspace holds its sends (development or test). Ok otherwise.
pub fn refused(environment: &str, name: &str, credential: &Credential, marked: bool) -> Result<(), String> {
    if !production(credential, marked) {
        return Ok(());
    }
    let how = match known(credential) {
        Some(k) if k.live() && !marked => format!(" ({})", k.words()),
        _ => String::new(),
    };
    Err(format!(
        "this is a {environment} workspace and {name} is a production account{how}: give this workspace a test \
         account's credential under the same name"
    ))
}
