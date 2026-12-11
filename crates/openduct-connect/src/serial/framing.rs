// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Bytes from a serial line cut into frames: by a delimiter (lines), by a fixed length, or by a quiet gap between
//! them. What is held while a frame is not yet whole is at most `max` bytes: a longer frame is dropped, and its
//! size said, so a device sending something else than was set up never grows memory.

use std::time::Duration;

/// How frames are told apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Framing {
    /// Each frame ends with these bytes, which are not part of it.
    Line(Vec<u8>),
    /// Each frame is this many bytes.
    Length(usize),
    /// A frame ends when the line has been quiet this long.
    Gap(Duration),
}

/// What a run of bytes gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece {
    Frame(Vec<u8>),
    /// A frame longer than the most held, dropped: how many bytes it had.
    Dropped(usize),
}

#[derive(Debug)]
pub(crate) struct Framer {
    framing: Framing,
    max: usize,
    held: Vec<u8>,
    /// Bytes dropped of a frame that grew past `max`, until it ends.
    dropping: Option<usize>,
}

impl Framer {
    pub(crate) fn new(framing: Framing, max: usize) -> Self {
        Self {
            framing,
            max,
            held: Vec::new(),
            dropping: None,
        }
    }

    /// Whether part of a frame is held (a gap then ends it).
    pub(crate) fn holding(&self) -> bool {
        !self.held.is_empty() || self.dropping.is_some()
    }

    /// The gap that ends a frame, when frames are told apart by one.
    pub(crate) fn gap(&self) -> Option<Duration> {
        match self.framing {
            Framing::Gap(gap) => Some(gap),
            Framing::Line(_) | Framing::Length(_) => None,
        }
    }

    /// Take `bytes` in; the frames they finish, in order.
    pub(crate) fn push(&mut self, bytes: &[u8], out: &mut Vec<Piece>) {
        match &self.framing {
            Framing::Line(delimiter) => {
                let delimiter = delimiter.clone();
                self.lines(bytes, &delimiter, out);
            }
            Framing::Length(n) => {
                let n = *n;
                let mut rest = bytes;
                while !rest.is_empty() {
                    let take = (n - self.held.len()).min(rest.len());
                    let (now, later) = rest.split_at(take);
                    self.held.extend_from_slice(now);
                    rest = later;
                    if self.held.len() == n {
                        out.push(Piece::Frame(std::mem::take(&mut self.held)));
                    }
                }
            }
            Framing::Gap(_) => self.hold(bytes),
        }
    }

    /// The line has been quiet for the gap: what is held is a frame.
    pub(crate) fn quiet(&mut self, out: &mut Vec<Piece>) {
        if let Some(n) = self.dropping.take() {
            out.push(Piece::Dropped(n));
        } else if !self.held.is_empty() {
            out.push(Piece::Frame(std::mem::take(&mut self.held)));
        }
    }

    /// Bytes held towards a frame, or counted as dropped once it is longer than the most held.
    fn hold(&mut self, bytes: &[u8]) {
        if let Some(n) = self.dropping.as_mut() {
            *n += bytes.len();
            return;
        }
        if self.held.len() + bytes.len() > self.max {
            self.dropping = Some(self.held.len() + bytes.len());
            self.held = Vec::new();
            return;
        }
        self.held.extend_from_slice(bytes);
    }

    /// Byte by byte, so a delimiter split between two reads is found. While a frame too long is dropped, the last
    /// bytes that could begin the delimiter are kept to look at.
    fn lines(&mut self, bytes: &[u8], delimiter: &[u8], out: &mut Vec<Piece>) {
        let d = delimiter.len();
        for &b in bytes {
            self.held.push(b);
            if d > 0 && self.held.ends_with(delimiter) {
                let body = self.held.len() - d;
                match self.dropping.take() {
                    Some(n) => {
                        self.held.clear();
                        out.push(Piece::Dropped(n + body));
                    }
                    None => {
                        self.held.truncate(body);
                        out.push(Piece::Frame(std::mem::take(&mut self.held)));
                    }
                }
            } else if self.held.len() + 1 > self.max + d {
                let drop = self.held.len() + 1 - d.max(1);
                *self.dropping.get_or_insert(0) += drop;
                self.held.drain(..drop);
            }
        }
    }
}

