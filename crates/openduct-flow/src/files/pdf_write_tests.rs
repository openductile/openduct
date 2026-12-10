// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! PDFs written, then read back with OpenDuct's own reader: what was written is what a reader finds, page by page.

use super::*;

fn read(bytes: &[u8]) -> Vec<String> {
    super::super::pdf::pages(bytes, false).unwrap()
}

fn all(bytes: &[u8]) -> String {
    read(bytes).join("\n")
}

#[test]
fn a_document_reads_back_as_written() {
    let pdf = document(
        "# Invoice A-1\n\nAcme Ltd\n1 High Street\n\nThank you for your order, **Café Rouge**.\n\n\
         - two boxes\n- one crate\n\n---\n\n| Item | Price |\n|---|---:|\n| Boxes | € 20.00 |\n| Crate | € 100.00 |\n\n\
         **Total: € 120.00**",
    )
    .unwrap();
    let text = all(&pdf);
    for wanted in [
        "Invoice A-1",
        "Acme Ltd",
        "1 High Street",
        "Café Rouge",
        "two boxes",
        "one crate",
        "Item",
        "Price",
        "Boxes",
        "€ 20.00",
        "€ 100.00",
        "Total: € 120.00",
    ] {
        assert!(text.contains(wanted), "{wanted:?} not in {text:?}");
    }
    // One page: no number at its foot.
    assert_eq!(read(&pdf).len(), 1);
    assert!(!text.contains("1 / 1"));
}

#[test]
fn the_file_is_whole() {
    let pdf = document("Hello").unwrap();
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    // The cross-reference table is where `startxref` says, and each object where the table says. (Found in the
    // bytes: the pages' drawing is compressed, so the file is not text.)
    let xref = pdf.windows(6).rposition(|w| w == b"\nxref\n").unwrap() + 1;
    let tail = std::str::from_utf8(&pdf[xref..]).unwrap();
    let start: usize = tail
        .split("startxref\n")
        .nth(1)
        .unwrap()
        .trim_end_matches("\n%%EOF\n")
        .parse()
        .unwrap();
    assert_eq!(start, xref);
    let entries: Vec<&str> = tail.lines().skip(3).take_while(|l| l.ends_with(" n ")).collect();
    assert_eq!(entries.len(), 7); // catalog, pages, two fonts, details, one page and its drawing
    for (i, entry) in entries.iter().enumerate() {
        let at: usize = entry[..10].parse().unwrap();
        assert!(
            pdf[at..].starts_with(format!("{} 0 obj\n", i + 1).as_bytes()),
            "object {}",
            i + 1
        );
    }
}

#[test]
fn long_text_runs_onto_numbered_pages() {
    let text: String = (1..=300)
        .map(|n| format!("Paragraph {n} of the report, long enough to fill a line or so.\n\n"))
        .collect();
    let pdf = document(&text).unwrap();
    let pages = read(&pdf);
    assert!(pages.len() >= 3, "{} pages", pages.len());
    let count = pages.len();
    for (i, page) in pages.iter().enumerate() {
        assert!(
            page.contains(&format!("{} / {count}", i + 1)),
            "page {} has no number: {page:?}",
            i + 1
        );
    }
    assert!(pages[0].contains("Paragraph 1 of"));
    assert!(pages[count - 1].contains("Paragraph 300 of"));
}

#[test]
fn a_table_from_rows_repeats_its_header_on_each_page() {
    let mut rows = vec![vec![
        "Order".to_owned(),
        "Customer".to_owned(),
        "Total".to_owned(),
    ]];
    rows.extend((1..=200).map(|n| vec![format!("A-{n}"), format!("Customer {n}"), format!("{n}.00")]));
    let pdf = table(rows, true).unwrap();
    let pages = read(&pdf);
    assert!(pages.len() >= 2);
    for page in &pages {
        assert!(
            page.contains("Order") && page.contains("Customer") && page.contains("Total"),
            "{page:?}"
        );
    }
    let text = pages.join("\n");
    assert!(text.contains("A-1") && text.contains("A-200") && text.contains("Customer 117"));
}

