// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The installation's own API: what whoever runs OpenDuct - a person, or a program of theirs - asks of the
//! installation as a whole, not of one workspace.
//!
//! - `GET /api/installation/hold`, `POST /api/installation/hold` (`{"held": true, "reason": "..."}`): whether new runs
//!   are held, and holding or releasing them (runner/hold.rs says what a hold does).
//! - `GET /api/installation/usage`: runs, AI tokens and bytes, by day and workspace (usage/).
//! - `GET /api/installation/activity`: runs going now, the last run's times, what is kept to run (activity.rs).
//!
//! A restore's test copy (test_copy.rs) is held for as long as it is one, and says so in the hold's words: its hold
//! is not released here, only by taking its marker off on its machine.
//!
//! **Who may ask:** a program with the installation's token (`--installation-token-file`, sent as
//! `Authorization: Bearer <token>`), or the installation's admin signed in - a change with the session's token, as
//! every change. The token is kept only as its SHA-256; a wrong one is refused as a wrong password is, and an address
//! that keeps trying waits. Any member signed in may read whether runs are held: the studio shows it on every page.
//!
//! Every change is written to the installation's audit log (audit.rs), with who made it.

use hyper::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::State;
use crate::http::{Answer, Call, json, problem};
use crate::model::{SCHEMA, Table, User};

mod activity;
mod test_copy; // a restore's test copy: paused, and reaching nothing outside

pub use test_copy::TestCopy;

/// Where the installation's own settings are kept: its hold.
const TOPIC: &str = "__openduct.installation";
/// The hold's key there.
const HOLD: &str = "hold";
/// The shortest installation token taken: a token is a secret, not a password a person remembers.
pub(crate) const MIN_TOKEN: usize = 32;
/// The longest reason a hold is given.
const MAX_REASON: usize = 200;

/// The installation's token, read from the file `path` names: one line, of at least 32 characters, with no space.
/// Kept in a file - never on the command line, where every user of the machine can read it.
pub fn read_token(path: &std::path::Path) -> Result<String, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("--installation-token-file {}: {e}", path.display()))?;
    let token = text.trim();
    if token.chars().count() < MIN_TOKEN || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!(
            "--installation-token-file {}: a token of at least {MIN_TOKEN} characters, on one line, with no space",
            path.display()
        ));
    }
    if token.starts_with(crate::api_tokens::PREFIX) {
        return Err(format!(
            "--installation-token-file {}: a token of its own - not one of a workspace's API tokens ({}...)",
            path.display(),
            crate::api_tokens::PREFIX
        ));
    }
    Ok(token.to_owned())
}

/// Whether new runs are held, as kept.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct HoldRecord {
    pub schema: u32,
    pub held: bool,
    /// When it was put on, or taken off: milliseconds since 1970.
    pub since: i64,
    /// Why, in the words of whoever held it ("Upgrade in progress").
    #[serde(default)]
    pub reason: String,
    /// Who: a person's address, or `installation token`.
    #[serde(default)]
    pub by: String,
}

/// The installation's token, its hold, and the wrong tokens counted by address.
#[derive(Debug)]
pub(crate) struct Installation {
    /// The SHA-256 of the installation's token, in hex; none: only its admin, signed in, uses this API.
    token: Option<String>,
    failures: crate::auth::Failures,
    table: Table<HoldRecord>,
    switch: watch::Sender<bool>,
    seen: openduct_flow::runner::Hold,
    /// A restore's test copy: held for as long as it is one, whatever the hold kept says - and never released here.
    test_copy: Option<TestCopy>,
}

