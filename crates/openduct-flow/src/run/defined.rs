// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The work of a step that runs an app's action (see [`crate::app_files`]): its request sent through the run's
//! effects - so a preview shows a write and does not send it, and the private-network rule holds - and its answer
//! read; a list action page after page, up to its most.

use openduct_expr::{Env, Record, Value};

use super::outside::Effects;
use crate::apps::Credential;
use crate::model::Defined;

/// A fresh token for an OAuth sign-in's credential, kept in it: refreshed (a person's sign-in) or fetched (client
/// credentials). The HTTP step signed in with an app's credential gets its token the same way.
async fn fresh(effects: &dyn Effects, d: &Defined, credential: &Credential) -> Result<Credential, String> {
    let sign_in = d
        .app
        .sign_in(&credential.kind)
        .ok_or_else(|| format!("{} has no sign-in {}", d.app.name, credential.kind))?;
    crate::http_step::tokens::app_fresh(effects, d.app, sign_in, &d.credential, credential).await
}

fn status_of(answer: &Value) -> u64 {
    match answer {
        Value::Record(r) => r
            .get("status")
            .and_then(|s| crate::template::as_text(s).parse().ok())
            .unwrap_or(0),
        _ => 0,
    }
}

/// Sends an action's request: its answer kept as a file when the action says its answer is one.
async fn send(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    action: &crate::app_files::Action,
    request: super::HttpRequest,
) -> Result<Value, String> {
    if action.file {
        return crate::files::steps::kept(effects, files, request, crate::files::Response::File).await;
    }
    effects.http(request).await
}

/// The step's inputs, each worked out for this run.
pub(super) fn inputs(d: &Defined, env: &Env<'_>) -> Result<Value, String> {
    let mut inputs = Record::new();
    for (name, tree) in &d.inputs {
        inputs.insert(
            name.clone(),
            super::tree(tree, env).map_err(|e| format!("{name}: {e}"))?,
        );
    }
    Ok(Value::record(inputs))
}

/// The step's result: what the action gave, the records of every page of a list, or (a preview) what would be sent.
pub(crate) async fn run(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    d: &Defined,
    env: &Env<'_>,
) -> Result<Value, String> {
    run_keyed(effects, files, d, env, None).await
}

