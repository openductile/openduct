// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! OpenDocument spreadsheets (ODS): a sheet's cells read from its `content.xml` - numbers, dates, times, true or
//! false and texts, cells and rows repeated as the format writes them (a run of empty ones never made unless
//! something follows), comments left out - and a sheet written, the first row in bold when it names the columns.

use super::csv::{MAX_CELLS, MAX_COLUMNS, MAX_ROWS};
use super::extract::{Cell, Grid};
use super::xml::{Event, Reader, attribute, escape};
use super::zip::Archive;

const MEDIA_TYPE: &str = "application/vnd.oasis.opendocument.spreadsheet";

/// A sheet's name as spreadsheets allow it: no `[]:*?/\` or control characters, at most 31 characters, never blank.
pub(super) fn sheet_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if "[]:*?/\\".contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .take(31)
        .collect();
    if clean.trim().is_empty() {
        "Sheet1".to_owned()
    } else {
        clean
    }
}

/// A count a row or cell is repeated, as written; 1 when it is not.
fn repeated(attributes: &[(&str, String)], name: &str) -> usize {
    attribute(attributes, name)
        .and_then(|n| n.trim().parse::<usize>().ok())
        .filter(|n| *n >= 1)
        .unwrap_or(1)
}

/// A time as the format writes it (`PT09H30M00S`) as `09:30:00`.
fn time_of(value: &str) -> String {
    let parse = || -> Option<String> {
        let rest = value.trim().strip_prefix("PT")?;
        let (h, rest) = rest.split_once('H')?;
        let (m, rest) = rest.split_once('M')?;
        let s = rest.strip_suffix('S')?;
        let seconds: f64 = s.parse().ok()?;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // a second's count, rounded
        let seconds = seconds.round().clamp(0.0, 59.0) as u32;
        Some(format!(
            "{:02}:{:02}:{seconds:02}",
            h.parse::<u32>().ok()?,
            m.parse::<u32>().ok()?
        ))
    };
    parse().unwrap_or_else(|| value.to_owned())
}

/// What is being read: the cell's kind and value, its text, and where in it.
#[derive(Default)]
struct Reading {
    kind: String,
    value: Option<String>,
    text: String,
    repeat: usize,
    paragraphs: usize,
    in_paragraph: usize,
    /// A comment's paragraphs are not the cell's.
    in_note: usize,
    last_space: bool,
}

impl Reading {
    fn cell(&self) -> Cell {
        let value = self.value.clone();
        match self.kind.as_str() {
            "float" | "percentage" | "currency" => {
                value.map_or_else(|| Cell::Text(self.text.clone()), Cell::Number)
            }
            "date" => value.map_or_else(|| Cell::Text(self.text.clone()), Cell::Date),
            "time" => value.map_or_else(|| Cell::Text(self.text.clone()), |v| Cell::Date(time_of(&v))),
            "boolean" => Cell::Bool(value.is_some_and(|v| v.trim() == "true")),
            "string" => Cell::Text(value.unwrap_or_else(|| self.text.clone())),
            _ if self.paragraphs > 0 => Cell::Text(self.text.clone()),
            _ => Cell::Empty,
        }
    }

    /// Text inside a paragraph: a run of white space is one space, none at its start.
    fn push(&mut self, text: &str) {
        for c in text.chars() {
            if c.is_whitespace() {
                let start = self.text.is_empty() || self.text.ends_with('\n');
                if !self.last_space && !start {
                    self.text.push(' ');
                }
                self.last_space = true;
            } else {
                self.text.push(c);
                self.last_space = false;
            }
        }
    }
}

/// The rows being read: rows and cells with nothing in them are counted, and made only when something follows.
#[derive(Default)]
struct Rows {
    rows: Vec<Vec<Cell>>,
    row: Vec<Cell>,
    empty_cells: usize,
    empty_rows: usize,
    cells: usize,
}

impl Rows {
    fn cell(&mut self, cell: Cell, repeat: usize) -> Result<(), String> {
        if cell == Cell::Empty {
            self.empty_cells = self.empty_cells.saturating_add(repeat);
            return Ok(());
        }
        let wide = self
            .row
            .len()
            .saturating_add(self.empty_cells)
            .saturating_add(repeat);
        if wide > MAX_COLUMNS {
            return Err(format!("a row of more than {MAX_COLUMNS} columns"));
        }
        self.row.resize(self.row.len() + self.empty_cells, Cell::Empty);
        self.empty_cells = 0;
        self.row.extend(std::iter::repeat_n(cell, repeat));
        Ok(())
    }