impl Installation {
    pub(crate) async fn open(
        broker: &str,
        token: Option<&str>,
        test_copy: Option<TestCopy>,
    ) -> Result<Self, String> {
        let table: Table<HoldRecord> = Table::open(broker, TOPIC).await?;
        let held = test_copy.is_some() || table.get(HOLD).await.is_some_and(|h| h.held);
        if test_copy.is_some() {
            tracing::warn!(
                "a restore test copy: every trigger is paused and steps reach nothing outside, until it goes live"
            );
        } else if held {
            tracing::warn!("runs are on hold: nothing new starts until the installation releases them");
        }
        let (switch, seen) = openduct_flow::runner::Hold::switch(held);
        Ok(Self {
            token: token.map(crate::api_tokens::hash),
            failures: crate::auth::Failures::default(),
            table,
            switch,
            seen,
            test_copy,
        })
    }

    /// The test copy this installation is, if it is one.
    pub(crate) fn test_copy(&self) -> Option<&TestCopy> {
        self.test_copy.as_ref()
    }

    /// Why a run may not be started, or kept to start later: a test copy's words.
    pub(crate) fn refuses_runs(&self) -> Option<String> {
        self.test_copy.as_ref().map(TestCopy::refusal)
    }

    /// What every workflow's runner reads of the hold.
    pub(crate) fn hold(&self) -> openduct_flow::runner::Hold {
        self.seen.clone()
    }

    /// Whether new runs are held now.
    pub(crate) fn is_held(&self) -> bool {
        self.seen.is_on()
    }

    /// The hold as kept, read again: another node of the cluster may have changed it.
    pub(crate) async fn refresh(&self) {
        if self.test_copy.is_none() && self.table.refresh().await.is_ok() {
            let held = self.table.get(HOLD).await.is_some_and(|h| h.held);
            self.switch
                .send_if_modified(|on| std::mem::replace(on, held) != held);
        }
    }

    async fn record(&self) -> HoldRecord {
        self.table.get(HOLD).await.unwrap_or_default()
    }
}

/// The words the studio shows while runs are held.
pub(crate) fn held_words(reason: &str) -> String {
    let why = if reason.trim().is_empty() {
        String::new()
    } else {
        format!(" ({})", reason.trim().trim_end_matches('.'))
    };
    format!(
        "Runs are on hold{why}. Webhooks, forms and chat messages are still taken and kept: they run, in the order \
         they came, when the hold ends. Scheduled times are skipped and polls wait until then. Runs already going \
         finish."
    )
}

/// The words a caller is given when what it sent is kept to run later.
pub(crate) const KEPT_WORDS: &str = "Runs are on hold: this is kept, and runs when the hold ends.";
/// What a chat says to a message sent while runs are held.
pub(crate) const CHAT_KEPT: &str =
    "Your message is kept: it is answered once runs resume (they are on hold just now).";

/// Who asks of the installation's API.
#[derive(Debug)]
pub(crate) enum Caller {
    /// A program with the installation's token.
    Token,
    /// The installation's admin, signed in.
    Admin(User),
}

impl Caller {
    fn name(&self) -> String {
        match self {
            Self::Token => "installation token".to_owned(),
            Self::Admin(user) => user.email.clone(),
        }
    }
}

/// The bearer token a request carries, if it is not one of a workspace's API tokens.
fn bearer(call: &Call) -> Option<&str> {
    call.headers
        .iter()
        .find(|(k, _)| k == "authorization")
        .map(|(_, v)| v.trim())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(str::trim)
        .filter(|t| !t.starts_with(crate::api_tokens::PREFIX))
}

/// Whether the request carries the installation's token: for the audit log, which names it.
pub(crate) fn named(state: &State, call: &Call) -> Option<Value> {
    let kept = state.installation.token.as_deref()?;
    let given = bearer(call)?;
    crate::hooks::same(crate::api_tokens::hash(given).as_bytes(), kept.as_bytes())
        .then(|| json!({ "kind": "installation-token" }))
}

