// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Every example in docs/formula-guide.md gives what the page says, on the page's own sample order.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use openduct_expr::{Env, Value, compile};

const PAGE: &str = include_str!("../../../docs/formula-guide.md");

/// The text of a cell that is one code span.
fn code(cell: &str) -> Option<&str> {
    let inner = cell.trim().strip_prefix('`')?.strip_suffix('`')?;
    (!inner.contains('`')).then_some(inner)
}

#[test]
fn every_example_in_the_formula_guide_gives_what_it_says() {
    let sample = PAGE
        .split("```json\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let order = Value::parse_json(sample).unwrap();
    let (mut checked, mut wrong) = (0, Vec::new());
    let mut in_table = false;
    for line in PAGE.lines() {
        if line.starts_with("| Formula | Gives |") {
            in_table = true;
            continue;
        }
        if !line.starts_with('|') {
            in_table = false;
            continue;
        }
        let cells: Vec<&str> = line.trim().trim_matches('|').split(" | ").collect();
        let (true, [formula, gives]) = (in_table, cells.as_slice()) else {
            continue;
        };
        let (Some(source), Some(want)) = (code(formula), code(gives)) else {
            continue;
        };
        let want =
            Value::parse_json(want).unwrap_or_else(|e| panic!("{source}: the page's answer {want:?}: {e}"));
        let got = compile("cel", source).and_then(|e| e.evaluate(&Env::of(&order)));
        match got {
            Ok(v) if v.to_json() == want.to_json() => {}
            other => wrong.push(format!(
                "{source}\n    page: {}\n    got:  {other:?}",
                want.to_json()
            )),
        }
        checked += 1;
    }
    assert!(
        checked >= 40,
        "only {checked} examples found: has the page's layout changed?"
    );
    assert!(
        wrong.is_empty(),
        "{} of {checked} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
