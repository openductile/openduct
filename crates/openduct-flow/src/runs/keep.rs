// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a workflow's history keeps: for how long, how many runs at the most, and - for successful runs, failed runs
//! and runs started by hand - everything, or only their steps (each step's name, how it ended and how long it took,
//! never the values it read or gave). A workflow's `keep_runs` says it for that workflow; what it leaves out comes
//! from the installation (`openduct start --keep-runs ...`), then from the defaults: every run kept whole, 14 days.
//!
//! The age is the history topic's own retention, set as the workflow's runner starts; the count is kept by taking the
//! oldest records away as new ones come (every [`TRIM_EVERY`] runs, so a history holds up to that many more).

use std::sync::OnceLock;
use std::time::Duration;

use openduct_broker::client::Routed;
use serde_json::{Map, Value as Json};

/// How long a history keeps runs unless the installation or the workflow says.
pub const DEFAULT_FOR: Duration = Duration::from_secs(14 * 86_400);
/// The shortest and longest a history may keep runs.
pub const MIN_FOR: Duration = Duration::from_secs(3600);
pub const MAX_FOR: Duration = Duration::from_secs(366 * 86_400);
/// The fewest and most runs a count may keep.
pub const MIN_MOST: u64 = 10;
pub const MAX_MOST: u64 = 1_000_000;
/// How often (in runs) a history kept to a count is cut back to it.
pub const TRIM_EVERY: i64 = 64;

/// What is kept of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// The whole run: its record, each step's result, what it logged.
    All,
    /// Its steps: their names, how they ended and how long they took; never a value.
    Steps,
}

impl Kept {
    fn read(text: &str) -> Option<Self> {
        match text.trim() {
            "all" => Some(Self::All),
            "steps" => Some(Self::Steps),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Steps => "steps",
        }
    }
}

/// What a history keeps, as a workflow or the installation says it: what is not said is left to the next.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KeepRuns {
    /// How long a run is kept (`for: 30d`).
    pub keep_for: Option<Duration>,
    /// The newest runs kept (`most: 1000`).
    pub most: Option<u64>,
    pub successful: Option<Kept>,
    pub failed: Option<Kept>,
    pub by_hand: Option<Kept>,
}

/// What a history keeps, everything said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keeping {
    pub keep_for: Duration,
    pub most: Option<u64>,
    pub successful: Kept,
    pub failed: Kept,
    pub by_hand: Kept,
}

const NAMES: &str = "for, most, successful, failed, by_hand";

impl KeepRuns {
    /// A workflow's `keep_runs`.
    pub(crate) fn read(setting: Option<&Json>) -> Result<Self, String> {
        let fields = match setting {
            None | Some(Json::Null) => return Ok(Self::default()),
            Some(Json::Object(fields)) => fields,
            Some(_) => return Err(format!("keep_runs: a set of settings ({NAMES})")),
        };
        let mut out = Self::default();
        for (name, value) in fields {
            let text = match value {
                Json::String(t) => t.clone(),
                Json::Number(n) => n.to_string(),
                _ => return Err(format!("keep_runs.{name}: {}", wanted(name))),
            };
            out.set(name, &text)
                .map_err(|e| format!("keep_runs.{name}: {e}"))?;
        }
        Ok(out)
    }

    /// The installation's, from `--keep-runs for=30d,most=5000,successful=steps`.
    pub fn from_flags(items: &[String]) -> Result<Self, String> {
        let mut out = Self::default();
        for item in items.iter().map(|i| i.trim()).filter(|i| !i.is_empty()) {
            let (name, value) = item
                .split_once('=')
                .ok_or_else(|| format!("--keep-runs {item:?}: name=value, as for=30d ({NAMES})"))?;
            out.set(name.trim(), value)
                .map_err(|e| format!("--keep-runs {}: {e}", name.trim()))?;
        }
        Ok(out)
    }

