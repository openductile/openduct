// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Check a credential: whether it works, asked of its service as a step would ask it - through the workspace's
//! effects and a preview, so nothing is ever written - and said in words, never with what the service answered.
//!
//! - **A model's API** (`ai`): its service lists its models.
//! - **An app**: a sign-in started and never finished is said at once, asking nothing; otherwise the app's `check`
//!   action (one that reads and needs nothing given), or the first such action, is asked once, with no retry. An
//!   app with no such action says it cannot be checked here.
//! - **Any other kind** says there is no check for it yet: a step's Test tries it.
//!
//! `POST /api/credentials/{name}/test` answers `{works, state, words, asked}`: `works` true, false, or null when
//! nothing was asked; `state` one of `works`, `not_connected`, `run_out`, `failed`, `no_check`; `asked` the label of
//! the action asked, when one was.

use hyper::StatusCode;
use openduct_expr::Value as Data;
use openduct_flow::Event;
use openduct_flow::app_files::Grant;
use openduct_flow::app_files::oauth::{NOT_CONNECTED, RUN_OUT};
use serde_json::{Value, json};

use crate::State;
use crate::api::access;
use crate::http::{Answer, Call, json, problem};
use crate::model::{PRODUCTION, Role};

/// The answer: whether it works (None: nothing was asked), in which state, in words, and what was asked.
fn said(works: Option<bool>, state: &str, words: &str, asked: Option<&str>) -> Answer {
    json(
        StatusCode::OK,
        &json!({ "works": works, "state": state, "words": words, "asked": asked }),
    )
}

pub(crate) async fn check(state: &State, call: &Call, name: &str) -> Answer {
    let access = match access(state, call, Role::Editor).await {
        Ok(a) => a,
        Err(answer) => return answer,
    };
    let workspace = access.workspace.id.clone();
    if !state.vault.found(&workspace, PRODUCTION, name) {
        return problem(StatusCode::NOT_FOUND, "no such credential");
    }
    // credential sharing: a check asks the service with it, so only someone who may use it checks it.
    if state
        .vault
        .usable(&workspace, PRODUCTION, name, Some(&access.user.id))
        .is_none()
    {
        return problem(
            StatusCode::FORBIDDEN,
            "this is someone's personal credential: only they, and the people they share it with, check it",
        );
    }
    let effects = match state.effects_as(&workspace, Some(&access.user.id)) {
        Ok(e) => e,
        Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
    };
    // outside stores of secrets: a field kept in one is read from it, as a run would - so the check says whether
    // the store answers too.
    let credential = match effects.credential(name) {
        Ok(c) => c,
        Err(e) => return said(Some(false), "failed", &e, None),
    };
    if credential.kind == "ai" {
        let found = match openduct_flow::models_request(&credential) {
            Ok(request) => effects
                .http(request)
                .await
                .and_then(|a| openduct_flow::models_in(&a)),
            Err(e) => Err(e),
        };
        return match found {
            Ok(models) if models.is_empty() => {
                said(Some(true), "works", "It works: the service answered.", None)
            }
            Ok(models) => said(
                Some(true),
                "works",
                &format!("It works: the service offers {} models.", models.len()),
                None,
            ),
            Err(e) => said(Some(false), "failed", &e, None),
        };
    }
    let Some((app, sign_in)) = openduct_flow::app_files::by_credential(&credential.kind) else {
        return said(
            None,
            "no_check",
            "There is no check for this kind of credential yet: a step's Test tries it.",
            None,
        );
    };
    let held = |field: &str| credential.fields.get(field).is_some_and(|v| !v.is_empty());
    let signs_in = sign_in
        .oauth2
        .as_ref()
        .is_some_and(|o| o.grant == Grant::AuthorizationCode);
    if signs_in && !held("refresh_token") && !held("access_token") {
        return said(
            Some(false),
            "not_connected",
            &format!("Not connected yet: connect it, to sign in at {}.", app.name),
            None,
        );
    }
    let Some((action, how)) = app.check_action() else {
        return said(
            None,
            "no_check",
            &format!(
                "{} has no action a check can ask: a step's Test tries it.",
                app.name
            ),
            None,
        );
    };
    // One step of the app, previewed: what it asks is a read, and a preview sends nothing that writes.
    let definition = json!({
        "name": "Check a credential",
        "steps": [{ "name": "check", app.id.as_str(): { "action": action, "credential": name } }],
    });
    let workflow = match crate::workflows::checked(&workspace, Some(&definition), "credential-check") {
        Ok(w) => w,
        Err(answer) => return answer,
    };
    let event = Event {
        value: Data::Null,
        details: Data::from_json(&json!({ "trigger": "check" })),
    };
    let ran = openduct_flow::run(&workflow, &event, &openduct_flow::Preview::new(effects)).await;
    let asked = Some(how.label.as_str());
    match ran.steps.first().map(|s| s.error.clone()) {
        Some(None) => said(
            Some(true),
            "works",
            &format!("It works: {} answered.", app.name),
            asked,
        ),
        Some(Some(e)) if e.contains(NOT_CONNECTED) => said(Some(false), "not_connected", &e, asked),
        Some(Some(e)) if e.contains(RUN_OUT) => said(Some(false), "run_out", &e, asked),
        Some(Some(e)) => said(Some(false), "failed", &e, asked),
        None => said(Some(false), "failed", &outcome_words(&ran.to_json()), asked),
    }
}

/// Why a check made no step's record: the run's own words.
fn outcome_words(run: &Value) -> String {
    run.get("error")
        .and_then(Value::as_str)
        .unwrap_or("the check did not run")
        .to_owned()
}
