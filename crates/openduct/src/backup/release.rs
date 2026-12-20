// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Which release may put a backup back.
//!
//! A release reads every format of the release before it, and none of a later one (docs/upgrades.md). So a backup
//! is put back by the release that made it, or a later one: by a later one it is brought up to that release when it
//! first starts, as an upgrade is. A backup of a later release is refused before anything is written, and so is a
//! log of a format this release does not open - one too old (from a release before the last that wrote it) as much
//! as one too new. What is best: restore on the release that made the backup, then upgrade as usual.

use std::cmp::Ordering;

/// This release.
pub(crate) const THIS: &str = env!("CARGO_PKG_VERSION");

/// What a release check found, when the backup may be put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Judged {
    /// Made by this release.
    Same,
    /// Made by an earlier release (or one that did not say): put back, and brought up to this one at its first start.
    Earlier { made_by: String },
}

impl Judged {
    /// What a restore says of it; nothing for the same release.
    pub(crate) fn words(&self) -> Option<String> {
        match self {
            Self::Same => None,
            Self::Earlier { made_by } => Some(format!(
                "This backup was made by OpenDuct {made_by}; this is OpenDuct {THIS}. It is brought up to {THIS} \
                 when it first starts, as an upgrade is. Best: restore on the release that made it, and upgrade \
                 afterwards."
            )),
        }
    }
}

/// A release's number: `0.3.0`, `1.2.3-rc.1`. Anything after `+` is left out.
fn parsed(release: &str) -> Option<([u64; 3], &str)> {
    let release = release.trim().trim_start_matches('v');
    let release = release.split_once('+').map_or(release, |(r, _)| r);
    let (numbers, pre) = release.split_once('-').unwrap_or((release, ""));
    let mut parts = numbers.split('.').map(|p| p.parse::<u64>().ok());
    let n = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some((n, pre))
}

/// How release `a` stands to release `b`; `None` when either is not a release's number.
pub(crate) fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (an, apre) = parsed(a)?;
    let (bn, bpre) = parsed(b)?;
    Some(
        an.cmp(&bn)
            .then_with(|| match (apre.is_empty(), bpre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A release candidate comes before its release.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => apre.cmp(bpre),
            }),
    )
}

/// Whether this release may put back a backup made by `made_by` (BACKUP.json's `openduct`), whose log is of the
/// format `log_format` (its `meta.json`'s): refused, saying what to do, when it may not.
pub(crate) fn judge(made_by: Option<&str>, log_format: Option<u32>) -> Result<Judged, String> {
    judge_against(made_by, log_format, THIS, openduct_storage::FORMAT_VERSION)
}

/// [`judge`], for a release and format given: what the tests check.
pub(crate) fn judge_against(
    made_by: Option<&str>,
    log_format: Option<u32>,
    this: &str,
    reads: u32,
) -> Result<Judged, String> {
    let made = made_by.filter(|m| !m.trim().is_empty());
    let order = made.and_then(|m| compare(m, this));
    if order == Some(Ordering::Greater) {
        let made = made.unwrap_or_default();
        return Err(format!(
            "this backup was made by OpenDuct {made}, a later release than this one ({this}): restore it with \
             OpenDuct {made} or later. A release reads the formats of the releases before it, never of those after."
        ));
    }
    match log_format {
        None => return Err("the backup holds no log (data/meta.json does not say its format)".to_owned()),
        Some(f) if f > reads => {
            return Err(format!(
                "this backup's log is of format {f}, which OpenDuct {this} cannot open (it reads format {reads}): \
                 restore it with the release that made it{}, or a later one",
                made.map(|m| format!(" (OpenDuct {m})")).unwrap_or_default()
            ));
        }
        Some(f) if f < reads => {
            return Err(format!(
                "this backup's log is of format {f}, too old for OpenDuct {this} to open (it reads format {reads}): \
                 restore it with the release that made it{}, start it once, then upgrade one release at a time",
                made.map(|m| format!(" (OpenDuct {m})")).unwrap_or_default()
            ));
        }
        Some(_) => {}
    }
    Ok(match (made, order) {
        (Some(_), Some(Ordering::Equal)) => Judged::Same,
        (Some(m), _) => Judged::Earlier {
            made_by: m.to_owned(),
        },
        (None, _) => Judged::Earlier {
            made_by: "a release that did not say which".to_owned(),
        },
    })
}

/// The log's format, from its `meta.json` as a backup holds it.
pub(crate) fn log_format(meta: &[u8]) -> Option<u32> {
    serde_json::from_slice::<serde_json::Value>(meta)
        .ok()?
        .get("format")?
        .as_u64()
        .and_then(|f| u32::try_from(f).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_are_compared_as_numbers() {
        assert_eq!(compare("0.10.0", "0.9.9"), Some(Ordering::Greater));
        assert_eq!(compare("0.3.0", "0.3.0"), Some(Ordering::Equal));
        assert_eq!(compare("v0.3.0", "0.3.0+build.7"), Some(Ordering::Equal));
        assert_eq!(compare("0.3.0-rc.1", "0.3.0"), Some(Ordering::Less));
        assert_eq!(compare("1.0.0", "0.99.0"), Some(Ordering::Greater));
        assert_eq!(compare("0.3", "0.3.0"), None);
        assert_eq!(compare("latest", "0.3.0"), None);
    }

    #[test]
    fn a_later_release_or_an_unreadable_log_is_refused_and_an_earlier_one_brought_up() {
        // The same release.
        assert_eq!(
            judge_against(Some("0.3.0"), Some(1), "0.3.0", 1),
            Ok(Judged::Same)
        );
        assert!(Judged::Same.words().is_none());
        // An earlier one: put back, and said.
        let earlier = judge_against(Some("0.2.0"), Some(1), "0.3.0", 1).unwrap();
        assert_eq!(
            earlier,
            Judged::Earlier {
                made_by: "0.2.0".to_owned()
            }
        );
        let words = earlier.words().unwrap();
        assert!(
            words.contains("brought up to") && words.contains("Best: restore on the release that made it")
        );
        // A later one: refused, saying which release to use.
        let later = judge_against(Some("0.4.0"), Some(1), "0.3.0", 1).unwrap_err();
        assert!(later.contains("a later release than this one (0.3.0)"), "{later}");
        assert!(
            later.contains("restore it with OpenDuct 0.4.0 or later"),
            "{later}"
        );
        assert!(judge_against(Some("0.3.1-rc.1"), Some(1), "0.3.0", 1).is_err());
        // A log format this release does not open, newer or older.
        let newer = judge_against(Some("0.3.0"), Some(2), "0.3.0", 1).unwrap_err();
        assert!(
            newer.contains("format 2, which OpenDuct 0.3.0 cannot open"),
            "{newer}"
        );
        let older = judge_against(Some("0.1.0"), Some(1), "0.9.0", 2).unwrap_err();
        assert!(older.contains("too old for OpenDuct 0.9.0 to open"), "{older}");
        assert!(older.contains("(OpenDuct 0.1.0)"), "{older}");
        // No log; a release not said.
        assert!(judge_against(Some("0.3.0"), None, "0.3.0", 1).is_err());
        assert!(matches!(
            judge_against(None, Some(1), "0.3.0", 1),
            Ok(Judged::Earlier { .. })
        ));
    }

    #[test]
    fn the_log_format_is_read_from_meta_json() {
        assert_eq!(log_format(br#"{"format":1,"next_producer_id":4}"#), Some(1));
        assert_eq!(log_format(b"{}"), None);
        assert_eq!(log_format(b"not json"), None);
    }
}
