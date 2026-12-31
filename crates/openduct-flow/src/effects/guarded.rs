// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The send guard where a real run's effects send ([`crate::send_guard`]): a request to a messaging service no app's
//! action checked, held; an e-mail checked by its addresses; a production account's credential refused - each in a
//! development or test workspace only.

use std::sync::Arc;

use openduct_expr::Value;

use super::Live;
use crate::apps::Credential;
use crate::run::{EmailRequest, HttpRequest};
use crate::send_guard::Guard;

impl Live {
    /// These effects, with their workspace's send guard read from `source` at each send.
    #[must_use]
    pub fn with_send_guard(mut self, source: Arc<dyn crate::send_guard::Source>) -> Self {
        self.guard = Some(source);
        self
    }

    /// The workspace's guard now.
    pub(super) fn guard_now(&self) -> Option<Arc<Guard>> {
        self.guard.as_ref().and_then(|s| s.guard())
    }

    /// The held step's result, when `r` goes to a messaging service by its address, no app's action checked it, and
    /// the workspace holds its sends.
    pub(super) fn raw_held(&self, r: &HttpRequest) -> Option<Value> {
        crate::send_guard::raw::held_request(self.guard_now()?.as_ref(), r)
    }

    /// The refusal of a request held: for the ways of sending that have no result of their own to give back.
    pub(super) fn refuse_held(&self, r: &HttpRequest) -> Result<(), String> {
        match self.raw_held(r) {
            Some(held) => Err(format!(
                "held: {}",
                crate::send_guard::held_note(&held)
                    .map(|n| n.to_json())
                    .unwrap_or_default()
            )),
            None => Ok(()),
        }
    }

    /// An e-mail as the guard lets it go, or the held step's result.
    pub(super) fn mail_checked(&self, request: EmailRequest) -> Result<EmailRequest, Value> {
        crate::send_guard::mail::checked(self.guard_now().as_deref(), request)
    }

    /// The credential called `name`, refused when it is a production account and the workspace holds its sends.
    pub(super) fn checked_credential(
        &self,
        name: &str,
        credential: Credential,
    ) -> Result<Credential, String> {
        if let Some(guard) = self.guard_now().filter(|g| g.holds()) {
            let marked = self.secrets.as_ref().is_some_and(|s| s.production(name));
            crate::send_guard::accounts::refused(guard.environment_word(), name, &credential, marked)?;
        }
        crate::unsaid::handed(&credential);
        Ok(credential)
    }
}
