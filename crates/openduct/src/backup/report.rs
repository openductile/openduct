// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A restore drill's report: what was checked and how each check went, as JSON for machines and a few lines of text
//! for people, named by its time (`openduct-drill-<time>.json` and `.txt`) and kept beside the backups.
//!
//! It holds results, counts, times, the backup's SHA-256 and the key's fingerprint - never a credential's value or a
//! key.

use serde_json::{Value, json};

/// What a check came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Passed,
    Failed,
    /// Not done, and why is said: never a failure.
    Skipped,
}

impl Outcome {
    fn word(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Skipped => "skipped",
        }
    }
}

/// One check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Check {
    pub name: String,
    pub result: Outcome,
    pub said: String,
}

/// The backup drilled.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Drilled {
    /// Its file name, and where it was.
    pub name: String,
    pub from: String,
    pub sha256: String,
    pub bytes: u64,
    /// What its BACKUP.json says: when, by which release, and whether OpenDuct was running.
    pub made: String,
    pub openduct: String,
    pub running: bool,
}

/// How long each part took, in seconds.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Seconds {
    pub restore: f64,
    pub start: f64,
    pub checks: f64,
    pub total: f64,
}

/// A drill's report.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Report {
    pub format: String,
    pub version: u32,
    /// Every check passed (or was skipped).
    pub ok: bool,
    pub at: String,
    /// The release that drilled it.
    pub openduct: String,
    pub backup: Drilled,
    /// The fingerprint of the key the credentials were opened with, when one was given.
    pub key_fingerprint: Option<String>,
    pub checks: Vec<Check>,
    /// What the backup noted it holds, and what came back.
    pub counts: Value,
    pub seconds: Seconds,
    /// Scheduled, or asked for by hand.
    pub scheduled: bool,
}

pub(crate) const FORMAT: &str = "openduct restore drill";

impl Report {
    pub(crate) fn new(at: &str, scheduled: bool) -> Self {
        Self {
            format: FORMAT.to_owned(),
            version: 1,
            ok: true,
            at: at.to_owned(),
            openduct: super::release::THIS.to_owned(),
            backup: Drilled::default(),
            key_fingerprint: None,
            checks: Vec::new(),
            counts: Value::Null,
            seconds: Seconds::default(),
            scheduled,
        }
    }

    /// A check, as it went: a failed one fails the drill.
    pub(crate) fn check(&mut self, name: &str, result: Outcome, said: impl Into<String>) {
        if result == Outcome::Failed {
            self.ok = false;
        }
        self.checks.push(Check {
            name: name.to_owned(),
            result,
            said: said.into(),
        });
    }

    pub(crate) fn passed(&mut self, name: &str, said: impl Into<String>) {
        self.check(name, Outcome::Passed, said);
    }

    pub(crate) fn failed(&mut self, name: &str, said: impl Into<String>) {
        self.check(name, Outcome::Failed, said);
    }

    pub(crate) fn skipped(&mut self, name: &str, said: impl Into<String>) {
        self.check(name, Outcome::Skipped, said);
    }

    /// The first check that failed, in words.
    pub(crate) fn first_failure(&self) -> Option<String> {
        self.checks
            .iter()
            .find(|c| c.result == Outcome::Failed)
            .map(|c| format!("{}: {}", c.name, c.said))
    }

    /// The report as JSON, for machines.
    pub(crate) fn json(&self) -> Value {
        let b = &self.backup;
        let s = &self.seconds;
        // Times to the millisecond: enough, and the same however they are printed.
        let ms = |secs: f64| (secs * 1000.0).round() / 1000.0;
        json!({
            "format": self.format,
            "version": self.version,
            "ok": self.ok,
            "at": self.at,
            "openduct": self.openduct,
            "scheduled": self.scheduled,
            "backup": {
                "name": b.name, "from": b.from, "sha256": b.sha256, "bytes": b.bytes, "made": b.made,
                "openduct": b.openduct, "running": b.running,
            },
            "key_fingerprint": self.key_fingerprint,
            "checks": self.checks.iter().map(|c| json!({
                "name": c.name, "result": c.result.word(), "said": c.said,
            })).collect::<Vec<_>>(),
            "counts": self.counts,
            "seconds": {
                "restore": ms(s.restore), "start": ms(s.start), "checks": ms(s.checks), "total": ms(s.total),
            },
        })
    }

