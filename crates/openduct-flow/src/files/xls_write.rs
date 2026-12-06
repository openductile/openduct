// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! XLS spreadsheets written (the binary format of Excel 97 to 2003), for the systems that take nothing newer: one
//! sheet of texts, numbers and true or false, the first row in bold when it names the columns, its workbook stream in
//! a compound file of its own. At most 65,536 rows and 256 columns, as the format holds; a text at most 32,767
//! characters.

use std::collections::HashMap;

use super::extract::Cell;

const MAX_ROWS: usize = 65_536;
const MAX_COLUMNS: usize = 256;
const MAX_TEXT: usize = 32_767;
/// The most data one record holds; a longer list of texts goes on in CONTINUE records.
const MAX_RECORD: usize = 8_224;

const SECTOR: usize = 512;
const PER_SECTOR: usize = SECTOR / 4;
const END_OF_CHAIN: u32 = 0xffff_fffe;
const FREE: u32 = 0xffff_ffff;
const FAT_SECTOR: u32 = 0xffff_fffd;
const DIFAT_SECTOR: u32 = 0xffff_fffc;
/// A stream shorter than this would be kept in the compound file's small-stream area: the workbook is padded to it.
const SMALL_STREAM: usize = 4_096;

/// The cell formats: 15 for a cell, 16 for a cell in bold.
const PLAIN: u16 = 15;
const BOLD: u16 = 16;

fn record(out: &mut Vec<u8>, kind: u16, data: &[u8]) {
    out.extend_from_slice(&kind.to_le_bytes());
    // Every record here is built under MAX_RECORD.
    out.extend_from_slice(&u16::try_from(data.len()).unwrap_or(u16::MAX).to_le_bytes());
    out.extend_from_slice(data);
}

/// A text's UTF-16 units, at most `most` (a character is never cut in two), and whether each fits in a byte - the
/// format writes those a byte each.
fn units(text: &str, most: usize) -> (Vec<u16>, bool) {
    let mut out = Vec::new();
    for c in text.chars() {
        let mut pair = [0u16; 2];
        let encoded = c.encode_utf16(&mut pair);
        if out.len() + encoded.len() > most {
            break;
        }
        out.extend_from_slice(encoded);
    }
    let narrow = out.iter().all(|u| *u <= 0xff);
    (out, narrow)
}

fn put_units(into: &mut Vec<u8>, units: &[u16], narrow: bool) {
    for u in units {
        match (narrow, u8::try_from(*u)) {
            (true, Ok(b)) => into.push(b),
            _ => into.extend_from_slice(&u.to_le_bytes()),
        }
    }
}

/// A text with a count of its characters in `wide` bytes (1 or 2), its flags, and its characters.
fn text(into: &mut Vec<u8>, text: &str, wide: bool) {
    let (units, narrow) = units(text, if wide { MAX_TEXT } else { 255 });
    let count = u16::try_from(units.len()).unwrap_or(u16::MAX);
    if wide {
        into.extend_from_slice(&count.to_le_bytes());
    } else {
        into.push(u8::try_from(count).unwrap_or(u8::MAX));
    }
    into.push(u8::from(!narrow));
    put_units(into, &units, narrow);
}

/// The shared texts' record and its CONTINUE records: a text whose characters do not fit goes on in the next, which
/// starts with its flags again.
fn shared_texts(texts: &[String], total: usize) -> Vec<Vec<u8>> {
    let mut parts: Vec<Vec<u8>> = Vec::new();
    let mut part = Vec::with_capacity(MAX_RECORD);
    part.extend_from_slice(&u32::try_from(total).unwrap_or(u32::MAX).to_le_bytes());
    part.extend_from_slice(&u32::try_from(texts.len()).unwrap_or(u32::MAX).to_le_bytes());
    for t in texts {
        let (units, narrow) = units(t, MAX_TEXT);
        let width = if narrow { 1 } else { 2 };
        // Its count, its flags and a first character together.
        if MAX_RECORD - part.len() < 3 + width {
            parts.push(std::mem::take(&mut part));
        }
        part.extend_from_slice(&u16::try_from(units.len()).unwrap_or(u16::MAX).to_le_bytes());
        part.push(u8::from(!narrow));
        let mut rest = units.as_slice();
        loop {
            let room = (MAX_RECORD - part.len()) / width;
            let (now, later) = rest.split_at(room.min(rest.len()));
            put_units(&mut part, now, narrow);
            rest = later;
            if rest.is_empty() {
                break;
            }
            parts.push(std::mem::take(&mut part));
            part.push(u8::from(!narrow));
        }
    }
    parts.push(part);
    parts
}

