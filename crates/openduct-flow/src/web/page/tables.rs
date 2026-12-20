// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A page's tables read as rows, in OpenDuct's own code. Each `<table>` is read on its own: a table inside another's
//! cell is a table of its own, never rows of the one it is in, and its text is not that cell's. A table's rows are
//! laid out as a browser lays them out - a cell that spans columns or rows (`colspan`, `rowspan`) is under each
//! column it covers, a cell a row leaves out is empty, the rows of its `<thead>` come first and those of its
//! `<tfoot>` last - and its columns are named by its header: the rows of its `<thead>`, else the rows at its top made
//! only of `<th>` cells, else (for a table with no `<th>` at all) its first row. Several header rows name a column
//! together (`Population 2020`). A row that is one cell across the whole table is a title at the top and a section's
//! name further down: never part of the names, and given once, in the first column. A column with no name is named
//! by its place (`Column 3`), a name twice told apart (`Price 2`). A cell's value is the text a person sees in it,
//! its white space one space; with links, the first link in it too, at its full address. Bounded: a table's columns,
//! and the cells laid out and the bytes given for one step, each has a most.

use std::collections::HashSet;
use std::ops::Range;

use super::dom::Page;
use super::meta::Base;
use super::select::{Budget, Selector};

/// The most columns a table gives: cells past it are left out.
const MAX_COLUMNS: usize = 1_000;
/// The most places one step lays tables' cells out on, those a span repeats counted.
const MAX_CELLS: usize = 1_000_000;
/// The widest and the tallest a cell spans, as HTML has them.
const MOST_COLSPAN: usize = 1_000;
const MOST_ROWSPAN: usize = 65_534;
/// The most elements a `within` selector picks to look in.
const MAX_WITHIN: usize = 1_000;
/// The most rows at a table's top read as its title and header.
const MAX_HEADER_ROWS: usize = 20;

/// Which rows name a table's columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Header {
    /// Its `<thead>`, else its rows of `<th>` at the top, else (with no `<th>` at all) its first row.
    Auto,
    /// Its first row, whatever its cells.
    FirstRow,
    /// None: the columns are named by their place.
    None,
}

/// A table on a page, before its rows are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub(crate) id: usize,
    /// Its place among the tables the page shows, from 1.
    pub(crate) number: usize,
    /// Its `<caption>`.
    pub(crate) caption: Option<String>,
    /// The nearest heading before it.
    pub(crate) heading: Option<String>,
}

/// How a table is read.
#[derive(Debug)]
pub(crate) struct Reading<'a> {
    pub(crate) header: Header,
    pub(crate) links: bool,
    pub(crate) max_rows: usize,
    pub(crate) base: &'a Base,
}

/// What one step may still lay out and give: places of cells, and bytes of rows.
#[derive(Debug)]
pub(crate) struct Room {
    pub(crate) cells: usize,
    pub(crate) bytes: usize,
}

impl Room {
    pub(crate) fn new(bytes: usize) -> Self {
        Self {
            cells: MAX_CELLS,
            bytes,
        }
    }
}

/// A table read as rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Table {
    pub(crate) columns: Vec<String>,
    /// Each row's values, in the columns' order; `None` only in a column of links, for a cell with no link.
    pub(crate) rows: Vec<Vec<Option<String>>>,
    /// The row across the whole table at its top, read as its title.
    pub(crate) title: Option<String>,
    /// Rows, columns or cells were left out at a limit.
    pub(crate) cut: bool,
}

/// A row as the page writes it.
struct Row {
    cells: Vec<usize>,
    /// The `<thead>`, `<tbody>` or `<tfoot>` it is in, if any: a cell spans down no further than its group.
    group: Option<usize>,
    head: bool,
    /// Its cells are all `<th>`.
    th: bool,
}

/// Rows laid out: each place holds the cell over it (an index into `cells`), or nothing.
struct Grid {
    cells: Vec<usize>,
    rows: Vec<Vec<Option<usize>>>,
    /// Of each row laid out: whether it is in the `<thead>`, and all `<th>`.
    kinds: Vec<(bool, bool)>,
    /// One more than the last column a cell starts in: past it, places hold only what spans into them.
    width: usize,
    cut: bool,
}

/// A page's tables, to be found and read.
#[derive(Debug)]
pub(crate) struct OnPage<'a> {
    page: &'a Page,
    /// What is never shown: left out of the tables found and of their cells.
    never: Vec<bool>,
}