    fn set(&mut self, name: &str, text: &str) -> Result<(), String> {
        let wrong = || wanted(name);
        match name {
            "for" => {
                self.keep_for = Some(
                    crate::model::duration(text)
                        .filter(|d| (MIN_FOR..=MAX_FOR).contains(d))
                        .ok_or_else(wrong)?,
                );
            }
            "most" => {
                self.most = Some(
                    text.trim()
                        .parse::<u64>()
                        .ok()
                        .filter(|n| (MIN_MOST..=MAX_MOST).contains(n))
                        .ok_or_else(wrong)?,
                );
            }
            "successful" => self.successful = Some(Kept::read(text).ok_or_else(wrong)?),
            "failed" => self.failed = Some(Kept::read(text).ok_or_else(wrong)?),
            "by_hand" => self.by_hand = Some(Kept::read(text).ok_or_else(wrong)?),
            other => return Err(format!("{other:?} is not a setting ({NAMES})")),
        }
        Ok(())
    }

    /// Whether it keeps less than a whole run of some kind: what a workflow that answers from its runs cannot.
    pub(crate) fn keeps_steps_only(&self) -> bool {
        [self.successful, self.by_hand].contains(&Some(Kept::Steps))
    }

    /// These settings, with what they leave out taken from `under`.
    fn over(&self, under: &Self) -> Self {
        Self {
            keep_for: self.keep_for.or(under.keep_for),
            most: self.most.or(under.most),
            successful: self.successful.or(under.successful),
            failed: self.failed.or(under.failed),
            by_hand: self.by_hand.or(under.by_hand),
        }
    }

    /// What a workflow with these settings keeps, on this installation.
    pub fn keeping(&self) -> Keeping {
        let all = self.over(&installation());
        Keeping {
            keep_for: all.keep_for.unwrap_or(DEFAULT_FOR),
            most: all.most,
            successful: all.successful.unwrap_or(Kept::All),
            failed: all.failed.unwrap_or(Kept::All),
            by_hand: all.by_hand.unwrap_or(Kept::All),
        }
    }

    /// As a workflow's file writes them.
    pub fn to_json(&self) -> Json {
        let mut out = Map::new();
        if let Some(d) = self.keep_for {
            out.insert("for".to_owned(), Json::String(span(d)));
        }
        if let Some(n) = self.most {
            out.insert("most".to_owned(), Json::from(n));
        }
        for (name, kept) in [
            ("successful", self.successful),
            ("failed", self.failed),
            ("by_hand", self.by_hand),
        ] {
            if let Some(k) = kept {
                out.insert(name.to_owned(), Json::String(k.word().to_owned()));
            }
        }
        Json::Object(out)
    }
}

