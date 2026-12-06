// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use super::*;

fn t(s: &str) -> Cell {
    Cell::Text(s.to_owned())
}

fn n(s: &str) -> Cell {
    Cell::Number(s.to_owned())
}

/// An ODS file of this `content.xml`, as an office suite packs it.
fn ods(content: &str) -> Vec<u8> {
    super::super::zip::write_storing(
        &[
            ("mimetype", MEDIA_TYPE.as_bytes().to_vec()),
            ("content.xml", content.as_bytes().to_vec()),
        ],
        1,
    )
    .unwrap()
}

/// Two sheets as an office suite writes them: values typed, cells and rows repeated, a merged cell, a comment, and the
/// rest of the sheet's million rows and thousand columns repeated empty.
const SUITE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:calcext="urn:org:documentfoundation:names:experimental:calc:xmlns:calcext:1.0" office:version="1.3"><office:body><office:spreadsheet><table:table table:name="Orders" table:style-name="ta1"><table:table-column table:number-columns-repeated="1024"/><table:table-row><table:table-cell office:value-type="string" calcext:value-type="string"><text:p>id</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>total</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>paid</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>ordered</text:p></table:table-cell><table:table-cell office:value-type="string"><text:p>note</text:p></table:table-cell><table:table-cell table:number-columns-repeated="1019"/></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>A-1</text:p></table:table-cell><table:table-cell office:value-type="currency" office:currency="EUR" office:value="12.5"><text:p>12,50 €</text:p></table:table-cell><table:table-cell office:value-type="boolean" office:boolean-value="true"><text:p>TRUE</text:p></table:table-cell><table:table-cell office:value-type="date" office:date-value="2026-12-04"><text:p>04.12.26</text:p></table:table-cell><table:table-cell office:value-type="string"><office:annotation><dc:creator>Ada</dc:creator><text:p>check this</text:p></office:annotation><text:p>two<text:s text:c="3"/>spaces <text:span text:style-name="T1">and   a</text:span><text:tab/>tab</text:p><text:p>second line<text:line-break/>third</text:p></table:table-cell><table:table-cell table:number-columns-repeated="1019"/></table:table-row><table:table-row table:number-rows-repeated="2"><table:table-cell table:number-columns-repeated="1024"/></table:table-row><table:table-row><table:table-cell office:value-type="string"><text:p>A-2</text:p></table:table-cell><table:table-cell office:value-type="percentage" office:value="0.25"><text:p>25%</text:p></table:table-cell><table:table-cell office:value-type="boolean" office:boolean-value="false"><text:p>FALSE</text:p></table:table-cell><table:table-cell office:value-type="date" office:date-value="2026-12-04T09:30:00"><text:p>04.12.26 09:30</text:p></table:table-cell><table:table-cell office:value-type="time" office:time-value="PT14H05M09S"><text:p>14:05:09</text:p></table:table-cell></table:table-row><table:table-row><table:table-cell office:value-type="float" office:value="7" table:number-columns-repeated="2" table:number-columns-spanned="1"><text:p>7</text:p></table:table-cell><table:covered-table-cell/><table:table-cell/><table:table-cell office:value-type="float" office:value="-1.5E3"><text:p>-1500</text:p></table:table-cell></table:table-row><table:table-row table:number-rows-repeated="1048570"><table:table-cell table:number-columns-repeated="1024"/></table:table-row></table:table><table:table table:name="Notes"><table:table-column/><table:table-row><table:table-cell office:value-type="string"><text:p>just a note</text:p></table:table-cell></table:table-row></table:table><table:named-expressions/></office:spreadsheet></office:body></office:document-content>"#;

#[test]
fn a_sheet_reads_as_an_office_suite_shows_it() {
    let grid = read(&ods(SUITE), None).unwrap();
    assert_eq!(grid.sheet.as_deref(), Some("Orders"));
    assert_eq!(grid.sheets, vec!["Orders", "Notes"]);
    assert_eq!(
        grid.rows,
        vec![
            vec![t("id"), t("total"), t("paid"), t("ordered"), t("note")],
            vec![
                t("A-1"),
                n("12.5"),
                Cell::Bool(true),
                Cell::Date("2026-12-04".into()),
                t("two   spaces and a\ttab\nsecond line\nthird"),
            ],
            vec![],
            vec![],
            vec![
                t("A-2"),
                n("0.25"),
                Cell::Bool(false),
                Cell::Date("2026-12-04T09:30:00".into()),
                Cell::Date("14:05:09".into()),
            ],
            vec![n("7"), n("7"), Cell::Empty, Cell::Empty, n("-1.5E3")],
        ]
    );
    let notes = read(&ods(SUITE), Some("Notes")).unwrap();
    assert_eq!(notes.rows, vec![vec![t("just a note")]]);
    let missing = read(&ods(SUITE), Some("Nope")).unwrap_err();
    assert!(
        missing.contains("no sheet \"Nope\": it has Orders, Notes"),
        "{missing}"
    );
}

