// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an installation keeps of the values its runs see: everything, as runs always have (`all`), or nothing at rest
//! (`none`: "Keep nothing").
//!
//! In **Keep nothing** a run's history holds its outline only - when it ran, how it ended, each step's name, kind,
//! tries and time, counts - never what started it, a step's result, what it logged, the words of an error, or the
//! data it saved. What a caller waits for (a webhook's answer, a chat's reply, a tool's answer) is held in memory
//! until it is read ([`held`]). A failed record is sent to the workflow `on_failure` names and to no CatchErr. Data
//! tables, a workflow's state, an agent's memory and items remembered as seen are refused ([`needs`]). Waiting runs
//! keep their record only while they wait. The events that start runs, and every other topic's records, are taken
//! from the disk soon after ([`trim`]).
//!
//! The installation's choice is one switch, the same for every workspace and workflow - no workflow's own settings
//! can keep more - changed while it runs ([`set`]): the studio keeps it and offers it to its admin.

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value as Json, json};

pub mod held; // whole runs held in memory for those waiting for them
pub mod needs; // what keeps values between runs, refused in Keep nothing
pub mod trim; // events and other topics' records taken from the disk

/// What an installation keeps of its runs' values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepValues {
    /// Nothing at rest: run outlines, configuration and the audit log only.
    None,
    /// Runs whole, set-aside failures, data tables, agents' memories: as each workflow says.
    All,
}

impl KeepValues {
    /// `none` or `all`.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text.trim() {
            "none" => Ok(Self::None),
            "all" => Ok(Self::All),
            other => Err(format!(
                "{other:?}: none (keep no record values) or all (keep run data and tables)"
            )),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::All => "all",
        }
    }
}

/// Whether the installation keeps values. Until it is set - a program that only uses this library - it does.
static KEEPS: AtomicBool = AtomicBool::new(true);

/// The installation keeps this from now on.
pub fn set(mode: KeepValues) {
    KEEPS.store(mode == KeepValues::All, Ordering::SeqCst);
}

/// What the installation keeps now.
pub fn mode() -> KeepValues {
    if keeps() {
        KeepValues::All
    } else {
        KeepValues::None
    }
}

/// Whether the installation keeps its runs' values now.
pub fn keeps() -> bool {
    #[cfg(test)]
    if let Some(keeps) = ON_THIS_THREAD.with(std::cell::Cell::get) {
        return keeps;
    }
    KEEPS.load(Ordering::SeqCst)
}