/// The same, its request that changes something carrying `key` (see [`super::http::with_key`]): a list read page
/// after page carries none, and each request that follows the action's own carries the key with its number.
pub(crate) async fn run_keyed(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    d: &Defined,
    env: &Env<'_>,
    key: Option<&str>,
) -> Result<Value, String> {
    // An app with no sign-in, in a step that names no credential: there is none to read.
    let mut credential = if d.credential.is_empty() && d.app.open {
        Credential {
            kind: d.app.id.clone(),
            ..Default::default()
        }
    } else {
        effects.credential(&d.credential)?
    };
    if credential.kind != "test" && d.app.sign_in(&credential.kind).is_none() {
        let kinds: Vec<&str> = d.app.sign_ins.iter().map(|s| s.id.as_str()).collect();
        return Err(format!(
            "{} is a {} credential: {} takes {}",
            d.credential,
            credential.kind,
            d.app.name,
            kinds.join(" or ")
        ));
    }
    // What the install's registration holds beside its client (a developer token) is read with the credential.
    if let Some(sign_in) = d.app.sign_in(&credential.kind)
        && sign_in
            .oauth2
            .as_ref()
            .is_some_and(|o| !o.registration_fields.is_empty())
    {
        let registration = effects.registration(&d.app.id);
        credential = crate::app_files::oauth::with_registration(sign_in, &credential, registration.as_ref());
    }
    let (_, action) = d
        .app
        .action(Some(&d.action))
        .ok_or_else(|| format!("{} has no action {}", d.app.name, d.action))?;
    let inputs = inputs(d, env)?;
    let oauth = d.app.sign_in(&credential.kind).filter(|s| s.oauth2.is_some());
    if let Some(sign_in) = oauth
        && crate::app_files::oauth::wanted(sign_in, &credential, false)
    {
        credential = fresh(effects, d, &credential).await?;
    }
    // app generator: an action that calls a tool of the app's MCP server, not a request of its own.
    if action.mcp.is_some() {
        return crate::app_files::mcp_action::run(effects, d.app, action, &credential, &inputs).await;
    }
    let mut page = Value::Null;
    let mut items: Vec<Value> = Vec::new();
    let key = key.filter(|_| action.items.is_none());
    let keyed = |request: &mut super::HttpRequest| {
        if let Some(key) = key {
            super::http::with_key(request, key);
        }
    };
    for _ in 0..action.max_pages {
        let mut request = crate::app_files::request(d.app, action, &credential, &inputs, &page)?;
        crate::app_files::follow_ups::load_file_body(effects, files, &mut request).await?; // messaging
        keyed(&mut request);
        let mut answer = send(effects, files, action, request).await?;
        // A token the vendor no longer takes: a fresh one, and the request once more.
        if status_of(&answer) == 401
            && let Some(sign_in) = oauth
            && crate::app_files::oauth::wanted(sign_in, &credential, true)
        {
            credential = fresh(effects, d, &credential).await?;
            let mut again = crate::app_files::request(d.app, action, &credential, &inputs, &page)?;
            crate::app_files::follow_ups::load_file_body(effects, files, &mut again).await?;
            keyed(&mut again);
            answer = send(effects, files, action, again).await?;
        }
        // Too many requests: sent again after the wait the app asks for (a test run does not wait).
        let mut tries = 0;
        while let Some(wait) = crate::app_files::again::wait_before_again(&answer, tries) {
            effects.sleep(wait).await;
            tries += 1;
            let mut again = crate::app_files::request(d.app, action, &credential, &inputs, &page)?;
            crate::app_files::follow_ups::load_file_body(effects, files, &mut again).await?;
            keyed(&mut again);
            answer = send(effects, files, action, again).await?;
        }
        // A test run answers with what it would have sent.
        if let Value::Record(r) = &answer
            && r.get("test").is_some()
        {
            return Ok(answer);
        }
        let got = crate::app_files::answer(d.app, action, &credential, &inputs, &answer, &page)?;
        if action.items.is_none() && !action.then.is_empty() {
            let asked = (&credential, &inputs);
            return follow_up(effects, files, d, action, asked, got.result, key).await; // messaging
        }
        if action.items.is_none() {
            return Ok(got.result);
        }
        items.extend(got.items);
        if matches!(got.next, Value::Null) {
            break;
        }
        page = got.next;
    }
    Ok(Value::list(items))
}

// messaging
/// The requests that follow an action's own, in order, each reading `input.previous` (what the one before gave):
/// the last one's result. A test run stops at the first, answered with what it would send.
async fn follow_up(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    d: &Defined,
    action: &crate::app_files::Action,
    (credential, inputs): (&Credential, &Value),
    first: Value,
    key: Option<&str>,
) -> Result<Value, String> {
    let mut answers = vec![first];
    for (n, next) in action.then.iter().enumerate() {
        let given = crate::app_files::follow_ups::with_previous(inputs, &answers);
        let mut request = crate::app_files::request(d.app, next, credential, &given, &Value::Null)?;
        crate::app_files::follow_ups::load_file_body(effects, files, &mut request).await?;
        if let Some(key) = key {
            super::http::with_key(&mut request, &format!("{key}-{}", n + 1));
        }
        let mut answer = send(effects, files, next, request).await?;
        if let Value::Record(r) = &answer
            && r.get("test").is_some()
        {
            return Ok(answer);
        }
        let mut result =
            crate::app_files::answer(d.app, next, credential, &given, &answer, &Value::Null)?.result;
        // A request that waits on a job: asked again, every so often, until its result says the work is done -
        // and no more often, or longer, than its definition allows.
        if let Some(wait) = &next.wait {
            let mut asked = 1;
            while !crate::app_files::follow_ups::done(next, &result)? {
                if asked >= wait.tries {
                    return Err(format!(
                        "{}'s {} was not done after {asked} asks ({} seconds)",
                        d.app.name,
                        action.label,
                        u64::from(asked) * wait.every.as_secs()
                    ));
                }
                effects.sleep(wait.every).await;
                asked += 1;
                let mut again = crate::app_files::request(d.app, next, credential, &given, &Value::Null)?;
                crate::app_files::follow_ups::load_file_body(effects, files, &mut again).await?;
                answer = send(effects, files, next, again).await?;
                result =
                    crate::app_files::answer(d.app, next, credential, &given, &answer, &Value::Null)?.result;
            }
        }
        answers.push(result);
    }
    Ok(answers.pop().unwrap_or(Value::Null))
}
