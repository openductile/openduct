// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use std::io::Write;

use super::*;

/// The text and the page count, as an `extract` step gives them.
fn text(bytes: &[u8]) -> Result<(String, usize), String> {
    let pages = pages(bytes, false)?;
    Ok((joined(&pages), pages.len()))
}

#[test]
fn pages_are_joined_by_a_blank_line_and_an_empty_one_is_left_out() {
    let pages = ["one".to_owned(), String::new(), "two\nlines".to_owned()];
    assert_eq!(joined(&pages), "one\n\ntwo\nlines");
    assert_eq!(joined(&[String::new(), "only".to_owned()]), "only");
}

/// A PDF printed by an operating system's own PDF writer: one page, a TrueType font in MacRoman, a line per `Tm`.
const PRINTED: &[u8] = include_bytes!("../../../tests/fixtures/invoice.pdf");

fn packed(data: &[u8]) -> Vec<u8> {
    let mut packer = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
    packer.write_all(data).unwrap();
    packer.finish().unwrap()
}

/// A PDF of these objects (`(number, dictionary, stream)`), and a trailer naming the catalog.
fn pdf(objects: &[(u32, &str, Option<Vec<u8>>)], trailer: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n".to_vec();
    for (n, dict, stream) in objects {
        out.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        match stream {
            Some(bytes) => {
                let dict = dict.replace("LEN", &bytes.len().to_string());
                out.extend_from_slice(format!("{dict}\nstream\n").as_bytes());
                out.extend_from_slice(bytes);
                out.extend_from_slice(b"\nendstream\n");
            }
            None => out.extend_from_slice(dict.as_bytes()),
        }
        out.extend_from_slice(b"\nendobj\n");
    }
    out.extend_from_slice(format!("trailer\n{trailer}\n%%EOF\n").as_bytes());
    out
}

#[test]
fn a_printed_pdf_reads_line_by_line() {
    let (text, pages) = text(PRINTED).unwrap();
    assert_eq!(pages, 1);
    assert_eq!(
        text,
        "Invoice 2041\nTotal due: 1,250.00 EUR\nThank you for your order."
    );
}

#[test]
fn composite_fonts_object_streams_forms_and_pages_read_in_order() {
    let cmap = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap 1 begincodespacerange <0000> <FFFF> \
                 endcodespacerange 3 beginbfchar <0001> <0048> <0002> <0069> <0003> <0021> endbfchar 1 beginbfrange \
                 <0010> <0012> <0061> endbfrange endcmap end end";
    // Page 1: "Hi!" then, a line down, "abc" and a word apart "Hi"; then a form that says "c!".
    let first = b"BT /F1 12 Tf 72 700 Td [<0001><0002>] TJ <0003> Tj 0 -14 Td [<00100011> -40 <0012> -600 <00010002>] TJ ET \
                  q /Fm1 Do Q BI /W 2 /H 2 /BPC 8 /CS /G ID \x00EI\xff EI Q";
    let form = b"BT /F1 9 Tf (ignored) Tj ET BT /F1 9 Tf 1 0 0 1 10 10 Tm <00120003> Tj ET";
    let second = b"BT /F1 12 Tf 72 700 Td (no font codes here) Tj ET";
    // The pages and the font are kept in an object stream: its header says where each is.
    let pages = "<< /Type /Pages /Kids [4 0 R 5 0 R] /Count 2 /Resources 6 0 R >>";
    let font = "<< /Type /Font /Subtype /Type0 /BaseFont /X /Encoding /Identity-H /ToUnicode 7 0 R >>";
    let header = format!("2 0 3 {} ", pages.len() + 1);
    let kept_stream = format!("{header}{pages}\n{font}");
    let header_len = header.len();
    let objects = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>".to_owned(), None),
        (
            9,
            format!("<< /Type /ObjStm /N 2 /First {header_len} /Length LEN /Filter /FlateDecode >>"),
            Some(packed(kept_stream.as_bytes())),
        ),
        (
            4,
            "<< /Type /Page /Parent 2 0 R /Contents [8 0 R] >>".to_owned(),
            None,
        ),
        (
            5,
            "<< /Type /Page /Parent 2 0 R /Contents 10 0 R /Resources << >> >>".to_owned(),
            None,
        ),
        (
            6,
            "<< /Font << /F1 3 0 R >> /XObject << /Fm1 11 0 R >> >>".to_owned(),
            None,
        ),
        (
            7,
            "<< /Length LEN /Filter /FlateDecode >>".to_owned(),
            Some(packed(cmap)),
        ),
        (
            8,
            "<< /Length LEN /Filter /FlateDecode >>".to_owned(),
            Some(packed(first)),
        ),
        (10, "<< /Length LEN >>".to_owned(), Some(second.to_vec())),
        (
            11,
            "<< /Type /XObject /Subtype /Form /Length LEN /Resources 6 0 R >>".to_owned(),
            Some(form.to_vec()),
        ),
    ];
    let objects: Vec<(u32, &str, Option<Vec<u8>>)> = objects
        .iter()
        .map(|(n, d, s)| (*n, d.as_str(), s.clone()))
        .collect();
    let bytes = pdf(&objects, "<< /Root 1 0 R /Size 12 >>");
    let (text, pages) = text(&bytes).unwrap();
    assert_eq!(pages, 2);
    assert_eq!(text, "Hi!\nabc Hi\nc!\n\nno font codes here");
}

