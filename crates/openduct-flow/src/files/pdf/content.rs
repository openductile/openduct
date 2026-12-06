// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A page's content read for its text: the strings each text operator shows, in the font set at the time, with a
//! new line where the text moves down and a space where it moves along - and the text of the forms it draws. Asked
//! for columns, a wide gap along a line (a table's next cell) is a tab instead of a space.

use std::collections::HashMap;

use super::Document;
use super::fonts::{Font, font};
use super::lex::{Lexer, Object, white};
use super::place::{COLUMN_GAP, Move, Place};

/// How deep forms are drawn inside forms.
const MAX_FORMS: usize = 8;
/// A move along a line, in thousandths of the font's size, that is a space between words.
const WORD_GAP: f64 = 200.0;
/// Reads pages' content, keeping the fonts it has read.
#[derive(Debug, Default)]
pub(super) struct Reader {
    fonts: HashMap<u32, Font>,
    /// A wide gap along a line is a tab (a table's columns kept apart).
    pub(super) columns: bool,
}

fn newline(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

fn space(out: &mut String) {
    if !out.is_empty() && !out.ends_with([' ', '\n', '\t']) {
        out.push(' ');
    }
}

fn tab(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with(['\n', '\t']) {
        out.push('\t');
    }
}

/// Shows a string in a font, and says how many characters it added and how wide it is (when the font says).
fn show(font: &Font, bytes: &[u8], out: &mut String) -> (usize, Option<f64>) {
    let before = out.len();
    font.text(bytes, out);
    let chars = out.get(before..).map_or(0, |added| added.chars().count());
    (chars, font.width(bytes))
}

/// An object resolved, and - a dictionary - each of its values resolved too.
fn deep(doc: &mut Document<'_>, value: &Object) -> Object {
    match doc.resolve(value) {
        Object::Dict(inner) => Object::Dict(inner.iter().map(|(k, v)| (k.clone(), doc.resolve(v))).collect()),
        other => other,
    }
}

impl Reader {
    /// The font a resource name sets, read once per font.
    fn font_of(&mut self, doc: &mut Document<'_>, resources: &Object, name: &[u8]) -> Font {
        let fonts = doc.resolve(resources.get(b"Font").unwrap_or(&Object::Null));
        let Some(reference) = fonts.get(name).cloned() else {
            return Font::plain();
        };
        if let Object::Ref(n) = reference
            && let Some(f) = self.fonts.get(&n)
        {
            return f.clone();
        }
        let dict = doc.resolve(&reference);
        let mut fields = Vec::new();
        if let Object::Dict(given) = &dict {
            for (key, value) in given {
                let value = match key.as_slice() {
                    // Kept a reference, so its stream can be read.
                    b"ToUnicode" => value.clone(),
                    // An encoding's dictionary, its values followed too.
                    b"Encoding" => deep(doc, value),
                    // The descendant font, with its widths.
                    b"DescendantFonts" => match doc.resolve(value) {
                        Object::Array(list) => {
                            Object::Array(list.iter().take(1).map(|d| deep(doc, d)).collect())
                        }
                        other => other,
                    },
                    _ => doc.resolve(value),
                };
                fields.push((key.clone(), value));
            }
        }
        let found = font(&Object::Dict(fields), &mut |o: &Object| doc.stream(o));
        if let Object::Ref(n) = reference {
            self.fonts.insert(n, found.clone());
        }
        found
    }

    /// The text a content stream shows, added to `out`.
    pub(super) fn run(
        &mut self,
        doc: &mut Document<'_>,
        bytes: &[u8],
        resources: &Object,
        out: &mut String,
        depth: usize,
    ) {
        if depth > MAX_FORMS {
            return;
        }
        let mut lexer = Lexer::new(bytes, 0, false);
        let mut operands: Vec<Object> = Vec::new();
        let mut current = Font::plain();
        let mut place = Place::new();
        let columns = self.columns;
        // A move along the line: a tab when it leaves a column's gap (and columns are asked for), else a space.
        let along = |place: &Place, out: &mut String| {
            if columns && place.wide_gap() {
                tab(out);
            } else {
                space(out);
            }
        };
        let moved = |found: Move, place: &Place, out: &mut String| match found {
            Move::Down => newline(out),
            Move::Along => along(place, out),
            Move::First => {}
        };
        // A string shown: on a new line first when it is lower or higher on the page than the last one.
        let shows = |place: &mut Place, font: &Font, s: &[u8], out: &mut String| {
            if place.lower() {
                newline(out);
            }
            let (chars, width) = show(font, s, out);
            place.shown(chars, width);
        };
        while let Some(object) = lexer.object() {
            if out.len() > super::MAX_TEXT {
                return;
            }
            let Object::Word(op) = object else {
                operands.push(object);
                continue;
            };
            let number = |i: usize| operands.get(i).and_then(Object::number).unwrap_or(0.0);
            let matrix = || [number(0), number(1), number(2), number(3), number(4), number(5)];
            match op.as_slice() {
                b"q" => place.save(),
                b"Q" => place.restore(),
                b"cm" => place.transform(matrix()),
                b"BT" => place.begin(),
                b"TL" => place.set_leading(number(0)),
                b"Tf" => {
                    if let Some(name) = operands.first().and_then(Object::name) {
                        current = self.font_of(doc, resources, name);
                    }
                    place.size = number(1);
                }
                b"Td" | b"TD" => {
                    let (x, y) = (number(0), number(1));
                    if op.as_slice() == b"TD" {
                        place.set_leading(-y);
                    }
                    let found = place.move_line(x, y);
                    moved(found, &place, out);
                }
                b"Tm" => {
                    let found = place.set_matrix(matrix());
                    moved(found, &place, out);
                }
                b"T*" => {
                    place.next_line();
                    newline(out);
                }
                b"Tj" => {
                    if let Some(Object::String(s)) = operands.first() {
                        shows(&mut place, &current, s, out);
                    }
                }
                b"'" | b"\"" => {
                    place.next_line();
                    newline(out);
                    if let Some(Object::String(s)) = operands.last() {
                        shows(&mut place, &current, s, out);
                    }
                }
                b"TJ" => {
                    if let Some(Object::Array(parts)) = operands.first() {
                        for part in parts {
                            match part {
                                Object::String(s) => shows(&mut place, &current, s, out),
                                Object::Number(n) => {
                                    place.kern(*n);
                                    if *n <= -COLUMN_GAP * 1000.0 && columns {
                                        tab(out);
                                    } else if *n < -WORD_GAP {
                                        space(out);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                b"Do" => {
                    if let Some(name) = operands.first().and_then(Object::name) {
                        self.form(doc, resources, name, out, depth);
                    }
                }
                b"BI" => skip_image(&mut lexer),
                _ => {}
            }
            operands.clear();
        }
    }

    /// A form drawn on the page (`Do`): its own content read, with its own resources (or the page's).
    fn form(
        &mut self,
        doc: &mut Document<'_>,
        resources: &Object,
        name: &[u8],
        out: &mut String,
        depth: usize,
    ) {
        let objects = doc.resolve(resources.get(b"XObject").unwrap_or(&Object::Null));
        let Some(reference) = objects.get(name).cloned() else {
            return;
        };
        let dict = doc.resolve(&reference);
        if dict.get(b"Subtype").and_then(Object::name) != Some(b"Form") {
            return;
        }
        let Some(bytes) = doc.stream(&reference) else {
            return;
        };
        let own = dict
            .get(b"Resources")
            .map_or_else(|| resources.clone(), |r| doc.resolve(r));
        newline(out);
        self.run(doc, &bytes, &own, out, depth + 1);
    }
}

/// An inline image (`BI ... ID <bytes> EI`) passed over: its bytes are not content.
fn skip_image(lexer: &mut Lexer<'_>) {
    let bytes = lexer.bytes;
    let Some(id) = memchr::memmem::find(bytes.get(lexer.at..).unwrap_or_default(), b"ID") else {
        lexer.at = bytes.len();
        return;
    };
    let mut at = lexer.at + id + 2;
    loop {
        let Some(found) = memchr::memmem::find(bytes.get(at..).unwrap_or_default(), b"EI") else {
            lexer.at = bytes.len();
            return;
        };
        let end = at + found;
        let before = end.checked_sub(1).and_then(|i| bytes.get(i));
        let after = bytes.get(end + 2);
        if before.is_some_and(|b| white(*b)) && after.is_none_or(|b| white(*b)) {
            lexer.at = end + 2;
            return;
        }
        at = end + 2;
    }
}
