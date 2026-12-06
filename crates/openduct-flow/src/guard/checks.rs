// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a match of a finding's pattern must also pass to be one: a card number its Luhn check, an IBAN its mod-97
//! check, a national id number its own check, a phone number the way phone numbers are written, a credential the way
//! credentials are made. Each looks at the match alone and keeps nothing.

use std::sync::OnceLock;

use base64::Engine as _;
use regex::Regex;

/// The digits of a match, in order.
fn digits(found: &str) -> Vec<u32> {
    found.chars().filter_map(|c| c.to_digit(10)).collect()
}

/// Every match is one.
pub(super) fn any(_: &str) -> bool {
    true
}

/// A payment card's number: 13 to 19 digits that pass the Luhn check.
pub(super) fn card(found: &str) -> bool {
    let digits = digits(found);
    (13..=19).contains(&digits.len()) && luhn(&digits)
}

fn luhn(digits: &[u32]) -> bool {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(i, d)| {
            if i % 2 == 1 {
                if d * 2 > 9 { d * 2 - 9 } else { d * 2 }
            } else {
                *d
            }
        })
        .sum();
    sum.is_multiple_of(10)
}

/// An IBAN: 15 to 34 letters and digits whose mod-97 check gives 1.
pub(super) fn iban(text: &str) -> bool {
    let plain: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if !(15..=34).contains(&plain.len()) {
        return false;
    }
    let moved = plain.iter().skip(4).chain(plain.iter().take(4));
    let mut rest: u32 = 0;
    for c in moved {
        let Some(value) = c.to_digit(36) else {
            return false;
        };
        rest = if value < 10 {
            (rest * 10 + value) % 97
        } else {
            (rest * 100 + value) % 97
        };
    }
    rest == 1
}

/// A phone number as people write one: 8 to 15 digits, after a `+` or with spaces, dashes, dots or brackets between
/// their groups. Not one: a run of bare digits (an order's number or a time as often as a phone's), a number after `#`
/// (`#1001`), what starts with a year (`2026-11-24 13`, `2026-11-0412`, `2026.11.27-2`) or holds a date
/// (`28.11.2026`), an amount (`1001 199.00`, `1234567.89`), a number in groups of thousands (`12 345 678`), an IP
/// address.
pub(super) fn phone(found: &str) -> bool {
    static NOT: OnceLock<Option<Regex>> = OnceLock::new();
    let t = found.trim();
    let count = digits(t).len();
    let written_as_one = t.starts_with('+') || t.contains([' ', '(', ')', '-', '.']);
    let amount = t.matches('.').count() == 1 && t.rsplit('.').next().is_some_and(|cents| cents.len() == 2);
    let not_one = NOT
        .get_or_init(|| {
            Regex::new(concat!(
                // a year first; a date within; an IP address
                r"^(?:19|20)\d{2}[-./]|\b\d{1,2}[-./]\d{1,2}[-./](?:19|20)\d{2}\b|^\d{1,3}(?:\.\d{1,3}){3}$",
                // thousands
                r"|^[1-9]\d{0,2}(?:[ .]\d{3})+$",
            ))
            .ok()
        })
        .as_ref()
        .is_some_and(|re| re.is_match(t));
    (8..=15).contains(&count) && written_as_one && !t.starts_with('#') && !amount && !not_one
}

/// A US Social Security number (`123-45-6789`): no area 000, 666 or 900 and up, no group 00, no serial 0000.
pub(super) fn ssn(found: &str) -> bool {
    let d = digits(found);
    let number = |from: usize, to: usize| {
        d.get(from..to)
            .map_or(0, |part| part.iter().fold(0, |n, x| n * 10 + x))
    };
    let (area, group, serial) = (number(0, 3), number(3, 5), number(5, 9));
    d.len() == 9 && area != 0 && area != 666 && area < 900 && group != 0 && serial != 0
}

/// A Brazilian CPF (`123.456.789-09`): its two check digits, mod 11; not one digit eleven times.
pub(super) fn cpf(found: &str) -> bool {
    let d = digits(found);
    if d.len() != 11 || d.iter().all(|x| Some(x) == d.first()) {
        return false;
    }
    let check = |len: usize| {
        let sum: usize = d
            .iter()
            .take(len)
            .enumerate()
            .map(|(i, x)| *x as usize * (len + 1 - i))
            .sum();
        let r = sum * 10 % 11;
        u32::try_from(if r == 10 { 0 } else { r }).unwrap_or(u32::MAX)
    };
    d.get(9) == Some(&check(9)) && d.get(10) == Some(&check(10))
}

