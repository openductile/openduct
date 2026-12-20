// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Every template the studio offers works as it comes: it carries a sample event for its trigger, every field it names
//! of that event is in it, and a test run on it - `openduct workflow test`, with lookup files at hand - goes through
//! without a step failing. Credentials the workspace does not have yet stand in, as they do in the studio; a template
//! that runs another finds it in its own folder (`--workflows-dir`). A template with several triggers may carry a
//! sample for each: a field it names is in one of them, and each trigger's run goes through.
//!
//! There are hundreds of templates, and each test run is a program started: they run as many at once as the machine
//! has processors, and CI splits them between jobs (`OPENDUCT_TEMPLATE_SHARD=i/N`, see [`share`]).

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(feature = "studio")]

use std::num::NonZero;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

const OPENDUCT: &str = env!("CARGO_BIN_EXE_openduct");

fn templates() -> Vec<PathBuf> {
    let mut found = templates_of("../../templates");
    found.sort();
    found
}

/// The template files of one folder, given from this crate.
fn templates_of(folder: &str) -> Vec<PathBuf> {
    std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(folder))
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "yaml"))
        .collect()
}

/// Every text a template's steps hold - but for a step's own `sample`, the answer a test run gives in its place:
/// that is data (another workflow's definition, say), not something the template reads of its event.
fn texts(value: &Value, into: &mut Vec<String>) {
    match value {
        Value::String(s) => into.push(s.clone()),
        Value::Array(list) => list.iter().for_each(|v| texts(v, into)),
        Value::Object(map) => map
            .iter()
            .filter(|(key, _)| key.as_str() != "sample")
            .for_each(|(_, v)| texts(v, into)),
        _ => {}
    }
}

