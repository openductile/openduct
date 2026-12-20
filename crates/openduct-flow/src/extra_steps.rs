// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Steps that each live in a module of their own, run through one place: a message said in the chat during a run
//! ([`crate::chat::during`]), the studio's own API ([`crate::own_api`]), a run's file shared by link
//! ([`crate::files::share`]), a picture made again ([`crate::files::picture`]), an e-invoice read ([`crate::einvoice`]),
//! a conversation that fills in fields ([`crate::intake`]), the suppression list kept ([`crate::sending::events`]), a
//! device's function called on Device Connect ([`crate::devices::step`]).

use openduct_expr::{Env, Value};

use crate::run::Effects;
use crate::template::Template;

/// One of these steps.
#[derive(Debug, Clone)]
pub enum ExtraStep {
    /// A message to the person in the chat the run came from (`chat_message: {say}`).
    ChatSay(Template),
    /// The studio's own API: workflows, runs, metrics; a run started, a workflow turned on or off (`openduct`).
    OwnApi(Box<crate::own_api::OwnApi>),
    /// A run's file given an address for a while (`share_file`).
    ShareFile(Box<crate::files::share::ShareStep>),
    /// A picture resized, cropped, padded, converted, compressed or given a logo; or its details (`picture`).
    Picture(Box<crate::files::picture::PictureStep>),
    /// An e-invoice read: XRechnung, Peppol BIS, Factur-X, ZUGFeRD; UBL or CII, as XML or inside a PDF (`read_einvoice`).
    EInvoice(Box<crate::einvoice::EInvoiceStep>),
    /// A conversation that fills in fields, one message a run: the model reads, rules decide (`intake`).
    Intake(Box<crate::intake::IntakeStep>),
    /// The workspace's suppression list kept from a delivery event, or by hand (`suppression`).
    Suppression(Box<crate::sending::events::SuppressionStep>),
    /// One function called on one device on Device Connect (`device_connect`).
    Device(Box<crate::devices::DeviceStep>),
}

impl ExtraStep {
    /// What a run's record calls it.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::ChatSay(_) => "chat_message",
            Self::OwnApi(_) => "openduct",
            Self::ShareFile(_) => "share_file",
            Self::Picture(_) => "picture",
            Self::EInvoice(_) => "read_einvoice",
            Self::Intake(_) => "intake",
            Self::Suppression(_) => "suppression",
            Self::Device(_) => "device_connect",
        }
    }

    /// Whether it reaches something outside the workflow that can fail for a moment.
    pub fn reaches_outside(&self) -> bool {
        match self {
            Self::ChatSay(_) | Self::Picture(_) | Self::EInvoice(_) => false,
            // The list is kept on the broker, as the studio's own records are.
            Self::Suppression(_) => true,
            Self::OwnApi(_) | Self::Device(_) => true,
            // A store reached over the network; the installation's own links are kept on the broker beside it.
            Self::ShareFile(s) => s.via.is_some(),
            // Its model, or a store of the workflow's own; a data table or the broker is the installation's.
            Self::Intake(i) => i.credential.is_some() || !i.kept_by_openduct(),
        }
    }
}

impl ExtraStep {
    /// Runs the step - of the workflow `asked_by.0`, named `asked_by.1` - for its result.
    pub(crate) async fn run(
        &self,
        effects: &dyn Effects,
        files: &crate::files::RunFiles,
        details: &Value,
        asked_by: (&str, &str),
        env: &Env<'_>,
    ) -> Result<Value, String> {
        match self {
            Self::ChatSay(text) => {
                let said = text.render(env).map_err(|e| format!("say: {e}"))?;
                let said = crate::chat::cut(said.trim(), crate::chat::during::MAX_SAID);
                Ok(Value::from_json(&crate::chat::during::say(details, &said)))
            }
            Self::OwnApi(step) => crate::own_api::run(effects, step, env).await,
            Self::ShareFile(step) => crate::files::share::run(effects, files, step, asked_by, env).await,
            Self::Picture(step) => step.run(effects, files, env).await,
            Self::EInvoice(step) => step.run(effects, files, env).await,
            Self::Intake(step) => step.run(effects, asked_by, env).await,
            Self::Suppression(step) => step.run(effects, env).await,
            Self::Device(step) => step.run(effects, env).await,
        }
    }
}
