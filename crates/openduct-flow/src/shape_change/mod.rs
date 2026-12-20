// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A field the workflow reads that went missing or changed kind is caught on the first run after the change, not
//! read as blank for months.
//!
//! A service that renames a field fails nothing: the old name reads as null, and null moves on quietly - a fallback
//! picks another field, a write sends a blank, a sum leaves the row out. So a workflow watches the fields its own
//! text reads from each step's answer (and from `value`, the event that started the run):
//!
//! - **What is watched** ([`Watch`]) is worked out once, when the workflow is read: each path a later field reads
//!   from `steps.<name>`, with which steps read it. A field nothing reads never matters. A path read only where a
//!   formula asks whether it is there (`has()`, `type()`, a comparison with null) is never a change.
//! - **What is kept** ([`kept`]) is, for each such path, whether it was there and of what kind - names written in
//!   the workflow and their kinds, never a value and never a name taken from the data. It is kept where the
//!   workflow's state is, in a record of its own beside it, changed in one turn. Once a path has settled, a run that
//!   finds it as it was writes nothing.
//! - **A change** is a path that was there in every run so far, at least [`SETTLE`] of them, and is gone or null
//!   now; or one whose kind was the same for [`SETTLE`] runs and is another now. A path that was missing in some
//!   run from the start is not one, nor is anything in the first runs, while the shape is being learned.
//! - **What then** ([`Mode`]): the run stops at that step, before anything after it reads the answer; or goes on,
//!   its record saying what changed; or nothing. Unless the workflow says, it stops when a step after it writes.
//!
//! A test run and a preview compare with what is kept and keep nothing.

pub(crate) mod kept;
mod seen;
mod watch;

pub use kept::{SETTLE, accept, is_kept_shape, kept_under, shown};
pub(crate) use watch::{Reads, Watch};

/// What a run does when an answer has changed shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The run fails at the step, with the change in words: nothing after it runs.
    Stop,
    /// The run goes on; the step's record says what changed.
    Note,
    Off,
}

impl Mode {
    /// `stop`, `note` or `off`, as `on_shape_change` writes it.
    pub(crate) fn read(given: Option<&serde_json::Value>, at: &str) -> Result<Option<Self>, String> {
        match given {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(serde_json::Value::String(word)) => match word.as_str() {
                "stop" => Ok(Some(Self::Stop)),
                "note" => Ok(Some(Self::Note)),
                "off" => Ok(Some(Self::Off)),
                other => Err(format!("{at}: stop, note or off, not {other:?}")),
            },
            Some(_) => Err(format!("{at}: stop, note or off")),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::Note => "note",
            Self::Off => "off",
        }
    }
}

/// The name the trigger's event is watched under: no step can have it.
pub const EVENT: &str = "value";

/// One path that changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Change {
    /// The path under the step's answer: `body.amount`.
    pub path: String,
    /// The kind it had (`number`), and what it is now (`absent`, `null`, `text`).
    pub was: String,
    pub now: &'static str,
    /// Since when it had been as it was, as a day.
    pub since: String,
    /// The steps that read it.
    pub read_by: Vec<String>,
    /// Fields beside where it was that the answer has now and nothing in the workflow reads: a rename, perhaps.
    /// Names from the answer itself, so they go to the run's record only and are never kept.
    pub beside: Vec<String>,
}

impl Change {
    fn gone(&self) -> bool {
        matches!(self.now, "absent" | "null")
    }

    /// What happened, in a sentence.
    fn says(&self) -> String {
        let since = if self.since.is_empty() {
            String::new()
        } else {
            format!(" since {}", self.since)
        };
        let readers = match self.read_by.as_slice() {
            [] => String::new(),
            [one] => format!(" `{one}` reads it."),
            [most @ .., last] => format!(
                " {} and `{last}` read it.",
                most.iter()
                    .map(|r| format!("`{r}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        match self.now {
            "absent" => format!(
                "`{}` is not in its answer any more. It was there in every run{since}.{readers}",
                self.path
            ),
            "null" => format!(
                "`{}` is empty in its answer now. It was filled in in every run{since}.{readers}",
                self.path
            ),
            now => format!(
                "`{}` is {} now. It was {} in every run{since}.{readers}",
                self.path,
                a(now),
                a(&self.was)
            ),
        }
    }
}

/// A kind with its article: `a number`, `text`.
fn a(kind: &str) -> String {
    match kind {
        "text" => "text".to_owned(),
        other => format!("a {other}"),
    }
}

/// What changed in one step's answer, and what the run did about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Changed {
    pub step: String,
    pub changes: Vec<Change>,
    pub mode: Mode,
    /// The first step after it that writes: what a stop kept from running.
    pub before: Option<String>,
}

impl Changed {
    /// The change in words: the same sentence in the run's record, a failed run's error and the API.
    pub(crate) fn says(&self) -> String {
        let what = if self.step == EVENT {
            "What started the run".to_owned()
        } else {
            format!("Step `{}`", self.step)
        };
        let each: Vec<String> = self.changes.iter().map(Change::says).collect();
        let then = match (self.mode, &self.before) {
            (Mode::Stop, Some(write)) => format!(" The run stopped before `{write}`."),
            (Mode::Stop, None) => " The run stopped here.".to_owned(),
            _ => " The run went on.".to_owned(),
        };
        format!("{what}: {}{then}", each.join(" "))
    }

    /// As a step's record holds it (`shape_change`).
    pub(crate) fn to_value(&self) -> openduct_expr::Value {
        let changes: Vec<serde_json::Value> = self
            .changes
            .iter()
            .map(|c| {
                serde_json::json!({
                    "path": c.path, "what": if c.gone() { "gone" } else { "kind" }, "was": c.was, "now": c.now,
                    "since": c.since, "read_by": c.read_by, "beside": c.beside,
                })
            })
            .collect();
        openduct_expr::Value::from_json(&serde_json::json!({
            "step": self.step, "then": self.mode.word(), "says": self.says(), "changes": changes,
        }))
    }
}