// Tests run side by side in one process: each sets the mode for its own thread, never for the others.
#[cfg(test)]
thread_local! {
    static ON_THIS_THREAD: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// The mode for this thread's test alone.
#[cfg(test)]
pub(crate) fn on_this_thread(mode: KeepValues) {
    ON_THIS_THREAD.with(|k| k.set(Some(mode == KeepValues::All)));
}

/// What a refusal says, after what is refused.
pub const NEEDS: &str = "needs Keep run data and tables";

/// `Ok` when the installation keeps values; else what refuses `what` (`a data table`), for a store that keeps values
/// between runs: the step that reaches it fails, saying so.
pub fn needed_for(what: &str) -> Result<(), String> {
    if keeps() {
        Ok(())
    } else {
        Err(format!(
            "{what} {NEEDS}: this installation keeps no record values"
        ))
    }
}

/// What is said in place of an error's words in a history that keeps none.
pub(crate) const NOT_KEPT: &str = "not kept: this installation keeps no record values";

/// `run`, as a history keeps it: whole, or in Keep nothing its outline. For the records a runner writes itself (a
/// failed poll) beside the runs it keeps.
pub fn in_history(run: Json) -> Json {
    if keeps() {
        run
    } else {
        crate::runs::outline::outline(&run, crate::runs::outline::Why::NothingKept, false)
    }
}

/// What a history that keeps no record values says in place of an error's words: what happened, from its kind
/// ([`error_kind`]) - `answered 403`, `timed out`, `could not be reached`, `refused`, `stopped` or `failed`, fixed words
/// and a status code - and that the words themselves are not kept.
pub fn said_of(kind: &Json) -> String {
    let what = match (kind["kind"].as_str(), kind["status"].as_u64()) {
        (Some("answered"), Some(code)) => format!("answered {code}"),
        (Some(MAY_HAVE_ARRIVED), Some(code)) => format!("answered {code}: {MAY_HAVE_ARRIVED}"),
        (Some(MAY_HAVE_ARRIVED), None) => MAY_HAVE_ARRIVED.to_owned(),
        (Some("timed out"), _) => "timed out".to_owned(),
        (Some("unreachable"), _) => "could not be reached".to_owned(),
        (Some("refused"), _) => "refused".to_owned(),
        (Some("stopped"), _) => "stopped".to_owned(),
        _ => "failed".to_owned(),
    };
    format!("{what}; its words are {NOT_KEPT}")
}

/// What a poll keeps of the error it failed with, to say a failure once until it changes: its first 500 characters,
/// or in Keep nothing its kind (so a failure is said again only when its kind changes).
pub fn failing(error: &str) -> String {
    let error = &crate::unsaid::said(error.to_owned());
    if keeps() {
        error.chars().take(500).collect()
    } else {
        error_kind(error).to_string()
    }
}

/// The kind of an error whose request changes something and may have arrived ([`crate::delivery`]).
pub const MAY_HAVE_ARRIVED: &str = "may have arrived";

/// A failed step's or run's error, as Keep nothing keeps it: its kind, and an answer's status code - never its words,
/// which can quote what a service said. The kinds are fixed words; the status is a number read from "answered 500".
pub fn error_kind(error: &str) -> Json {
    let lower = error.to_ascii_lowercase();
    let status = answered_status(&lower);
    let kind = if lower.contains(crate::delivery::MAY_HAVE_ARRIVED_SAID) {
        MAY_HAVE_ARRIVED
    } else if status.is_some() {
        "answered"
    } else if lower.contains("timed out") || lower.contains("took longer") || lower.contains("timeout") {
        "timed out"
    } else if lower.contains("cannot reach")
        || lower.contains("could not connect")
        || lower.contains("connection")
    {
        "unreachable"
    } else if lower.contains("refused") || lower.contains("not allowed") || lower.contains("forbidden") {
        "refused"
    } else if lower.contains("stopped") {
        "stopped"
    } else {
        "failed"
    };
    match status {
        Some(code) => json!({ "kind": kind, "status": code }),
        None => json!({ "kind": kind }),
    }
}

/// The status code in `answered 404` (or `answered with 404`), when an error says one.
fn answered_status(lower: &str) -> Option<u16> {
    let at = lower.find("answered")?;
    let rest = lower.get(at + "answered".len()..)?.trim_start();
    let rest = rest.strip_prefix("with").map_or(rest, str::trim_start);
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits
        .parse::<u16>()
        .ok()
        .filter(|code| digits.len() == 3 && (100..=599).contains(code))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_two_words_and_nothing_else() {
        assert_eq!(KeepValues::parse(" none ").unwrap(), KeepValues::None);
        assert_eq!(KeepValues::parse("all").unwrap(), KeepValues::All);
        assert!(
            KeepValues::parse("some")
                .unwrap_err()
                .contains("none (keep no record values)")
        );
        assert_eq!(KeepValues::None.word(), "none");
    }

    #[test]
    fn an_error_is_kept_as_its_kind_and_status_never_its_words() {
        let secret = "answered 500: {\"email\":\"a@x.example\"}";
        let kind = error_kind(secret);
        assert_eq!(kind, json!({ "kind": "answered", "status": 500 }));
        assert!(!kind.to_string().contains("a@x.example"));
        assert_eq!(
            error_kind("the service answered with 404 for /orders/A-1")["status"],
            404
        );
        assert_eq!(
            error_kind("timed out after 30s waiting for a@x.example")["kind"],
            "timed out"
        );
        assert_eq!(error_kind("cannot reach crm.example: dns")["kind"], "unreachable");
        assert_eq!(error_kind("refused: not allowed")["kind"], "refused");
        assert_eq!(error_kind("Order A-1 has no customer")["kind"], "failed");
        assert_eq!(
            error_kind("answered 12345")["kind"],
            "failed",
            "not a status code"
        );
    }

    #[test]
    fn what_is_said_in_place_of_an_errors_words_is_its_kind_in_fixed_words() {
        let said = |error: &str| said_of(&error_kind(error));
        assert_eq!(
            said("Gmail answered 403: Request had insufficient authentication scopes for a@x.example"),
            "answered 403; its words are not kept: this installation keeps no record values"
        );
        assert!(said("timed out waiting for a@x.example").starts_with("timed out; "));
        assert!(said("cannot reach crm.example: dns").starts_with("could not be reached; "));
        assert!(said("refused: not allowed").starts_with("refused; "));
        assert!(said("the run was stopped").starts_with("stopped; "));
        assert!(said("Order A-1 has no customer").starts_with("failed; "));
        // A write whose request may have arrived says so, its status kept when it was answered.
        assert!(
            said("no answer in time from a@x.example - the request was sent and may have arrived")
                .starts_with("may have arrived; ")
        );
        assert_eq!(
            error_kind("answered 502: bad gateway - the request was sent and may have arrived"),
            json!({ "kind": "may have arrived", "status": 502 })
        );
        assert!(
            said("answered 504 - the request was sent and may have arrived")
                .starts_with("answered 504: may have arrived; ")
        );
        for error in ["timed out waiting for a@x.example", "Order A-1 has no customer"] {
            let text = said(error);
            assert!(!text.contains("a@x.example") && !text.contains("A-1"), "{text}");
        }
    }
}
