// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! PDF documents written: text laid out on A4 pages - headings (`#`, `##`, `###`), paragraphs with their lines kept as
//! written, `**bold**`, lists (`-`, `1.`), rules (`---`) and tables (`| a | b |`, a `|---|` line under a header row,
//! `---:` for a column of figures set right) - or a table from rows, its header row again at the top of each page it
//! runs on. A document of more than one page is numbered at each page's foot.
//!
//! The text is in the PDF's own Helvetica, which every reader has: nothing is embedded, so a file is small and reads
//! the same everywhere. Its letters are those of Windows Western - Latin-1, and `€ – — ‘ ’ “ ” • … ™` - and any other
//! shows as `?`. Bounded: the text, the pages, a table's cells.

use std::fmt::Write as _;
use std::io::Write as _;

/// An A4 page, in points, and its margins.
const PAGE_W: f32 = 595.28;
const PAGE_H: f32 = 841.89;
const MARGIN: f32 = 56.0;
/// Where a page's number stands, from the foot.
const FOOT_Y: f32 = 30.0;
/// The most text a document is written from, the most pages, the most cells in a table.
const MAX_TEXT: usize = 2 * 1024 * 1024;
const MAX_PAGES: usize = 1_000;
const MAX_CELLS: usize = 200_000;
/// Body text's size, a table's, and the room a line takes as a share of its size.
const BODY: f32 = 10.5;
const CELL: f32 = 9.5;
const LEADING: f32 = 1.42;
/// The room inside a table's cell.
const PAD: f32 = 5.0;
/// Text, and the grey of what is said about it (a page's number).
const INK: &str = "0.063 0.094 0.157";
const MUTED: &str = "0.4 0.44 0.52";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Font {
    Regular,
    Bold,
}

impl Font {
    fn name(self) -> &'static str {
        match self {
            Self::Regular => "F1",
            Self::Bold => "F2",
        }
    }
}

/// Helvetica's widths of the printable ASCII letters, space to `~`, in thousandths of the size.
const REGULAR: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, // space to /
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // 0 to 9
    278, 278, 584, 584, 584, 556, 1015, // : to @
    667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722,
    667, 944, 667, 667, 611, // A to Z
    278, 278, 278, 469, 556, 333, // [ to `
    556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556,
    500, 722, 500, 500, 500, // a to z
    334, 260, 334, 584, // { to ~
];
/// Helvetica Bold's, the same way.
const BOLD: [u16; 95] = [
    278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, // space to /
    556, 556, 556, 556, 556, 556, 556, 556, 556, 556, // 0 to 9
    333, 333, 584, 584, 584, 611, 975, // : to @
    722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722,
    667, 944, 667, 667, 611, // A to Z
    333, 278, 333, 584, 556, 333, // [ to `
    556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611,
    556, 778, 556, 556, 500, // a to z
    389, 280, 389, 584, // { to ~
];

/// A letter's code in Windows Western: `?` for one it has not.
fn code(c: char) -> u8 {
    match c {
        '\t' => b' ',
        ' '..='~' | '\u{A0}'..='\u{FF}' => u8::try_from(u32::from(c)).unwrap_or(b'?'),
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8A,
        '‹' => 0x8B,
        'Œ' => 0x8C,
        'Ž' => 0x8E,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9A,
        '›' => 0x9B,
        'œ' => 0x9C,
        'ž' => 0x9E,
        'Ÿ' => 0x9F,
        _ => b'?',
    }
}

/// A code's width in thousandths of the size: the font's own for ASCII, near enough for the rest.
fn width(code: u8, font: Font) -> u16 {
    let table = match font {
        Font::Regular => &REGULAR,
        Font::Bold => &BOLD,
    };
    match code {
        32..=126 => table.get(usize::from(code - 32)).copied().unwrap_or(556),
        0x85 | 0x89 | 0x97 | 0x99 => 1000,
        0x95 => 350,
        0x82 | 0x91 | 0x92 if font == Font::Bold => 278,
        0x82 | 0x91 | 0x92 => 222,
        0x84 | 0x93 | 0x94 if font == Font::Bold => 500,
        0x84 | 0x93 | 0x94 => 333,
        0xA0 => 278,
        0xC0..=0xDE => 722,
        _ => 556,
    }
}

