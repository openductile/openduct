// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! RTF documents: their text read - paragraphs a line each, a table's cells apart by tabs, characters however they
//! are written (`\'e9`, `\u233`, Windows Latin bytes) - with fonts, colours, styles, document details, pictures,
//! headers, footers and field codes left out, as a word processor does not show them. And text written as RTF, every
//! character kept.

/// The deepest groups are nested in a document read.
const MAX_DEPTH: usize = 1_000;

/// Destinations whose text is not the document's.
const HIDDEN: &[&str] = &[
    "author",
    "bkmkend",
    "bkmkstart",
    "colortbl",
    "colorschememapping",
    "comment",
    "datastore",
    "docvar",
    "falt",
    "filetbl",
    "fldinst",
    "fonttbl",
    "footer",
    "footerf",
    "footerl",
    "footerr",
    "footnote",
    "generator",
    "header",
    "headerf",
    "headerl",
    "headerr",
    "info",
    "keywords",
    "latentstyles",
    "listoverridetable",
    "listtable",
    "mmathPr",
    "nonshppict",
    "object",
    "operator",
    "pgdsctbl",
    "pict",
    "private",
    "revtbl",
    "rsidtbl",
    "shpinst",
    "stylesheet",
    "subject",
    "template",
    "themedata",
    "title",
    "xe",
    "xmlnstbl",
];

/// Windows Latin (code page 1252) characters 0x80 to 0x9f; the rest are Latin-1's.
const WINDOWS_LATIN: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}',
    '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

fn windows_latin(b: u8) -> char {
    match b {
        0x80..=0x9f => WINDOWS_LATIN.get(usize::from(b - 0x80)).copied().unwrap_or('?'),
        _ => char::from(b),
    }
}

#[derive(Clone, Copy)]
struct Group {
    hidden: bool,
    /// How many characters stand in for a `\u` character after it.
    fallback: usize,
}

/// What has been read: the text, and what the next bytes are.
struct Text {
    out: String,
    /// Stand-in characters still to pass over after a `\u` character.
    skip: usize,
    /// The first half of a character beyond the 65,536 first, waiting for its second.
    high: Option<u16>,
}

impl Text {
    fn push(&mut self, c: char, group: Group) {
        if group.hidden {
            return;
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        self.out.push(c);
    }

    fn unit(&mut self, n: i32, group: Group) {
        self.skip = group.fallback;
        if group.hidden {
            return;
        }
        let unit = u16::try_from(if n < 0 { n + 65_536 } else { n }).unwrap_or(0xfffd);
        match (self.high.take(), unit) {
            (None, 0xd800..=0xdbff) => self.high = Some(unit),
            (Some(high), 0xdc00..=0xdfff) => {
                self.out
                    .extend(char::decode_utf16([high, unit]).map(|c| c.unwrap_or('\u{fffd}')));
            }
            // A line or paragraph separator is a new line, as in the rest of the text.
            (_, 0x2028 | 0x2029) => self.out.push('\n'),
            (_, unit) => self
                .out
                .extend(char::decode_utf16([unit]).map(|c| c.unwrap_or('\u{fffd}'))),
        }
    }

    fn word(&mut self, word: &str, group: Group) {
        if group.hidden {
            return;
        }
        let c = match word {
            "par" | "line" | "sect" | "page" => '\n',
            "tab" | "cell" => '\t',
            "row" => {
                if self.out.ends_with('\t') {
                    self.out.pop();
                }
                '\n'
            }
            "emdash" => '—',
            "endash" => '–',
            "bullet" => '•',
            "lquote" => '‘',
            "rquote" => '’',
            "ldblquote" => '“',
            "rdblquote" => '”',
            "emspace" | "enspace" | "qmspace" => ' ',
            _ => return,
        };
        self.out.push(c);
    }
}

/// A control word's name and number, from just after its backslash; and where it ends.
fn control(bytes: &[u8], mut at: usize) -> (&str, Option<i32>, usize) {
    let start = at;
    while at - start < 32 && bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
        at += 1;
    }
    let word = std::str::from_utf8(bytes.get(start..at).unwrap_or_default()).unwrap_or_default();
    let number_start = at;
    if bytes.get(at) == Some(&b'-') {
        at += 1;
    }
    while at - number_start < 11 && bytes.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    let number = std::str::from_utf8(bytes.get(number_start..at).unwrap_or_default())
        .ok()
        .and_then(|n| n.parse::<i32>().ok());
    if bytes.get(at) == Some(&b' ') {
        at += 1;
    }
    (word, number, at)
}

