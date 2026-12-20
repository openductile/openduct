// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `catcherr:` as a workflow says it: its failed records tried again later (`run_again`), and an alert once the oldest
//! has waited too long (`alert`).
//!
//! ```yaml
//! catcherr:
//!   run_again: { times: 3, first: 5m, most: 2h }   # 5m, 10m, 20m after each failure; or [5m, 15m, 1h]; or true
//!   alert: { oldest_over: 30m }
//! ```

use std::time::Duration;

use serde_json::{Map, Value as Json};

/// The most tries later a record is given.
pub const MOST_TRIES: u32 = 20;
/// `run_again: true`: three tries, 5, 10 and 20 minutes after each failure.
pub const TIMES: u32 = 3;
pub const FIRST: Duration = Duration::from_secs(5 * 60);
pub const MOST: Duration = Duration::from_secs(2 * 3600);
/// The shortest and longest wait before a try.
const SHORTEST: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(7 * 24 * 3600);
/// The shortest and longest age an alert waits for.
const ALERT_SOONEST: Duration = Duration::from_secs(60);
const ALERT_LATEST: Duration = Duration::from_secs(30 * 24 * 3600);

/// What a workflow says of its records in CatchErr.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CatchErr {
    /// Its failed records tried again later; none: they wait for a person.
    pub run_again: Option<RunAgain>,
    /// An alert once the oldest record has waited this long.
    pub alert_over: Option<Duration>,
}

/// When a failed record is tried again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunAgain {
    /// `times` tries, the first `first` after the failure, each wait twice the one before, none longer than `most`.
    Doubling {
        times: u32,
        first: Duration,
        most: Duration,
    },
    /// A try after each wait, in turn.
    Waits(Vec<Duration>),
}

impl RunAgain {
    /// How many tries later a record gets.
    #[must_use]
    pub fn times(&self) -> u32 {
        match self {
            Self::Doubling { times, .. } => *times,
            Self::Waits(waits) => u32::try_from(waits.len()).unwrap_or(MOST_TRIES),
        }
    }

    /// How long after a failure try `n` (the first is 1) comes; none past the last.
    #[must_use]
    pub fn wait_before(&self, n: u32) -> Option<Duration> {
        if n == 0 || n > self.times() {
            return None;
        }
        match self {
            Self::Doubling { first, most, .. } => {
                let doubled = first.saturating_mul(1u32.checked_shl(n - 1).unwrap_or(u32::MAX));
                Some(doubled.min(*most))
            }
            Self::Waits(waits) => waits.get(usize::try_from(n - 1).ok()?).copied(),
        }
    }
}

const SAID: &str = "catcherr: { run_again: { times: 3, first: 5m, most: 2h }, alert: { oldest_over: 30m } }";

/// Reads `catcherr:`; none when it is not there.
pub(crate) fn read(setting: Option<&Json>) -> Result<Option<CatchErr>, String> {
    let fields = match setting {
        None | Some(Json::Null) => return Ok(None),
        Some(Json::Object(fields)) => fields,
        Some(_) => return Err(SAID.to_owned()),
    };
    only(fields, "catcherr", &["run_again", "alert"])?;
    Ok(Some(CatchErr {
        run_again: run_again(fields.get("run_again"))?,
        alert_over: alert(fields.get("alert"))?,
    }))
}

fn run_again(setting: Option<&Json>) -> Result<Option<RunAgain>, String> {
    let doubling = |times, first, most| RunAgain::Doubling { times, first, most };
    match setting {
        None | Some(Json::Null | Json::Bool(false)) => Ok(None),
        Some(Json::Bool(true)) => Ok(Some(doubling(TIMES, FIRST, MOST))),
        Some(Json::Array(waits)) => {
            if waits.is_empty() || waits.len() > MOST_TRIES as usize {
                return Err(format!(
                    "catcherr.run_again: 1 to {MOST_TRIES} waits, as [5m, 15m, 1h]"
                ));
            }
            let waits = waits
                .iter()
                .map(|w| wait(Some(w), "catcherr.run_again", SHORTEST, LONGEST))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Some(RunAgain::Waits(waits.into_iter().flatten().collect())))
        }
        Some(Json::Object(fields)) => {
            only(fields, "catcherr.run_again", &["times", "first", "most", "then"])?;
            // `then: double`, as it may be written: each wait twice the one before is the only way.
            match fields.get("then") {
                None | Some(Json::Null) => {}
                Some(Json::String(t)) if t == "double" => {}
                Some(_) => {
                    return Err(
                        "catcherr.run_again.then: double (each wait twice the one before); for waits of \
                                your own, give them as a list: run_again: [5m, 15m, 1h]"
                            .to_owned(),
                    );
                }
            }
            let times = match fields.get("times") {
                None | Some(Json::Null) => TIMES,
                Some(t) => t
                    .as_u64()
                    .and_then(|t| u32::try_from(t).ok())
                    .filter(|t| (1..=MOST_TRIES).contains(t))
                    .ok_or_else(|| format!("catcherr.run_again.times: 1 to {MOST_TRIES}"))?,
            };
            let first =
                wait(fields.get("first"), "catcherr.run_again.first", SHORTEST, LONGEST)?.unwrap_or(FIRST);
            let most = wait(fields.get("most"), "catcherr.run_again.most", SHORTEST, LONGEST)?
                .unwrap_or_else(|| MOST.max(first));
            if most < first {
                return Err("catcherr.run_again.most: at least as long as first".to_owned());
            }
            Ok(Some(doubling(times, first, most)))
        }
        Some(_) => Err(format!("catcherr.run_again: true, a list of waits, or {SAID}")),
    }
}

fn alert(setting: Option<&Json>) -> Result<Option<Duration>, String> {
    match setting {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Object(fields)) => {
            only(fields, "catcherr.alert", &["oldest_over"])?;
            let over = wait(
                fields.get("oldest_over"),
                "catcherr.alert.oldest_over",
                ALERT_SOONEST,
                ALERT_LATEST,
            )?;
            over.map(Some)
                .ok_or_else(|| "catcherr.alert: { oldest_over: 30m }".to_owned())
        }
        Some(_) => Err("catcherr.alert: { oldest_over: 30m }".to_owned()),
    }
}

/// A wait as 30s, 5m or 2h, from `shortest` to `longest`.
fn wait(
    setting: Option<&Json>,
    at: &str,
    shortest: Duration,
    longest: Duration,
) -> Result<Option<Duration>, String> {
    let wrong = || {
        format!(
            "{at}: a wait as 30s, 5m or 2h, from {} to {}",
            written(shortest),
            written(longest)
        )
    };
    match setting {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(text)) => crate::model::duration(text)
            .filter(|d| *d >= shortest && *d <= longest)
            .map(Some)
            .ok_or_else(wrong),
        Some(_) => Err(wrong()),
    }
}

/// A wait as it is written: 90s, 5m, 2h, 7d.
#[must_use]
pub fn written(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        _ if s >= 86_400 && s.is_multiple_of(86_400) => format!("{}d", s / 86_400),
        _ if s >= 3_600 && s.is_multiple_of(3_600) => format!("{}h", s / 3_600),
        _ if s >= 60 && s.is_multiple_of(60) => format!("{}m", s / 60),
        _ => format!("{s}s"),
    }
}

fn only(fields: &Map<String, Json>, at: &str, known: &[&str]) -> Result<(), String> {
    match fields.keys().find(|k| !known.contains(&k.as_str())) {
        Some(k) => Err(format!("{at}.{k}: not a setting of {at} ({})", known.join(", "))),
        None => Ok(()),
    }
}