fn measure(text: &str, font: Font, size: f32) -> f32 {
    text.chars().map(|c| f32::from(width(code(c), font))).sum::<f32>() * size / 1000.0
}

/// Text as a PDF string's inside: its codes, `(`, `)` and `\` escaped, every code past ASCII written in octal.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match code(c) {
            b'(' => out.push_str("\\("),
            b')' => out.push_str("\\)"),
            b'\\' => out.push_str("\\\\"),
            b @ 32..=126 => out.push(char::from(b)),
            b => {
                let _ = write!(out, "\\{b:03o}");
            }
        }
    }
    out
}

/// Text in one font.
#[derive(Debug, Clone)]
struct Run {
    text: String,
    font: Font,
}

/// A line's text in runs: `**` turns bold on and off.
fn runs(line: &str, base: Font) -> Vec<Run> {
    let other = if base == Font::Bold {
        Font::Regular
    } else {
        Font::Bold
    };
    line.split("**")
        .enumerate()
        .filter(|(_, part)| !part.is_empty())
        .map(|(i, part)| Run {
            text: part.to_owned(),
            font: if i % 2 == 0 { base } else { other },
        })
        .collect()
}

/// A line laid out: its text in runs of one font each, the spaces between words in them, drawn one after another
/// as one line of text (as a reader then reads it); and how wide it is in all.
#[derive(Debug, Default)]
struct Line {
    pieces: Vec<(Font, String)>,
    width: f32,
}

impl Line {
    fn add(&mut self, font: Font, text: &str, wide: f32) {
        match self.pieces.last_mut() {
            Some((f, t)) if *f == font => t.push_str(text),
            _ => self.pieces.push((font, text.to_owned())),
        }
        self.width += wide;
    }
}

/// Runs broken into lines no wider than `room`: at spaces, and a word wider than the room at its letters.
fn wrap(runs: &[Run], size: f32, room: f32) -> Vec<Line> {
    // Each word with its font, and whether a space comes before it.
    let mut words: Vec<(String, Font, bool)> = Vec::new();
    let mut spaced = false;
    for run in runs {
        for (j, word) in run.text.split(' ').enumerate() {
            if j > 0 {
                spaced = true;
            }
            if !word.is_empty() {
                words.push((word.to_owned(), run.font, spaced));
                spaced = false;
            }
        }
    }
    let mut lines = Vec::new();
    let mut line = Line::default();
    for (word, font, spaced) in words {
        let space = measure(" ", font, size);
        let mut spaced = spaced && !line.pieces.is_empty();
        let wide = measure(&word, font, size);
        if !line.pieces.is_empty() && line.width + if spaced { space } else { 0.0 } + wide > room {
            lines.push(std::mem::take(&mut line));
            spaced = false;
        }
        if spaced {
            line.add(font, " ", space);
        }
        if wide <= room {
            line.add(font, &word, wide);
            continue;
        }
        // Too wide for any line: it is broken where the room ends.
        for c in word.chars() {
            let w = f32::from(width(code(c), font)) * size / 1000.0;
            if !line.pieces.is_empty() && line.width + w > room {
                lines.push(std::mem::take(&mut line));
            }
            line.add(font, c.encode_utf8(&mut [0; 4]), w);
        }
    }
    if !line.pieces.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// What a document is made of, read from its text.
#[derive(Debug)]
enum Block {
    Heading(usize, String),
    /// A paragraph's lines, each kept as written.
    Paragraph(Vec<String>),
    Item {
        depth: usize,
        mark: String,
        text: String,
    },
    Rule,
    Table(Table),
}

#[derive(Debug, Default)]
struct Table {
    rows: Vec<Vec<String>>,
    header: bool,
    /// The columns set right.
    right: Vec<bool>,
}

fn heading(line: &str) -> Option<Block> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = line.get(level..)?;
    (1..=6).contains(&level).then_some(())?;
    let text = rest.strip_prefix(' ')?;
    Some(Block::Heading(level.min(3), text.trim().to_owned()))
}