/// A cell's `colspan` or `rowspan`, read as HTML reads a number: its digits, after any spaces.
fn span(page: &Page, id: usize, name: &str) -> Option<usize> {
    let value = page.attr(id, name)?.trim_start();
    let end = value.find(|c: char| !c.is_ascii_digit()).unwrap_or(value.len());
    let digits = value.get(..end).filter(|d| !d.is_empty())?;
    Some(digits.parse().unwrap_or(usize::MAX))
}

/// The cell spanning down into place `col`, if one does: it has one row less to go.
fn carried_into(carried: &mut [Option<(usize, usize)>], col: usize) -> Option<usize> {
    let slot = carried.get_mut(col)?;
    let (left, index) = (*slot)?;
    *slot = (left > 1).then_some((left - 1, index));
    Some(index)
}

fn put(row: &mut Vec<Option<usize>>, col: usize, index: usize) {
    if row.len() <= col {
        row.resize(col + 1, None);
    }
    if let Some(place) = row.get_mut(col) {
        *place = Some(index);
    }
}

/// A name not taken yet: `name`, else `name 2`, `name 3` ...
fn unique(name: String, taken: &mut HashSet<String>) -> String {
    let mut out = name.clone();
    let mut n = 2;
    while taken.contains(&out) {
        out = format!("{name} {n}");
        n += 1;
    }
    taken.insert(out.clone());
    out
}

impl<'a> OnPage<'a> {
    pub(crate) fn of(page: &'a Page) -> Self {
        Self {
            page,
            never: super::read::never(page),
        }
    }

    fn hidden(&self, id: usize) -> bool {
        self.never.get(id).copied().unwrap_or(true)
    }

    /// The text a person sees in `id`, its white space one space; what is never shown, and tables inside it, left
    /// out.
    fn text(&self, id: usize) -> String {
        self.page
            .text_of(id, &|i| self.hidden(i) || self.page.is(i, "table"))
    }

    /// The tables the page shows - those inside what `within` picks, with `caption` in their caption or the
    /// heading before them (in any case) - in the page's order.
    pub(crate) fn find(
        &self,
        within: Option<&Selector>,
        caption: Option<&str>,
        budget: &mut Budget,
    ) -> Result<Vec<Found>, String> {
        let page = self.page;
        let places = match within {
            None => None,
            Some(selector) => {
                let mut places: Vec<Range<usize>> = Vec::new();
                for id in selector.select(page, 0, MAX_WITHIN, budget)? {
                    // One picked inside another is looked in with it.
                    if !places.last().is_some_and(|p| p.contains(&id)) {
                        places.push(page.within(id));
                    }
                }
                Some(places)
            }
        };
        let wanted = caption.map(|c| c.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase());
        let headings: Vec<usize> = (0..page.nodes.len())
            .filter(|i| {
                matches!(page.name(*i), Some("h1" | "h2" | "h3" | "h4" | "h5" | "h6")) && !self.hidden(*i)
            })
            .collect();
        let text = |id: usize| Some(self.text(id)).filter(|t| !t.is_empty());
        let mut out = Vec::new();
        for (n, table) in page.all("table").filter(|t| !self.hidden(*t)).enumerate() {
            if let Some(places) = &places {
                let at = places.partition_point(|p| p.end <= table);
                if !places.get(at).is_some_and(|p| p.contains(&table)) {
                    continue;
                }
            }
            let caption = page
                .elements(table)
                .find(|c| page.is(*c, "caption") && !self.hidden(*c))
                .and_then(text);
            let heading = headings
                .partition_point(|h| *h < table)
                .checked_sub(1)
                .and_then(|i| headings.get(i).copied())
                .and_then(text);
            if let Some(wanted) = &wanted {
                let says = |t: &Option<String>| t.as_ref().is_some_and(|t| t.to_lowercase().contains(wanted));
                if !says(&caption) && !says(&heading) {
                    continue;
                }
            }
            out.push(Found {
                id: table,
                number: n + 1,
                caption,
                heading,
            });
        }
        Ok(out)
    }

