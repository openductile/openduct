// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Word documents (DOCX): the body's text, a paragraph a line - a table's cells apart by tabs, its rows a line each -
//! tabs and line breaks as written, and the title the document was given. Text deleted with changes tracked, field
//! codes and a text box's stand-in copy are left out, as Word shows them.

use super::xml::{Event, Reader, attribute};
use super::zip::Archive;

const NOT_WORD: &str = "not a Word document (DOCX), or a damaged one";

/// Where the document's body is: as its package says, or where Word keeps it.
fn body_part(archive: &Archive<'_>) -> Result<String, String> {
    let rels = archive.read("_rels/.rels")?.unwrap_or_default();
    let rels = String::from_utf8_lossy(&rels);
    let mut reader = Reader::new(&rels);
    while let Some(event) = reader.next_event() {
        if let Event::Open {
            name: "Relationship",
            attributes,
            ..
        } = event
        {
            let main = attribute(&attributes, "Type").is_some_and(|t| t.ends_with("/officeDocument"));
            if let (true, Some(target)) = (main, attribute(&attributes, "Target")) {
                return Ok(target.trim_start_matches('/').to_owned());
            }
        }
    }
    Ok("word/document.xml".to_owned())
}

/// Where the reader is in the body.
#[derive(Default)]
struct Place {
    run: usize,
    text: usize,
    cell: usize,
    /// A text box's copy for programs that cannot show it: its text is there twice.
    stand_in: usize,
}

/// The text of a document's body.
fn body_text(xml: &str) -> String {
    let mut out = String::new();
    let mut at = Place::default();
    let mut reader = Reader::new(xml);
    while let Some(event) = reader.next_event() {
        match event {
            Event::Open {
                name: "Fallback",
                empty: false,
                ..
            } => at.stand_in += 1,
            Event::Close("Fallback") => at.stand_in = at.stand_in.saturating_sub(1),
            _ if at.stand_in > 0 => {}
            Event::Open {
                name: "r",
                empty: false,
                ..
            } => at.run += 1,
            Event::Close("r") => at.run = at.run.saturating_sub(1),
            Event::Open {
                name: "t",
                empty: false,
                ..
            } => at.text += 1,
            Event::Close("t") => at.text = at.text.saturating_sub(1),
            Event::Text(t) if at.text > 0 => out.push_str(&t),
            Event::Open { name: "tab", .. } if at.run > 0 => out.push('\t'),
            Event::Open {
                name: "br" | "cr", ..
            } if at.run > 0 => out.push('\n'),
            Event::Open {
                name: "noBreakHyphen",
                ..
            } if at.run > 0 => out.push('-'),
            Event::Close("p")
            | Event::Open {
                name: "p",
                empty: true,
                ..
            } => {
                out.push(if at.cell > 0 { ' ' } else { '\n' });
            }
            Event::Open {
                name: "tc",
                empty: false,
                ..
            } => at.cell += 1,
            Event::Close("tc") => {
                at.cell = at.cell.saturating_sub(1);
                let kept = out.trim_end_matches(' ').len();
                out.truncate(kept);
                out.push('\t');
            }
            Event::Close("tr") => {
                if out.ends_with('\t') {
                    out.pop();
                }
                out.push('\n');
            }
            _ => {}
        }
    }
    let kept = out.trim_end().len();
    out.truncate(kept);
    out
}

/// The title the document's properties give, if any.
fn title(archive: &Archive<'_>) -> Result<String, String> {
    let Some(core) = archive.read("docProps/core.xml")? else {
        return Ok(String::new());
    };
    let core = String::from_utf8_lossy(&core);
    let mut reader = Reader::new(&core);
    let (mut inside, mut title) = (false, String::new());
    while let Some(event) = reader.next_event() {
        match event {
            Event::Open {
                name: "title",
                empty: false,
                ..
            } => inside = true,
            Event::Close("title") => inside = false,
            Event::Text(t) if inside => title.push_str(&t),
            _ => {}
        }
    }
    Ok(title.trim().to_owned())
}