fn is_rule(line: &str) -> bool {
    let bare: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    bare.len() >= 3 && ['-', '*', '_'].iter().any(|m| bare.chars().all(|c| c == *m))
}

/// A list's item: its mark (a bullet, or its number) and its text.
fn item(line: &str) -> Option<(String, String)> {
    for bullet in ["- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(bullet) {
            return Some(("•".to_owned(), rest.trim().to_owned()));
        }
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if (1..=9).contains(&digits) {
        let rest = line.get(digits..)?;
        let text = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") "))?;
        return Some((format!("{}.", line.get(..digits)?), text.trim().to_owned()));
    }
    None
}

/// A table's cells, from its `|` lines; a line of dashes under the first makes it the header.
fn table_of(lines: &[&str]) -> Table {
    let cells = |line: &str| -> Vec<String> {
        let line = line.trim();
        let line = line.strip_prefix('|').unwrap_or(line);
        let line = line.strip_suffix('|').unwrap_or(line);
        line.split('|').map(|c| c.trim().to_owned()).collect()
    };
    let rule = |row: &[String]| {
        !row.is_empty()
            && row.iter().all(|c| {
                let bare = c.trim_matches(':');
                !bare.is_empty() && bare.chars().all(|ch| ch == '-')
            })
    };
    let mut table = Table::default();
    for (i, line) in lines.iter().enumerate() {
        let row = cells(line);
        if rule(&row) {
            if i == 1 {
                table.header = true;
            }
            table.right = row
                .iter()
                .map(|c| c.ends_with(':') && !c.starts_with(':'))
                .collect();
            continue;
        }
        table.rows.push(row);
    }
    table
}

fn blocks(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut paragraph: Vec<String> = Vec::new();
    let flush = |paragraph: &mut Vec<String>, out: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            out.push(Block::Paragraph(std::mem::take(paragraph)));
        }
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while let Some(raw) = lines.get(i) {
        let line = raw.trim_end();
        let bare = line.trim_start();
        let indent = line.len() - bare.len();
        if bare.is_empty() {
            flush(&mut paragraph, &mut out);
        } else if bare.starts_with('|') {
            flush(&mut paragraph, &mut out);
            let first = i;
            while lines.get(i).is_some_and(|l| l.trim_start().starts_with('|')) {
                i += 1;
            }
            out.push(Block::Table(table_of(lines.get(first..i).unwrap_or_default())));
            continue;
        } else if let Some(h) = heading(bare) {
            flush(&mut paragraph, &mut out);
            out.push(h);
        } else if is_rule(bare) {
            flush(&mut paragraph, &mut out);
            out.push(Block::Rule);
        } else if let Some((mark, text)) = item(bare) {
            flush(&mut paragraph, &mut out);
            out.push(Block::Item {
                depth: (indent / 2).min(4),
                mark,
                text,
            });
        } else {
            paragraph.push(bare.to_owned());
        }
        i += 1;
    }
    flush(&mut paragraph, &mut out);
    out
}

/// What is drawn on a page.
#[derive(Debug)]
enum Draw {
    /// A line of text from `x`: its runs, each in its font, one after another.
    Text {
        x: f32,
        y: f32,
        size: f32,
        runs: Vec<(Font, String)>,
        muted: bool,
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        width: f32,
        grey: f32,
    },
    Fill {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        grey: f32,
    },
}

/// The pages being laid out, and how far down the last has been filled.
#[derive(Debug)]
struct Pages {
    pages: Vec<Vec<Draw>>,
    y: f32,
}

const TOP: f32 = PAGE_H - MARGIN;
const ROOM: f32 = PAGE_W - 2.0 * MARGIN;

impl Pages {
    fn new() -> Self {
        Self {
            pages: vec![Vec::new()],
            y: TOP,
        }
    }

    fn at_top(&self) -> bool {
        self.y >= TOP - 0.01
    }