#[test]
fn a_sheet_written_reads_back_cell_for_cell() {
    let rows = vec![
        vec![t("id"), t("total"), t("paid"), t("note")],
        vec![
            t("A-1"),
            n("12.5"),
            Cell::Bool(true),
            t("  two  spaces, <b>&\"x\" \nand a\ttab "),
        ],
        vec![
            t("A-2"),
            n("not a number"),
            Cell::Empty,
            Cell::Date("2026-12-04".into()),
        ],
        vec![],
        vec![Cell::Empty, n("-3")],
    ];
    let bytes = write("Orders: Q3", &rows, true).unwrap();
    // The media type first and kept as it is, so the file is known for what it is.
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..38 + MEDIA_TYPE.len()], MEDIA_TYPE.as_bytes());
    let grid = read(&bytes, None).unwrap();
    assert_eq!(grid.sheet.as_deref(), Some("Orders_ Q3"));
    let mut want = rows.clone();
    want[2] = vec![t("A-2"), t("not a number"), Cell::Empty, t("2026-12-04")];
    assert_eq!(grid.rows, want);
    let content = String::from_utf8(
        super::super::zip::Archive::open(&bytes)
            .unwrap()
            .read("content.xml")
            .unwrap()
            .unwrap(),
    )
    .unwrap();
    assert!(content.contains("table:style-name=\"ce1\" office:value-type=\"string\"><text:p>id</text:p>"));
    // Nothing at all is still a spreadsheet.
    assert!(
        read(&write("", &[], false).unwrap(), None)
            .unwrap()
            .rows
            .is_empty()
    );
}

#[test]
fn what_is_too_big_or_not_a_spreadsheet_is_refused() {
    let wide = SUITE.replace(
        "office:value=\"7\" table:number-columns-repeated=\"2\"",
        "office:value=\"7\" table:number-columns-repeated=\"5000\"",
    );
    assert!(
        read(&ods(&wide), None)
            .unwrap_err()
            .contains("more than 1000 columns")
    );
    let long = SUITE.replace(
        "<table:table-row><table:table-cell office:value-type=\"string\"><text:p>A-2",
        "<table:table-row table:number-rows-repeated=\"4000000000\"><table:table-cell office:value-type=\"string\"><text:p>A-2",
    );
    assert!(
        read(&ods(&long), None)
            .unwrap_err()
            .contains("more than 100000 rows")
    );
    let many = SUITE.replace(
        "<table:table-row><table:table-cell office:value-type=\"string\"><text:p>A-2",
        "<table:table-row table:number-rows-repeated=\"90000\"><table:table-cell office:value-type=\"string\" \
         table:number-columns-repeated=\"20\"><text:p>A-2",
    );
    assert!(
        read(&ods(&many), None)
            .unwrap_err()
            .contains("more than 1000000 cells")
    );
    let text_document = super::super::zip::write_storing(
        &[
            ("mimetype", b"application/vnd.oasis.opendocument.text".to_vec()),
            ("content.xml", b"<x/>".to_vec()),
        ],
        1,
    )
    .unwrap();
    assert!(
        read(&text_document, None)
            .unwrap_err()
            .contains("opendocument.text")
    );
    assert!(
        read(b"not a zip at all", None)
            .unwrap_err()
            .contains("not an ODS spreadsheet")
    );
    let no_content = super::super::zip::write(&[("a.txt", b"x".to_vec())]).unwrap();
    assert!(read(&no_content, None).unwrap_err().contains("no content.xml"));
    assert_eq!(sheet_name("  "), "Sheet1");
    assert_eq!(sheet_name(&"a/b".repeat(20)).chars().count(), 31);
}