fn bof(kind: u16) -> Vec<u8> {
    let mut b = Vec::with_capacity(16);
    for n in [0x0600u16, kind, 0x0dbb, 0x07cc] {
        b.extend_from_slice(&n.to_le_bytes());
    }
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&6u32.to_le_bytes());
    b
}

fn font(bold: bool) -> Vec<u8> {
    let mut f = Vec::new();
    // 10 points, no flags, the automatic colour, its weight, no script, underline, family or character set.
    for n in [200u16, 0, 0x7fff, if bold { 700 } else { 400 }, 0] {
        f.extend_from_slice(&n.to_le_bytes());
    }
    f.extend_from_slice(&[0, 0, 0, 0]);
    text(&mut f, "Arial", false);
    f
}

/// A cell format: a style's (`style`) or a cell's, with its font.
fn xf(font: u16, style: bool, used: u8) -> Vec<u8> {
    let mut x = Vec::with_capacity(20);
    x.extend_from_slice(&font.to_le_bytes());
    x.extend_from_slice(&0u16.to_le_bytes());
    x.extend_from_slice(&(if style { 0xfff5u16 } else { 0x0001 }).to_le_bytes());
    x.extend_from_slice(&[0x20, 0, 0, used]);
    x.extend_from_slice(&[0; 8]);
    x.extend_from_slice(&0x20c0u16.to_le_bytes());
    x
}