    /// The report in a few lines, for people.
    pub(crate) fn text(&self) -> String {
        let mut out = format!(
            "OpenDuct restore drill: {}\n\n",
            if self.ok { "PASSED" } else { "FAILED" }
        );
        let b = &self.backup;
        out.push_str(&format!(
            "  Drilled:  {} by OpenDuct {}{}\n",
            self.at,
            self.openduct,
            if self.scheduled { ", on its schedule" } else { "" }
        ));
        out.push_str(&format!(
            "  Backup:   {} ({}), made {} by OpenDuct {}{}\n",
            b.name,
            crate::workspace::bytes_said(b.bytes),
            b.made,
            b.openduct,
            if b.running { " while it ran" } else { "" }
        ));
        out.push_str(&format!("  From:     {}\n", b.from));
        out.push_str(&format!("  SHA-256:  {}\n", b.sha256));
        if let Some(fp) = &self.key_fingerprint {
            out.push_str(&format!("  Key:      fingerprint {fp}\n"));
        }
        let s = &self.seconds;
        out.push_str(&format!(
            "  Took:     restore {:.1} s, start {:.1} s, checks {:.1} s; {:.1} s in all\n\n",
            s.restore, s.start, s.checks, s.total
        ));
        for c in &self.checks {
            let result = match c.result {
                Outcome::Failed => "FAILED",
                other => other.word(),
            };
            out.push_str(&format!("  {result:<7}  {:<16} {}\n", c.name, c.said));
        }
        out
    }
}

/// A report's file name, without its extension: `openduct-drill-<time>`.
pub(crate) fn base_name(stamp: &str) -> String {
    format!("openduct-drill-{stamp}")
}

/// Whether `name` is a report's, of extension `ext` (`.json` or `.txt`).
pub(crate) fn is_report_name(name: &str, ext: &str) -> bool {
    name.starts_with("openduct-drill-") && name.ends_with(ext) && !name.contains('/')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Report {
        let mut r = Report::new("2026-12-14T08:00:00Z", false);
        r.backup = Drilled {
            name: "openduct-backup-20261213-213501Z.tar.gz".to_owned(),
            from: "/srv/openduct/backups".to_owned(),
            sha256: "ab".repeat(32),
            bytes: 2_400_000,
            made: "2026-12-13T21:35:01Z".to_owned(),
            openduct: "0.3.0".to_owned(),
            running: true,
        };
        r.key_fingerprint = Some("1f2e3d4c5b6a7980".to_owned());
        r.seconds = Seconds {
            restore: 0.42,
            start: 3.1,
            checks: 0.2,
            total: 4.0,
        };
        r
    }

    #[test]
    fn a_report_says_each_check_and_fails_on_any() {
        let mut r = sample();
        r.passed("archive", "every file as it was written (57 files)");
        r.skipped("test run", "a test copy runs nothing");
        assert!(r.ok, "skipped is not failed");
        let text = r.text();
        assert!(text.starts_with("OpenDuct restore drill: PASSED"), "{text}");
        assert!(text.contains(&"ab".repeat(32)), "the backup's SHA-256");
        assert!(text.contains("fingerprint 1f2e3d4c5b6a7980"));
        assert!(text.contains("restore 0.4 s, start 3.1 s"), "{text}");
        assert!(text.contains("skipped  test run"), "{text}");
        r.failed("counts", "workflows: 3 in the backup, 2 came back");
        assert!(!r.ok);
        assert!(r.text().starts_with("OpenDuct restore drill: FAILED"));
        assert_eq!(
            r.first_failure().unwrap(),
            "counts: workflows: 3 in the backup, 2 came back"
        );
        // As JSON.
        let json = r.json();
        assert_eq!(json["format"], FORMAT);
        assert_eq!(json["ok"], false);
        assert_eq!(json["checks"][0]["result"], "passed");
        assert_eq!(json["checks"][2]["result"], "failed");
        assert_eq!(json["backup"]["sha256"], "ab".repeat(32));
        assert_eq!(json["backup"]["openduct"], "0.3.0");
        assert_eq!(json["key_fingerprint"], "1f2e3d4c5b6a7980");
        assert_eq!(json["seconds"]["restore"], 0.42);
    }

    #[test]
    fn report_names_are_their_own() {
        assert_eq!(base_name("20261214-080000Z"), "openduct-drill-20261214-080000Z");
        assert!(is_report_name("openduct-drill-20261214-080000Z.json", ".json"));
        assert!(!is_report_name("openduct-drill-20261214-080000Z.txt", ".json"));
        assert!(!is_report_name(
            "openduct-backup-20261214-080000Z.tar.gz",
            ".json"
        ));
    }
}