/// A Word document's text and its title.
pub(super) fn read(bytes: &[u8]) -> Result<(String, String), String> {
    let archive = Archive::open(bytes).map_err(|_| NOT_WORD.to_owned())?;
    let part = body_part(&archive)?;
    let body = archive.read(&part)?.ok_or(NOT_WORD)?;
    Ok((body_text(&String::from_utf8_lossy(&body)), title(&archive)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";

    #[test]
    fn the_body_reads_as_word_shows_it() {
        let body = format!(
            "<w:document {W}><w:body>\
             <w:p><w:pPr><w:tabs><w:tab w:val=\"left\" w:pos=\"720\"/></w:tabs></w:pPr>\
             <w:r><w:t>Order</w:t></w:r><w:r><w:tab/><w:t xml:space=\"preserve\"> A-1 &amp; A-2</w:t></w:r></w:p>\
             <w:p><w:r><w:t>Kept</w:t></w:r><w:del><w:r><w:delText> deleted</w:delText></w:r></w:del>\
             <w:ins><w:r><w:t> added</w:t></w:r></w:ins><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r>\
             <w:r><w:instrText> PAGE </w:instrText></w:r><w:r><w:t>1</w:t></w:r><w:r><w:br/><w:t>next</w:t></w:r></w:p>\
             <w:p/>\
             <w:tbl><w:tr><w:tc><w:p><w:r><w:t>id</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>total</w:t></w:r></w:p>\
             </w:tc></w:tr><w:tr><w:tc><w:p><w:r><w:t>A-1</w:t></w:r></w:p><w:p><w:r><w:t>two lines</w:t></w:r></w:p>\
             </w:tc><w:tc><w:p><w:r><w:t>12.50</w:t></w:r></w:p></w:tc></w:tr></w:tbl>\
             <w:p><w:r><mc:AlternateContent><mc:Choice><w:drawing><w:txbxContent><w:p><w:r><w:t>In a box</w:t></w:r>\
             </w:p></w:txbxContent></w:drawing></mc:Choice><mc:Fallback><w:pict><w:txbxContent><w:p><w:r>\
             <w:t>In a box</w:t></w:r></w:p></w:txbxContent></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>\
             <w:p><w:r><w:t>Grüße 東京 non</w:t><w:noBreakHyphen/><w:t>stop</w:t></w:r></w:p>\
             <w:sectPr/></w:body></w:document>"
        );
        assert_eq!(
            body_text(&body),
            "Order\t A-1 & A-2\nKept added1\nnext\n\nid\ttotal\nA-1 two lines\t12.50\nIn a box\n\n\
             Grüße 東京 non-stop"
        );
    }

    #[test]
    fn a_document_s_text_and_title_and_what_is_not_one() {
        let rels = "<Relationships><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/\
                    officeDocument/2006/relationships/officeDocument\" Target=\"/word/main.xml\"/></Relationships>";
        let core = "<cp:coreProperties><dc:title>Quarterly &amp; more</dc:title></cp:coreProperties>";
        let docx = super::super::zip::write(&[
            ("_rels/.rels", rels.as_bytes().to_vec()),
            ("docProps/core.xml", core.as_bytes().to_vec()),
            (
                "word/main.xml",
                format!(
                    "<w:document {W}><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p></w:body></w:document>"
                )
                .into_bytes(),
            ),
        ])
        .unwrap();
        assert_eq!(
            read(&docx).unwrap(),
            ("Hello".to_owned(), "Quarterly & more".to_owned())
        );
        assert!(
            read(b"PK not really")
                .unwrap_err()
                .contains("not a Word document")
        );
        let sheet = super::super::zip::write(&[("xl/workbook.xml", b"<workbook/>".to_vec())]).unwrap();
        assert!(read(&sheet).unwrap_err().contains("not a Word document"));
    }
}