    fn turn(&mut self) -> Result<(), String> {
        if self.pages.len() >= MAX_PAGES {
            return Err(format!("a PDF of at most {MAX_PAGES} pages"));
        }
        self.pages.push(Vec::new());
        self.y = TOP;
        Ok(())
    }

    /// Room for `need` more down this page, or a new page.
    fn room(&mut self, need: f32) -> Result<(), String> {
        if self.y - need < MARGIN && !self.at_top() {
            self.turn()?;
        }
        Ok(())
    }

    fn draw(&mut self, d: Draw) {
        if let Some(page) = self.pages.last_mut() {
            page.push(d);
        }
    }

    /// Lines of text at `x`, each on a new line down the page.
    fn lines(&mut self, lines: &[Line], x: f32, size: f32) -> Result<(), String> {
        let lead = size * LEADING;
        for line in lines {
            self.room(lead)?;
            let baseline = self.y - size;
            self.draw(Draw::Text {
                x,
                y: baseline,
                size,
                runs: line.pieces.clone(),
                muted: false,
            });
            self.y -= lead;
        }
        Ok(())
    }

    fn gap(&mut self, by: f32) {
        if !self.at_top() {
            self.y -= by;
        }
    }

    fn block(&mut self, block: &Block) -> Result<(), String> {
        match block {
            Block::Heading(level, text) => {
                let size = match level {
                    1 => 20.0,
                    2 => 15.0,
                    _ => 12.5,
                };
                self.gap(if *level == 1 { 6.0 } else { 10.0 });
                // A heading is never left alone at a page's foot.
                self.room(size * LEADING + BODY * LEADING * 2.0)?;
                self.lines(&wrap(&runs(text, Font::Bold), size, ROOM), MARGIN, size)?;
                self.y -= 3.0;
            }
            Block::Paragraph(lines) => {
                for line in lines {
                    self.lines(&wrap(&runs(line, Font::Regular), BODY, ROOM), MARGIN, BODY)?;
                }
                self.y -= 7.0;
            }
            Block::Item { depth, mark, text } => {
                let indent = MARGIN + 16.0 + 16.0 * *depth as f32;
                let lines = wrap(&runs(text, Font::Regular), BODY, ROOM - (indent - MARGIN));
                self.room(BODY * LEADING)?;
                let baseline = self.y - BODY;
                let mark_x = indent - 5.0 - measure(mark, Font::Regular, BODY);
                self.draw(Draw::Text {
                    x: mark_x,
                    y: baseline,
                    size: BODY,
                    runs: vec![(Font::Regular, mark.clone())],
                    muted: false,
                });
                self.lines(&lines, indent, BODY)?;
                self.y -= 2.0;
            }
            Block::Rule => {
                self.room(16.0)?;
                self.y -= 6.0;
                let y = self.y;
                self.draw(Draw::Line {
                    x1: MARGIN,
                    y1: y,
                    x2: PAGE_W - MARGIN,
                    y2: y,
                    width: 0.75,
                    grey: 0.82,
                });
                self.y -= 10.0;
            }
            Block::Table(table) => {
                self.gap(4.0);
                self.table(table)?;
                self.y -= 10.0;
            }
        }
        Ok(())
    }