/// Who asks, if they may: the installation's token, or its admin signed in (a change with the session's token).
pub(crate) async fn caller(state: &State, call: &Call) -> Result<Caller, Answer> {
    let installation = &state.installation;
    if let Some(given) = bearer(call) {
        if !installation.failures.may_try(call.peer) {
            return Err(problem(
                StatusCode::TOO_MANY_REQUESTS,
                "too many wrong tokens: wait a minute",
            ));
        }
        let Some(kept) = installation.token.as_deref() else {
            installation.failures.failed(call.peer);
            return Err(problem(
                StatusCode::UNAUTHORIZED,
                "this installation takes no installation token: start it with --installation-token-file",
            ));
        };
        if !crate::hooks::same(crate::api_tokens::hash(given).as_bytes(), kept.as_bytes()) {
            installation.failures.failed(call.peer);
            return Err(problem(
                StatusCode::UNAUTHORIZED,
                "this is not the installation's token",
            ));
        }
        installation.failures.succeeded(call.peer);
        return Ok(Caller::Token);
    }
    if call.cookie.is_none() {
        return Err(problem(
            StatusCode::UNAUTHORIZED,
            "sign in as the installation's admin, or send the installation's token",
        ));
    }
    let change = call.method != Method::GET && call.method != Method::HEAD;
    let (user, _) = if change {
        crate::api::changing(state, call).await?
    } else {
        crate::api::signed_in(state, call).await?
    };
    if !user.admin {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "this is the installation's admin's to do",
        ));
    }
    Ok(Caller::Admin(user))
}

pub(crate) async fn route(state: &State, call: &Call) -> Option<Answer> {
    let answer = match (&call.method, call.path.as_str()) {
        (&Method::GET, "/api/installation/hold") => hold_now(state, call).await,
        (&Method::POST, "/api/installation/hold") => set_hold(state, call).await,
        (&Method::GET, "/api/installation/usage") => match caller(state, call).await {
            Ok(_) => crate::usage::answer(state, &call.query).await,
            Err(refused) => refused,
        },
        (&Method::GET, "/api/installation/activity") => match caller(state, call).await {
            Ok(_) => activity::answer(state).await,
            Err(refused) => refused,
        },
        // Where the installation keeps its work, and its backups.
        (&Method::GET, "/api/installation/folder") => match caller(state, call).await {
            Ok(_) => json(StatusCode::OK, &crate::folder::shown(state).await),
            Err(refused) => refused,
        },
        (_, path) if path.starts_with("/api/installation/") => {
            problem(StatusCode::NOT_FOUND, "no such request")
        }
        _ => return None,
    };
    Some(answer)
}

/// The hold as an answer: whether runs are held, since when, why, and the words the studio shows.
fn hold_body(record: &HoldRecord, by: bool) -> Value {
    let since = (record.since > 0).then(|| openduct_flow::runner::iso(record.since));
    let mut body = json!({
        "held": record.held,
        "since": since,
        "reason": (!record.reason.is_empty()).then(|| record.reason.clone()),
        "words": record.held.then(|| held_words(&record.reason)),
    });
    if by && let Some(fields) = body.as_object_mut() {
        fields.insert("by".to_owned(), json!(record.by));
    }
    body
}

/// `GET /api/installation/hold`: for the installation's token and admin, and any member signed in.
async fn hold_now(state: &State, call: &Call) -> Answer {
    let by = match caller(state, call).await {
        Ok(_) => true,
        Err(refused) => {
            // A member signed in reads it too, without who held it.
            if call.cookie.is_none() || crate::api::signed_in(state, call).await.is_err() {
                return refused;
            }
            false
        }
    };
    if let Some(copy) = state.installation.test_copy() {
        return json(StatusCode::OK, &test_copy_body(copy));
    }
    let _ = state.installation.table.refresh().await;
    json(StatusCode::OK, &hold_body(&state.installation.record().await, by))
}

/// A test copy's hold, as an answer: held since it was put back, saying what it is, on every page.
fn test_copy_body(copy: &TestCopy) -> Value {
    json!({
        "held": true,
        "since": copy.restored,
        "reason": "a restore test copy",
        "words": copy.words(),
        "test_copy": copy,
    })
}

