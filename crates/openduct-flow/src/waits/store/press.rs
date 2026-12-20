// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An approval answered by a press in the chat ([`crate::messenger_wait::in_chat`]): each button's press sealed with
//! the runs that wait's own key, a press read back and checked against it, and what a press is checked against - the
//! approval's form (who may answer) and how it was asked (whose message started the run).

use super::{Head, Waits, wait_of};
use crate::forms::Form;
use crate::messenger_wait::Asked;
use crate::messenger_wait::in_chat::{self, Choice, Presses};

/// An approval waiting for a press, as a press is checked against it.
#[derive(Debug, Clone)]
pub struct Pressed {
    /// The approval's token.
    pub token: String,
    pub choice: Choice,
    /// The workflow it waits in.
    pub workflow: String,
    /// Its page's form: who alone may answer.
    form: Option<Form>,
    /// How it was asked: where, and whose message started the run.
    asked: Option<Asked>,
}

impl Pressed {
    /// The app its question went through.
    pub fn app(&self) -> Option<&str> {
        self.asked.as_ref()?.place.as_ref().map(|p| p.app.as_str())
    }

    /// The person whose message started the run, as `approvers` names them (`telegram:12345`).
    pub fn requester(&self) -> Option<&str> {
        self.asked.as_ref()?.requester.as_deref()
    }

    /// Whom the approval names, as its form has them (none: anyone in the chat).
    pub fn approvers(&self) -> &[String] {
        self.form
            .as_ref()
            .and_then(|f| f.approval.as_ref())
            .map_or(&[], |a| a.approvers.as_slice())
    }
}

impl Waits {
    /// The presses of the buttons of the approval waiting at `token`, each choice's sealed (Change's when asked for).
    pub(crate) async fn presses(&self, token: &str, change: bool) -> Result<Presses, String> {
        let inner = self.inner.lock().await;
        let key = Self::key_of(&inner)?;
        Ok(Presses {
            approve: in_chat::data(&key, token, Choice::Approve),
            reject: in_chat::data(&key, token, Choice::Reject),
            change: change.then(|| in_chat::data(&key, token, Choice::Change)),
        })
    }

    /// What a press of a button (`data`) answers, when it is one of the runs that wait's, sealed with their key, for
    /// an approval that waits (or waited): none for anything else - another button, a press made up or changed.
    pub async fn pressed(&self, data: &str) -> Result<Option<Pressed>, String> {
        let mut inner = self.inner.lock().await;
        let found = async {
            self.read(&mut inner).await?;
            let Some((token, choice)) = in_chat::read(&Self::key_of(&inner)?, data) else {
                return Ok(None);
            };
            let Some(entry) = inner.entries.get(&token) else {
                // Gone on already: a late press, told so.
                return Ok(Some(Pressed {
                    token,
                    choice,
                    workflow: String::new(),
                    form: None,
                    asked: None,
                }));
            };
            let (workflow, at) = (entry.summary.workflow.clone(), entry.at);
            let head: Head = serde_json::from_value(wait_of(self.record_at(&mut inner, at).await?))
                .map_err(|e| format!("a run that waits does not read: {e}"))?;
            Ok(Some(Pressed {
                token,
                choice,
                workflow,
                form: head.waiting.form.as_ref().and_then(Form::from_json),
                asked: head.waiting.asked.map(|a| *a),
            }))
        }
        .await;
        if found.is_err() {
            inner.client = None;
        }
        found
    }
}
