// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `tables` action: a page's tables as rows - each row a record of the table's columns, named by its header -
//! that the steps after it filter, keep only the new of, or write to a sheet or a file as they are; and, when asked,
//! each table as a CSV file of the run's. One table (the first, the n-th, the first inside what `within` picks or
//! under a caption) gives its rows at the top of the answer; `table: all` gives a list of tables, each with its rows.
//! How a table is read is [`super::page::tables`]'s.

use serde_json::{Map, Value as Json, json};

use super::page::tables::{Found, Header, OnPage, Reading, Room, Table};
use super::page::{BUDGET, Base, Budget, Page, Part};
use super::{WebStep, fetch};
use crate::files::RunFiles;
use crate::run::Effects;

/// The tables `table: all` gives, by default and at most.
pub(crate) const TABLES: usize = 20;
pub(crate) const MOST_TABLES: usize = 100;
/// The rows one table gives, by default and at most.
pub(crate) const TABLE_ROWS: usize = 1_000;
pub(crate) const MOST_TABLE_ROWS: usize = 50_000;
/// The highest `table: n`.
pub(crate) const MOST_TABLE: usize = 1_000;
/// The most bytes of rows one step gives, in all: a step's result is at most 4 MiB ([`crate::run::MAX_RESULT`]).
const ROWS_BYTES: usize = 3 * 1024 * 1024;

/// Which of the tables found are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which {
    /// The n-th, from 1.
    Nth(usize),
    All,
}

/// A `tables` step's own settings.
#[derive(Debug, Clone)]
pub(crate) struct Tables {
    pub(crate) which: Which,
    /// Words the table's caption, or the heading before it, holds.
    pub(crate) caption: Option<String>,
    pub(crate) header: Header,
    pub(crate) max_tables: usize,
    pub(crate) max_rows: usize,
    /// Each table given as a CSV file too.
    pub(crate) csv: bool,
}

/// A table's rows as records, each its columns' values in order.
fn records(table: &Table) -> Vec<Json> {
    table
        .rows
        .iter()
        .map(|row| {
            let record: Map<String, Json> = table
                .columns
                .iter()
                .zip(row)
                .map(|(name, value)| (name.clone(), value.clone().map_or(Json::Null, Json::String)))
                .collect();
            Json::Object(record)
        })
        .collect()
}

/// One table's answer: which it is, what it is called, its columns and its rows.
fn table_value(found: &Found, table: &Table) -> Map<String, Json> {
    let caption = found.caption.clone().or_else(|| table.title.clone());
    let value = json!({
        "table": found.number,
        "caption": caption,
        "heading": found.heading,
        "columns": table.columns,
        "count": table.rows.len(),
        "cut": table.cut,
        "rows": records(table),
    });
    match value {
        Json::Object(m) => m,
        _ => Map::new(),
    }
}

/// A table as a run's CSV file: its columns' names, then its rows.
async fn csv_file(
    effects: &dyn Effects,
    files: &RunFiles,
    got: &fetch::Got,
    found: &Found,
    table: &Table,
) -> Result<Json, String> {
    let mut lines: Vec<Vec<String>> = Vec::with_capacity(table.rows.len() + 1);
    lines.push(table.columns.clone());
    lines.extend(
        table
            .rows
            .iter()
            .map(|row| row.iter().map(|v| v.clone().unwrap_or_default()).collect()),
    );
    let text = crate::files::csv::write(&lines, b',');
    let stem = got
        .url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .map(|s| s.rsplit_once('.').map_or(s, |(stem, _)| stem))
        .filter(|s| !s.is_empty())
        .unwrap_or("page");
    let name = format!("{stem}-table-{}.csv", found.number);
    let file = files.make(effects, &name, "text/csv", text.into_bytes()).await?;
    Ok(serde_json::from_str(&file.to_json()).unwrap_or(Json::Null))
}

/// What is said when the table asked for is not there.
fn missing(got: &fetch::Got, found: usize, n: usize, within: bool, caption: Option<&str>) -> String {
    let said = match (found, within, caption) {
        (0, _, Some(c)) => {
            format!("caption: no table has a caption, or a heading before it, that says {c:?}")
        }
        (0, true, None) => "within: no table there".to_owned(),
        (0, false, None) => {
            "the page has no table (a page that builds its tables with scripts gives what its HTML \
                             holds)"
                .to_owned()
        }
        (1, ..) => format!("table: one table is there, not {n}"),
        _ => format!("table: {found} tables are there, not {n}"),
    };
    format!("{}: {said}", got.url)
}

/// The answer of a page's tables: the one asked for, at the top, or with `table: all` a list of them.
pub(crate) async fn answer(
    effects: &dyn Effects,
    files: &RunFiles,
    step: &WebStep,
    got: &fetch::Got,
    page: &Page,
) -> Result<Json, String> {
    let asked = step.tables.as_ref().ok_or("tables: no settings")?;
    let base = Base::of(page, &got.url);
    let within = match &step.part {
        Part::Within(selector) => Some(selector),
        _ => None,
    };
    let on_page = OnPage::of(page);
    let found = on_page.find(within, asked.caption.as_deref(), &mut Budget(BUDGET))?;
    let reading = Reading {
        header: asked.header,
        links: step.links,
        max_rows: asked.max_rows,
        base: &base,
    };
    let mut room = Room::new(ROWS_BYTES);
    let mut out = Map::new();
    out.insert("url".to_owned(), json!(got.url.as_str()));
    out.insert("status".to_owned(), json!(got.status));
    out.insert(
        "title".to_owned(),
        json!(super::page::meta::meta(page, &base).title),
    );
    out.insert("found".to_owned(), json!(found.len()));
    match asked.which {
        Which::Nth(n) => {
            let Some(one) = n.checked_sub(1).and_then(|i| found.get(i)) else {
                return Err(missing(
                    got,
                    found.len(),
                    n,
                    within.is_some(),
                    asked.caption.as_deref(),
                ));
            };
            let table = on_page.read(one.id, &reading, &mut room);
            out.extend(table_value(one, &table));
            if asked.csv {
                out.insert(
                    "file".to_owned(),
                    csv_file(effects, files, got, one, &table).await?,
                );
            }
        }
        Which::All => {
            let mut cut = found.len() > asked.max_tables;
            let mut given = Vec::new();
            for one in found.iter().take(asked.max_tables) {
                let table = on_page.read(one.id, &reading, &mut room);
                cut |= table.cut;
                let mut value = table_value(one, &table);
                if asked.csv {
                    value.insert(
                        "file".to_owned(),
                        csv_file(effects, files, got, one, &table).await?,
                    );
                }
                given.push(Json::Object(value));
            }
            out.insert("count".to_owned(), json!(given.len()));
            out.insert("cut".to_owned(), json!(cut));
            out.insert("tables".to_owned(), Json::Array(given));
        }
    }
    Ok(Json::Object(out))
}
