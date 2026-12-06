// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the tree says of itself in words is held to what it is: each app's README says in one of two fixed
//! sentences whether it was run against a live account, and the release's notes give the same count; the notes of
//! this version are a file the release is published with; every place that writes the version agrees; no page and no
//! `--help` carries a label left from the code; and every template reads the same in a strict YAML parser.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(file: &str) -> String {
    std::fs::read_to_string(root().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

/// Every Markdown file of the tree but third-party code's, by its path from the top.
fn pages() -> Vec<String> {
    fn walk(dir: &Path, top: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !matches!(
                    name.as_str(),
                    "target" | "node_modules" | "vendor" | ".git" | "dist"
                ) {
                    walk(&path, top, found);
                }
            } else if name.ends_with(".md") {
                found.push(path.strip_prefix(top).unwrap().to_string_lossy().into_owned());
            }
        }
    }
    let top = root().canonicalize().unwrap();
    let mut found = Vec::new();
    walk(&top, &top, &mut found);
    found.sort();
    found
}

const NOT_RUN: &str = "Not run against a live account; tested against recorded exchanges.";
const RUN: &str = "Run against a live test account on 20";

#[test]
fn every_app_says_in_one_of_two_sentences_whether_it_was_run_live_and_the_notes_count_the_same() {
    let (mut live, mut not, mut wrong) = (0, 0, Vec::new());
    for entry in std::fs::read_dir(root().join("apps")).unwrap().flatten() {
        if !entry.path().join("app.yaml").exists() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().into_owned();
        let text = std::fs::read_to_string(entry.path().join("README.md")).unwrap_or_default();
        let tested = text
            .split("\n## Tested\n")
            .nth(1)
            .unwrap_or_default()
            .trim_start();
        match (tested.starts_with(NOT_RUN), tested.starts_with(RUN)) {
            (true, false) if text.matches(RUN).count() == 0 => not += 1,
            (false, true) if text.matches(NOT_RUN).count() == 0 => live += 1,
            _ => wrong.push(format!(
                "apps/{id}/README.md: Tested begins with neither sentence, or holds both"
            )),
        }
        // A day's notes of what was tried are not what the app is.
        for diary in ["Tried on ", "had run out", "test company", "test organisation"] {
            if text.contains(diary) {
                wrong.push(format!("apps/{id}/README.md: {diary:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(live + not > 400, "only {} apps read", live + not);
    // The release's notes and the changelog say how many were run live, and that no other was.
    let version = env!("CARGO_PKG_VERSION");
    let said_live = format!("{} apps were run against a live test account", number(live));
    let said_not = "No other app has been run against a live account".to_owned();
    assert!(not > 0);
    for file in [format!("docs/releases/v{version}.md"), "CHANGELOG.md".to_owned()] {
        let text = read(&file).replace('\n', " ").replace("  ", " ");
        assert!(text.contains(&said_live), "{file}: does not say {said_live:?}");
        assert!(text.contains(&said_not), "{file}: does not say {said_not:?}");
    }
}

/// A count as the notes write it: a word up to twenty, figures after.
fn number(n: usize) -> String {
    const WORDS: [&str; 21] = [
        "None",
        "One",
        "Two",
        "Three",
        "Four",
        "Five",
        "Six",
        "Seven",
        "Eight",
        "Nine",
        "Ten",
        "Eleven",
        "Twelve",
        "Thirteen",
        "Fourteen",
        "Fifteen",
        "Sixteen",
        "Seventeen",
        "Eighteen",
        "Nineteen",
        "Twenty",
    ];
    WORDS.get(n).map_or_else(|| n.to_string(), |w| (*w).to_owned())
}

#[test]
fn this_version_s_notes_are_a_file_and_the_release_is_published_with_it() {
    let version = env!("CARGO_PKG_VERSION");
    let notes = read(&format!("docs/releases/v{version}.md"));
    assert!(
        notes.starts_with(&format!("# OpenDuct {version}\n")),
        "docs/releases/v{version}.md begins with its title"
    );
    assert!(notes.len() > 2000, "the notes say what is in the release");
    for unfinished in ["TODO", "TBD", "_SENTENCE", "EXPORT_PATH", "XXX"] {
        assert!(!notes.contains(unfinished), "the notes hold {unfinished:?}");
    }
    let workflow = read(".github/workflows/release.yml");
    assert!(workflow.contains("--notes-file \"docs/releases/${GITHUB_REF_NAME}.md\""));
    assert!(
        !workflow
            .lines()
            .any(|l| !l.trim_start().starts_with('#') && l.contains("--generate-notes")),
        "a release cannot be changed once published: its text is never a generated one"
    );
    assert!(read("CHANGELOG.md").contains(&format!("\n## [{version}]")));
}

#[test]
fn every_place_that_writes_the_version_agrees() {
    let version = env!("CARGO_PKG_VERSION");
    let page: serde_json::Value = serde_json::from_str(&read("ui/package.json")).unwrap();
    assert_eq!(page["version"], version, "ui/package.json");
    let lock: serde_json::Value = serde_json::from_str(&read("ui/package-lock.json")).unwrap();
    assert_eq!(lock["version"], version, "ui/package-lock.json");
    assert_eq!(
        lock["packages"][""]["version"], version,
        "ui/package-lock.json, its own package"
    );
    let chart = read("deploy/helm/openduct/Chart.yaml");
    assert!(
        chart.contains(&format!("\nappVersion: \"{version}\"\n")),
        "the chart's appVersion"
    );
    assert!(
        chart.contains(&format!("\nversion: {version}\n")),
        "the chart's version"
    );
}

/// A comment that is a label left from the code (`<!-- storage -->`), not a page's own text. A pull request
/// template's comments are its instructions.
fn label(line: &str) -> Option<&str> {
    let at = line.find("<!--")?;
    let inner = line[at + 4..].split("-->").next()?.trim();
    Some(inner)
}

#[test]
fn no_page_carries_a_label_left_from_the_code() {
    let mut found = Vec::new();
    let mut read_pages = 0;
    for page in pages() {
        if page.starts_with(".github/") {
            continue;
        }
        read_pages += 1;
        for (n, line) in read(&page).lines().enumerate() {
            if let Some(inner) = label(line) {
                found.push(format!("{page}:{}: <!-- {inner} -->", n + 1));
            }
            if line.trim_end().ends_with(" // computer use") || line.contains("{/*") {
                found.push(format!("{page}:{}: a code comment", n + 1));
            }
        }
    }
    assert!(read_pages > 400, "only {read_pages} pages read");
    assert!(found.is_empty(), "{}", found.join("\n"));
    assert_eq!(label("text <!-- storage places -->"), Some("storage places"));
    assert_eq!(label("<!-- -->"), Some(""));
    assert_eq!(label("a < b -- c"), None);
}

/// Every command of `openduct`, as its own `--help` lists them, to `depth` levels.
fn commands(path: &[String], depth: usize, all: &mut Vec<Vec<String>>) {
    all.push(path.to_vec());
    if depth == 0 {
        return;
    }
    let help = help_of(path);
    let Some(listed) = help.split("\nCommands:\n").nth(1) else {
        return;
    };
    for line in listed.lines().take_while(|l| l.starts_with("  ")) {
        let Some(name) = line.split_whitespace().next() else {
            continue;
        };
        if name != "help" && line.starts_with("  ") && !line.starts_with("    ") {
            let mut next = path.to_vec();
            next.push(name.to_owned());
            commands(&next, depth - 1, all);
        }
    }
}

fn help_of(path: &[String]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_openduct"))
        .args(path)
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success(), "openduct {} --help", path.join(" "));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn no_help_text_carries_a_label_left_from_the_code_or_a_word_of_another_product() {
    let mut all = Vec::new();
    commands(&[], 2, &mut all);
    assert!(all.len() > 20, "only {} commands found", all.len());
    assert!(all.contains(&vec!["start".to_owned()]));
    let mut found = Vec::new();
    for path in &all {
        let help = help_of(path);
        let said = format!("openduct {} --help", path.join(" "));
        for (n, line) in help.lines().enumerate() {
            // A code comment's opening in what a person reads; an address's `//` is not one.
            if line.contains(" // ") || line.trim_end().ends_with(" //") || line.contains("<!--") {
                found.push(format!("{said}:{}: {}", n + 1, line.trim()));
            }
            if states_a_count(line) {
                found.push(format!(
                    "{said}:{}: a count of apps or templates: {}",
                    n + 1,
                    line.trim()
                ));
            }
            let lower = line.to_lowercase();
            for word in ["managed from", "the console", "trial", "edition"] {
                if lower.contains(word) {
                    found.push(format!("{said}:{}: {word:?}: {}", n + 1, line.trim()));
                }
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
    assert!(states_a_count("431 apps come with it") && states_a_count("one of 1,200 templates"));
    assert!(!states_a_count("apps of your own") && !states_a_count("a folder of apps, v2 apps"));
}

/// Whether a line says how many apps, templates or triggers there are (`431 apps`): figures, then the word.
fn states_a_count(line: &str) -> bool {
    ["apps", "templates", "triggers", "ready-made"]
        .iter()
        .any(|word| {
            line.match_indices(word).any(|(at, _)| {
                let before = line[..at].trim_end();
                let number = before.trim_end_matches(|c: char| c.is_ascii_digit() || c == ',');
                // Figures that stand alone: `v2 apps` names a version, not a count.
                line[..at].ends_with(' ')
                    && number.len() < before.len()
                    && number.chars().next_back().is_none_or(|c| !c.is_alphanumeric())
            })
        })
}

/// The plain (unquoted) values of the flow collection a line ends with (`{ a: b, c: [d, e] }`), if it has one.
fn plain_values(line: &str) -> Vec<String> {
    if line.trim_start().starts_with('#') {
        return Vec::new();
    }
    let opens = |at: usize| {
        let before = &line[..at];
        before.trim().is_empty() || before.ends_with(": ") || before.ends_with("- ")
    };
    let Some(start) = line
        .char_indices()
        .find(|(at, c)| matches!(c, '{' | '[') && opens(*at))
        .map(|(at, _)| at)
    else {
        return Vec::new();
    };
    // A flow collection ends its line (a comment may follow); anything else that opens with a bracket is text.
    let ends = line.split(" #").next().unwrap_or(line).trim_end();
    if !(ends.ends_with('}') || ends.ends_with(']')) {
        return Vec::new();
    }
    let body: Vec<char> = line[start..].chars().collect();
    let (mut values, mut current, mut quote, mut quoted) = (Vec::new(), String::new(), None, false);
    let mut i = 0;
    while i < body.len() {
        let c = body[i];
        let next = body.get(i + 1).copied();
        match quote {
            Some('"') if c == '\\' => i += 1,
            Some('\'') if c == '\'' && next == Some('\'') => i += 1,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if matches!(c, '"' | '\'') && current.trim().is_empty() => {
                quote = Some(c);
                quoted = true;
            }
            None if c == '#' && body.get(i.wrapping_sub(1)) == Some(&' ') && current.trim().is_empty() => {
                break;
            }
            None if matches!(c, '{' | '}' | '[' | ']' | ',') => {
                if !quoted && !current.trim().is_empty() {
                    values.push(current.trim().to_owned());
                }
                current.clear();
                quoted = false;
            }
            None if c == ':' && matches!(next, Some(' ') | None) => {
                current.clear();
                quoted = false;
            }
            None => current.push(c),
        }
        i += 1;
    }
    values
}

/// Why a plain value is not read alike by every YAML parser, if it is not: a strict one takes `?` for the sign of
/// a key, and a `:` with no space after it for the end of one.
fn not_strict(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    value.contains('?') || chars.windows(2).any(|w| w[0] == ':' && !w[1].is_whitespace())
}

#[test]
fn every_template_reads_the_same_in_a_strict_yaml_parser() {
    let mut found = Vec::new();
    let mut templates = 0;
    for entry in std::fs::read_dir(root().join("templates")).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".yaml") {
            continue;
        }
        templates += 1;
        let text = std::fs::read_to_string(entry.path()).unwrap();
        // The lines of a block of text (`key: |`, `key: >`) are text, whatever they hold: until a line indented no
        // deeper than the one that opened it.
        let mut block: Option<usize> = None;
        for (n, line) in text.lines().enumerate() {
            let indent = line.len() - line.trim_start().len();
            if let Some(opened) = block {
                if line.trim().is_empty() || indent > opened {
                    continue;
                }
                block = None;
            }
            let end = line.trim_end();
            if [
                ": |", ": >", ": |-", ": >-", ": |+", ": >+", "- |", "- >", "- |-", "- >-",
            ]
            .iter()
            .any(|opens| end.ends_with(opens))
            {
                block = Some(indent);
                continue;
            }
            for value in plain_values(line) {
                if not_strict(&value) {
                    found.push(format!(
                        "templates/{name}:{}: {value:?} needs quotes: a strict parser refuses it unquoted",
                        n + 1
                    ));
                }
            }
        }
    }
    assert!(templates > 800, "only {templates} templates read");
    assert!(found.is_empty(), "{}", found.join("\n"));
    // What the rule finds, and what it leaves.
    let line = "      - { name: a, label: Are you working with an agent?, options: [\"Yes\", \"No\"] }";
    assert_eq!(plain_values(line), ["a", "Are you working with an agent?"]);
    assert!(not_strict("Are you working with an agent?"));
    assert!(not_strict("Channel::WebWidget") && not_strict("Wide (16:9)") && not_strict("https://a.example"));
    assert!(!not_strict("To buy") && !not_strict("a: b"));
    assert!(plain_values("  - { label: \"What for?\", url: 'https://a.example/?q=1' }").is_empty());
    assert!(plain_values("description: Is it late? See https://a.example").is_empty());
    assert!(plain_values("    when: '{{ a ? \"b\" : \"c\" }}'").is_empty());
}