/// The paths of the event a text names - `value.data.object.amount`, `value.lines[0]` - leaving out a method called on
/// one (`value.email.trim()`) and one only asked about (`has(value.x)`, or as a formula `IsMissing(value.x)` and
/// `IsBlank(value.x)`).
fn named(text: &str) -> Vec<Vec<String>> {
    let bytes = text.as_bytes();
    let ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find("value.") {
        let start = at + found;
        at = start + 6;
        if start > 0 && (ident(bytes[start - 1]) || bytes[start - 1] == b'.') {
            continue;
        }
        let before = text[..start].trim_end().to_ascii_lowercase();
        if ["has(", "ismissing(", "isblank("]
            .iter()
            .any(|asked| before.ends_with(asked))
        {
            continue;
        }
        let mut path = Vec::new();
        let mut i = start + 5;
        loop {
            if i < bytes.len() && bytes[i] == b'.' {
                let begin = i + 1;
                let mut end = begin;
                while end < bytes.len() && ident(bytes[end]) {
                    end += 1;
                }
                if end == begin {
                    break;
                }
                if end < bytes.len() && bytes[end] == b'(' {
                    break;
                }
                path.push(text[begin..end].to_owned());
                i = end;
            } else if i < bytes.len() && bytes[i] == b'[' {
                let Some(close) = text[i..].find(']') else { break };
                let inner = &text[i + 1..i + close];
                if inner.chars().all(|c| c.is_ascii_digit()) && !inner.is_empty() {
                    path.push(format!("[{inner}]"));
                    i += close + 1;
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        if !path.is_empty() {
            out.push(path);
        }
    }
    out
}

fn found(sample: &Value, path: &[String]) -> bool {
    let mut here = sample;
    for key in path {
        let next = match key.strip_prefix('[').and_then(|k| k.strip_suffix(']')) {
            Some(n) => here.as_array().and_then(|a| a.get(n.parse::<usize>().unwrap())),
            None => here.as_object().and_then(|o| o.get(key)),
        };
        match next {
            Some(v) => here = v,
            None => return false,
        }
    }
    true
}

/// Which share of the templates this run checks: `OPENDUCT_TEMPLATE_SHARD=i/N`, the i-th of N (from 1); all of them
/// when it is not set.
fn shard() -> (usize, usize) {
    let Ok(given) = std::env::var("OPENDUCT_TEMPLATE_SHARD") else {
        return (1, 1);
    };
    let parsed = given
        .split_once('/')
        .and_then(|(i, n)| Some((i.trim().parse().ok()?, n.trim().parse().ok()?)));
    match parsed {
        Some((i, n)) if (1..=n).contains(&i) => (i, n),
        _ => panic!("OPENDUCT_TEMPLATE_SHARD={given}: give i/N, the i-th of N shards, as 2/4"),
    }
}

/// The templates (in file-name order) that shard `i` of `n` checks: one unbroken run of them, the runs of shards 1 to
/// `n` one after another - so the shards together check every template, each once.
fn share(total: usize, (i, n): (usize, usize)) -> Range<usize> {
    total * (i - 1) / n..total * i / n
}

/// What is wrong with one template, in the order found; nothing when it works.
fn problems_of(template: &Path, files: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(template).unwrap();
    let json = openduct_flow::yaml_to_json(&text).unwrap();
    // Its sample, and each of its several triggers' own.
    let mut samples: Vec<&Value> = json.get("sample").into_iter().collect();
    if let Some(triggers) = json.get("triggers").and_then(Value::as_array) {
        samples.extend(triggers.iter().filter_map(|t| t.get("sample")));
    }
    if samples.is_empty() {
        return vec!["no sample: a test of it would run on an event it does not expect".to_owned()];
    }
    let mut problems = Vec::new();
    let mut said = Vec::new();
    texts(json.get("steps").unwrap_or(&Value::Null), &mut said);
    for path in said.iter().flat_map(|t| named(t)) {
        if !samples.iter().any(|sample| found(sample, &path)) {
            problems.push(format!(
                "names value.{} - not in its sample",
                path.join(".").replace(".[", "[")
            ));
        }
    }
    let out = Command::new(OPENDUCT)
        .args(["workflow", "test"])
        .arg(template)
        .arg("--files-dir")
        .arg(files)
        // A template that runs another (run_workflow) finds it among the templates beside it, by its name.
        .arg("--workflows-dir")
        .arg(template.parent().unwrap())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    // Each run it made: one for each of several triggers with a sample of its own.
    let runs: Vec<Value> = stdout
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect();
    if runs.is_empty() {
        problems.push(format!(
            "did not run: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    for run in runs.iter().filter(|run| run["status"] == "failed") {
        let by = run["trigger"]
            .as_str()
            .map_or_else(String::new, |t| format!(" (trigger {t})"));
        problems.push(format!("failed at {}{by}: {}", run["at"], run["error"]));
    }
    problems
}

#[test]
fn every_template_runs_on_its_own_sample_and_names_only_fields_it_has() {
    let files = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/template_files");
    let all = templates();
    assert!(all.len() >= 28, "only {} templates", all.len());
    let (i, n) = shard();
    let range = share(all.len(), (i, n));
    let mine = all.get(range.clone()).unwrap_or_default();
    let name = |t: &PathBuf| t.file_name().unwrap().to_string_lossy().into_owned();
    // Said whether the test passes or not: the shards' ranges side by side show every template checked once.
    eprintln!(
        "templates shard {i}/{n}: {} of {}, numbers {} to {} in file-name order ({} to {})",
        mine.len(),
        all.len(),
        range.start + 1,
        range.end,
        mine.first().map(name).unwrap_or_default(),
        mine.last().map(name).unwrap_or_default(),
    );
    // As many test runs at once as the machine has processors: each is a program of its own.
    let next = AtomicUsize::new(0);
    let checked: Mutex<Vec<(usize, Vec<String>)>> = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism().map_or(2, NonZero::get);
    std::thread::scope(|scope| {
        for _ in 0..workers.min(mine.len()) {
            scope.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(template) = mine.get(at) else { break };
                    let problems = problems_of(template, &files);
                    if let Some(first) = problems.first() {
                        eprintln!("{}: {first}", name(template));
                    }
                    checked.lock().unwrap().push((at, problems));
                }
            });
        }
    });
    let mut checked = checked.into_inner().unwrap();
    checked.sort_by_key(|(at, _)| *at);
    assert_eq!(checked.len(), mine.len(), "every template of the share checked");
    // Each template that fails, by name, with the first thing wrong with it.
    let failing: Vec<String> = checked
        .iter()
        .filter_map(|(at, problems)| {
            let first = problems.first()?;
            let more = match problems.len() - 1 {
                0 => String::new(),
                more => format!(" (and {more} more)"),
            };
            Some(format!("{}: {first}{more}", name(&mine[*at])))
        })
        .collect();
    assert!(
        failing.is_empty(),
        "{} of the {} templates of shard {i}/{n} fail:\n{}",
        failing.len(),
        mine.len(),
        failing.join("\n")
    );
}

#[test]
fn the_shards_check_every_template_once() {
    for total in [0, 1, 7, 28, 901, 1000] {
        for n in 1..=8 {
            let ranges: Vec<Range<usize>> = (1..=n).map(|i| share(total, (i, n))).collect();
            assert_eq!(ranges.first().map(|r| r.start), Some(0));
            assert_eq!(ranges.last().map(|r| r.end), Some(total));
            assert!(
                ranges.windows(2).all(|w| w[0].end == w[1].start),
                "{total} in {n}: {ranges:?}"
            );
            assert!(
                ranges.iter().all(|r| r.len() <= total / n + 1),
                "{total} in {n}: {ranges:?}"
            );
        }
    }
}

#[test]
fn the_paths_a_text_names_are_read_as_written() {
    assert_eq!(
        named("{{ value.data.object.amount / 100 }}"),
        vec![vec!["data", "object", "amount"]]
    );
    assert_eq!(named("value.email.trim().lowerAscii()"), vec![vec!["email"]]);
    assert_eq!(
        named("has(value.x) && value.lines[0].sku"),
        vec![vec!["lines", "[0]", "sku"]]
    );
    assert!(named("steps.value.x and myvalue.y").is_empty());
    // A step's sample answer is not read for the fields it names.
    let steps = serde_json::json!([{ "http": { "url": "{{ value.url }}", "sample": { "formula": "{{ value.amount }}" } } }]);
    let mut said = Vec::new();
    texts(&steps, &mut said);
    assert_eq!(said, ["{{ value.url }}"]);
}

/// One event a template is given, and the way its run must go: filtered out (`skipped`), refused (`failed`, saying
/// why), or through - writing where it says.
struct Case {
    template: &'static str,
    event: &'static str,
    status: &'static str,
    says: &'static str,
}

const CASES: &[Case] = &[
    Case {
        template: "big-orders-alert",
        event: r#"{"id":"A-1","customer":"Ada","lines":[{"sku":"CAP","qty":1,"price":24}]}"#,
        status: "skipped",
        says: "",
    },
    Case {
        template: "slack-failed-payment",
        event: r#"{"type":"payment_intent.succeeded","data":{"object":{"amount":7600}}}"#,
        status: "skipped",
        says: "",
    },
    Case {
        template: "telegram-ai-assistant",
        event: r#"{"update_id":2,"edited_message":{"chat":{"id":1},"text":"hi"}}"#,
        status: "skipped",
        says: "",
    },
    Case {
        template: "whatsapp-order-confirmation",
        event: r#"{"id":"A-1","name":"Ada","total":5}"#,
        status: "skipped",
        says: "",
    },
    Case {
        template: "email-order-shipped",
        event: r#"{"id":"A-1","name":"Ada","tracking":"1Z"}"#,
        status: "skipped",
        says: "",
    },
    Case {
        template: "teams-service-down",
        event: r#"{"service":"checkout","status":"up","message":"back"}"#,
        status: "skipped",
        says: "",
    },
    Case {
        template: "code-score-a-lead",
        event: r#"{"email":"sam@home.example","company":"Home","employees":1,"message":"hello"}"#,
        status: "skipped",
        says: "",
    },
    Case {
        template: "lookup-price-an-item",
        event: r#"{"sku":"NOPE","qty":1}"#,
        status: "failed",
        says: "no price for sku NOPE",
    },
    Case {
        template: "lookup-convert-currency",
        event: r#"{"amount":5,"currency":"XYZ"}"#,
        status: "failed",
        says: "no rate for XYZ",
    },
    Case {
        template: "topic-route-events",
        event: r#"{"type":"refund","id":"R-1"}"#,
        status: "done",
        says: "other-events",
    },
    Case {
        template: "topic-route-events",
        event: r#"{"type":"order","id":"A-1"}"#,
        status: "done",
        says: "\"orders\"",
    },
    // MCP: a tool's call for an item not in the price list answers with why.
    Case {
        template: "mcp-price-list-tool",
        event: r#"{"sku":"NOPE","qty":1}"#,
        status: "failed",
        says: "no price for sku NOPE",
    },
];

#[test]
fn each_template_filters_refuses_and_routes_as_its_events_say() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = dir.join("tests/template_files");
    let scratch = std::env::temp_dir().join(format!("openduct-template-cases-{}", std::process::id()));
    std::fs::create_dir_all(&scratch).unwrap();
    let mut wrong = Vec::new();
    for (n, case) in CASES.iter().enumerate() {
        let input = scratch.join(format!("{n}.json"));
        std::fs::write(&input, case.event).unwrap();
        let out = Command::new(OPENDUCT)
            .args(["workflow", "test"])
            .arg(dir.join(format!("../../templates/{}.yaml", case.template)))
            .arg("--input")
            .arg(&input)
            .arg("--files-dir")
            .arg(&files)
            .output()
            .unwrap();
        let line = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        let run: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        if run["status"] != case.status || !line.contains(case.says) {
            wrong.push(format!(
                "{} on {}: {} (wanted {} saying {:?})",
                case.template, case.event, line, case.status, case.says
            ));
        }
    }
    std::fs::remove_dir_all(&scratch).ok();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The templates that read e-invoices, each tried on its kept cases (`tests/template_cases/<template>/`): real
/// e-invoices given as the mail's attachments, the sheet's rows, the order's lines - so each main path runs, through
/// the e-invoice step, on the apps' recorded answers.
#[test]
fn the_e_invoice_templates_run_their_main_paths_on_kept_cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cases = dir.join("tests/template_cases");
    let mut tried = 0;
    let mut wrong = Vec::new();
    for entry in std::fs::read_dir(&cases).unwrap().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let out = Command::new(OPENDUCT)
            .args(["workflow", "test"])
            .arg(dir.join(format!("../../templates/{name}.yaml")))
            .arg("--cases")
            .arg(entry.path())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        // "3 of 3 cases passed." - or "1 of 1 case passed.": every case, and the command ended well.
        let all_passed = said.lines().any(|line| {
            line.ends_with(" passed.")
                && line
                    .split_once(" of ")
                    .is_some_and(|(passed, rest)| rest.starts_with(&format!("{passed} case")))
        });
        if !out.status.success() || !all_passed {
            wrong.push(format!("{name}:\n{said}{}", String::from_utf8_lossy(&out.stderr)));
        }
        tried += 1;
    }
    assert!(tried >= 4, "only {tried} templates with cases");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
