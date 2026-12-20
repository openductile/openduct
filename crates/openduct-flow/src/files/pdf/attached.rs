// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The files a PDF carries: those its catalog names in its embedded files (`/Names /EmbeddedFiles`) and its associated
//! files (`/AF`, where PDF/A-3 - and so Factur-X and ZUGFeRD - put an invoice's XML), each with its name, what it is
//! to the document (`/AFRelationship`), its media type and its bytes. Read with the same bounds as a PDF's text: a
//! protected PDF is refused, its streams unpack to 64 MiB in all, and a file is at most 10 MiB.

use std::collections::HashSet;

use super::Document;
use super::lex::Object;

/// The most files read from one PDF.
pub(crate) const MAX_ATTACHED: usize = 50;
/// The deepest a name tree is walked.
const MAX_TREE_DEPTH: usize = 16;

/// A file a PDF carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attached {
    /// Its name, without any folder before it.
    pub(crate) name: String,
    /// What it is to the document: `Data`, `Alternative`, `Source`, `Supplement`, `Unspecified` - when it says.
    pub(crate) relationship: Option<String>,
    /// Its media type, when the PDF says (`text/xml`).
    pub(crate) media_type: Option<String>,
    pub(crate) bytes: Vec<u8>,
}

/// A PDF's text string: UTF-16 with its byte-order mark, UTF-8 with its own, or PDFDocEncoding (read as Latin-1,
/// which it is for every letter a file name uses).
fn text_string(raw: &[u8]) -> String {
    if let Some(utf16) = raw.strip_prefix(&[0xfe, 0xff]) {
        let units: Vec<u16> = utf16
            .chunks(2)
            .map(|p| u16::from_be_bytes([p.first().copied().unwrap_or(0), p.get(1).copied().unwrap_or(0)]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(utf8) = raw.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(utf8).into_owned();
    }
    raw.iter().map(|b| char::from(*b)).collect()
}

/// A name as a file's: what follows the last folder, without characters that cannot be in one.
fn file_name(given: &str) -> String {
    let last = given.rsplit(['/', '\\']).next().unwrap_or_default();
    last.chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .to_owned()
}

impl Document<'_> {
    /// The file specifications of a name tree's leaves, in order (`/Names [key spec key spec ...]`, `/Kids`).
    fn name_tree(&self, node: &Object, depth: usize, seen: &mut HashSet<u32>, out: &mut Vec<Object>) {
        if depth > MAX_TREE_DEPTH || out.len() >= MAX_ATTACHED {
            return;
        }
        if let Object::Ref(n) = node
            && !seen.insert(*n)
        {
            return;
        }
        let dict = self.resolve(node);
        if let Some(Object::Array(pairs)) = dict.get(b"Names").map(|n| self.resolve(n)) {
            out.extend(pairs.iter().skip(1).step_by(2).cloned());
        }
        if let Some(Object::Array(kids)) = dict.get(b"Kids").map(|k| self.resolve(k)) {
            for kid in &kids {
                self.name_tree(kid, depth + 1, seen, out);
            }
        }
    }
}

/// The files a PDF carries, each once (its associated files first, then its embedded files), at most
/// [`MAX_ATTACHED`]. A file whose bytes cannot be read is left out; a PDF that cannot be read at all is an error.
pub(crate) fn attached(bytes: &[u8]) -> Result<Vec<Attached>, String> {
    let mut doc = Document::open(bytes)?;
    let Some(root) = doc.root() else {
        return Err(super::BROKEN.to_owned());
    };
    let mut specs: Vec<Object> = Vec::new();
    if let Some(Object::Array(list)) = root.get(b"AF").map(|a| doc.resolve(a)) {
        specs.extend(list);
    }
    if let Some(tree) = root
        .get(b"Names")
        .map(|n| doc.resolve(n))
        .and_then(|names| names.get(b"EmbeddedFiles").cloned())
    {
        doc.name_tree(&tree, 0, &mut HashSet::new(), &mut specs);
    }
    let mut out = Vec::new();
    let mut streams = HashSet::new();
    for spec in specs {
        if out.len() >= MAX_ATTACHED {
            break;
        }
        let spec = doc.resolve(&spec);
        let Some(files) = spec.get(b"EF").map(|f| doc.resolve(f)) else {
            continue;
        };
        let Some(Object::Ref(stream)) = files.get(b"UF").or_else(|| files.get(b"F")).cloned() else {
            continue;
        };
        if !streams.insert(stream) {
            continue;
        }
        let name = [b"UF".as_slice(), b"F"]
            .iter()
            .find_map(|k| match spec.get(k).map(|v| doc.resolve(v)) {
                Some(Object::String(s)) => Some(file_name(&text_string(&s))),
                _ => None,
            })
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "attachment".to_owned());
        let media_type = doc
            .objects
            .get(&stream)
            .and_then(|h| h.object.get(b"Subtype"))
            .and_then(Object::name)
            .map(|n| String::from_utf8_lossy(n).to_ascii_lowercase());
        let relationship = spec
            .get(b"AFRelationship")
            .and_then(Object::name)
            .map(|n| String::from_utf8_lossy(n).into_owned());
        let Some(bytes) = doc.stream_of(stream) else {
            continue;
        };
        if bytes.len() > crate::files::MAX_FILE {
            return Err(format!(
                "the PDF carries a file of more than {} bytes ({name})",
                crate::files::MAX_FILE
            ));
        }
        out.push(Attached {
            name,
            relationship,
            media_type,
            bytes,
        });
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn names_read_as_a_pdf_writes_them() {
        assert_eq!(text_string(b"factur-x.xml"), "factur-x.xml");
        assert_eq!(
            text_string(&[0xfe, 0xff, 0, b'x', 0, b'.', 0, b'x', 0, b'm', 0, b'l']),
            "x.xml"
        );
        assert_eq!(text_string(&[0xef, 0xbb, 0xbf, b'a']), "a");
        assert_eq!(text_string(&[0xe9]), "\u{e9}");
        assert_eq!(file_name("C:\\in\\factur-x.xml"), "factur-x.xml");
        assert_eq!(file_name("../../etc/passwd"), "passwd");
        assert_eq!(file_name("a\u{0}b"), "ab");
    }
}