#[test]
fn protected_damaged_and_hostile_pdfs_are_refused_not_followed() {
    let protected = pdf(
        &[(1, "<< /Type /Catalog /Pages 2 0 R >>", None)],
        "<< /Root 1 0 R /Encrypt 5 0 R >>",
    );
    assert!(text(&protected).unwrap_err().contains("protected"));
    assert!(text(b"%PDF-1.4 nothing here").unwrap_err().contains("no pages"));
    assert!(text(b"GIF89a").is_err());
    for cut in [10, PRINTED.len() / 3, PRINTED.len() / 2, PRINTED.len() - 40] {
        let _ = text(&PRINTED[..cut]);
    }
    // Pages that are each other's kids.
    let looped = pdf(
        &[
            (1, "<< /Type /Catalog /Pages 2 0 R >>", None),
            (2, "<< /Type /Pages /Kids [3 0 R] >>", None),
            (3, "<< /Type /Pages /Kids [2 0 R] >>", None),
        ],
        "<< /Root 1 0 R >>",
    );
    assert!(text(&looped).is_err());
}

#[test]
fn a_tables_columns_are_kept_apart_by_tabs_when_asked_for() {
    // A heading, a table placed cell by cell (`Tm`), a row moved along by `Td` and by a wide `TJ` gap, and a
    // sentence whose words are placed one by one, close together.
    let content = b"BT /F1 11 Tf 1 0 0 1 72 760 Tm (Revenue by region) Tj \
                    1 0 0 1 72 742 Tm (Region) Tj 1 0 0 1 260 742 Tm (2025) Tj 1 0 0 1 360 742 Tm (2026) Tj \
                    1 0 0 1 72 724 Tm (North) Tj 188 0 Td (1,240) Tj 100 0 Td (1,410) Tj \
                    0 -18 Td [(South) -9000 (980) -5000 (1,105)] TJ \
                    1 0 0 1 72 680 Tm (Export) Tj 1 0 0 1 108 680 Tm (grew) Tj 1 0 0 1 135 680 Tm (fastest.) Tj ET";
    let objects = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>", None),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", None),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
            None,
        ),
        (4, "<< /Length LEN >>", Some(content.to_vec())),
        (5, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>", None),
    ];
    let bytes = pdf(&objects, "<< /Root 1 0 R /Size 6 >>");
    assert_eq!(
        pages(&bytes, true).unwrap(),
        [
            "Revenue by region\nRegion\t2025\t2026\nNorth\t1,240\t1,410\nSouth\t980\t1,105\nExport grew fastest."
        ]
    );
    // Not asked for, the cells are a space apart, as before.
    assert_eq!(
        pages(&bytes, false).unwrap(),
        ["Revenue by region\nRegion 2025 2026\nNorth 1,240 1,410\nSouth 980 1,105\nExport grew fastest."]
    );
}

/// One page of `content`, in Helvetica as F1.
fn page_of(content: &[u8]) -> Vec<u8> {
    let objects = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>", None),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", None),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
            None,
        ),
        (4, "<< /Length LEN >>", Some(content.to_vec())),
        (5, "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>", None),
    ];
    pdf(&objects, "<< /Root 1 0 R /Size 6 >>")
}