/// An Indian Aadhaar number (`2345 6789 0123`): 12 digits, the first 2 to 9, that pass the Verhoeff check.
pub(super) fn aadhaar(found: &str) -> bool {
    const D: [[u8; 10]; 10] = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        [1, 2, 3, 4, 0, 6, 7, 8, 9, 5],
        [2, 3, 4, 0, 1, 7, 8, 9, 5, 6],
        [3, 4, 0, 1, 2, 8, 9, 5, 6, 7],
        [4, 0, 1, 2, 3, 9, 5, 6, 7, 8],
        [5, 9, 8, 7, 6, 0, 4, 3, 2, 1],
        [6, 5, 9, 8, 7, 1, 0, 4, 3, 2],
        [7, 6, 5, 9, 8, 2, 1, 0, 4, 3],
        [8, 7, 6, 5, 9, 3, 2, 1, 0, 4],
        [9, 8, 7, 6, 5, 4, 3, 2, 1, 0],
    ];
    const P: [[u8; 10]; 8] = [
        [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        [1, 5, 7, 6, 2, 8, 3, 0, 9, 4],
        [5, 8, 0, 3, 7, 9, 6, 1, 4, 2],
        [8, 9, 1, 6, 0, 4, 3, 5, 2, 7],
        [9, 4, 5, 3, 1, 2, 8, 7, 6, 0],
        [4, 2, 8, 6, 5, 7, 3, 9, 0, 1],
        [2, 7, 9, 3, 8, 0, 6, 4, 1, 5],
        [7, 0, 4, 6, 9, 1, 3, 2, 5, 8],
    ];
    let d = digits(found);
    if d.len() != 12 || d.first().is_none_or(|first| *first < 2) {
        return false;
    }
    let mut c: u8 = 0;
    for (i, x) in d.iter().rev().enumerate() {
        let permuted = P
            .get(i % 8)
            .and_then(|row| row.get(*x as usize))
            .copied()
            .unwrap_or(0);
        c = D
            .get(c as usize)
            .and_then(|row| row.get(permuted as usize))
            .copied()
            .unwrap_or(u8::MAX);
    }
    c == 0
}

/// A Spanish DNI (`12345678Z`) or NIE (`X1234567L`): its letter is its number's, mod 23.
pub(super) fn dni(found: &str) -> bool {
    const LETTERS: &[u8; 23] = b"TRWAGMYFPDXBNJZSQVHLCKE";
    let plain: String = found.chars().filter(|c| *c != '-').collect();
    let mut chars = plain.chars();
    let Some(letter) = chars.next_back() else {
        return false;
    };
    let number: String = chars
        .map(|c| match c {
            'X' => '0',
            'Y' => '1',
            'Z' => '2',
            other => other,
        })
        .collect();
    let Ok(n) = number.parse::<usize>() else {
        return false;
    };
    LETTERS.get(n % 23).map(|l| char::from(*l)) == Some(letter)
}

/// A bearer token, not a word: 16 or more characters, with a digit among them or 32 or more.
pub(super) fn token(found: &str) -> bool {
    found.len() >= 16 && (found.chars().any(|c| c.is_ascii_digit()) || found.len() >= 32)
}

/// A basic credential: base64 that reads as `user:password`.
pub(super) fn basic(found: &str) -> bool {
    let engine = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new()
            .with_decode_padding_mode(base64::engine::DecodePaddingMode::Indifferent),
    );
    engine
        .decode(found.trim_end_matches('='))
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .is_some_and(|pair| pair.find(':').is_some_and(|at| at > 0) && !pair.contains(char::is_control))
}

/// A password, not a word: with a digit, a sign, or both capital and small letters in it.
pub(super) fn password(found: &str) -> bool {
    found.chars().any(|c| c.is_ascii_digit() || !c.is_alphanumeric())
        || (found.chars().any(char::is_uppercase) && found.chars().any(char::is_lowercase))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn national_ids_pass_their_own_checks() {
        assert!(ssn("123-45-6789"));
        assert!(!ssn("000-45-6789") && !ssn("666-45-6789") && !ssn("912-45-6789"));
        assert!(!ssn("123-00-6789") && !ssn("123-45-0000"));
        assert!(cpf("529.982.247-25"));
        assert!(!cpf("529.982.247-26") && !cpf("111.111.111-11"));
        assert!(aadhaar("2341 2341 2346"));
        assert!(!aadhaar("2341 2341 2345") && !aadhaar("1341 2341 2346"));
        assert!(dni("12345678Z") && dni("X1234567L"));
        assert!(!dni("12345678A"));
    }

    #[test]
    fn credentials_are_told_from_words() {
        assert!(token("abcdef0123456789xyz"));
        assert!(!token("authentication"));
        assert!(basic("dXNlcjpwYXNz"), "user:pass");
        assert!(!basic("authentication"));
        assert!(password("hunter22") && password("Tr0ub4dor"));
        assert!(!password("required"));
    }

    #[test]
    fn a_phone_is_written_as_one() {
        assert!(phone("+15550100199"));
        assert!(phone("555 010 0199") && phone("(555) 010-0199"));
        for written in [
            "+1 (415) 555-0100",
            "+44 20 7946 0958",
            "415.555.0100",
            "030 12345678",
            "(030) 1234 5678",
            "01 23 45 67 89",
            "+33 1.23.45.67.89",
        ] {
            assert!(phone(written), "{written}");
        }
        assert!(!phone("5550100199"), "bare digits: an order's number as often");
        assert!(!phone("1234567.89"), "an amount");
        assert!(!phone("2026-12-04"));
        // What templates' texts hold that is no phone: dates and times, ids by the year, versions, orders, amounts.
        for not in [
            "2026-11-24 13",
            "2026-12-05 13",
            "2026-11-19 (12",
            "2026-11-0412",
            "2026-0412",
            "2026.11.27-2",
            "28.11.2026 0412",
            "#1001 199.00",
            "1001 199.00",
            "12 345 678",
            "1.234.567",
        ] {
            assert!(!phone(not), "{not}");
        }
    }
}
