// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A webhook that treats repeats as one (`idempotency:` on its trigger): each call's key is worked out from the call -
//! once its caller is signed in - and a call whose key was seen within `keep` starts no run.
//!
//! - **The first call** runs, as any call does; its caller's answer is kept with its key.
//! - **A repeat after it was answered** is given the same answer - the respond step's status, headers and body, or the
//!   `202` - with `x-openduct-repeat-of: <run>`.
//! - **A repeat while the first still runs** is answered `409` with `Retry-After`: the seconds until the first
//!   caller's answer is due. Past that, it is given the `202` the first caller got.
//! - **The same key with another call** (another body, path or query) is refused `422` - when the key is read from a
//!   header; a key read from the body is the sender's own id for the event, and its resend is the event.
//! - **A repeat of a call whose run failed** is given its `500` again (`failed: answer`, the default: nothing is sent
//!   twice); with `failed: run_again`, the failed run runs again from the step it failed at, as Run again does.
//! - **A call with no key** is refused `400` (`required: true`, the default) or runs as any call (`required: false`).
//!
//! Which call holds a key is decided by the order of the workflow's key log (see [`log`]), so two calls with one key
//! at the same moment - on one node or on two - start one run. A key is kept for `keep`, never longer than the
//! workflow keeps its runs; installations that keep no record values refuse the setting.

mod log;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::StatusCode;
use hyper::header::{HeaderName, HeaderValue};
use openduct_broker::client::Shared;
use openduct_flow::runner::Topics;
use openduct_flow::{AfterFailure, Idempotency};
use ring::digest;
use serde_json::{Value, json};

use crate::State;
use crate::history::records_from;
use crate::hooks::{Taken, kept, reply};
use crate::http::{Answer, Call, json as answer_json, problem};
pub(crate) use log::Keys;
use log::{Claim, Entry, GIVE_UP, Hash, LEASE, MAX_KEYS, Seen, now_ms};

/// The header a repeat's answer carries: the run of the call it repeats.
pub(crate) const REPEAT_OF: &str = "x-openduct-repeat-of";
/// The header the event of a call that holds a key carries: its claim, found again if its node is lost.
const CLAIM: &str = "openduct-key-claim";
/// The largest answer kept to give again: a larger one is given again from the run's history.
const MAX_KEPT_ANSWER: usize = 1024 * 1024;
/// How long after its claim a call answered at once is answered at the latest.
const AT_ONCE: Duration = Duration::from_secs(10);
/// Beyond the time a caller waits for its run, before its answer counts as late.
const LATE: Duration = Duration::from_secs(5);

/// What a call that treats repeats as one came to, counted for the trigger's window.
#[derive(Debug, Clone, Copy)]
enum Counted {
    AnsweredAgain,
    InFlight,
    OtherCall,
    WithoutKey,
    RanAgain,
}

#[derive(Debug, Default, Clone, Copy)]
struct Counts {
    answered_again: u64,
    in_flight: u64,
    other_call: u64,
    without_key: u64,
    ran_again: u64,
}

/// The keys of repeats, and what repeats came to on this node.
#[derive(Debug)]
pub(crate) struct Repeats {
    pub(crate) keys: Keys,
    counts: Mutex<HashMap<String, Counts>>,
    since: i64,
}

impl Default for Repeats {
    fn default() -> Self {
        Self {
            keys: Keys::default(),
            counts: Mutex::new(HashMap::new()),
            since: now_ms(),
        }
    }
}

/// The most workflows whose repeats are counted.
const MAX_COUNTED: usize = 10_000;

impl Repeats {
    fn count(&self, workflow: &str, what: Counted) {
        let Ok(mut all) = self.counts.lock() else {
            return;
        };
        if !all.contains_key(workflow) && all.len() >= MAX_COUNTED {
            return;
        }
        let c = all.entry(workflow.to_owned()).or_default();
        let n = match what {
            Counted::AnsweredAgain => &mut c.answered_again,
            Counted::InFlight => &mut c.in_flight,
            Counted::OtherCall => &mut c.other_call,
            Counted::WithoutKey => &mut c.without_key,
            Counted::RanAgain => &mut c.ran_again,
        };
        *n = n.saturating_add(1);
    }