    fn end_row(&mut self, repeat: usize) -> Result<(), String> {
        self.empty_cells = 0;
        if self.row.is_empty() {
            self.empty_rows = self.empty_rows.saturating_add(repeat);
            return Ok(());
        }
        let many = self
            .rows
            .len()
            .saturating_add(self.empty_rows)
            .saturating_add(repeat);
        if many > MAX_ROWS {
            return Err(format!("more than {MAX_ROWS} rows"));
        }
        self.cells = self.cells.saturating_add(self.row.len().saturating_mul(repeat));
        if self.cells > MAX_CELLS {
            return Err(format!("a sheet of more than {MAX_CELLS} cells"));
        }
        self.rows.resize(self.rows.len() + self.empty_rows, Vec::new());
        self.empty_rows = 0;
        let row = std::mem::take(&mut self.row);
        self.rows.extend(std::iter::repeat_n(row, repeat));
        Ok(())
    }
}

/// The sheet `wanted` (or the first) of an ODS file.
pub(super) fn read(bytes: &[u8], wanted: Option<&str>) -> Result<Grid, String> {
    let archive = Archive::open(bytes).map_err(|_| "not an ODS spreadsheet, or a damaged one".to_owned())?;
    if let Some(kind) = archive.read("mimetype")?
        && !String::from_utf8_lossy(&kind).trim().starts_with(MEDIA_TYPE)
    {
        return Err(format!(
            "not an ODS spreadsheet: it is {}",
            String::from_utf8_lossy(&kind).trim()
        ));
    }
    let content = archive
        .read("content.xml")?
        .ok_or("not an ODS spreadsheet: it has no content.xml")?;
    let text = String::from_utf8_lossy(&content);
    let mut reader = Reader::new(&text);
    let (mut names, mut chosen): (Vec<String>, Option<String>) = (Vec::new(), None);
    let (mut rows, mut reading, mut row_repeat) = (Rows::default(), None::<Reading>, 1);
    let mut here = false;
    while let Some(event) = reader.next_event() {
        match event {
            Event::Open {
                name: "table",
                attributes,
                empty,
            } => {
                let name = attribute(&attributes, "name").unwrap_or_default().to_owned();
                here = chosen.is_none() && wanted.is_none_or(|w| w == name);
                if here {
                    chosen = Some(name.clone());
                }
                names.push(name);
                if empty {
                    here = false;
                }
            }
            Event::Close("table") => here = false,
            _ if !here => {}
            Event::Open {
                name: "table-row",
                attributes,
                empty,
            } => {
                row_repeat = repeated(&attributes, "number-rows-repeated");
                if empty {
                    rows.end_row(row_repeat)?;
                }
            }
            Event::Close("table-row") => rows.end_row(row_repeat)?,
            Event::Open {
                name: "table-cell" | "covered-table-cell",
                attributes,
                empty,
            } => {
                let cell = Reading {
                    kind: attribute(&attributes, "value-type")
                        .unwrap_or_default()
                        .to_owned(),
                    value: [
                        "value",
                        "date-value",
                        "time-value",
                        "boolean-value",
                        "string-value",
                    ]
                    .iter()
                    .find_map(|k| attribute(&attributes, k).map(str::to_owned)),
                    repeat: repeated(&attributes, "number-columns-repeated"),
                    ..Reading::default()
                };
                if empty {
                    rows.cell(cell.cell(), cell.repeat)?;
                } else {
                    reading = Some(cell);
                }
            }
            Event::Close("table-cell" | "covered-table-cell") => {
                if let Some(cell) = reading.take() {
                    rows.cell(cell.cell(), cell.repeat)?;
                }
            }
            event => {
                if let Some(cell) = reading.as_mut() {
                    read_text(cell, event);
                }
            }
        }
    }
    let Some(sheet) = chosen else {
        return Err(match wanted {
            Some(w) => format!("there is no sheet {w:?}: it has {}", names.join(", ")),
            None => "the spreadsheet has no sheets".to_owned(),
        });
    };
    Ok(Grid {
        sheet: Some(sheet),
        sheets: names,
        rows: rows.rows,
    })
}

/// A cell's text: its paragraphs on lines of their own, spaces, tabs and line breaks as written; a comment's left out.
fn read_text(cell: &mut Reading, event: Event<'_>) {
    match event {
        Event::Open {
            name: "annotation",
            empty: false,
            ..
        } => cell.in_note += 1,
        Event::Close("annotation") => cell.in_note = cell.in_note.saturating_sub(1),
        _ if cell.in_note > 0 => {}
        Event::Open {
            name: "p" | "h",
            empty,
            ..
        } => {
            if cell.paragraphs > 0 {
                cell.text.push('\n');
            }
            cell.paragraphs += 1;
            cell.last_space = false;
            if !empty {
                cell.in_paragraph += 1;
            }
        }
        Event::Close("p" | "h") => cell.in_paragraph = cell.in_paragraph.saturating_sub(1),
        _ if cell.in_paragraph == 0 => {}
        Event::Open {
            name: "s",
            attributes,
            ..
        } => {
            let count = repeated(&attributes, "c").min(1_000);
            cell.text.extend(std::iter::repeat_n(' ', count));
            cell.last_space = false;
        }
        Event::Open { name: "tab", .. } => {
            cell.text.push('\t');
            cell.last_space = false;
        }
        Event::Open {
            name: "line-break", ..
        } => {
            cell.text.push('\n');
            cell.last_space = false;
        }
        Event::Text(t) => cell.push(&t),
        _ => {}
    }
}