/// A time as a workflow's file writes it: `30d`, `12h`, `90m`.
fn span(d: Duration) -> String {
    match d.as_secs() {
        s if s % 86_400 == 0 => format!("{}d", s / 86_400),
        s if s % 3600 == 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

fn wanted(name: &str) -> String {
    match name {
        "for" => "how long a run is kept, as 12h, 30d or 366d (1h to 366d)".to_owned(),
        "most" => format!("how many of the newest runs are kept, {MIN_MOST} to {MAX_MOST}"),
        _ => "all (the whole run) or steps (its steps' names, how they ended and how long they took: no values)".to_owned(),
    }
}

impl Keeping {
    /// What is kept of a run that ended so (`done`, `skipped`, `failed`, `waiting`), started by hand or not.
    pub fn of(&self, status: &str, by_hand: bool) -> Kept {
        if by_hand {
            self.by_hand
        } else if status == "failed" {
            self.failed
        } else {
            self.successful
        }
    }
}

static INSTALLATION: OnceLock<KeepRuns> = OnceLock::new();

/// Sets what the installation keeps, once, as it starts.
pub fn set_installation(keep: KeepRuns) -> Result<(), String> {
    INSTALLATION
        .set(keep)
        .map_err(|_| "what the installation keeps is set already".to_owned())
}

/// What the installation keeps, where a workflow does not say.
pub fn installation() -> KeepRuns {
    INSTALLATION.get().cloned().unwrap_or_default()
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// How long a new history keeps its runs, until its workflow's runner says.
pub(crate) fn new_history_ms() -> i64 {
    millis(KeepRuns::default().keeping().keep_for)
}

/// Sets how long the history `runs` keeps its runs. A broker that refuses is said, not a failure: the history keeps
/// what it kept.
pub(crate) async fn retain(client: &mut Routed, runs: &str, keeping: &Keeping) {
    if let Err(e) = client.set_retention(runs, millis(keeping.keep_for)).await {
        tracing::warn!(topic = runs, error = %e, "how long the runs are kept could not be set");
    }
}

/// After the run at `offset` of the history `runs`, its oldest runs past the count taken away (every
/// [`TRIM_EVERY`] runs).
pub(crate) async fn trim(
    shared: &openduct_broker::client::Shared,
    runs: &str,
    keeping: &Keeping,
    offset: i64,
) {
    let Some(most) = keeping.most.and_then(|m| i64::try_from(m).ok()) else {
        return;
    };
    let before = offset.saturating_add(1).saturating_sub(most);
    if before <= 0 || offset % TRIM_EVERY != 0 {
        return;
    }
    let trimmed = async {
        let mut client = shared.lend().await.map_err(|e| e.to_string())?;
        client
            .delete_records_before(runs, 0, before)
            .await
            .map_err(|e| e.to_string())
    };
    if let Err(e) = trimmed.await {
        tracing::warn!(topic = runs, error = e, "the oldest runs could not be taken away");
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use serde_json::json;

    use super::*;

    #[test]
    fn a_workflow_says_how_long_how_many_and_what_of_each_run() {
        let k = KeepRuns::read(Some(&json!({
            "for": "30d", "most": 500, "successful": "steps", "failed": "all", "by_hand": "steps",
        })))
        .unwrap();
        assert_eq!(k.keep_for, Some(Duration::from_secs(30 * 86_400)));
        assert_eq!(k.most, Some(500));
        let keeping = k.keeping();
        assert_eq!(keeping.of("done", false), Kept::Steps);
        assert_eq!(keeping.of("skipped", false), Kept::Steps);
        assert_eq!(keeping.of("failed", false), Kept::All);
        assert_eq!(keeping.of("failed", true), Kept::Steps);
        assert_eq!(KeepRuns::read(Some(&k.to_json())).unwrap(), k);
        assert!(k.keeps_steps_only());
    }

    #[test]
    fn what_a_workflow_leaves_out_is_the_installations_then_the_defaults() {
        let installation = KeepRuns::from_flags(&["for=7d".to_owned(), " failed=steps ".to_owned()]).unwrap();
        let workflow = KeepRuns::read(Some(&json!({ "failed": "all", "most": 100 }))).unwrap();
        let all = workflow.over(&installation);
        assert_eq!(all.keep_for, Some(Duration::from_secs(7 * 86_400)));
        assert_eq!((all.failed, all.most), (Some(Kept::All), Some(100)));
        let nothing_said = KeepRuns::default().keeping();
        assert_eq!(nothing_said.keep_for, DEFAULT_FOR);
        assert_eq!(nothing_said.most, None);
        assert_eq!(nothing_said.of("done", false), Kept::All);
    }

    #[test]
    fn what_is_wrong_is_said_with_where() {
        for (wrong, said) in [
            (json!({ "for": "30m" }), "keep_runs.for: how long"),
            (json!({ "for": "400d" }), "keep_runs.for"),
            (json!({ "most": 5 }), "keep_runs.most: how many"),
            (json!({ "most": "lots" }), "keep_runs.most"),
            (
                json!({ "successful": "none" }),
                "keep_runs.successful: all (the whole run) or steps",
            ),
            (json!({ "failed": true }), "keep_runs.failed"),
            (json!({ "forever": "1d" }), "is not a setting"),
            (json!("30d"), "a set of settings"),
        ] {
            let e = KeepRuns::read(Some(&wrong)).unwrap_err();
            assert!(e.contains(said), "{wrong}: {e}");
        }
        assert!(
            KeepRuns::from_flags(&["30d".to_owned()])
                .unwrap_err()
                .contains("name=value")
        );
        assert!(
            KeepRuns::from_flags(&["most=3".to_owned()])
                .unwrap_err()
                .contains("--keep-runs most")
        );
    }
}