    /// What the trigger's window shows: the repeats this node took since it started, and the keys kept now.
    pub(crate) async fn shown(&self, shared: &Shared, workflow: &str) -> Value {
        let c = self
            .counts
            .lock()
            .ok()
            .and_then(|all| all.get(workflow).copied())
            .unwrap_or_default();
        json!({
            "since": self.since,
            "answered_again": c.answered_again,
            "in_flight": c.in_flight,
            "other_call": c.other_call,
            "without_key": c.without_key,
            "ran_again": c.ran_again,
            "keys": self.keys.held(shared, workflow).await,
        })
    }
}

/// The answer to a call to a webhook that treats repeats as one.
pub(crate) async fn answered(state: &State, call: &Call, mut taken: Taken, setting: &Idempotency) -> Answer {
    let id = taken.record.id.clone();
    // Keep nothing: the keys and their answers are values kept between runs.
    if let Err(e) = openduct_flow::keep_values::needed_for("webhook.idempotency") {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let key = match key_of(setting, &taken.value, &taken.details) {
        Ok(key) => key,
        Err(e) => return problem(StatusCode::BAD_REQUEST, &e),
    };
    let Some(key) = key else {
        if setting.required {
            state.hook_repeats.count(&id, Counted::WithoutKey);
            return problem(
                StatusCode::BAD_REQUEST,
                &format!(
                    "this webhook takes each call with its key ({}): the call had none",
                    setting.key.source()
                ),
            );
        }
        return crate::hooks::answered(state, taken).await;
    };
    if let Some(details) = taken.details.as_object_mut() {
        details.insert("idempotency_key".to_owned(), Value::String(key.clone()));
    }
    let wait = crate::hooks::answers(&taken.workflow.steps).filter(|_| !state.installation.is_held());
    let claim = Claim {
        key: key_hash("", &key),
        call: if compares_calls(setting) {
            call_hash(call, &taken.value, &taken.details)
        } else {
            [0; 32]
        },
        // Never kept longer than the workflow keeps its runs.
        keep: setting.keep.min(taken.workflow.runs.keep.keeping().keep_for),
        due_in: wait.map_or(AT_ONCE, |w| w + LATE),
        replaces: None,
    };
    let seen = state.hook_repeats.keys.take(&state.shared, &id, &claim).await;
    match seen {
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
        Ok(Seen::Full) => {
            let mut answer = problem(
                StatusCode::TOO_MANY_REQUESTS,
                &format!("this webhook keeps as many keys as it may ({MAX_KEYS}): try again later"),
            );
            retry_after(&mut answer, 60);
            answer
        }
        Ok(Seen::Mine(entry)) => first(state, taken, &claim, &entry, wait, Vec::new()).await,
        Ok(Seen::Held(entry)) => repeat(state, taken, claim, entry, setting, wait).await,
    }
}

/// The call's key, as its formula works it out over the call: none when it is blank. A formula that fails gives no
/// key; a key over [`openduct_flow::MAX_KEY_CHARS`] is refused.
fn key_of(setting: &Idempotency, value: &Value, details: &Value) -> Result<Option<String>, String> {
    let names = vec![("trigger".to_owned(), openduct_expr::Value::from_json(details))];
    let value = openduct_expr::Value::from_json(value);
    let env = openduct_expr::Env {
        value: &value,
        message: &openduct_expr::Value::Null,
        names: &names,
    };
    let key = setting.key.template().render(&env).unwrap_or_default();
    let key = key.trim();
    if key.is_empty() {
        return Ok(None);
    }
    if key.chars().count() > openduct_flow::MAX_KEY_CHARS {
        return Err(format!(
            "the call's key is longer than {} characters",
            openduct_flow::MAX_KEY_CHARS
        ));
    }
    Ok(Some(key.to_owned()))
}

fn sha256(parts: &[&[u8]]) -> Hash {
    let mut context = digest::Context::new(&digest::SHA256);
    for part in parts {
        context.update(&u64::try_from(part.len()).unwrap_or(0).to_be_bytes());
        context.update(part);
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(context.finish().as_ref());
    out
}

/// A key's hash, with the webhook it came to (`scope`: the workflow's one webhook is `""`).
fn key_hash(scope: &str, key: &str) -> Hash {
    sha256(&[scope.as_bytes(), key.as_bytes()])
}

/// Whether a repeat's call is compared with the first: not when its key is read from the body - a sender's own id for
/// the event, whose resend is the event even when something else in it changed (a count the sender keeps, say).
fn compares_calls(setting: &Idempotency) -> bool {
    !setting.key.template().names().iter().any(|n| n == "value")
}

/// A call's hash: its method, path, query and body - a JSON body as read (its spacing aside), a multipart form's
/// without its boundary (a sender sends each try with a new one), any other as it came.
fn call_hash(call: &Call, value: &Value, details: &Value) -> Hash {
    let body: Vec<u8> = if call.content_type.contains("json") && !value.is_null() {
        value.to_string().into_bytes()
    } else if let Some(boundary) = call
        .content_type
        .split(';')
        .find_map(|p| p.trim().strip_prefix("boundary="))
        .map(|b| b.trim_matches('"'))
        .filter(|b| !b.is_empty() && call.content_type.starts_with("multipart/"))
    {
        without(&call.raw, boundary.as_bytes())
    } else {
        call.raw.to_vec()
    };
    sha256(&[
        call.method.as_str().as_bytes(),
        details["path"].as_str().unwrap_or_default().as_bytes(),
        details["query"].to_string().as_bytes(),
        &body,
    ])
}

/// `bytes` with every `cut` taken out.
fn without(bytes: &[u8], cut: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while !rest.is_empty() {
        if rest.starts_with(cut) {
            rest = rest.get(cut.len()..).unwrap_or_default();
        } else {
            out.extend(rest.first());
            rest = rest.get(1..).unwrap_or_default();
        }
    }
    out
}

fn retry_after(answer: &mut Answer, seconds: i64) {
    answer
        .headers_mut()
        .insert(hyper::header::RETRY_AFTER, HeaderValue::from(seconds.max(1)));
}

fn repeat_of(mut answer: Answer, run: Option<&str>) -> Answer {
    if let Some(Ok(run)) = run.map(HeaderValue::from_str) {
        answer
            .headers_mut()
            .insert(HeaderName::from_static(REPEAT_OF), run);
    }
    answer
}

/// The first call with its key: run, its caller answered as any caller is, and the answer kept for its repeats.
async fn first(
    state: &State,
    taken: Taken,
    claim: &Claim,
    entry: &Entry,
    wait: Option<Duration>,
    mut headers: Vec<(String, Bytes)>,
) -> Answer {
    let Taken {
        record,
        value,
        details,
        stamp,
        ..
    } = taken;
    // contract: the answer says the run that gave it.
    let stamped = |mut answer: Answer, run: &str| {
        crate::contract::stamp(&mut answer, stamp.as_ref(), Some(run));
        answer
    };
    let (id, keys, shared) = (&record.id, &state.hook_repeats.keys, &state.shared);
    let remember = |kept: Value, failed: bool| async move {
        if let Err(e) = keys
            .answered(shared, id, &claim.key, &entry.by, kept, failed)
            .await
        {
            tracing::warn!(workflow = id, error = %e, "the answer to a call with a key could not be kept");
        }
    };
    // The call that held the key before was taken in, but its node was lost before it said its run: that run is
    // this call's.
    if let Some((by, at)) = &entry.lapsed
        && let Some(run) = taken_before(state, id, by, *at).await
    {
        if let Err(e) = keys.started(shared, id, &claim.key, &entry.by, &run).await {
            tracing::warn!(workflow = id, error = %e, "the run of a call with a key could not be kept");
        }
        let found = crate::history::kept_run(state, id, &run).await.ok().flatten();
        let answer = match &found {
            Some(kept) => reply(state, &record.workspace, kept, &run).await,
            None => accepted(&run, false),
        };
        let (kept, failed) = to_keep(found.as_ref(), &run, None);
        remember(kept, failed).await;
        return stamped(answer, &run);
    }
    // Taken too long after its claim: another call may take its key over soon, so it is not kept.
    if now_ms() > entry.at + millis(GIVE_UP) {
        return problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "the call could not be taken in time: send it again",
        );
    }
    headers.push((CLAIM.to_owned(), Bytes::from(entry.by.clone().into_bytes())));
    let Some(wait) = wait else {
        // Answered at once: kept, then answered 202.
        let run = match crate::workflows::queued_with(state, id, &value, &details, headers).await {
            Ok(run) => run,
            Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
        };
        let held = state.installation.is_held();
        if let Err(e) = keys.started(shared, id, &claim.key, &entry.by, &run).await {
            tracing::warn!(workflow = id, error = %e, "the run of a call with a key could not be kept");
        }
        let (kept, failed) = to_keep(None, &run, Some(held));
        remember(kept, failed).await;
        return stamped(accepted(&run, held), &run);
    };
    let (runs, from, run) = match crate::hooks::started_with(state, &record, &value, &details, headers).await
    {
        Ok(started) => started,
        Err(answer) => return answer,
    };
    if let Err(e) = keys.started(shared, id, &claim.key, &entry.by, &run).await {
        tracing::warn!(workflow = id, error = %e, "the run of a call with a key could not be kept");
    }
    let deadline = Instant::now() + wait;
    let found = kept(shared, &runs, from, &run, deadline, state.stopping.subscribe()).await;
    let answer = match &found {
        Some(kept) => reply(state, &record.workspace, kept, &run).await,
        None => accepted(&run, false),
    };
    let (kept, failed) = to_keep(found.as_ref(), &run, None);
    remember(kept, failed).await;
    stamped(answer, &run)
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// `202`, with the run that will take the call.
fn accepted(run: &str, held: bool) -> Answer {
    answer_json(StatusCode::ACCEPTED, &accepted_body(run, held))
}

fn accepted_body(run: &str, held: bool) -> Value {
    if held {
        json!({ "accepted": true, "run": run, "held": true, "note": crate::installation::KEPT_WORDS })
    } else {
        json!({ "accepted": true, "run": run })
    }
}

/// What is kept of a caller's answer, to give it again: the run (as it ended, if it did) and whether it failed. A
/// respond step's answer is kept as it gave it, up to [`MAX_KEPT_ANSWER`]; a larger one is given again from the run's
/// history.
fn to_keep(kept: Option<&Value>, run: &str, held: Option<bool>) -> (Value, bool) {
    let Some(kept) = kept else {
        return (
            json!({ "run": run, "accepted": accepted_body(run, held.unwrap_or(false)) }),
            false,
        );
    };
    if kept["status"] == "failed" {
        return (json!({ "run": run, "failed": true }), true);
    }
    match crate::hooks::given_of(kept) {
        None => (
            json!({ "run": run, "accepted": accepted_body(run, false) }),
            false,
        ),
        Some(given) if given.to_string().len() <= MAX_KEPT_ANSWER => {
            (json!({ "run": run, "given": given }), false)
        }
        Some(_) => (json!({ "run": run, "in_history": true }), false),
    }
}

/// The first call's answer given again, as kept.
async fn again(state: &State, workspace: &str, id: &str, kept: &Value) -> Answer {
    let run = kept["run"].as_str().unwrap_or_default();
    let answer = if kept["failed"] == true {
        problem(StatusCode::INTERNAL_SERVER_ERROR, "the workflow failed")
    } else if let Some(given) = kept.get("given") {
        crate::hooks::given_answer(state, workspace, given).await
    } else if kept["in_history"] == true {
        match crate::history::kept_run(state, id, run).await {
            Ok(Some(found)) => reply(state, workspace, &found, run).await,
            _ => problem(
                StatusCode::GONE,
                &format!("the first call's answer is no longer kept: its run is {run}"),
            ),
        }
    } else {
        answer_json(StatusCode::ACCEPTED, &kept["accepted"])
    };
    repeat_of(answer, Some(run))
}

/// A call whose key another call holds.
async fn repeat(
    state: &State,
    taken: Taken,
    claim: Claim,
    entry: Entry,
    setting: &Idempotency,
    wait: Option<Duration>,
) -> Answer {
    let id = taken.record.id.clone();
    let repeats = &state.hook_repeats;
    if entry.call != claim.call {
        repeats.count(&id, Counted::OtherCall);
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "this key came with another call before: a new call needs a new key",
        );
    }
    if let Some((offset, failed)) = entry.answered {
        let kept = match repeats.keys.answer(&state.shared, &id, offset).await {
            Ok(kept) => kept,
            Err(e) => return problem(StatusCode::SERVICE_UNAVAILABLE, &e),
        };
        if setting.failed == AfterFailure::RunAgain {
            let failed_since =
                !failed && kept.get("accepted").is_some() && failed_in_history(state, &id, &entry).await;
            if failed || failed_since {
                return run_again(state, taken, claim, &entry, &kept, failed_since, wait).await;
            }
        }
        repeats.count(&id, Counted::AnsweredAgain);
        return again(state, &taken.record.workspace, &id, &kept).await;
    }
    let now = now_ms();
    if now < entry.due {
        repeats.count(&id, Counted::InFlight);
        return in_flight(entry.due - now, entry.run.as_deref());
    }
    // The first caller's wait is over, and its answer was not kept: it was given 202.
    if let Some(run) = &entry.run {
        repeats.count(&id, Counted::AnsweredAgain);
        return repeat_of(accepted(run, false), Some(run));
    }
    repeats.count(&id, Counted::InFlight);
    in_flight(entry.at + millis(LEASE) - now, None)
}

/// `409`: the first call with this key is still being taken; try again in `ms`.
fn in_flight(ms: i64, run: Option<&str>) -> Answer {
    let mut answer = problem(
        StatusCode::CONFLICT,
        "a call with this key is still running: its answer is given to this call once it is done",
    );
    retry_after(&mut answer, (ms + 999) / 1000);
    repeat_of(answer, run)
}

/// Whether the run of the call holding a key, answered `202` before it ended, failed since.
async fn failed_in_history(state: &State, id: &str, entry: &Entry) -> bool {
    let Some(run) = &entry.run else {
        return false;
    };
    matches!(
        crate::history::kept_run(state, id, run).await,
        Ok(Some(found)) if found.get("status").and_then(Value::as_str) == Some("failed")
    )
}

/// `failed: run_again`: the failed run of the call holding the key run again from the step it failed at - its
/// steps' requests carrying the same keys as before - by the one repeat that takes the key over from it.
async fn run_again(
    state: &State,
    taken: Taken,
    claim: Claim,
    entry: &Entry,
    kept: &Value,
    failed_since: bool,
    wait: Option<Duration>,
) -> Answer {
    let id = taken.record.id.clone();
    let (keys, shared) = (&state.hook_repeats.keys, &state.shared);
    if failed_since
        && let Err(e) = keys
            .answered(shared, &id, &claim.key, &entry.by, kept.clone(), true)
            .await
    {
        return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
    }
    let claim = Claim {
        replaces: Some(entry.by.clone()),
        ..claim
    };
    match keys.take(shared, &id, &claim).await {
        Err(e) => problem(StatusCode::SERVICE_UNAVAILABLE, &e),
        Ok(Seen::Mine(mine)) => {
            state.hook_repeats.count(&id, Counted::RanAgain);
            // As Run again: the first run's id, and the steps it had ended, as its history kept them.
            let headers = match &entry.run {
                Some(run) => {
                    let found = crate::history::kept_run(state, &id, run).await.ok().flatten();
                    let history: HashMap<String, Value> =
                        found.into_iter().map(|f| (run.clone(), f)).collect();
                    crate::history::again_headers(Some(Bytes::from(run.clone().into_bytes())), &history)
                }
                None => Vec::new(),
            };
            first(state, taken, &claim, &mine, wait, headers).await
        }
        // Another repeat took it over first: it runs the run again.
        Ok(Seen::Held(other)) => {
            state.hook_repeats.count(&id, Counted::InFlight);
            in_flight((other.due - now_ms()).max(1000), other.run.as_deref())
        }
        Ok(Seen::Full) => problem(
            StatusCode::TOO_MANY_REQUESTS,
            "this webhook keeps as many keys as it may",
        ),
    }
}

/// The run of the call that held a key by claim `by` (made at `at`), if it was kept before its node was lost.
async fn taken_before(state: &State, id: &str, by: &str, at: i64) -> Option<String> {
    let input = Topics::of(id).input;
    let (by, until) = (by.to_owned(), at + millis(GIVE_UP) + 10_000);
    state
        .with_client(|client| {
            Box::pin(async move {
                let partitions = client.partition_count(&input).await.map_err(|e| e.to_string())?;
                for p in 0..partitions {
                    let Ok(mut next) = client.list_offset(&input, p, at - 1000).await else {
                        continue;
                    };
                    if next < 0 {
                        continue;
                    }
                    loop {
                        let fetched = client
                            .fetch(&input, &[(p, next)], 0, 4 * 1024 * 1024)
                            .await
                            .map_err(|e| e.to_string())?;
                        let before = next;
                        let records: Vec<_> = fetched
                            .into_iter()
                            .filter(|f| f.partition == p && f.error_code == 0)
                            .flat_map(|f| records_from(f.batches, &mut next))
                            .collect();
                        for r in &records {
                            let claimed = r
                                .headers
                                .iter()
                                .any(|(k, v)| k.as_str() == CLAIM && v.as_deref() == Some(by.as_bytes()));
                            if claimed {
                                return Ok(Some(format!("{p}-{}", r.offset)));
                            }
                        }
                        if next == before || records.last().is_none_or(|r| r.timestamp > until) {
                            break;
                        }
                    }
                }
                Ok(None)
            })
        })
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests;
