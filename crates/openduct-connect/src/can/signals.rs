// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Named signals in a frame's data, as a CAN database describes them: where the bits start, how many there are,
//! their byte order, whether they are signed, and the scale and offset that make the raw number a value.
//!
//! Bits are numbered as such databases number them: bit `n` is bit `n % 8` of byte `n / 8`, 0 the least
//! significant. A little-endian (Intel) signal starts at its least significant bit and goes up; a big-endian
//! (Motorola) one starts at its most significant bit and goes down through each byte, then on to the next byte's
//! most significant bit.

use std::str::FromStr;

use rust_decimal::Decimal;

use super::frame::Id;

/// The most bits a frame carries: 64 bytes of CAN FD data.
const MAX_BITS: u16 = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Signal {
    pub(crate) name: String,
    pub(crate) id: Id,
    start: u16,
    length: u8,
    big_endian: bool,
    signed: bool,
    scale: Option<Decimal>,
    offset: Option<Decimal>,
}

pub(crate) const SIGNAL_SETTINGS: &[&str] =
    &["id", "start", "length", "byte_order", "signed", "scale", "offset"];

impl Signal {
    /// A signal from its settings; `at` is where they are, for errors.
    pub(crate) fn read(name: &str, items: &[(String, String)], at: &str) -> Result<Self, String> {
        if let Some((unknown, _)) = items.iter().find(|(k, _)| !SIGNAL_SETTINGS.contains(&k.as_str())) {
            return Err(format!(
                "{at}: {unknown:?} is not a setting: the settings are {}",
                SIGNAL_SETTINGS.join(", ")
            ));
        }
        let get = |k: &str| items.iter().find(|(n, _)| n == k).map(|(_, v)| v.trim());
        let id = Id::parse(
            get("id").ok_or_else(|| format!("{at}.id: is required: the id of the frame it is in"))?,
        )
        .ok_or_else(|| format!("{at}.id: is a CAN id, 0x000 to 0x7FF, or up to 0x1FFFFFFF extended"))?;
        let start = get("start")
            .ok_or_else(|| format!("{at}.start: is required: the bit it starts at, from 0"))?
            .parse::<u16>()
            .ok()
            .filter(|s| *s < MAX_BITS)
            .ok_or_else(|| format!("{at}.start: is a bit number, 0 to 511"))?;
        let length = get("length")
            .ok_or_else(|| format!("{at}.length: is required: how many bits it has"))?
            .parse::<u8>()
            .ok()
            .filter(|l| (1..=64).contains(l))
            .ok_or_else(|| format!("{at}.length: is 1 to 64 bits"))?;
        let big_endian = match get("byte_order") {
            None | Some("little_endian" | "little" | "intel") => false,
            Some("big_endian" | "big" | "motorola") => true,
            Some(other) => {
                return Err(format!(
                    "{at}.byte_order: is little_endian (Intel, the default) or big_endian (Motorola), not {other:?}"
                ));
            }
        };
        let signed = match get("signed") {
            None | Some("false") => false,
            Some("true") => true,
            Some(other) => return Err(format!("{at}.signed: is true or false, not {other:?}")),
        };
        let number = |k: &str| {
            get(k)
                .map(|v| {
                    Decimal::from_str(v)
                        .or_else(|_| Decimal::from_scientific(v))
                        .map_err(|_| format!("{at}.{k}: is a number, such as 0.125"))
                })
                .transpose()
        };
        let signal = Self {
            name: name.to_owned(),
            id,
            start,
            length,
            big_endian,
            signed,
            scale: number("scale")?,
            offset: number("offset")?,
        };
        if signal.raw(&[0; 64]).is_none() {
            return Err(format!("{at}: runs past the end of the largest frame (bit 511)"));
        }
        Ok(signal)
    }

    /// The signal's raw bits from `data`; `None` when the frame is too short to hold them.
    fn raw(&self, data: &[u8]) -> Option<u64> {
        let bit = |n: u16| data.get(usize::from(n / 8)).map(|b| u64::from(b >> (n % 8) & 1));
        let mut value = 0u64;
        if self.big_endian {
            let mut n = self.start;
            for k in 0..self.length {
                value = (value << 1) | bit(n)?;
                if k + 1 < self.length {
                    // Down through the byte, then on to the next byte's most significant bit.
                    n = if n.is_multiple_of(8) { n + 15 } else { n - 1 };
                    if n >= MAX_BITS {
                        return None;
                    }
                }
            }
        } else {
            for k in 0..u16::from(self.length) {
                let n = self.start.checked_add(k).filter(|n| *n < MAX_BITS)?;
                value |= bit(n)? << k;
            }
        }
        Some(value)
    }

