// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Tokens kept fresh for the credentials that sign in with one: an app's OAuth sign-in (refreshed, or fetched with
//! client credentials, as the app's file says - [`crate::app_files::oauth`]), shared by an app's steps and the HTTP
//! step; and an `oauth2` credential of OpenDuct's own (see `super::oauth2`). A new token is kept in the credential, and read back through the run's effects, so a preview knows it as
//! a secret and hides it in what it shows.

use std::collections::BTreeMap;

use crate::app_files::{AppDef, SignIn, oauth};
use crate::apps::Credential;
use crate::run::Effects;

/// Keeps `tokens` in the credential called `name`; the credential with them.
async fn keep(
    effects: &dyn Effects,
    name: &str,
    credential: &Credential,
    tokens: BTreeMap<String, String>,
) -> Result<Credential, String> {
    effects.keep_credential(name, tokens.clone()).await?;
    let mut updated = credential.clone();
    updated.fields.extend(tokens);
    // Read again: a preview learns the new token, to hide it in what it shows (what it gives is the same).
    let _ = effects.credential(name);
    Ok(updated)
}

/// A fresh token for `credential` (called `name`), of `app`'s OAuth sign-in `sign_in`: refreshed (a person's
/// sign-in, with the install's registration with the vendor) or fetched (client credentials), and kept in it.
pub(crate) async fn app_fresh(
    effects: &dyn Effects,
    app: &AppDef,
    sign_in: &SignIn,
    name: &str,
    credential: &Credential,
) -> Result<Credential, String> {
    let registration = effects.registration(&app.id);
    let request =
        oauth::refresh(sign_in, credential, registration.as_ref()).map_err(|e| format!("{name}: {e}"))?;
    let answer = effects.http(request).await?;
    let tokens = oauth::tokens_of(sign_in, &answer, credential).map_err(|e| format!("{name}: {e}"))?;
    keep(effects, name, credential, tokens).await
}

/// A fresh token for an `oauth2` credential (called `name`): the client's own, or a person's sign-in refreshed; kept
/// in it.
pub(crate) async fn own_fresh(
    effects: &dyn Effects,
    name: &str,
    credential: &Credential,
) -> Result<Credential, String> {
    let request = super::oauth2::refresh(credential).map_err(|e| format!("{name}: {e}"))?;
    let answer = effects.http(request).await?;
    let tokens = oauth::tokens(&answer, credential).map_err(|e| format!("{name}: {e}"))?;
    keep(effects, name, credential, tokens).await
}

/// A credential whose token is kept fresh: an app's OAuth sign-in, or an `oauth2` credential of OpenDuct's own.
#[derive(Clone, Copy)]
pub(crate) enum Renew {
    App(&'static AppDef, &'static SignIn),
    Own,
}

impl Renew {
    pub(crate) fn of(credential: &Credential) -> Option<Self> {
        if credential.kind == "oauth2" {
            return Some(Self::Own);
        }
        crate::app_files::by_credential(&credential.kind)
            .filter(|(_, s)| s.oauth2.is_some())
            .map(|(app, sign_in)| Self::App(app, sign_in))
    }

    /// Whether it wants a token now (`force`: the service no longer takes the one it has).
    pub(crate) fn wanted(self, credential: &Credential, force: bool) -> bool {
        match self {
            Self::App(_, sign_in) => oauth::wanted(sign_in, credential, force),
            Self::Own => super::oauth2::wanted(credential, force),
        }
    }

    /// The credential with a fresh token, kept in it.
    pub(crate) async fn fresh(
        self,
        effects: &dyn Effects,
        name: &str,
        credential: &Credential,
    ) -> Result<Credential, String> {
        match self {
            Self::App(app, sign_in) => app_fresh(effects, app, sign_in, name, credential).await,
            Self::Own => own_fresh(effects, name, credential).await,
        }
    }
}