/// An RTF document's text.
pub(super) fn read(bytes: &[u8]) -> Result<String, String> {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .filter(|at| bytes.get(*at..*at + 5) == Some(b"{\\rtf"))
        .ok_or("not an RTF document: it does not start with {\\rtf")?;
    let mut groups: Vec<Group> = Vec::new();
    let mut group = Group {
        hidden: false,
        fallback: 1,
    };
    let mut text = Text {
        out: String::new(),
        skip: 0,
        high: None,
    };
    let mut first_in_group = false;
    let mut at = start;
    while let Some(&b) = bytes.get(at) {
        at += 1;
        let opened = std::mem::take(&mut first_in_group);
        match b {
            b'{' => {
                if groups.len() >= MAX_DEPTH {
                    return Err(format!("an RTF document nested more than {MAX_DEPTH} deep"));
                }
                groups.push(group);
                first_in_group = true;
            }
            b'}' => match groups.pop() {
                // The document's own group closed: what follows is not the document.
                Some(outer) if !groups.is_empty() => group = outer,
                _ => break,
            },
            b'\r' | b'\n' => {}
            b'\\' => match bytes.get(at) {
                Some(b'\'') => {
                    let hex = bytes
                        .get(at + 1..at + 3)
                        .and_then(|h| std::str::from_utf8(h).ok());
                    if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                        text.push(windows_latin(byte), group);
                    }
                    at += 3;
                }
                Some(b'*') => {
                    at += 1;
                    if opened {
                        group.hidden = true;
                    }
                }
                Some(&c @ (b'\\' | b'{' | b'}')) => {
                    text.push(char::from(c), group);
                    at += 1;
                }
                Some(b'~') => {
                    text.push('\u{a0}', group);
                    at += 1;
                }
                Some(b'_') => {
                    text.push('-', group);
                    at += 1;
                }
                Some(b'\r' | b'\n') => {
                    text.word("par", group);
                    at += 1;
                }
                Some(c) if c.is_ascii_alphabetic() => {
                    let (word, number, next) = control(bytes, at);
                    at = next;
                    match word {
                        "u" => {
                            if let Some(n) = number {
                                text.unit(n, group);
                            }
                        }
                        "uc" => group.fallback = usize::try_from(number.unwrap_or(1)).unwrap_or(1).min(8),
                        "bin" => at = at.saturating_add(usize::try_from(number.unwrap_or(0)).unwrap_or(0)),
                        w if HIDDEN.contains(&w) => group.hidden = true,
                        w => text.word(w, group),
                    }
                }
                // Any other symbol (an optional hyphen, a formula's mark) shows nothing.
                Some(_) => at += 1,
                None => {}
            },
            b => text.push(windows_latin(b), group),
        }
    }
    let kept = text.out.trim_end().len();
    text.out.truncate(kept);
    Ok(text.out)
}

/// Text as an RTF document: a line a paragraph, every character kept (beyond ASCII as `\u`, with `?` for programs
/// that cannot show it).
pub(super) fn write(text: &str) -> Vec<u8> {
    let mut out = String::from(
        "{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1{\\fonttbl{\\f0\\fswiss Helvetica;}}\\f0\\fs24\n",
    );
    for c in text.chars() {
        match c {
            '\\' | '{' | '}' => {
                out.push('\\');
                out.push(c);
            }
            '\n' => out.push_str("\\par\n"),
            '\t' => out.push_str("\\tab "),
            ' '..='~' => out.push(c),
            c if c.is_control() => {}
            c => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    #[allow(clippy::cast_possible_wrap)] // RTF writes a unit as a signed 16-bit number
                    out.push_str(&format!("\\u{}?", *unit as i16));
                }
            }
        }
    }
    out.push_str("}\n");
    out.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_processor_s_document_reads_as_it_shows() {
        let doc = br#"{\rtf1\ansi\ansicpg1252\deff0\uc1{\fonttbl{\f0\froman\fcharset0 Times New Roman;}{\f1 Arial;}}
{\colortbl;\red255\green0\blue0;}{\stylesheet{\s0 Normal;}}{\info{\title Secret title}{\author Ada}}
{\*\generator Some Writer 1.0;}{\*\unknownthing with text}\viewkind4\pard\f0\fs24 Caf\'e9 \ldblquote ok\rdblquote  \'93quoted\'94\par
\u26481?\u20140?\u8232? and \uc2\u-10179??\u-8550?? truck, \uc0\u233 t\u233\par
{\field{\*\fldinst{HYPERLINK "https://example.com"}}{\fldrslt{a link}}} and {\b bold}\line next\tab tabbed\par
{\pict\pngblip 89504e470d0a}{\header page header}text with \{braces\} and a \\ backslash, a\~b, non\_break, op\-tional\par
\trowd\cellx1000\cellx2000 id\cell total\cell\row A-1\cell 12.50\cell\row
\bin3 {}xafter binary\
new paragraph}trailing text never read"#;
        assert_eq!(
            read(doc).unwrap(),
            "Café “ok” “quoted”\n東京\n and 🚚 truck, été\na link and bold\nnext\ttabbed\n\
             text with {braces} and a \\ backslash, a\u{a0}b, non-break, optional\nid\ttotal\nA-1\t12.50\n\
             after binary\nnew paragraph"
        );
    }

    #[test]
    fn text_written_reads_back_and_what_is_not_rtf_is_refused() {
        let text = "Order {A-1} \\ paid\n\tGrüße, 東京 🚚 — “done”\n\nlast";
        let written = write(text);
        assert!(written.starts_with(b"{\\rtf1"));
        assert!(written.is_ascii());
        assert_eq!(read(&written).unwrap(), text);
        assert!(read(b"plain text").unwrap_err().contains("not an RTF document"));
        let deep = format!(
            "{{\\rtf1 {}x{}",
            "{".repeat(MAX_DEPTH + 1),
            "}".repeat(MAX_DEPTH + 1)
        );
        assert!(
            read(deep.as_bytes())
                .unwrap_err()
                .contains("nested more than 1000 deep")
        );
        // Cut short, or a \bin longer than the file: what was read is the text.
        assert_eq!(read(br"{\rtf1 half a docu").unwrap(), "half a docu");
        assert_eq!(read(br"{\rtf1 a\bin99999999 b}").unwrap(), "a");
        assert_eq!(read(br"{\rtf1 \'zz\u99999999999 x\'").unwrap(), "x");
    }
}
