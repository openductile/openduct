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

/// The step's inputs, each worked out for this run; those the action marks `one_line` on one line, for every request
/// it makes.
pub(super) fn inputs(d: &Defined, env: &Env<'_>) -> Result<Value, String> {
    let mut inputs = Record::new();
    for (name, tree) in &d.inputs {
        inputs.insert(
            name.clone(),
            super::tree(tree, env).map_err(|e| format!("{name}: {e}"))?,
        );
    }
    let inputs = Value::record(inputs);
    match d.app.action(Some(&d.action)) {
        Some((_, action)) => crate::app_files::one_line::given(d.app, action, &inputs),
        None => Ok(inputs),
    }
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
    let (named, action) = d
        .app
        .action(Some(&d.action))
        .ok_or_else(|| format!("{} has no action {}", d.app.name, d.action))?;
    // The header its service takes a key in, when the app says it honours one for this action.
    let header = d
        .app
        .idempotency
        .as_ref()
        .filter(|k| k.covers(named))
        .map(|k| k.header.as_str());
    let inputs = inputs(d, env)?;
    // The send guard of a development or test workspace: whom the action reaches, checked before anything is sent -
    // held whole when one is not on the test list. Its requests then go as checked.
    let guard = effects.send_guard();
    let inputs = match crate::send_guard::action::check(guard.as_deref(), d.app, action, &credential, inputs)
    {
        crate::send_guard::action::Checked::Held(held) => return Ok(held),
        crate::send_guard::action::Checked::Go(inputs) => inputs,
    };
    let asked = Asked {
        d,
        action,
        header,
        key,
    };
    crate::send_guard::raw::checked(sent(effects, files, asked, credential, inputs)).await
}

/// What an action's requests are made of, besides its credential and inputs.
struct Asked<'a> {
    d: &'a Defined,
    action: &'a crate::app_files::Action,
    /// The header its service takes a key in.
    header: Option<&'a str>,
    key: Option<&'a str>,
}

/// The action's requests, sent: its token made fresh first, page after page for a list.
async fn sent(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    asked: Asked<'_>,
    mut credential: Credential,
    inputs: Value,
) -> Result<Value, String> {
    let Asked {
        d,
        action,
        header,
        key,
    } = asked;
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
    // Rows by column names: the header row read first, and the record put in its order - the request after it is
    // the action's own, or the one for a row that has the key (see [`crate::app_files::header_row`]).
    let (action, inputs) = match &action.header_row {
        None => (action, inputs),
        Some(h) => {
            let make =
                |c: &Credential| crate::app_files::header_row::first_request(d.app, action, c, &inputs);
            let answer = ask(effects, files, (d, &h.read, oauth), &mut credential, make).await?;
            if test_answer(&answer) {
                return Ok(answer);
            }
            let rows = crate::app_files::answer(d.app, &h.read, &credential, &inputs, &answer, &Value::Null)?;
            let inputs = crate::app_files::header_row::given(d.app, h, &inputs, &rows.result)?;
            (h.chosen(action, &inputs), inputs)
        }
    };
    let mut page = Value::Null;
    let mut items: Vec<Value> = Vec::new();
    let key = key.filter(|_| action.items.is_none());
    for _ in 0..action.max_pages {
        let make = |c: &Credential| {
            let mut request = crate::app_files::request(d.app, action, c, &inputs, &page)?;
            if let Some(key) = key {
                super::http::with_key(&mut request, key, header);
            }
            Ok(request)
        };
        let answer = ask(effects, files, (d, action, oauth), &mut credential, make).await?;
        // A test run answers with what it would have sent.
        if test_answer(&answer) {
            return Ok(answer);
        }
        let got = crate::app_files::answer(d.app, action, &credential, &inputs, &answer, &page)?;
        if action.items.is_none() && !action.then.is_empty() {
            let asked = (&credential, &inputs);
            let key = key.map(|k| (k, header));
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

/// A test run's answer: what it would have sent, sent nowhere.
fn test_answer(answer: &Value) -> bool {
    matches!(answer, Value::Record(r) if r.get("test").is_some())
}

/// One of an action's requests sent (`make` makes it with the credential at hand): again with a fresh token when
/// the vendor no longer takes the one it had, and again after the wait the app asks for when there were too many.
async fn ask(
    effects: &dyn Effects,
    files: &crate::files::RunFiles,
    (d, action, oauth): (
        &Defined,
        &crate::app_files::Action,
        Option<&crate::app_files::SignIn>,
    ),
    credential: &mut Credential,
    make: impl Fn(&Credential) -> Result<super::HttpRequest, String>,
) -> Result<Value, String> {
    let mut request = make(credential)?;
    crate::app_files::follow_ups::load_file_body(effects, files, &mut request).await?; // messaging
    let mut answer = send(effects, files, action, request).await?;
    if status_of(&answer) == 401
        && let Some(sign_in) = oauth
        && crate::app_files::oauth::wanted(sign_in, credential, true)
    {
        *credential = fresh(effects, d, credential).await?;
        let mut again = make(credential)?;
        crate::app_files::follow_ups::load_file_body(effects, files, &mut again).await?;
        answer = send(effects, files, action, again).await?;
    }
    // Too many requests: sent again after the wait the app asks for (a test run does not wait).
    let mut tries = 0;
    while let Some(wait) = crate::app_files::again::wait_before_again(&answer, tries) {
        effects.sleep(wait).await;
        tries += 1;
        let mut again = make(credential)?;
        crate::app_files::follow_ups::load_file_body(effects, files, &mut again).await?;
        answer = send(effects, files, action, again).await?;
    }
    Ok(answer)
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
    key: Option<(&str, Option<&str>)>,
) -> Result<Value, String> {
    let mut answers = vec![first];
    for (n, next) in action.then.iter().enumerate() {
        let given = crate::app_files::follow_ups::with_previous(inputs, &answers);
        let mut request = crate::app_files::request(d.app, next, credential, &given, &Value::Null)?;
        crate::app_files::follow_ups::load_file_body(effects, files, &mut request).await?;
        if let Some((key, header)) = key {
            super::http::with_key(&mut request, &format!("{key}-{}", n + 1), header);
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