/// The workbook stream: its globals (fonts, cell formats, the sheet, the shared texts), then the sheet's cells.
fn workbook(sheet: &str, rows: &[Vec<Cell>], header: bool) -> Vec<u8> {
    let mut strings: Vec<String> = Vec::new();
    let mut known: HashMap<&str, u32> = HashMap::new();
    let mut total = 0;
    let mut cells = Vec::new();
    let mut widest = 0;
    for (r, row) in rows.iter().enumerate() {
        let format = if header && r == 0 { BOLD } else { PLAIN };
        let row_at = u16::try_from(r).unwrap_or(u16::MAX).to_le_bytes();
        widest = widest.max(row.len());
        if row.iter().all(|c| *c == Cell::Empty) {
            continue;
        }
        // The row: its columns, the default height, and the flag the format says is always set.
        let mut row_record = row_at.to_vec();
        row_record.extend_from_slice(&0u16.to_le_bytes());
        row_record.extend_from_slice(&u16::try_from(row.len()).unwrap_or(u16::MAX).to_le_bytes());
        for n in [0x00ffu16, 0, 0, 0x0100, 0x000f] {
            row_record.extend_from_slice(&n.to_le_bytes());
        }
        record(&mut cells, 0x0208, &row_record);
        for (c, cell) in row.iter().enumerate() {
            let mut at = Vec::with_capacity(14);
            at.extend_from_slice(&row_at);
            at.extend_from_slice(&u16::try_from(c).unwrap_or(u16::MAX).to_le_bytes());
            at.extend_from_slice(&format.to_le_bytes());
            let number = match cell {
                Cell::Number(n) => n.trim().parse::<f64>().ok().filter(|f| f.is_finite()),
                _ => None,
            };
            match (cell, number) {
                (Cell::Empty, _) => continue,
                (Cell::Bool(b), _) => {
                    at.extend_from_slice(&[u8::from(*b), 0]);
                    record(&mut cells, 0x0205, &at);
                }
                (_, Some(n)) => {
                    at.extend_from_slice(&n.to_le_bytes());
                    record(&mut cells, 0x0203, &at);
                }
                (Cell::Text(t) | Cell::Date(t) | Cell::Number(t), None) => {
                    let next = u32::try_from(strings.len()).unwrap_or(u32::MAX);
                    let index = *known.entry(t.as_str()).or_insert_with(|| {
                        strings.push(t.clone());
                        next
                    });
                    total += 1;
                    at.extend_from_slice(&index.to_le_bytes());
                    record(&mut cells, 0x00fd, &at);
                }
            }
        }
    }

    let mut globals = Vec::new();
    record(&mut globals, 0x0809, &bof(0x0005));
    record(&mut globals, 0x0042, &1200u16.to_le_bytes());
    let mut window = Vec::new();
    for n in [0x01e0u16, 0x005a, 0x3fcf, 0x2a4e, 0x0038, 0, 0, 1, 0x0258] {
        window.extend_from_slice(&n.to_le_bytes());
    }
    record(&mut globals, 0x003d, &window);
    record(&mut globals, 0x0022, &0u16.to_le_bytes());
    for bold in [false, true, false, false] {
        record(&mut globals, 0x0031, &font(bold));
    }
    record(&mut globals, 0x00e0, &xf(0, true, 0));
    for _ in 1..15 {
        record(&mut globals, 0x00e0, &xf(0, true, 0xf4));
    }
    record(&mut globals, 0x00e0, &xf(0, false, 0));
    record(&mut globals, 0x00e0, &xf(1, false, 0x08));
    record(&mut globals, 0x0293, &[0x00, 0x80, 0x00, 0xff]);
    // The sheet: where its records start is set once the globals' length is known.
    let mut sheet_record = vec![0; 4];
    sheet_record.extend_from_slice(&[0, 0]);
    text(&mut sheet_record, sheet, false);
    let sheet_at = globals.len() + 4;
    record(&mut globals, 0x0085, &sheet_record);
    let mut parts = shared_texts(&strings, total).into_iter();
    if let Some(first) = parts.next() {
        record(&mut globals, 0x00fc, &first);
    }
    for more in parts {
        record(&mut globals, 0x003c, &more);
    }
    record(&mut globals, 0x000a, &[]);
    let start = u32::try_from(globals.len()).unwrap_or(u32::MAX).to_le_bytes();
    if let Some(at) = globals.get_mut(sheet_at..sheet_at + 4) {
        at.copy_from_slice(&start);
    }

    let mut out = globals;
    record(&mut out, 0x0809, &bof(0x0010));
    let mut dimensions = Vec::new();
    dimensions.extend_from_slice(&0u32.to_le_bytes());
    dimensions.extend_from_slice(&u32::try_from(rows.len()).unwrap_or(u32::MAX).to_le_bytes());
    dimensions.extend_from_slice(&0u16.to_le_bytes());
    dimensions.extend_from_slice(&u16::try_from(widest).unwrap_or(u16::MAX).to_le_bytes());
    dimensions.extend_from_slice(&0u16.to_le_bytes());
    record(&mut out, 0x0200, &dimensions);
    out.extend_from_slice(&cells);
    // How the sheet is shown, after its cells, as the format orders them.
    let mut window = Vec::new();
    for n in [0x06b6u16, 0, 0, 0x40, 0, 0, 0] {
        window.extend_from_slice(&n.to_le_bytes());
    }
    window.extend_from_slice(&0u32.to_le_bytes());
    record(&mut out, 0x023e, &window);
    record(&mut out, 0x000a, &[]);
    if out.len() < SMALL_STREAM {
        out.resize(SMALL_STREAM, 0);
    }
    out
}

fn put_u32s(into: &mut Vec<u8>, values: impl IntoIterator<Item = u32>) {
    for v in values {
        into.extend_from_slice(&v.to_le_bytes());
    }
}

fn sector_number(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(END_OF_CHAIN)
}

