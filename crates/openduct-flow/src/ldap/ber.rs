// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! BER as LDAP uses it (RFC 4511, section 5.1): definite lengths only, tags of one byte. Written as a tree of
//! [`Ber`] and read back from bytes into one, with the size of what is read and how deep it goes bounded.

/// How deep a message read goes: LDAP's own are a few levels; a filter nests more.
const MAX_DEPTH: usize = 32;

/// Universal tags.
pub(crate) const BOOLEAN: u8 = 0x01;
pub(crate) const INTEGER: u8 = 0x02;
pub(crate) const OCTETS: u8 = 0x04;
pub(crate) const ENUMERATED: u8 = 0x0a;
pub(crate) const SEQUENCE: u8 = 0x30;
pub(crate) const SET: u8 = 0x31;

/// One element: its tag, and its bytes or the elements in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ber {
    Primitive(u8, Vec<u8>),
    Constructed(u8, Vec<Ber>),
}

impl Ber {
    pub(crate) fn octets(bytes: impl Into<Vec<u8>>) -> Self {
        Self::Primitive(OCTETS, bytes.into())
    }

    pub(crate) fn integer(n: i64) -> Self {
        Self::Primitive(INTEGER, integer_bytes(n))
    }

    pub(crate) fn enumerated(n: i64) -> Self {
        Self::Primitive(ENUMERATED, integer_bytes(n))
    }

    pub(crate) fn boolean(b: bool) -> Self {
        Self::Primitive(BOOLEAN, vec![if b { 0xff } else { 0 }])
    }

    pub(crate) fn sequence(items: Vec<Self>) -> Self {
        Self::Constructed(SEQUENCE, items)
    }

    pub(crate) fn tag(&self) -> u8 {
        match self {
            Self::Primitive(t, _) | Self::Constructed(t, _) => *t,
        }
    }

    /// The elements in it: none for a primitive.
    pub(crate) fn items(&self) -> &[Self] {
        match self {
            Self::Constructed(_, items) => items,
            Self::Primitive(..) => &[],
        }
    }

    /// Its bytes: none for a constructed element.
    pub(crate) fn bytes(&self) -> &[u8] {
        match self {
            Self::Primitive(_, b) => b,
            Self::Constructed(..) => &[],
        }
    }

    /// As a whole number: an INTEGER's or ENUMERATED's two's-complement bytes, at most 8 of them.
    pub(crate) fn number(&self) -> Option<i64> {
        let b = self.bytes();
        if b.is_empty() || b.len() > 8 {
            return None;
        }
        let mut n: i64 = if b.first().is_some_and(|f| f & 0x80 != 0) {
            -1
        } else {
            0
        };
        for byte in b {
            n = (n << 8) | i64::from(*byte);
        }
        Some(n)
    }

    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(self.bytes()).into_owned()
    }

    /// Its bytes on the wire.
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Self::Primitive(tag, bytes) => {
                out.push(*tag);
                length(bytes.len(), out);
                out.extend_from_slice(bytes);
            }
            Self::Constructed(tag, items) => {
                let mut inner = Vec::new();
                for item in items {
                    item.write(&mut inner);
                }
                out.push(*tag);
                length(inner.len(), out);
                out.extend_from_slice(&inner);
            }
        }
    }
}

fn integer_bytes(n: i64) -> Vec<u8> {
    let all = n.to_be_bytes();
    // The fewest bytes that keep the sign: leading 0x00 (or 0xff) dropped while the next byte's top bit agrees.
    let mut start = 0;
    while start < 7 {
        let (Some(&a), Some(&b)) = (all.get(start), all.get(start + 1)) else {
            break;
        };
        if (a == 0 && b & 0x80 == 0) || (a == 0xff && b & 0x80 != 0) {
            start += 1;
        } else {
            break;
        }
    }
    all.get(start..).unwrap_or_default().to_vec()
}

fn length(n: usize, out: &mut Vec<u8>) {
    if n < 0x80 {
        out.push(u8::try_from(n).unwrap_or(0));
        return;
    }
    let bytes = n.to_be_bytes();
    let skip = bytes.iter().take_while(|b| **b == 0).count();
    let rest = bytes.get(skip..).unwrap_or_default();
    out.push(0x80 | u8::try_from(rest.len()).unwrap_or(0));
    out.extend_from_slice(rest);
}

