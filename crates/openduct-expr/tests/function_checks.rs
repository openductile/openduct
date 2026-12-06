// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Checks of the formula functions, kept in `tests/formulas/more.json`: a formula that answers true, false or a
//! text, or one that is refused. The ones answered as the file says are listed in `more.passing.txt`, and none of
//! those may stop passing: the list only grows. What the others lack is in `MORE-STATUS.md`.
//! `FUNCTION_CHECKS_WRITE=1` writes the list and `MORE-STATUS.md` again.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::PathBuf;

use openduct_expr::{Env, Value};
use serde_json::Value as Json;

fn here() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/formulas")
}

/// The same answer: numbers by their value (3 and 3.0), lists in order, records by their fields.
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => {
            match (x.to_string().parse::<f64>(), y.to_string().parse::<f64>()) {
                (Ok(x), Ok(y)) => (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0),
                _ => x == y,
            }
        }
        (Json::Array(x), Json::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn the_checks_that_are_answered_stay_answered() {
    let checks: Vec<Json> =
        serde_json::from_str(&std::fs::read_to_string(here().join("more.json")).unwrap()).unwrap();
    let (mut passing, mut failing) = (BTreeSet::new(), Vec::new());
    for check in &checks {
        let id = check["id"].as_str().unwrap().to_owned();
        let outcome =
            openduct_expr::compile_formula(check["formula"].as_str().unwrap().trim_start_matches('='))
                .and_then(|f| f.evaluate(&Env::of(&Value::Null)))
                .and_then(|v| serde_json::from_str::<Json>(&v.to_json()).map_err(|e| e.to_string()));
        let same = match (&outcome, check.get("refused"), check.get("result")) {
            (Err(_), Some(_), _) => true,
            (Ok(got), None, Some(wanted)) => same(got, wanted),
            _ => false,
        };
        if same {
            passing.insert(id);
        } else {
            failing.push(format!(
                "{id}: {} -> {outcome:?}",
                check["formula"].as_str().unwrap()
            ));
        }
    }
    let list = here().join("more.passing.txt");
    if std::env::var_os("FUNCTION_CHECKS_WRITE").is_some() {
        std::fs::write(
            &list,
            passing.iter().map(|id| format!("{id}\n")).collect::<String>(),
        )
        .unwrap();
        let mut status = format!(
            "# Checks of the formula functions\n\nWritten by `tests/function_checks.rs`.\n\n**{} of {} answered as the file says.**\n\n",
            passing.len(),
            checks.len()
        );
        for line in &failing {
            let _ = writeln!(status, "- {}", line.chars().take(300).collect::<String>());
        }
        std::fs::write(here().join("MORE-STATUS.md"), status).unwrap();
    }
    let kept: BTreeSet<String> = std::fs::read_to_string(&list)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect();
    let lost: Vec<&String> = kept.difference(&passing).collect();
    assert!(
        lost.is_empty(),
        "checks that were answered the same and no longer are: {lost:?}"
    );
}