/// A directory entry: its name, kind (5 the root, 2 a stream), child, first sector and size.
fn entry(name: &str, kind: u8, child: u32, start: u32, size: usize) -> Vec<u8> {
    let mut e = Vec::with_capacity(128);
    let utf16: Vec<u16> = name.encode_utf16().collect();
    for u in &utf16 {
        e.extend_from_slice(&u.to_le_bytes());
    }
    e.resize(64, 0);
    let name_bytes = if name.is_empty() { 0 } else { (utf16.len() + 1) * 2 };
    e.extend_from_slice(&u16::try_from(name_bytes).unwrap_or(0).to_le_bytes());
    e.extend_from_slice(&[kind, u8::from(kind != 0)]);
    put_u32s(&mut e, [FREE, FREE, child]);
    e.resize(0x74, 0);
    put_u32s(&mut e, [start]);
    e.extend_from_slice(&u64::try_from(size).unwrap_or(0).to_le_bytes());
    e
}

/// A compound file holding `stream` (at least 4,096 bytes) as its `Workbook`.
fn compound(stream: &[u8]) -> Vec<u8> {
    let data = stream.len().div_ceil(SECTOR);
    // The allocation table's sectors, and the sectors listing them beyond the 109 the header lists.
    let (mut fat, mut difat) = (1, 0);
    loop {
        let need_fat = (data + 1 + fat + difat).div_ceil(PER_SECTOR);
        let need_difat = need_fat.saturating_sub(109).div_ceil(PER_SECTOR - 1);
        if need_fat <= fat && need_difat <= difat {
            break;
        }
        fat = fat.max(need_fat);
        difat = difat.max(need_difat);
    }
    let directory = data;
    let fat_at = data + 1;
    let difat_at = fat_at + fat;
    let mut table: Vec<u32> = (1..data).map(sector_number).collect();
    table.push(END_OF_CHAIN);
    table.push(END_OF_CHAIN);
    table.extend(std::iter::repeat_n(FAT_SECTOR, fat));
    table.extend(std::iter::repeat_n(DIFAT_SECTOR, difat));
    table.resize(fat * PER_SECTOR, FREE);
    let fat_sectors: Vec<u32> = (fat_at..fat_at + fat).map(sector_number).collect();

    let mut out = Vec::with_capacity((difat_at + difat + 1) * SECTOR);
    out.extend_from_slice(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]);
    out.extend_from_slice(&[0; 16]);
    for n in [0x003eu16, 0x0003, 0xfffe, 9, 6] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(&[0; 6]);
    let first_difat = if difat == 0 {
        END_OF_CHAIN
    } else {
        sector_number(difat_at)
    };
    put_u32s(
        &mut out,
        [
            0,
            sector_number(fat),
            sector_number(directory),
            0,
            4_096,
            END_OF_CHAIN,
            0,
            first_difat,
            sector_number(difat),
        ],
    );
    put_u32s(
        &mut out,
        (0..109).map(|i| fat_sectors.get(i).copied().unwrap_or(FREE)),
    );
    out.extend_from_slice(stream);
    out.resize(SECTOR + data * SECTOR, 0);
    let mut entries = entry("Root Entry", 5, 1, END_OF_CHAIN, 0);
    entries.extend(entry("Workbook", 2, FREE, 0, stream.len()));
    entries.extend(entry("", 0, FREE, 0, 0));
    entries.extend(entry("", 0, FREE, 0, 0));
    out.extend_from_slice(&entries);
    put_u32s(&mut out, table);
    for d in 0..difat {
        let listed = fat_sectors
            .iter()
            .skip(109 + d * (PER_SECTOR - 1))
            .take(PER_SECTOR - 1);
        let mut sector: Vec<u32> = listed.copied().collect();
        sector.resize(PER_SECTOR - 1, FREE);
        sector.push(if d + 1 == difat {
            END_OF_CHAIN
        } else {
            sector_number(difat_at + d + 1)
        });
        put_u32s(&mut out, sector);
    }
    out
}