    /// The signal's value in `data` as JSON: the raw number, signed if it is, times `scale`, plus `offset`.
    /// `null` when the frame is too short to hold it.
    pub(crate) fn value(&self, data: &[u8]) -> String {
        let Some(raw) = self.raw(data) else {
            return "null".to_owned();
        };
        let number = if self.signed && self.length < 64 && raw >> (self.length - 1) & 1 == 1 {
            // Two's complement in `length` bits.
            Decimal::from(raw as i64 - (1i64 << self.length))
        } else if self.signed {
            Decimal::from(raw as i64)
        } else {
            Decimal::from(raw)
        };
        let scaled = match self.scale {
            Some(s) => number.checked_mul(s),
            None => Some(number),
        };
        let shifted = match (scaled, self.offset) {
            (Some(v), Some(o)) => v.checked_add(o),
            (v, None) => v,
            (None, Some(_)) => None,
        };
        shifted.map_or_else(|| "null".to_owned(), |v| v.normalize().to_string())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn signal(settings: &[(&str, &str)]) -> Result<Signal, String> {
        let items: Vec<(String, String)> = settings
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Signal::read("s", &items, "from.can.signals.s")
    }

    #[test]
    fn little_endian_signals_go_up_from_their_least_significant_bit() {
        let s = signal(&[("id", "0x100"), ("start", "8"), ("length", "16")]).unwrap();
        assert_eq!(s.value(&[0x00, 0x34, 0x12]), "4660");
        let nibble = signal(&[("id", "0x100"), ("start", "4"), ("length", "4")]).unwrap();
        assert_eq!(nibble.value(&[0xa5]), "10");
        // A frame too short for the signal.
        assert_eq!(s.value(&[0x00, 0x34]), "null");
    }

    #[test]
    fn big_endian_signals_go_down_from_their_most_significant_bit() {
        let s = signal(&[
            ("id", "0x100"),
            ("start", "7"),
            ("length", "16"),
            ("byte_order", "big_endian"),
        ])
        .unwrap();
        assert_eq!(s.value(&[0x12, 0x34]), "4660");
        let across = signal(&[
            ("id", "0x100"),
            ("start", "3"),
            ("length", "12"),
            ("byte_order", "motorola"),
        ])
        .unwrap();
        assert_eq!(across.value(&[0x0a, 0xbc]), "2748");
    }

    #[test]
    fn signed_scaled_and_offset_values() {
        let temp = signal(&[
            ("id", "0x18fef100"),
            ("start", "0"),
            ("length", "8"),
            ("scale", "1"),
            ("offset", "-40"),
        ])
        .unwrap();
        assert_eq!(temp.value(&[0x7d]), "85");
        let torque = signal(&[
            ("id", "0x100"),
            ("start", "0"),
            ("length", "12"),
            ("signed", "true"),
            ("scale", "0.5"),
        ])
        .unwrap();
        assert_eq!(torque.value(&[0xff, 0x0f]), "-0.5");
        assert_eq!(torque.value(&[0xff, 0x07]), "1023.5");
        let speed = signal(&[
            ("id", "0x100"),
            ("start", "0"),
            ("length", "16"),
            ("scale", "0.00390625"),
        ])
        .unwrap();
        assert_eq!(speed.value(&[0x00, 0x32]), "50");
        let all = signal(&[
            ("id", "0x100"),
            ("start", "0"),
            ("length", "64"),
            ("signed", "true"),
        ])
        .unwrap();
        assert_eq!(all.value(&[0xff; 8]), "-1");
    }

    #[test]
    fn settings_say_what_is_wrong() {
        for (settings, wanted) in [
            (
                vec![("start", "0"), ("length", "8")],
                "from.can.signals.s.id: is required",
            ),
            (
                vec![("id", "0x1"), ("start", "512"), ("length", "8")],
                "is a bit number, 0 to 511",
            ),
            (
                vec![("id", "0x1"), ("start", "0"), ("length", "65")],
                "is 1 to 64 bits",
            ),
            (
                vec![("id", "0x1"), ("start", "508"), ("length", "8")],
                "runs past the end",
            ),
            (
                vec![
                    ("id", "0x1"),
                    ("start", "0"),
                    ("length", "8"),
                    ("byte_order", "middle"),
                ],
                "little_endian (Intel",
            ),
            (
                vec![("id", "0x1"), ("start", "0"), ("length", "8"), ("factor", "2")],
                "\"factor\" is not a setting",
            ),
        ] {
            let err = signal(&settings).unwrap_err();
            assert!(err.contains(wanted), "{err}");
        }
        // A big-endian signal from the last byte's lowest bit would run past it.
        assert!(
            signal(&[
                ("id", "0x1"),
                ("start", "504"),
                ("length", "2"),
                ("byte_order", "big")
            ])
            .is_err()
        );
    }
}