    fn table(&mut self, table: &Table) -> Result<(), String> {
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return Ok(());
        }
        if columns.saturating_mul(table.rows.len()) > MAX_CELLS {
            return Err(format!("a table of at most {MAX_CELLS} cells"));
        }
        // Each column as wide as its widest cell would have it, then all of them made to fill the page's width.
        let mut widths = vec![36.0_f32; columns];
        for (r, row) in table.rows.iter().enumerate() {
            let font = if table.header && r == 0 {
                Font::Bold
            } else {
                Font::Regular
            };
            for (c, cell) in row.iter().enumerate() {
                let natural = (measure(cell, font, CELL) + 2.0 * PAD).min(ROOM * 0.6);
                if let Some(w) = widths.get_mut(c) {
                    *w = w.max(natural);
                }
            }
        }
        let total: f32 = widths.iter().sum();
        for w in &mut widths {
            *w *= ROOM / total;
        }
        let lead = CELL * LEADING;
        // A cell has at most the lines one page holds.
        let most_lines = (((TOP - MARGIN) - 2.0 * PAD) / lead).floor().max(1.0) as usize;
        let laid: Vec<(Vec<Vec<Line>>, f32)> = table
            .rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                let font = if table.header && r == 0 {
                    Font::Bold
                } else {
                    Font::Regular
                };
                let cells: Vec<Vec<Line>> = (0..columns)
                    .map(|c| {
                        let text = row.get(c).map_or("", String::as_str);
                        let room = widths.get(c).copied().unwrap_or(36.0) - 2.0 * PAD;
                        let mut lines = wrap(&runs(text, font), CELL, room);
                        lines.truncate(most_lines);
                        lines
                    })
                    .collect();
                let height = cells.iter().map(Vec::len).max().unwrap_or(1) as f32 * lead + 2.0 * PAD;
                (cells, height)
            })
            .collect();
        let header = if table.header { laid.first() } else { None };
        let mut top_line = true;
        for (r, (cells, height)) in laid.iter().enumerate() {
            if self.y - height < MARGIN && !self.at_top() {
                self.turn()?;
                top_line = true;
                // The header row again at the top of each page the table runs on.
                if let (Some((head, head_height)), true) = (header, r > 0) {
                    self.row(head, *head_height, &widths, &table.right, true, top_line);
                    top_line = false;
                }
            }
            self.row(
                cells,
                *height,
                &widths,
                &table.right,
                table.header && r == 0,
                top_line,
            );
            top_line = false;
        }
        Ok(())
    }

    fn row(
        &mut self,
        cells: &[Vec<Line>],
        height: f32,
        widths: &[f32],
        right: &[bool],
        header: bool,
        top_line: bool,
    ) {
        let top = self.y;
        if header {
            self.draw(Draw::Fill {
                x: MARGIN,
                y: top - height,
                w: ROOM,
                h: height,
                grey: 0.95,
            });
        }
        if top_line {
            self.draw(Draw::Line {
                x1: MARGIN,
                y1: top,
                x2: PAGE_W - MARGIN,
                y2: top,
                width: 0.6,
                grey: 0.82,
            });
        }
        let mut x = MARGIN;
        for (c, lines) in cells.iter().enumerate() {
            let w = widths.get(c).copied().unwrap_or(0.0);
            let set_right = right.get(c).copied().unwrap_or(false);
            for (n, line) in lines.iter().enumerate() {
                let baseline = top - PAD - CELL - n as f32 * CELL * LEADING + 1.5;
                let shift = if set_right {
                    w - 2.0 * PAD - line.width
                } else {
                    0.0
                };
                self.draw(Draw::Text {
                    x: x + PAD + shift,
                    y: baseline,
                    size: CELL,
                    runs: line.pieces.clone(),
                    muted: false,
                });
            }
            x += w;
        }
        self.y = top - height;
        let y = self.y;
        self.draw(Draw::Line {
            x1: MARGIN,
            y1: y,
            x2: PAGE_W - MARGIN,
            y2: y,
            width: 0.6,
            grey: 0.82,
        });
    }
}

/// A page's drawing as the PDF's operators.
fn content(page: &[Draw]) -> String {
    let mut s = String::new();
    for d in page {
        let _ = match d {
            Draw::Text {
                x,
                y,
                size,
                runs,
                muted,
            } => {
                let _ = write!(s, "BT {} rg {x:.2} {y:.2} Td", if *muted { MUTED } else { INK });
                for (font, text) in runs {
                    let _ = write!(s, " /{} {size:.2} Tf ({}) Tj", font.name(), escaped(text));
                }
                writeln!(s, " ET")
            }
            Draw::Line {
                x1,
                y1,
                x2,
                y2,
                width,
                grey,
            } => {
                writeln!(
                    s,
                    "{grey:.3} G {width:.2} w {x1:.2} {y1:.2} m {x2:.2} {y2:.2} l S"
                )
            }
            Draw::Fill { x, y, w, h, grey } => writeln!(s, "{grey:.3} g {x:.2} {y:.2} {w:.2} {h:.2} re f"),
        };
    }
    s
}