/// Text with the escapes people write for control bytes - `\n`, `\r`, `\t`, `\0`, `\\` and `\xHH` - as bytes.
pub(crate) fn unescape(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut b = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut b).as_bytes());
            continue;
        }
        match chars.next()? {
            'n' => out.push(b'\n'),
            'r' => out.push(b'\r'),
            't' => out.push(b'\t'),
            '0' => out.push(0),
            '\\' => out.push(b'\\'),
            'x' => {
                let hex: String = [chars.next()?, chars.next()?].iter().collect();
                out.push(u8::from_str_radix(&hex, 16).ok()?);
            }
            _ => return None,
        }
    }
    Some(out)
}

/// The hostile-input tests' door (see `crate::hostile`): `bytes` cut into frames each way, in pieces of the sizes
/// the first bytes say, with a gap between some.
pub(crate) fn replay(bytes: &[u8]) {
    let (head, rest) = bytes.split_at(bytes.len().min(2));
    let piece = usize::from(head.first().copied().unwrap_or(1)).max(1);
    let gaps = head.get(1).copied().unwrap_or(0);
    for framing in [
        Framing::Line(b"\r\n".to_vec()),
        Framing::Line(b"\n".to_vec()),
        Framing::Length(7),
        Framing::Gap(Duration::from_millis(1)),
    ] {
        let mut f = Framer::new(framing, 64);
        let mut out = Vec::new();
        for (i, chunk) in rest.chunks(piece).enumerate() {
            f.push(chunk, &mut out);
            if gaps >> (i % 8) & 1 == 1 {
                f.quiet(&mut out);
            }
            out.clear();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn frames(framing: Framing, max: usize, chunks: &[&[u8]]) -> Vec<Piece> {
        let mut f = Framer::new(framing, max);
        let mut out = Vec::new();
        for c in chunks {
            f.push(c, &mut out);
        }
        out
    }

    fn frame(bytes: &[u8]) -> Piece {
        Piece::Frame(bytes.to_vec())
    }

    #[test]
    fn lines_end_at_the_delimiter_even_when_it_comes_in_two_reads() {
        assert_eq!(
            frames(
                Framing::Line(b"\r\n".to_vec()),
                64,
                &[b"T=21.5\r", b"\nT=21", b".6\r\n\r\n"]
            ),
            vec![frame(b"T=21.5"), frame(b"T=21.6"), frame(b"")]
        );
        assert_eq!(
            frames(
                Framing::Line(vec![0x03]),
                64,
                &[&[0x02, b'a', 0x03, 0x02], &[b'b', 0x03]]
            ),
            vec![frame(&[0x02, b'a']), frame(&[0x02, b'b'])]
        );
    }

    #[test]
    fn a_line_longer_than_the_most_held_is_dropped_and_the_next_is_read() {
        let long = vec![b'x'; 100];
        assert_eq!(
            frames(
                Framing::Line(b"\n".to_vec()),
                16,
                &[b"ok\n", &long, &long, b"\nnext\n"]
            ),
            vec![frame(b"ok"), Piece::Dropped(200), frame(b"next")]
        );
    }

    #[test]
    fn fixed_lengths_are_cut_across_reads() {
        assert_eq!(
            frames(Framing::Length(3), 64, &[b"abcd", b"ef", b"g"]),
            vec![frame(b"abc"), frame(b"def")]
        );
    }

    #[test]
    fn a_gap_ends_a_frame() {
        let mut f = Framer::new(Framing::Gap(Duration::from_millis(5)), 8);
        let mut out = Vec::new();
        f.push(b"ab", &mut out);
        f.push(b"c", &mut out);
        assert!(out.is_empty() && f.holding());
        f.quiet(&mut out);
        assert_eq!(out, vec![frame(b"abc")]);
        f.push(&[1; 20], &mut out);
        f.quiet(&mut out);
        assert_eq!(out.last(), Some(&Piece::Dropped(20)));
        assert!(!f.holding());
    }

    #[test]
    fn escapes_are_read_as_bytes() {
        assert_eq!(unescape(r"\r\n").unwrap(), b"\r\n");
        assert_eq!(unescape(r"\x03").unwrap(), vec![3]);
        assert_eq!(unescape("END").unwrap(), b"END");
        assert_eq!(unescape("\r\n").unwrap(), b"\r\n");
        assert!(unescape(r"\q").is_none());
        assert!(unescape(r"\x0").is_none());
    }

    #[test]
    fn random_bytes_never_break_the_framer() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for _ in 0..20_000 {
            let len = (next() % 300) as usize;
            let bytes: Vec<u8> = (0..len)
                .map(|_| [b'\r', b'\n', b'a', 0, 0xff][(next() % 5) as usize])
                .collect();
            replay(&bytes);
        }
    }
}