/// The tag and length at the start of `bytes`: the tag, where the content starts, and its length. `None` when more
/// bytes are needed; an error when they can never be a BER element LDAP sends.
pub(crate) fn header(bytes: &[u8]) -> Result<Option<(u8, usize, usize)>, String> {
    let (Some(&tag), Some(&first)) = (bytes.first(), bytes.get(1)) else {
        return Ok(None);
    };
    if tag & 0x1f == 0x1f {
        return Err("a tag of more than one byte: not something LDAP sends".to_owned());
    }
    if first < 0x80 {
        return Ok(Some((tag, 2, usize::from(first))));
    }
    let count = usize::from(first & 0x7f);
    if count == 0 || count > 4 {
        return Err("a length LDAP does not send (indefinite, or more than 4 bytes)".to_owned());
    }
    let Some(digits) = bytes.get(2..2 + count) else {
        return Ok(None);
    };
    let n = digits.iter().fold(0usize, |n, d| (n << 8) | usize::from(*d));
    Ok(Some((tag, 2 + count, n)))
}

/// Reads one whole element: `bytes` holds it and nothing more.
pub(crate) fn decode(bytes: &[u8]) -> Result<Ber, String> {
    let (ber, used) = one(bytes, 0)?;
    if used != bytes.len() {
        return Err("bytes after the message".to_owned());
    }
    Ok(ber)
}

fn one(bytes: &[u8], depth: usize) -> Result<(Ber, usize), String> {
    if depth > MAX_DEPTH {
        return Err(format!("a message more than {MAX_DEPTH} levels deep"));
    }
    let (tag, start, len) = header(bytes)?.ok_or("a message cut short")?;
    let content = bytes.get(start..start + len).ok_or("a message cut short")?;
    let ber = if tag & 0x20 != 0 {
        let mut items = Vec::new();
        let mut at = 0;
        while at < content.len() {
            let (item, used) = one(content.get(at..).unwrap_or_default(), depth + 1)?;
            items.push(item);
            at += used;
        }
        Ber::Constructed(tag, items)
    } else {
        Ber::Primitive(tag, content.to_vec())
    };
    Ok((ber, start + len))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn an_anonymous_bind_is_the_bytes_every_ldap_server_knows() {
        let bind = Ber::sequence(vec![
            Ber::integer(1),
            Ber::Constructed(
                0x60,
                vec![Ber::integer(3), Ber::octets(""), Ber::Primitive(0x80, Vec::new())],
            ),
        ]);
        let bytes = bind.encode();
        assert_eq!(
            bytes,
            [
                0x30, 0x0c, 0x02, 0x01, 0x01, 0x60, 0x07, 0x02, 0x01, 0x03, 0x04, 0x00, 0x80, 0x00
            ]
        );
        assert_eq!(decode(&bytes).unwrap(), bind);
    }

    #[test]
    fn numbers_take_the_fewest_bytes_and_keep_their_sign() {
        for (n, want) in [
            (0_i64, vec![0x00]),
            (127, vec![0x7f]),
            (128, vec![0x00, 0x80]),
            (256, vec![0x01, 0x00]),
            (-1, vec![0xff]),
            (-129, vec![0xff, 0x7f]),
            (2_147_483_647, vec![0x7f, 0xff, 0xff, 0xff]),
        ] {
            let b = Ber::integer(n);
            assert_eq!(b.bytes(), want.as_slice(), "{n}");
            assert_eq!(b.number(), Some(n));
        }
    }

    #[test]
    fn long_lengths_go_both_ways() {
        let big = Ber::octets(vec![b'a'; 300]);
        let bytes = big.encode();
        assert_eq!(&bytes[..4], &[0x04, 0x82, 0x01, 0x2c]);
        assert_eq!(decode(&bytes).unwrap(), big);
    }

    #[test]
    fn what_ldap_never_sends_is_refused() {
        assert!(
            decode(&[0x04, 0x80, 0x00, 0x00])
                .unwrap_err()
                .contains("indefinite")
        );
        assert!(decode(&[0x04, 0x85, 1, 1, 1, 1, 1]).is_err());
        assert!(
            decode(&[0x1f, 0x01, 0x00])
                .unwrap_err()
                .contains("more than one byte")
        );
        assert!(decode(&[0x04, 0x05, b'a']).unwrap_err().contains("cut short"));
        assert!(decode(&[0x04, 0x01, b'a', 0x00]).unwrap_err().contains("after"));
        assert_eq!(header(&[0x30]).unwrap(), None, "more bytes needed");
        let mut deep = Ber::octets("x");
        for _ in 0..40 {
            deep = Ber::sequence(vec![deep]);
        }
        assert!(decode(&deep.encode()).unwrap_err().contains("levels deep"));
    }
}