#[test]
fn letters_it_has_not_show_as_question_marks_and_the_rest_are_kept() {
    let text = all(&document("Tokyo 東京, naïve “quotes” – (a) \\ b").unwrap());
    assert!(text.contains("Tokyo ??,"), "{text:?}");
    assert!(text.contains("naïve"), "{text:?}");
    assert!(text.contains("(a) \\ b"), "{text:?}");
}

#[test]
fn a_word_wider_than_the_page_is_broken_across_lines() {
    let word = "x".repeat(600);
    let pdf = document(&word).unwrap();
    let text: String = all(&pdf).chars().filter(|c| *c == 'x').collect();
    assert_eq!(text.len(), 600);
    let lines = wrap(&runs(&word, Font::Regular), BODY, ROOM);
    assert!(lines.len() > 1);
    assert!(lines.iter().all(|l| l.width <= ROOM + 0.01));
}

#[test]
fn lines_break_at_spaces_and_keep_their_fonts() {
    let lines = wrap(&runs("one **two** three", Font::Regular), BODY, ROOM);
    assert_eq!(lines.len(), 1);
    let fonts: Vec<(Font, &str)> = lines[0].pieces.iter().map(|(f, t)| (*f, t.as_str())).collect();
    assert_eq!(
        fonts,
        [
            (Font::Regular, "one"),
            (Font::Bold, " two"),
            (Font::Regular, " three")
        ]
    );
    let narrow = wrap(
        &runs("alpha beta gamma delta", Font::Regular),
        BODY,
        measure("gamma delta", Font::Regular, BODY).max(measure("alpha beta", Font::Regular, BODY)) + 1.0,
    );
    let said: Vec<String> = narrow
        .iter()
        .map(|l| l.pieces.iter().map(|p| p.1.as_str()).collect::<String>())
        .collect();
    assert_eq!(said, ["alpha beta", "gamma delta"]);
}

#[test]
fn a_list_ends_with_the_space_a_paragraph_ends_with() {
    // Where each line's baseline is, down the page: from the page's drawing.
    let baselines = |text: &str| -> Vec<f32> {
        laid_out(text).unwrap().pages[0]
            .iter()
            .filter_map(|d| match d {
                Draw::Text { y, runs, .. }
                    if runs.iter().any(|(_, t)| t.chars().any(char::is_alphabetic)) =>
                {
                    Some(*y)
                }
                _ => None,
            })
            .collect()
    };
    let after_paragraph = baselines("One\n\nTwo");
    let after_list = baselines("- One\n\nTwo");
    assert_eq!(
        after_paragraph[0] - after_paragraph[1],
        after_list[0] - after_list[1]
    );
}

#[test]
fn its_text_is_read_into_blocks() {
    let read = blocks(
        "# Title\n## Part\nline one\nline two\n\n- a\n  - b\n2. c\n***\n| A | B |\n|:--|--:|\n| 1 | 2 |\n#nohash",
    );
    let said: Vec<String> = read
        .iter()
        .map(|b| match b {
            Block::Heading(l, t) => format!("h{l} {t}"),
            Block::Paragraph(lines) => format!("p {}", lines.join("/")),
            Block::Item { depth, mark, text } => format!("i{depth} {mark} {text}"),
            Block::Rule => "rule".to_owned(),
            Block::Table(t) => format!("t {:?} {} {:?}", t.rows, t.header, t.right),
        })
        .collect();
    assert_eq!(
        said,
        [
            "h1 Title",
            "h2 Part",
            "p line one/line two",
            "i0 • a",
            "i1 • b",
            "i0 2. c",
            "rule",
            "t [[\"A\", \"B\"], [\"1\", \"2\"]] true [false, true]",
            "p #nohash",
        ]
    );
}

#[test]
fn it_is_bounded() {
    let big = "a".repeat(MAX_TEXT + 1);
    assert!(document(&big).unwrap_err().contains("at most 2 MiB"));
    let wide = vec![vec!["x".to_owned(); 1_000]; 201];
    assert!(table(wide, false).unwrap_err().contains("at most 200000 cells"));
}