/// One object of the file, numbered in the order written.
fn object(out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]) {
    offsets.push(out.len());
    out.extend_from_slice(format!("{} 0 obj\n", offsets.len()).as_bytes());
    out.extend_from_slice(body);
    out.extend_from_slice(b"\nendobj\n");
}

/// The pages as a PDF file: a catalog, the pages, Helvetica and its bold, then each page with its compressed drawing.
fn file(mut pages: Vec<Vec<Draw>>) -> Result<Vec<u8>, String> {
    let count = pages.len();
    if count > 1 {
        for (i, page) in pages.iter_mut().enumerate() {
            let text = format!("{} / {count}", i + 1);
            let x = (PAGE_W - measure(&text, Font::Regular, 8.5)) / 2.0;
            page.push(Draw::Text {
                x,
                y: FOOT_Y,
                size: 8.5,
                runs: vec![(Font::Regular, text)],
                muted: true,
            });
        }
    }
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    let kids: Vec<String> = (0..count).map(|k| format!("{} 0 R", 6 + 2 * k)).collect();
    object(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    object(
        &mut out,
        &mut offsets,
        format!("<< /Type /Pages /Kids [{}] /Count {count} >>", kids.join(" ")).as_bytes(),
    );
    for base in ["Helvetica", "Helvetica-Bold"] {
        let font = format!("<< /Type /Font /Subtype /Type1 /BaseFont /{base} /Encoding /WinAnsiEncoding >>");
        object(&mut out, &mut offsets, font.as_bytes());
    }
    object(&mut out, &mut offsets, b"<< /Producer (OpenDuct) >>");
    for (k, page) in pages.iter().enumerate() {
        let page_object = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
            7 + 2 * k
        );
        object(&mut out, &mut offsets, page_object.as_bytes());
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        packed
            .write_all(content(page).as_bytes())
            .map_err(|e| e.to_string())?;
        let packed = packed.finish().map_err(|e| e.to_string())?;
        let mut stream =
            format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", packed.len()).into_bytes();
        stream.extend_from_slice(&packed);
        stream.extend_from_slice(b"\nendstream");
        object(&mut out, &mut offsets, &stream);
    }
    let start = out.len();
    let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for at in &offsets {
        let _ = writeln!(tail, "{at:010} 00000 n ");
    }
    let _ = write!(
        tail,
        "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{start}\n%%EOF\n",
        offsets.len() + 1
    );
    out.extend_from_slice(tail.as_bytes());
    Ok(out)
}

/// A document written from its text: headings, paragraphs, bold, lists, rules and tables, as the module says.
pub(super) fn document(text: &str) -> Result<Vec<u8>, String> {
    if text.len() > MAX_TEXT {
        return Err(format!(
            "text: a PDF is written from at most {} MiB of text",
            MAX_TEXT / 1024 / 1024
        ));
    }
    file(laid_out(text)?.pages)
}

/// A document's text laid out on pages.
fn laid_out(text: &str) -> Result<Pages, String> {
    let mut pages = Pages::new();
    let blocks = blocks(text);
    for (i, block) in blocks.iter().enumerate() {
        pages.block(block)?;
        // A list ends with the space a paragraph ends with.
        let next_is_item = matches!(blocks.get(i + 1), Some(Block::Item { .. }));
        if matches!(block, Block::Item { .. }) && !next_is_item {
            pages.y -= 5.0;
        }
    }
    Ok(pages)
}

/// A table written from rows: the first a header when `header`, repeated at the top of each page.
pub(super) fn table(rows: Vec<Vec<String>>, header: bool) -> Result<Vec<u8>, String> {
    let mut pages = Pages::new();
    pages.table(&Table {
        rows,
        header,
        right: Vec::new(),
    })?;
    file(pages.pages)
}

#[cfg(test)]
#[path = "pdf_write_tests.rs"]
mod tests;
