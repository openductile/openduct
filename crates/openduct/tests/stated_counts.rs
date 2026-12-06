// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! No page states how many apps, templates or triggers OpenDuct has. A count is out of date the day after it is
//! written, two pages never agree for long, and it tells a reader nothing of what they can do: the pages say what
//! there is in words, and the folders show how many. Every page that is not an app's or a template's own is read;
//! the changelog's sections for earlier versions are history and are left as they were written.
//!
//! What keeps a number: measurements with their conditions, limits and defaults, and what a count of something
//! else says by the same word - each named in [`KEPT`] with its reason.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(feature = "studio")]

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The whole numbers written just before `word` in `text`, with the line each is on: `36 apps` gives 36.
/// A number that is part of a larger one (`250,000 actions`) or of a name is not one of them.
fn before(text: &str, word: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let mut rest = line;
        let mut at = 0;
        while let Some(i) = rest.find(word) {
            let head = &line[..at + i];
            let ends_a_word = rest[i + word.len()..]
                .chars()
                .next()
                .is_none_or(|c| !c.is_alphanumeric());
            let digits: String = head
                .trim_end()
                .chars()
                .rev()
                .take_while(char::is_ascii_digit)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            let before_digits = head.trim_end().len() - digits.len();
            let alone = head[..before_digits]
                .chars()
                .next_back()
                .is_none_or(|c| c == ' ' || c == '(' || c == '|' || c == '*');
            if ends_a_word && head.ends_with(' ') && !digits.is_empty() && alone {
                found.push((n + 1, digits.parse().unwrap()));
            }
            at += i + word.len();
            rest = &line[at..];
        }
    }
    found
}

/// Every Markdown page that states what OpenDuct has: all of them but an app's or a template's own page, a
/// tutorial's or an example's (which count their own things), and third-party code's.
fn pages() -> Vec<String> {
    fn walk(dir: &Path, top: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let from_top = path.strip_prefix(top).unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                let skipped = matches!(
                    name.as_str(),
                    "target" | "node_modules" | "vendor" | ".git" | "dist"
                ) || matches!(from_top.as_str(), "apps" | "examples" | "docs/tutorials")
                    || from_top.starts_with("templates");
                if !skipped {
                    walk(&path, top, found);
                }
            } else if name.ends_with(".md") {
                found.push(from_top);
            }
        }
    }
    let top = root().canonicalize().unwrap();
    let mut found = Vec::new();
    walk(&top, &top, &mut found);
    found.sort();
    found
}

/// The part of the changelog that is this version's: what earlier versions had is theirs to say.
fn this_version_s(changelog: &str) -> &str {
    let start = changelog
        .find(&format!("\n## [{}]", env!("CARGO_PKG_VERSION")))
        .unwrap_or(0);
    let rest = &changelog[start..];
    let end = rest
        .get(4..)
        .and_then(|r| r.find("\n## ["))
        .map_or(rest.len(), |at| at + 4);
    &rest[..end]
}

/// A number before one of these words is a count of what OpenDuct has.
const COUNTED: &[&str] = &["apps", "templates", "triggers", "ready-made"];

/// The lines that keep such a number, each by its page and a text of the line, with why.
const KEPT: &[(&str, &str, &str)] = &[];

#[test]
fn no_page_states_how_many_apps_templates_or_triggers_there_are() {
    let mut wrong = Vec::new();
    let pages = pages();
    assert!(pages.len() > 40, "only {} pages read", pages.len());
    for must in [
        "README.md",
        "CHANGELOG.md",
        "docs/capabilities.md",
        "docs/comparison.md",
    ] {
        assert!(pages.iter().any(|p| p == must), "{must} is read");
    }
    assert!(
        pages.iter().any(|p| p.starts_with("docs/releases/")),
        "the release's notes are read"
    );
    let mut kept_seen = vec![false; KEPT.len()];
    for file in &pages {
        let whole = std::fs::read_to_string(root().join(file)).unwrap();
        let (text, first_line) = if file == "CHANGELOG.md" {
            let part = this_version_s(&whole);
            let before = whole.len() - whole[whole.find(part).unwrap_or(0)..].len();
            (part, whole[..before].lines().count())
        } else {
            (whole.as_str(), 0)
        };
        let lines: Vec<&str> = text.lines().collect();
        for word in COUNTED {
            for (line, n) in before(text, word) {
                let said = lines.get(line - 1).copied().unwrap_or_default();
                let kept = KEPT
                    .iter()
                    .position(|(page, holds, _)| page == file && said.contains(holds));
                match kept {
                    Some(at) => kept_seen[at] = true,
                    None => wrong.push(format!(
                        "{file}:{}: says {n} {word}: say what a person can do, not how many",
                        first_line + line
                    )),
                }
            }
        }
    }
    for (seen, (page, holds, why)) in kept_seen.iter().zip(KEPT) {
        if !seen {
            wrong.push(format!(
                "{page}: no longer says {holds:?} ({why}): take it out of KEPT"
            ));
        }
    }
    let version = env!("CARGO_PKG_VERSION");
    let short = version.rsplit_once('.').map_or(version, |(v, _)| v);
    let page = std::fs::read_to_string(root().join("docs/capabilities.md")).unwrap();
    if !page.contains(&format!("OpenDuct is **{short}**")) {
        wrong.push(format!(
            "docs/capabilities.md: does not say OpenDuct is **{short}**"
        ));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_count_is_read_only_where_it_stands_alone() {
    assert_eq!(before("It has 36 apps, not thousands", "apps"), vec![(1, 36)]);
    assert_eq!(
        before("| 163 triggers of 93 apps, defined", "apps"),
        vec![(1, 93)]
    );
    assert_eq!(before("(OpenDuct has 130 apps)", "apps"), vec![(1, 130)]);
    assert!(before("thousands of apps and 250,000 actions", "apps").is_empty());
    assert!(before("the v2 apps and web apps", "apps").is_empty());
}
