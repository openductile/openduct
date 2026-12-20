// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An approval answered in the chat: a press of one of its buttons comes back with the bot's news - to a workflow's
//! trigger on that bot, at its address - and is taken here before the trigger sees it
//! ([`openduct_flow::in_chat`]). Signed as the messenger signs its deliveries, its press sealed with the runs that
//! wait's own key, pressed by someone the approval lets answer: the press is the approval's answer, the first one in
//! the log, as on its page. The presser is told what it did - "Approved", "Already answered", "Only the person who
//! asked may answer this" - and the question's message is changed to say what it came to once the run goes on.
//! Every other press, and every message, goes to the trigger as before.

use hyper::StatusCode;
use openduct_flow::AppTrigger;
use openduct_flow::app_files::hook::{self, Delivery};
use openduct_flow::in_chat::{self, Press};
use openduct_flow::waits::{Answered, Pressed};

use crate::State;
use crate::http::{Answer, json, problem};
use crate::model::WorkflowRecord;
use crate::workflows::now_ms;

/// A delivery from `app` to the workflow of `record`, when it is a press of an approval's button: its answer - none
/// for anything else, which the trigger takes as before.
pub(crate) async fn taken(
    state: &State,
    record: &WorkflowRecord,
    t: &AppTrigger,
    (app, secret): (&str, Option<&str>),
    delivery: &Delivery<'_>,
) -> Option<Answer> {
    let press = in_chat::press_of(app, &hook::body_json(delivery))?;
    let (_, def) = t.definition()?;
    // Believed only as signed: who pressed is the messenger's word.
    if let Err(refused) = hook::verified(def, secret, &t.settings, delivery, now_ms()) {
        let status = StatusCode::from_u16(refused.status).unwrap_or(StatusCode::UNAUTHORIZED);
        return Some(problem(status, &refused.reason));
    }
    let pressed = match state.waits.pressed(&press.data).await {
        Ok(Some(p)) => p,
        // Not sealed with this studio's key: a button of the workflow's own, for its trigger.
        Ok(None) => return None,
        Err(e) => return Some(problem(StatusCode::SERVICE_UNAVAILABLE, &e)),
    };
    let said = answer(state, record, &press, &pressed).await;
    let (words, refused) = match &said {
        Ok(words) => (words.as_str(), false),
        Err(words) => (words.as_str(), true),
    };
    tracing::debug!(
        workflow = record.id,
        app,
        refused,
        "a press of an approval's button"
    );
    Some(json(StatusCode::OK, &in_chat::reply(&press, words, refused)))
}

/// The press taken as the approval's answer: what the presser is told - or why it was not taken.
async fn answer(
    state: &State,
    record: &WorkflowRecord,
    press: &Press,
    pressed: &Pressed,
) -> Result<String, String> {
    if pressed.workflow.is_empty() {
        return Err(closed(state, &pressed.token).await);
    }
    // The approval's own messenger, and a workflow of the same workspace as the bot's.
    let same_place = match state.model.workflows.get(&pressed.workflow).await {
        Some(w) => w.workspace == record.workspace && pressed.app() == Some(press.app),
        None => false,
    };
    if !same_place {
        return Err("This button is not one of this chat's approvals.".to_owned());
    }
    if !in_chat::may_press(pressed.approvers(), &press.by, pressed.requester()) {
        return Err(if pressed.approvers().iter().any(|a| a == "requester") {
            "Only the person who asked may answer this.".to_owned()
        } else {
            "You are not one of the people who may answer this.".to_owned()
        });
    }
    let result = pressed.choice.result(&press.answered_by());
    match state.waits.answer(&pressed.token, "answer", &result).await {
        Ok(Answered::Taken) => Ok(pressed.choice.said().to_owned()),
        Ok(Answered::Already(_)) => Err("Already answered: this press changes nothing.".to_owned()),
        Ok(Answered::Unknown) => Err(closed(state, &pressed.token).await),
        Err(e) => {
            tracing::warn!(error = e, "a press could not be kept");
            Err("Not taken just now: press again in a moment.".to_owned())
        }
    }
}

/// What a press of a request that has gone on is told.
async fn closed(state: &State, token: &str) -> String {
    match state.waits.closed(token).await {
        Ok(Some(c)) if c.by == "timeout" => "This request expired: an answer now changes nothing.".to_owned(),
        Ok(Some(_)) => "Already answered: this press changes nothing.".to_owned(),
        _ => "This request is closed.".to_owned(),
    }
}
