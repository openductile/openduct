// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The web step's tables, as a workflow reads them: a public page's table (saved in tests/fixtures, as the page writes
//! it - rows a `</tr>` ends but no `<tr>` starts, a cell spanning past its last column) read into rows named by its
//! header and written as a CSV file a later step reads back; a table chosen by its place, a selector, or the heading
//! before it, and said plainly when it is not there; a test run's sample table; settings checked. Nothing reaches the
//! internet: the page is one the run already has.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use openduct_expr::Value;
use openduct_flow::{DryRun, Event, Workflow, run};
use serde_json::{Value as Json, json};

/// The Federal Reserve Board's weekly exchange rates (H.10), trimmed to its content.
const RATES: &str = include_str!("fixtures/exchange-rates-table.html");
const RATES_URL: &str = "https://www.federalreserve.gov/releases/h10/current/default.htm";

/// The run of a workflow of `steps` (YAML, indented under `steps:`) on `value`, as its history keeps it.
fn go(steps: &str, value: Json) -> Json {
    let yaml = format!("name: Tables\ntrigger: manual\nsteps:\n{steps}");
    let workflow = Workflow::parse(&yaml).unwrap_or_else(|e| panic!("{e}\n{yaml}"));
    let event = Event {
        value: Value::from_json(&value),
        details: Value::Null,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(run(&workflow, &event, &DryRun::default()))
        .to_json()
}

/// A tables step reading the saved page, with `more` settings.
fn rates(more: &str) -> String {
    format!("  - name: rates\n    web: {{ action: tables, from: value.html, url: \"{RATES_URL}\"{more} }}\n")
}

fn page() -> Json {
    json!({ "html": RATES })
}

#[test]
fn a_public_pages_table_is_read_into_rows_and_a_csv_file() {
    let steps = format!(
        "{}  - name: back\n    extract_file: {{ file: '{{{{ steps.rates.file }}}}' }}\n",
        rates(", csv: true")
    );
    let record = go(&steps, page());
    assert_eq!(record["status"], "done", "{record:#}");
    let r = &record["steps"][0]["result"];
    assert_eq!(r["url"], RATES_URL);
    assert_eq!(r["status"], 200);
    assert_eq!(
        r["title"],
        "Federal Reserve Board - Foreign Exchange Rates - H.10 - December 07, 2026"
    );
    assert_eq!((r["found"].clone(), r["table"].clone()), (json!(1), json!(1)));
    assert_eq!(r["heading"], "Foreign Exchange Rates -- H.10 Weekly");
    assert_eq!(r["caption"], Json::Null);
    assert_eq!(
        r["columns"],
        json!([
            "COUNTRY", "CURRENCY", "Nov. 30", "Dec. 1", "Dec. 2", "Dec. 3", "Dec. 4"
        ])
    );
    assert_eq!(
        r["count"], 28,
        "23 currencies, the memo's line, the dollar and 3 indexes"
    );
    assert_eq!(r["cut"], false);
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(
        rows[0],
        json!({ "COUNTRY": "*AUSTRALIA", "CURRENCY": "DOLLAR", "Nov. 30": "0.6605", "Dec. 1": "0.6635",
                "Dec. 2": "0.6636", "Dec. 3": "0.6624", "Dec. 4": "0.6597" })
    );
    assert_eq!(rows[22]["COUNTRY"], "VENEZUELA");
    assert_eq!(rows[22]["Dec. 4"], "933.1432");
    // A row the page starts with no <tr>, one cell across the table: a section's name, in the first column.
    assert_eq!(
        rows[23],
        json!({ "COUNTRY": "Memo:", "CURRENCY": "", "Nov. 30": "", "Dec. 1": "", "Dec. 2": "", "Dec. 3": "",
                "Dec. 4": "" })
    );
    assert_eq!(rows[24]["COUNTRY"], "UNITED STATES");
    assert_eq!(rows[24]["CURRENCY"], "DOLLAR");
    assert_eq!(rows[24]["Dec. 4"], "", "a space of &nbsp; is empty");
    assert_eq!(rows[27]["COUNTRY"], "3) EME");
    assert_eq!(rows[27]["CURRENCY"], "JAN06=100");

    assert_eq!(r["file"]["name"], "default-table-1.csv");
    assert_eq!(r["file"]["type"], "text/csv");
    let back = &record["steps"][1]["result"];
    assert_eq!(back["count"], 28);
    assert_eq!(back["columns"], r["columns"]);
    assert_eq!(back["rows"][0]["Nov. 30"], "0.6605");
    assert_eq!(back["rows"][27]["COUNTRY"], "3) EME");
}

#[test]
fn a_table_is_chosen_by_its_place_a_selector_or_its_heading_and_its_absence_is_said() {
    for more in [
        ", table: 1",
        ", within: \"table.statistics\"",
        ", within: body",
        ", caption: \"h.10 weekly\"",
    ] {
        let record = go(&rates(more), page());
        assert_eq!(record["status"], "done", "{more}: {record:#}");
        assert_eq!(record["steps"][0]["result"]["count"], 28, "{more}");
    }
    let r = go(&rates(", table: all, max_rows: 3"), page());
    let r = &r["steps"][0]["result"];
    assert_eq!((r["count"].clone(), r["found"].clone()), (json!(1), json!(1)));
    assert_eq!(r["cut"], true, "a table's rows were cut at max_rows");
    assert_eq!(r["tables"][0]["count"], 3);
    assert_eq!(r["tables"][0]["rows"][2]["COUNTRY"], "CANADA");
    assert!(r.get("rows").is_none(), "with all, each table has its own rows");

    for (more, says) in [
        (", table: 2", "table: one table is there, not 2"),
        (", within: \"#nothing\"", "within: no table there"),
        (", caption: daily", "caption: no table has a caption"),
    ] {
        let record = go(&rates(more), page());
        assert_eq!(record["status"], "failed", "{more}");
        let e = record["error"].as_str().unwrap();
        assert!(e.contains(says) && e.contains(RATES_URL), "{more}: {e}");
    }
    let record = go(&rates(""), json!({ "html": "<p>No tables here.</p>" }));
    assert!(
        record["error"]
            .as_str()
            .unwrap()
            .contains("the page has no table"),
        "{record}"
    );
    let record = go(
        &rates(", table: all"),
        json!({ "html": "<p>No tables here.</p>" }),
    );
    assert_eq!(record["status"], "done");
    assert_eq!(record["steps"][0]["result"]["tables"], json!([]));
}

#[test]
fn a_test_run_reads_a_sample_table_whichever_is_asked_for() {
    let record = go(
        "  - web: { action: tables, url: \"https://shop.example/prices\", caption: Rates, table: 3, links: true }\n",
        json!({}),
    );
    assert_eq!(record["status"], "done", "{record:#}");
    let r = &record["steps"][0]["result"];
    assert_eq!(r["test"], "sample page, nothing fetched");
    assert_eq!(r["heading"], "A table");
    assert_eq!(r["columns"], json!(["Item", "Item link", "Price", "In stock"]));
    assert_eq!(
        r["rows"][0],
        json!({ "Item": "Cap", "Item link": "https://shop.example/items/cap", "Price": "24.00", "In stock": "yes" })
    );
    let record = go(
        "  - web: { action: tables, url: \"https://shop.example/prices\", table: all }\n",
        json!({}),
    );
    let r = &record["steps"][0]["result"];
    assert_eq!(r["tables"][0]["rows"][1]["Item"], "Tote");
}

#[test]
fn wrong_settings_are_told_plainly() {
    for (wrong, says) in [
        (
            "table: 0",
            "which table - a number, 1 (the first) to 1000, or all",
        ),
        ("table: first", "which table"),
        ("header: yes", "auto, first_row or none"),
        ("max_rows: 0", "max_rows: a whole number, 1 to 50000"),
        ("max_tables: 500", "max_tables: a whole number, 1 to 100"),
        ("caption: \"\"", "caption: words of the table's caption"),
        ("csv: yes", "csv: true or false"),
        ("format: text", "not a setting of web's tables"),
    ] {
        let yaml =
            format!("name: W\nsteps:\n  - web: {{ action: tables, url: \"https://x.example/\", {wrong} }}\n");
        let e = Workflow::parse(&yaml).unwrap_err();
        assert!(e.contains(says), "{wrong}: {e}");
    }
}