/// `POST /api/installation/hold`: runs held, or released - those kept then run, in the order they came.
async fn set_hold(state: &State, call: &Call) -> Answer {
    let who = match caller(state, call).await {
        Ok(who) => who,
        Err(refused) => return refused,
    };
    // A test copy is held until its marker is taken off, on its machine - never released from the studio.
    if let Some(copy) = state.installation.test_copy() {
        return problem(StatusCode::CONFLICT, &copy.refusal());
    }
    let Some(held) = call.body.get("held").and_then(Value::as_bool) else {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            "say whether runs are held: {\"held\": true} or {\"held\": false}",
        );
    };
    let reason = call
        .body
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    if reason.chars().count() > MAX_REASON || reason.chars().any(char::is_control) {
        return problem(
            StatusCode::UNPROCESSABLE_ENTITY,
            &format!("a reason of at most {MAX_REASON} characters, on one line"),
        );
    }
    let installation = &state.installation;
    let _ = installation.table.refresh().await;
    let before = installation.record().await;
    // Held already, or released already: nothing changes - and a new reason for a hold leaves its time as it was.
    let record = if before.held == held && (!held || reason.is_empty() || reason == before.reason) {
        before
    } else {
        let record = HoldRecord {
            schema: SCHEMA,
            held,
            since: if before.held == held && before.since > 0 {
                before.since
            } else {
                crate::workflows::now_ms()
            },
            reason: if held { reason } else { String::new() },
            by: who.name(),
        };
        if let Err(e) = installation.table.put(HOLD, &record).await {
            return problem(StatusCode::SERVICE_UNAVAILABLE, &e);
        }
        if held {
            tracing::warn!(
                by = record.by,
                "runs held: nothing new starts until they are released"
            );
        } else {
            tracing::warn!(by = record.by, "runs released: what was kept runs now");
        }
        record
    };
    installation
        .switch
        .send_if_modified(|on| std::mem::replace(on, held) != held);
    json(StatusCode::OK, &hold_body(&record, true))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_token_file_holds_one_long_token_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, text).unwrap();
            path
        };
        let good = "k3y-of-the-installation-0123456789abcdef";
        assert_eq!(read_token(&at("good", &format!("{good}\n"))).unwrap(), good);
        assert!(read_token(&at("short", "too-short")).is_err());
        assert!(read_token(&at("spaced", "two words two words two words two words")).is_err());
        let api = format!("{}{}", crate::api_tokens::PREFIX, "a".repeat(43));
        assert!(read_token(&at("api", &api)).unwrap_err().contains("of its own"));
        assert!(read_token(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn the_words_say_what_a_hold_does_and_why() {
        let words = held_words("Upgrade in progress.");
        assert!(
            words.starts_with("Runs are on hold (Upgrade in progress)."),
            "{words}"
        );
        assert!(words.contains("kept") && words.contains("skipped") && words.contains("finish"));
        assert!(held_words("  ").starts_with("Runs are on hold."));
    }

    #[test]
    fn the_hold_answers_with_its_time_and_words_and_says_who_only_to_the_installation() {
        let record = HoldRecord {
            schema: SCHEMA,
            held: true,
            since: 1_764_928_800_000,
            reason: "Upgrade".to_owned(),
            by: "installation token".to_owned(),
        };
        let shown = hold_body(&record, false);
        assert_eq!(shown["held"], true);
        assert_eq!(shown["since"], "2025-12-05T10:00:00Z");
        assert!(shown["words"].as_str().unwrap_or_default().contains("Upgrade"));
        assert!(shown.get("by").is_none());
        assert_eq!(hold_body(&record, true)["by"], "installation token");
        let released = hold_body(&HoldRecord::default(), true);
        assert_eq!(released["held"], false);
        assert!(released["words"].is_null() && released["since"].is_null());
    }
}
