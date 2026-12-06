// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where a page's text is on the page: the graphics state's matrix (moved by `cm`, saved by `q`, put back by `Q`)
//! and the text's own matrices (`Tm`, `Td`, `T*`, and the strings shown), so a line is told from the next however a
//! PDF writer places it - by moving the text, or by moving the page under it.

/// A matrix as a PDF writes one: `[a b c d e f]`.
pub(super) type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// How far apart two strings' heights may be on the same line, in the page's units.
const LINE_GAP: f64 = 0.5;
/// How many saved graphics states are kept; past this a `q` is counted, not kept, so a hostile page cannot grow it.
const MAX_SAVED: usize = 64;
/// A gap along a line, in the font's size, that is the next column of a table (when columns are asked for): where
/// the gap is known - the font gives its widths, or a `TJ` says it - and where the last string's end is guessed.
/// Words are a third of that apart, and loosely set ones less than all of it.
pub(super) const COLUMN_GAP: f64 = 1.0;
const GUESSED_COLUMN_GAP: f64 = 2.0;
/// How wide a character is taken to be, in the font's size, when its font gives no widths (the standard fonts need
/// not): where a string ends is then this guess - a little wide, so a long string is not split.
const CHAR_WIDTH: f64 = 0.55;

/// `m` applied first, then `n`.
fn times(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

/// `m` moved by `(x, y)` in its own units.
fn moved(x: f64, y: f64, m: &Matrix) -> Matrix {
    times(&[1.0, 0.0, 0.0, 1.0, x, y], m)
}

/// What a line break is decided on: where the text is, its font's size, and the last line and string.
#[derive(Debug)]
pub(super) struct Place {
    page: Matrix,
    saved: Vec<Matrix>,
    /// `q`s past `MAX_SAVED`, put back by `Q`s before anything saved is.
    unsaved: usize,
    /// The text line matrix and the text matrix.
    line: Matrix,
    text: Matrix,
    pub(super) size: f64,
    leading: f64,
    /// The height on the page of the line the text last moved to, and of the last string shown.
    line_y: Option<f64>,
    shown_y: Option<f64>,
    /// Where the last string shown is guessed to end along its line.
    end: Option<f64>,
    /// Whether that end is the font's own width, not a guess.
    end_known: bool,
}

/// Where a new move puts the text: on another line, along the same one, or nowhere known yet.
pub(super) enum Move {
    Down,
    Along,
    First,
}

impl Place {
    pub(super) fn new() -> Self {
        Self {
            page: IDENTITY,
            saved: Vec::new(),
            unsaved: 0,
            line: IDENTITY,
            text: IDENTITY,
            size: 0.0,
            leading: 0.0,
            line_y: None,
            shown_y: None,
            end: None,
            end_known: false,
        }
    }

    /// Where a matrix's origin is on the page.
    fn on_page(&self, m: &Matrix) -> (f64, f64) {
        let p = &self.page;
        (m[4] * p[0] + m[5] * p[2] + p[4], m[4] * p[1] + m[5] * p[3] + p[5])
    }

    /// The font's size on the page.
    fn em(&self) -> f64 {
        let m = times(&self.text, &self.page);
        let em = self.size.abs() * m[0].hypot(m[1]);
        if em > 0.0 { em } else { 10.0 }
    }

    pub(super) fn save(&mut self) {
        if self.saved.len() < MAX_SAVED {
            self.saved.push(self.page);
        } else {
            self.unsaved += 1;
        }
    }

    pub(super) fn restore(&mut self) {
        if self.unsaved > 0 {
            self.unsaved -= 1;
        } else if let Some(m) = self.saved.pop() {
            self.page = m;
        }
    }

    pub(super) fn transform(&mut self, m: Matrix) {
        self.page = times(&m, &self.page);
    }

    /// `BT`: the text starts where the page's matrix is.
    pub(super) fn begin(&mut self) {
        (self.line, self.text) = (IDENTITY, IDENTITY);
    }

    pub(super) fn set_leading(&mut self, leading: f64) {
        self.leading = leading;
    }

    /// `Td`: the line moved by `(x, y)` - says whether that is down a line (any move up or down) or along it.
    pub(super) fn move_line(&mut self, x: f64, y: f64) -> Move {
        self.line = moved(x, y, &self.line);
        self.text = self.line;
        self.line_y = Some(self.on_page(&self.line).1);
        if y.abs() > 0.01 {
            self.end = None;
            Move::Down
        } else if x > 0.0 {
            Move::Along
        } else {
            Move::First
        }
    }

    /// `T*`: down to the next line, by the leading.
    pub(super) fn next_line(&mut self) {
        let leading = self.leading;
        self.move_line(0.0, -leading);
    }

    /// `Tm`: the text placed - down a line when its height on the page is not the last line's.
    pub(super) fn set_matrix(&mut self, m: Matrix) -> Move {
        (self.line, self.text) = (m, m);
        let y = self.on_page(&m).1;
        let found = match self.line_y {
            Some(old) if (old - y).abs() > LINE_GAP => {
                self.end = None;
                Move::Down
            }
            Some(_) => Move::Along,
            None => Move::First,
        };
        self.line_y = Some(y);
        found
    }

    /// Whether the text, moved along its line, now leaves a column's gap after the last string.
    pub(super) fn wide_gap(&self) -> bool {
        let x = self.on_page(&self.text).0;
        let gap = if self.end_known {
            COLUMN_GAP
        } else {
            GUESSED_COLUMN_GAP
        };
        self.end.is_some_and(|end| x - end >= gap * self.em())
    }

    /// A string about to be shown: whether it is on another line than the last one shown, which a PDF that moves
    /// the page under its text (`cm`) says only by where it is.
    pub(super) fn lower(&mut self) -> bool {
        let y = self.on_page(&self.text).1;
        let other = self.shown_y.is_some_and(|old| (old - y).abs() > LINE_GAP);
        if other {
            self.end = None;
        }
        other
    }

    /// `chars` characters shown, `width` wide in thousandths of the font's size when the font says: the text moves
    /// on by that width, or by a guess at it.
    pub(super) fn shown(&mut self, chars: usize, width: Option<f64>) {
        if chars == 0 {
            return;
        }
        self.shown_y = Some(self.on_page(&self.text).1);
        #[allow(clippy::cast_precision_loss)] // a string's length
        let wide = width.map_or(chars as f64 * CHAR_WIDTH, |w| w / 1000.0);
        self.text = moved(wide * self.size, 0.0, &self.text);
        self.end = Some(self.on_page(&self.text).0);
        self.end_known = width.is_some();
    }

    /// A number in a `TJ` array: the next string moved back by it, in thousandths of the font's size.
    pub(super) fn kern(&mut self, n: f64) {
        self.text = moved(-n / 1000.0 * self.size, 0.0, &self.text);
    }
}