#[test]
fn text_placed_by_moving_the_page_under_it_reads_line_by_line() {
    // As a Mac writes a PDF: each line and each cell drawn where `cm` moves the page to, the text matrix the same.
    let content = b"q 1 0 0 1 5 702 cm BT 18 0 0 18 0 0 Tm /F1 1 Tf [(Annual) 0.2 ( report)] TJ ET Q \
                    q 1 0 0 1 5 671 cm BT 12 0 0 12 0 0 Tm /F1 1 Tf (Revenue grew.) Tj ET Q \
                    q 1 0 0 1 5 640 cm BT 12 0 0 12 0 0 Tm /F1 1 Tf (Region) Tj ET Q \
                    q 1 0 0 1 200 640 cm BT 12 0 0 12 0 0 Tm /F1 1 Tf (2026) Tj ET Q \
                    q 1 0 0 1 5 620 cm BT /F1 12 Tf (No text matrix) Tj ET Q \
                    BT /F1 1 Tf 11 0 0 11 72 600 Tm (Name) Tj 10 0 Td (Total) Tj 0 -1.4 Td (Ana) Tj 10 0 Td (40) Tj ET";
    let bytes = page_of(content);
    assert_eq!(
        pages(&bytes, false).unwrap(),
        ["Annual report\nRevenue grew.\nRegion 2026\nNo text matrix\nName Total\nAna 40"]
    );
    assert_eq!(
        pages(&bytes, true).unwrap(),
        ["Annual report\nRevenue grew.\nRegion\t2026\nNo text matrix\nName\tTotal\nAna\t40"]
    );
}

#[test]
fn saved_states_past_the_limit_are_counted_and_put_back() {
    let mut content = "q ".repeat(100);
    content.push_str("1 0 0 1 0 -100 cm BT /F1 12 Tf 1 0 0 1 72 700 Tm (low) Tj ET ");
    content.push_str(&"Q ".repeat(100));
    content.push_str("BT /F1 12 Tf 1 0 0 1 200 600 Tm (back) Tj ET");
    // Put back by every Q, the second string is on the line the first is on (700 - 100 = 600).
    assert_eq!(pages(&page_of(content.as_bytes()), false).unwrap(), ["low back"]);
}

#[test]
fn a_fonts_own_widths_say_where_a_string_ends() {
    // Narrow glyphs, in a simple font and a composite one: they end well before the next cell.
    let widths = format!("[{}]", vec!["250"; 95].join(" "));
    let content = b"BT /F1 10 Tf 1 0 0 1 72 700 Tm (iiiiiiiiiiiiiiiiiiii) Tj 1 0 0 1 150 700 Tm (next) Tj ET \
                    BT /F2 10 Tf 1 0 0 1 72 680 Tm <000100020003000100020003000100020003000100020003> Tj 1 0 0 1 150 680 Tm <0003> Tj ET";
    let cmap = b"/CIDInit /ProcSet findresource begin 1 begincodespacerange <0000> <FFFF> endcodespacerange \
                 1 beginbfrange <0001> <0003> <0069> endbfrange end";
    let simple = format!(
        "<< /Type /Font /Subtype /TrueType /BaseFont /Narrow /FirstChar 32 /LastChar 126 /Widths {widths} >>"
    );
    let objects = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>".to_owned(), None),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(), None),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /Contents 4 0 R /Resources << /Font << /F1 5 0 R /F2 6 0 R >> >> >>"
                .to_owned(),
            None,
        ),
        (4, "<< /Length LEN >>".to_owned(), Some(content.to_vec())),
        (5, simple, None),
        (
            6,
            "<< /Type /Font /Subtype /Type0 /BaseFont /N /Encoding /Identity-H /DescendantFonts [7 0 R] /ToUnicode 8 0 R >>"
                .to_owned(),
            None,
        ),
        (7, "<< /Type /Font /Subtype /CIDFontType2 /DW 1000 /W 9 0 R >>".to_owned(), None),
        (8, "<< /Length LEN >>".to_owned(), Some(cmap.to_vec())),
        (9, "[1 [250 250] 3 3 250]".to_owned(), None),
    ];
    let objects: Vec<(u32, &str, Option<Vec<u8>>)> = objects
        .iter()
        .map(|(n, d, s)| (*n, d.as_str(), s.clone()))
        .collect();
    let bytes = pdf(&objects, "<< /Root 1 0 R /Size 10 >>");
    // Guessed, both strings would end past 150, where the next cell starts.
    assert_eq!(
        pages(&bytes, true).unwrap(),
        ["iiiiiiiiiiiiiiiiiiii\tnext\nijkijkijkijk\tk"]
    );
}