/// A cell's text as paragraphs, its spaces kept: a run of them, or one at a line's start or end, written as `text:s`.
fn paragraphs(text: &str) -> String {
    let mut out = String::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        out.push_str("<text:p>");
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while let Some(&c) = chars.get(i) {
            if c == ' ' {
                let run = chars.iter().skip(i).take_while(|c| **c == ' ').count();
                let inside = i > 0 && i + run < chars.len();
                if inside {
                    out.push(' ');
                }
                let left = if inside { run - 1 } else { run };
                if left > 0 {
                    out.push_str(&format!("<text:s text:c=\"{left}\"/>"));
                }
                i += run;
                continue;
            }
            if c == '\t' {
                out.push_str("<text:tab/>");
            } else {
                out.push_str(&escape(&c.to_string()));
            }
            i += 1;
        }
        out.push_str("</text:p>");
    }
    out
}

fn cell_xml(cell: &Cell, bold: &str) -> String {
    let number = match cell {
        Cell::Number(n) => n
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|_| n.trim()),
        _ => None,
    };
    match (cell, number) {
        (Cell::Empty, _) => format!("<table:table-cell{bold}/>"),
        (Cell::Bool(b), _) => format!(
            "<table:table-cell{bold} office:value-type=\"boolean\" office:boolean-value=\"{b}\"><text:p>{}</text:p>\
             </table:table-cell>",
            if *b { "TRUE" } else { "FALSE" }
        ),
        (_, Some(n)) => format!(
            "<table:table-cell{bold} office:value-type=\"float\" office:value=\"{}\"><text:p>{}</text:p>\
             </table:table-cell>",
            escape(n),
            escape(n)
        ),
        (Cell::Text(t) | Cell::Date(t) | Cell::Number(t), None) => format!(
            "<table:table-cell{bold} office:value-type=\"string\">{}</table:table-cell>",
            paragraphs(t)
        ),
    }
}

/// A spreadsheet of one sheet: `rows`, the first in bold when `header`.
pub(super) fn write(sheet: &str, rows: &[Vec<Cell>], header: bool) -> Result<Vec<u8>, String> {
    let ns = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
              xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
              xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
              xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" \
              xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" office:version=\"1.2\"";
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    let widest = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let mut body = String::new();
    for (r, row) in rows.iter().enumerate() {
        let bold = if header && r == 0 {
            " table:style-name=\"ce1\""
        } else {
            ""
        };
        body.push_str("<table:table-row>");
        if row.is_empty() {
            body.push_str("<table:table-cell/>");
        }
        for cell in row {
            body.push_str(&cell_xml(cell, bold));
        }
        body.push_str("</table:table-row>");
    }
    if rows.is_empty() {
        body.push_str("<table:table-row><table:table-cell/></table:table-row>");
    }
    let content = format!(
        "{head}<office:document-content {ns}><office:automatic-styles><style:style style:name=\"ce1\" \
         style:family=\"table-cell\"><style:text-properties fo:font-weight=\"bold\"/></style:style>\
         </office:automatic-styles><office:body><office:spreadsheet><table:table table:name=\"{}\">\
         <table:table-column table:number-columns-repeated=\"{widest}\"/>{body}</table:table></office:spreadsheet>\
         </office:body></office:document-content>",
        escape(&sheet_name(sheet))
    );
    let styles = format!("{head}<office:document-styles {ns}/>");
    let manifest = format!(
        "{head}<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" \
         manifest:version=\"1.2\"><manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.2\" \
         manifest:media-type=\"{MEDIA_TYPE}\"/><manifest:file-entry manifest:full-path=\"content.xml\" \
         manifest:media-type=\"text/xml\"/><manifest:file-entry manifest:full-path=\"styles.xml\" \
         manifest:media-type=\"text/xml\"/></manifest:manifest>"
    );
    super::zip::write_storing(
        &[
            ("mimetype", MEDIA_TYPE.as_bytes().to_vec()),
            ("META-INF/manifest.xml", manifest.into_bytes()),
            ("content.xml", content.into_bytes()),
            ("styles.xml", styles.into_bytes()),
        ],
        1,
    )
}

#[cfg(test)]
#[path = "ods_tests.rs"]
mod tests;