    /// A table's rows as the page writes them: its own (not a table's inside it), its head first and its foot last.
    fn rows(&self, table: usize) -> Vec<Row> {
        let page = self.page;
        let mut placed: Vec<(u8, Row)> = Vec::new();
        let mut range = page.within(table);
        range.next();
        while let Some(i) = range.next() {
            let Some(name) = page.name(i) else { continue };
            if self.hidden(i) || name == "table" {
                range = page.within(i).end..range.end;
                continue;
            }
            if name != "tr" {
                continue;
            }
            let end = page.within(i).end;
            let mut cells = Vec::new();
            let mut inside = i + 1..end;
            while let Some(c) = inside.next() {
                let Some(name) = page.name(c) else { continue };
                let cell = matches!(name, "td" | "th");
                if cell && !self.hidden(c) {
                    cells.push(c);
                }
                // What a cell holds is its text, not more cells; a table inside one is a table of its own.
                if cell || name == "table" || self.hidden(c) {
                    inside = page.within(c).end..end;
                }
            }
            range = end..range.end;
            if cells.is_empty() {
                continue;
            }
            let group = page
                .ancestors(i)
                .take_while(|a| *a != table)
                .find(|a| matches!(page.name(*a), Some("thead" | "tbody" | "tfoot")));
            let head = group.is_some_and(|g| page.is(g, "thead"));
            let foot = group.is_some_and(|g| page.is(g, "tfoot"));
            let th = cells.iter().all(|c| page.is(*c, "th"));
            placed.push((
                u8::from(!head) + u8::from(foot),
                Row {
                    cells,
                    group,
                    head,
                    th,
                },
            ));
        }
        // As a browser shows them, wherever the page writes its head and its foot.
        placed.sort_by_key(|(place, _)| *place);
        placed.into_iter().map(|(_, row)| row).collect()
    }

    /// The first `most_rows` rows laid out on a grid, each cell at the places it spans.
    fn lay_out(&self, rows: &[Row], most_rows: usize, room: &mut Room) -> Grid {
        let page = self.page;
        let mut grid = Grid {
            cells: Vec::new(),
            rows: Vec::new(),
            kinds: Vec::new(),
            width: 0,
            cut: false,
        };
        // Each column's cell spanning down: the rows it has still to cover, and which it is.
        let mut carried: Vec<Option<(usize, usize)>> = Vec::new();
        let mut group = None;
        for (n, row) in rows.iter().enumerate() {
            if n >= most_rows {
                grid.cut = true;
                break;
            }
            if n == 0 || row.group != group {
                carried.clear();
                group = row.group;
            }
            let mut out: Vec<Option<usize>> = Vec::new();
            let mut col = 0;
            for cell in &row.cells {
                while let Some(index) = carried_into(&mut carried, col) {
                    put(&mut out, col, index);
                    col += 1;
                }
                if col >= MAX_COLUMNS {
                    grid.cut = true;
                    break;
                }
                let index = grid.cells.len();
                grid.cells.push(*cell);
                grid.width = grid.width.max(col + 1);
                let across = span(page, *cell, "colspan").unwrap_or(1).clamp(1, MOST_COLSPAN);
                // A rowspan of 0 spans to its group's end.
                let down = match span(page, *cell, "rowspan") {
                    Some(0) => MOST_ROWSPAN,
                    Some(n) => n.min(MOST_ROWSPAN),
                    None => 1,
                };
                for _ in 0..across {
                    if col >= MAX_COLUMNS {
                        break;
                    }
                    put(&mut out, col, index);
                    if carried.len() <= col {
                        carried.resize(col + 1, None);
                    }
                    if let Some(slot) = carried.get_mut(col) {
                        *slot = (down > 1).then_some((down - 1, index));
                    }
                    col += 1;
                }
            }
            // Cells from rows above spanning down past this row's own.
            for c in col..carried.len() {
                if let Some(index) = carried_into(&mut carried, c) {
                    put(&mut out, c, index);
                }
            }
            let places = out.len().max(1);
            if room.cells < places {
                grid.cut = true;
                break;
            }
            room.cells -= places;
            grid.rows.push(out);
            grid.kinds.push((row.head, row.th));
        }
        for row in &mut grid.rows {
            row.resize(grid.width, None);
        }
        grid
    }

    /// The first link in a cell, at its full address.
    fn link(&self, cell: usize, base: &Base) -> Option<String> {
        let page = self.page;
        let mut range = page.within(cell);
        range.next();
        while let Some(i) = range.next() {
            if self.hidden(i) || page.is(i, "table") {
                range = page.within(i).end..range.end;
                continue;
            }
            if page.is(i, "a")
                && let Some(url) = page.attr(i, "href").and_then(|h| base.link(h))
            {
                return Some(url);
            }
        }
        None
    }