/// An XLS workbook of one sheet: `rows`, the first in bold when `header`.
pub(super) fn write(sheet: &str, rows: &[Vec<Cell>], header: bool) -> Result<Vec<u8>, String> {
    if rows.len() > MAX_ROWS {
        return Err(format!(
            "an XLS sheet holds at most {MAX_ROWS} rows, not {}: write xlsx for more",
            rows.len()
        ));
    }
    if let Some(wide) = rows.iter().map(Vec::len).max().filter(|w| *w > MAX_COLUMNS) {
        return Err(format!(
            "an XLS sheet holds at most {MAX_COLUMNS} columns, not {wide}: write xlsx for more"
        ));
    }
    Ok(compound(&workbook(&super::ods::sheet_name(sheet), rows, header)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> Cell {
        Cell::Text(s.to_owned())
    }

    /// Rows without the empty cells at their ends.
    fn trimmed(rows: &[Vec<Cell>]) -> Vec<Vec<Cell>> {
        rows.iter()
            .map(|r| {
                let mut r = r.clone();
                while r.last() == Some(&Cell::Empty) {
                    r.pop();
                }
                r
            })
            .collect()
    }

    #[test]
    fn a_sheet_written_reads_back_cell_for_cell() {
        let rows = vec![
            vec![t("id"), t("total"), t("paid"), t("note")],
            vec![
                t("A-1"),
                Cell::Number("12.5".into()),
                Cell::Bool(true),
                t("Grüße, 東京 🚚"),
            ],
            vec![
                t("A-2"),
                Cell::Number("-3".into()),
                Cell::Bool(false),
                Cell::Empty,
            ],
            vec![t("A-1"), Cell::Number("not a number".into()), Cell::Empty, t("")],
            vec![Cell::Date("2026-12-04".into()), Cell::Number("1e3".into())],
        ];
        let bytes = write("Orders: Q3", &rows, true).unwrap();
        let grid = super::super::xls::read(&bytes, None).unwrap();
        assert_eq!(grid.sheet.as_deref(), Some("Orders_ Q3"));
        let mut want = rows.clone();
        // What is not a number is its text; a date is written as its text, as an XLSX file has it.
        want[3][1] = t("not a number");
        want[4] = vec![t("2026-12-04"), Cell::Number("1000".into())];
        assert_eq!(trimmed(&grid.rows), trimmed(&want));
        assert!(super::super::xls::read(&bytes, Some("Nope")).is_err());
    }

    #[test]
    fn long_texts_and_many_rows_go_on_in_continue_records_and_more_sectors() {
        // Texts long and many enough to fill several records, wide and narrow, across their ends.
        let mut rows = vec![vec![t("n"), t("text")]];
        for i in 0..1_200 {
            let text = match i % 4 {
                0 => format!("narrow {i} {}", "x".repeat(20_000 + i)),
                1 => format!("wide ünïcödé {i} {}", "é€".repeat(2_000 + i)),
                2 => format!("short {i}"),
                _ => String::new(),
            };
            rows.push(vec![Cell::Number(i.to_string()), t(&text)]);
        }
        let bytes = write("Big", &rows, true).unwrap();
        assert!(
            bytes.len() > 109 * PER_SECTOR * SECTOR,
            "big enough to need more than the header's sectors: {}",
            bytes.len()
        );
        let grid = super::super::xls::read(&bytes, None).unwrap();
        assert_eq!(trimmed(&grid.rows), trimmed(&rows));
    }

    #[test]
    fn what_the_format_cannot_hold_is_refused() {
        let wide = vec![vec![t("x"); MAX_COLUMNS + 1]];
        assert!(
            write("S", &wide, false)
                .unwrap_err()
                .contains("at most 256 columns")
        );
        let long = vec![vec![t("x")]; MAX_ROWS + 1];
        assert!(
            write("S", &long, false)
                .unwrap_err()
                .contains("at most 65536 rows")
        );
        // A text longer than a cell holds is cut, never split inside a character.
        let huge = format!("{}🚚", "y".repeat(MAX_TEXT - 1));
        let bytes = write("S", &[vec![t(&huge)]], false).unwrap();
        let grid = super::super::xls::read(&bytes, None).unwrap();
        assert_eq!(grid.rows[0][0], t(&"y".repeat(MAX_TEXT - 1)));
        // Nothing at all is still a workbook.
        let empty = write("", &[], false).unwrap();
        assert!(super::super::xls::read(&empty, None).unwrap().rows.is_empty());
    }
}