    /// The table `table` read as rows, within the step's `room`.
    pub(crate) fn read(&self, table: usize, reading: &Reading<'_>, room: &mut Room) -> Table {
        let rows = self.rows(table);
        // Rows that may name the columns or title the table (a header is seldom more than a few), then those asked
        // for, and one more to tell if any is left.
        let top = rows
            .iter()
            .take(MAX_HEADER_ROWS)
            .take_while(|r| r.head || r.th || r.cells.len() == 1)
            .count();
        let grid = self.lay_out(
            &rows,
            top.saturating_add(reading.max_rows).saturating_add(1),
            room,
        );
        let texts: Vec<String> = grid.cells.iter().map(|c| self.text(*c)).collect();
        let links: Vec<Option<String>> = if reading.links {
            grid.cells.iter().map(|c| self.link(*c, reading.base)).collect()
        } else {
            Vec::new()
        };
        let width = grid.width;
        // One cell across the whole table: a title, or a section's name.
        let across = |row: &[Option<usize>]| {
            width > 1
                && row
                    .first()
                    .copied()
                    .flatten()
                    .is_some_and(|c| row.iter().all(|p| *p == Some(c)))
        };
        let text_at = |at: Option<usize>| at.and_then(|i| texts.get(i)).cloned().unwrap_or_default();
        let (skip, header) = match reading.header {
            Header::None => (0, 0),
            Header::FirstRow => (0, grid.rows.len().min(1)),
            Header::Auto => {
                let mut skip = 0;
                while skip + 1 < grid.rows.len() && grid.rows.get(skip).is_some_and(|r| across(r)) {
                    skip += 1;
                }
                let kinds = grid.kinds.get(skip..).unwrap_or_default();
                let head = kinds.iter().take_while(|(head, _)| *head).count();
                // Below the first, a row of one <th> across the table names a section of the rows, not the columns.
                let th = grid
                    .rows
                    .get(skip..)
                    .unwrap_or_default()
                    .iter()
                    .zip(kinds)
                    .enumerate()
                    .take_while(|(i, (row, (_, th)))| *th && (*i == 0 || !across(row)))
                    .count();
                let any_th = rows
                    .iter()
                    .any(|r| r.cells.iter().any(|c| self.page.is(*c, "th")));
                let header = if head > 0 {
                    head
                } else if th > 0 {
                    th
                } else {
                    usize::from(!any_th)
                };
                // A table that is all header has its first row as its header, the rest as its rows.
                let header = if header == kinds.len() && header > 1 {
                    1
                } else {
                    header
                };
                (skip, header.min(kinds.len()))
            }
        };
        let title = grid
            .rows
            .first()
            .filter(|_| skip > 0)
            .and_then(|r| r.first().copied())
            .map(text_at)
            .filter(|t| !t.is_empty());
        let heads = grid.rows.get(skip..skip + header).unwrap_or_default();
        let body = grid.rows.get(skip + header..).unwrap_or_default();
        let mut taken = HashSet::new();
        let names: Vec<String> = (0..width)
            .map(|col| {
                let mut parts: Vec<String> = Vec::new();
                for row in heads {
                    if heads.len() > 1 && across(row) {
                        continue;
                    }
                    let text = text_at(row.get(col).copied().flatten());
                    if !text.is_empty() && parts.last() != Some(&text) {
                        parts.push(text);
                    }
                }
                let name = parts.join(" ");
                let name = if name.is_empty() {
                    format!("Column {}", col + 1)
                } else {
                    name
                };
                unique(name, &mut taken)
            })
            .collect();
        let linked: Vec<bool> = (0..width)
            .map(|col| {
                body.iter().any(|row| {
                    row.get(col)
                        .copied()
                        .flatten()
                        .is_some_and(|i| links.get(i).is_some_and(Option::is_some))
                })
            })
            .collect();
        let mut columns = Vec::with_capacity(width * 2);
        for (col, name) in names.iter().enumerate() {
            columns.push(name.clone());
            if linked.get(col).copied().unwrap_or(false) {
                columns.push(unique(format!("{name} link"), &mut taken));
            }
        }
        // What a row's names cost in the step's answer, beside its values.
        let names_cost: usize = columns.iter().map(|c| c.len() + 6).sum();
        let mut given: Vec<Vec<Option<String>>> = Vec::new();
        let mut cut = grid.cut;
        for row in body {
            let section = across(row);
            let mut values = Vec::with_capacity(columns.len());
            let mut any = false;
            for col in 0..width {
                let at = if section && col > 0 {
                    None
                } else {
                    row.get(col).copied().flatten()
                };
                let text = text_at(at);
                any |= !text.is_empty();
                values.push(Some(text));
                if linked.get(col).copied().unwrap_or(false) {
                    let link = at.and_then(|i| links.get(i).cloned().flatten());
                    any |= link.is_some();
                    values.push(link);
                }
            }
            if !any {
                continue;
            }
            if given.len() >= reading.max_rows {
                cut = true;
                break;
            }
            let cost = names_cost + values.iter().flatten().map(String::len).sum::<usize>();
            if room.bytes < cost {
                cut = true;
                break;
            }
            room.bytes -= cost;
            given.push(values);
        }
        Table {
            columns,
            rows: given,
            title,
            cut,
        }
    }
}

#[cfg(test)]
#[path = "tables_tests.rs"]
mod tests;
