// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Numbers and dates read the way a document writes them. `1.250,00` is 1250 where decimals take a comma and
//! `1,250.00` is the same number where they take a point; `03/04/2026` is 3 April or 4 March. A number is read in a
//! style that is given ([`read_number`]), never guessed; the style and the order of a document's dates are found
//! from the document's own text ([`number_style`], [`date_order`]), which says when it cannot tell. Both formula
//! engines and the `extract` step call these, so they answer alike.

use std::str::FromStr;

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::{Record, Value};

/// The styles, each named by a number written in it.
pub const DOT: &str = "1,234.56";
pub const COMMA: &str = "1.234,56";
pub const SPACE: &str = "1 234,56";
pub const SWISS: &str = "1'234.56";
/// The orders of a numeric date.
pub const DAY_FIRST: &str = "day_first";
pub const MONTH_FIRST: &str = "month_first";
/// The most numbers [`amounts_in`] gives, and examples a finding shows.
const MAX_AMOUNTS: usize = 10_000;
const EXAMPLES: usize = 5;

/// A space that groups digits: a plain one, a no-break one, a narrow no-break one, a thin one.
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\u{202f}' | '\u{2009}')
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}')
}

/// The decimal mark of a style: a style by its example, or a language (`de-DE`) by how it writes numbers.
fn decimal_mark(style: &str) -> Result<char, String> {
    let style = style.trim();
    match style {
        DOT | SWISS => return Ok('.'),
        COMMA | SPACE => return Ok(','),
        _ => {}
    }
    let lower = style.to_ascii_lowercase().replace('_', "-");
    let (language, region) = lower.split_once('-').unwrap_or((lower.as_str(), ""));
    let known = language.len() == 2 && language.bytes().all(|b| b.is_ascii_lowercase());
    if known {
        // Where a language is written both ways, its region decides.
        let dot = match (language, region) {
            ("de" | "fr" | "it", "ch" | "li")
            | ("es", "mx" | "us" | "pr" | "do" | "gt" | "pa" | "pe" | "sv") => true,
            ("en", "za") | ("pt", _) => false,
            ("en" | "ja" | "zh" | "ko" | "hi" | "th" | "he" | "ms" | "ar" | "bn" | "ta" | "ur", _) => true,
            (
                "de" | "fr" | "it" | "es" | "nl" | "da" | "sv" | "nb" | "no" | "fi" | "pl" | "cs" | "sk"
                | "hu" | "ro" | "bg" | "el" | "tr" | "ru" | "uk" | "id" | "vi" | "hr" | "sl" | "sr" | "lt"
                | "lv" | "et" | "ca" | "is",
                _,
            ) => false,
            _ => {
                return Err(format!(
                    "{style:?} is not a number style: {DOT:?}, {COMMA:?}, {SPACE:?}, {SWISS:?}, or a language as \
                     \"de-DE\""
                ));
            }
        };
        return Ok(if dot { '.' } else { ',' });
    }
    Err(format!(
        "{style:?} is not a number style: {DOT:?}, {COMMA:?}, {SPACE:?}, {SWISS:?}, or a language as \"de-DE\""
    ))
}

/// The digits of a number written with `decimal` as its decimal mark: grouping marks (the other of `.` and `,`,
/// an apostrophe, a space) are dropped when they stand where grouping marks stand - one kind in a number, the
/// last group of three digits, the others of two or three (India groups by two). `None` when it does not fit.
fn plain_digits(core: &str, decimal: char) -> Option<String> {
    let (whole, fraction) = match core.split_once(decimal) {
        Some((w, f)) => (w, Some(f)),
        None => (core, None),
    };
    if let Some(f) = fraction
        && (f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let other = if decimal == '.' { ',' } else { '.' };
    let mut kind: Option<u8> = None;
    let mut groups: Vec<usize> = vec![0];
    let mut digits = String::with_capacity(core.len());
    for c in whole.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            if let Some(last) = groups.last_mut() {
                *last += 1;
            }
            continue;
        }
        let this = if c == other {
            1
        } else if is_apostrophe(c) {
            2
        } else if is_space(c) {
            3
        } else {
            return None;
        };
        if kind.is_some_and(|k| k != this) {
            return None;
        }
        kind = Some(this);
        groups.push(0);
    }
    let (first, rest) = groups.split_first()?;
    if *first == 0 {
        return None;
    }
    if let Some((last, middle)) = rest.split_last()
        && (*first > 3 || *last != 3 || middle.iter().any(|g| !(2..=3).contains(g)))
    {
        return None;
    }
    if let Some(f) = fraction {
        digits.push('.');
        digits.push_str(f);
    }
    Some(digits)
}

/// Short currency words that are not three capitals.
const CODES: &[&str] = &[
    "kr", "kr.", "zł", "Kč", "Fr.", "Rs", "Rs.", "R$", "RM", "Rp", "лв", "Ft", "S/",
];

fn is_currency_sign(c: char) -> bool {
    matches!(
        c,
        '$' | '€'
            | '£'
            | '¥'
            | '¢'
            | '₹'
            | '₩'
            | '₽'
            | '₺'
            | '₪'
            | '₫'
            | '฿'
            | '₴'
            | '₦'
            | '₱'
            | '₡'
            | '₲'
            | '₵'
            | '₸'
            | '₼'
            | '₾'
    )
}

/// `text` without a currency's sign or code at its start (`from_start`) or its end; `None` when there is none.
fn without_currency(text: &str, from_start: bool) -> Option<&str> {
    let sign = if from_start {
        text.chars().next()
    } else {
        text.chars().next_back()
    };
    if let Some(c) = sign.filter(|c| is_currency_sign(*c)) {
        return Some(if from_start {
            text.get(c.len_utf8()..)?
        } else {
            text.get(..text.len() - c.len_utf8())?
        });
    }
    let cut = |n: usize| -> Option<(&str, &str)> {
        let at = if from_start {
            text.char_indices().nth(n).map(|(i, _)| i)?
        } else {
            text.char_indices().rev().nth(n - 1).map(|(i, _)| i)?
        };
        let (a, b) = text.split_at(at);
        Some(if from_start { (a, b) } else { (b, a) })
    };
    for code in CODES {
        if let Some((word, rest)) = cut(code.chars().count())
            && word == *code
        {
            return Some(rest);
        }
    }
    let (word, rest) = cut(3)?;
    // Three capitals standing against the number, with no letter beyond them.
    let beyond = if from_start {
        rest.chars().next()
    } else {
        rest.chars().next_back()
    };
    (word.bytes().all(|b| b.is_ascii_uppercase()) && !beyond.is_some_and(char::is_alphabetic)).then_some(rest)
}

/// The number `text` holds, written in `style`: with a currency's sign or code around it (`€ 1.250,00`,
/// `1,250.00 USD`), and negative by a minus before or after it or by brackets. A text that does not fit the style
/// is an error, never a guess.
pub fn read_number(text: &str, style: &str) -> Result<Decimal, String> {
    let decimal = decimal_mark(style)?;
    let misfit = || format!("{text:?} is not a number written as {style}");
    let mut rest = text.trim_matches(|c: char| c.is_whitespace() || is_space(c));
    let mut negative = false;
    let mut signed = false;
    // Whatever stands around the digits, from the outside in: brackets, a sign, a currency.
    loop {
        let before = rest;
        rest = rest.trim_matches(|c: char| c.is_whitespace() || is_space(c));
        if let Some(inner) = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            if signed {
                return Err(misfit());
            }
            (negative, signed, rest) = (true, true, inner);
            continue;
        }
        if let Some(r) = rest
            .strip_prefix('-')
            .or_else(|| rest.strip_prefix('\u{2212}'))
            .or_else(|| rest.strip_suffix('-'))
            .or_else(|| rest.strip_suffix('\u{2212}'))
        {
            if signed {
                return Err(misfit());
            }
            (negative, signed, rest) = (true, true, r);
            continue;
        }
        if let Some(r) = rest.strip_prefix('+') {
            if signed {
                return Err(misfit());
            }
            (signed, rest) = (true, r);
            continue;
        }
        if let Some(r) = without_currency(rest, true).or_else(|| without_currency(rest, false)) {
            rest = r;
        }
        if rest == before {
            break;
        }
    }
    let digits = plain_digits(rest, decimal).ok_or_else(misfit)?;
    let n = Decimal::from_str(&digits).map_err(|_| misfit())?;
    Ok(if negative { -n } else { n }.normalize())
}

/// A run of digits with the marks numbers are written with between them, and what stands on each side of it.
#[derive(Debug)]
struct Token {
    text: String,
    before: Option<char>,
    before_that: Option<char>,
    after: Option<char>,
    after_that: Option<char>,
}

impl Token {
    /// Part of a date or a time of day (`03/04`, `12:30`), not an amount.
    fn in_a_date(&self) -> bool {
        matches!(self.before, Some('/' | ':')) || matches!(self.after, Some('/' | ':'))
    }
}

/// Every run of digits in `text`, each with the grouping and decimal marks inside it.
fn tokens(text: &str) -> Vec<Token> {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !digit(i) {
            i += 1;
            continue;
        }
        let start = i;
        let mut first_run = 0usize;
        let mut marks = 0usize;
        while digit(i) {
            i += 1;
            if marks == 0 {
                first_run += 1;
            }
            if digit(i) {
                continue;
            }
            let Some(mark) = chars.get(i).copied() else { break };
            let joins = if mark == ' ' {
                // A plain space joins only what reads as groups: up to three digits, then threes.
                first_run <= 3 && digit(i + 1) && digit(i + 2) && digit(i + 3) && !digit(i + 4)
            } else {
                (matches!(mark, '.' | ',') || is_apostrophe(mark) || is_space(mark)) && digit(i + 1)
            };
            if !joins {
                break;
            }
            marks += 1;
            i += 1;
        }
        let at = |k: Option<usize>| k.and_then(|k| chars.get(k).copied());
        out.push(Token {
            text: chars.get(start..i).unwrap_or_default().iter().collect(),
            before: at(start.checked_sub(1)),
            before_that: at(start.checked_sub(2)),
            after: at(Some(i)),
            after_that: at(Some(i + 1)),
        });
    }
    out
}

/// What one number says about the document's decimal mark: `Some('.')`, `Some(',')`, or nothing either way.
fn evidence(token: &str) -> Option<char> {
    let marks: Vec<(usize, char)> = token
        .char_indices()
        .filter(|(_, c)| matches!(c, '.' | ','))
        .collect();
    let (last_at, last) = *marks.last()?;
    let after_last = token.len() - last_at - 1;
    let both = marks.iter().any(|(_, c)| *c != last);
    if both {
        // Both marks in one number: the last is the decimal mark, when the number reads that way.
        return plain_digits(token, last).map(|_| last);
    }
    if marks.len() > 1 {
        // One mark several times groups the digits: the decimal mark is the other one.
        let other = if last == '.' { ',' } else { '.' };
        return plain_digits(token, other).map(|_| other);
    }
    // One mark: two digits after it are cents. Three could be thousands or thousandths: it says nothing.
    (after_last == 2).then_some(last)
}

fn finding(name: &str, found: Option<&str>, sure: bool, examples: Vec<String>) -> Value {
    let mut out = Record::new();
    out.insert(name.to_owned(), found.map_or(Value::Null, Value::text));
    out.insert("sure".to_owned(), Value::Bool(sure));
    out.insert(
        "examples".to_owned(),
        Value::List(std::sync::Arc::new(
            examples.into_iter().map(Value::text).collect(),
        )),
    );
    Value::record(out)
}

/// How a document writes its numbers, from its own text: `{style, sure, examples}`. `sure` is false when its
/// numbers disagree or none of them says; `style` is then the more common one, or nothing.
pub fn number_style(text: &str) -> Value {
    let (mut dot, mut comma) = (0usize, 0usize);
    let (mut spaces, mut apostrophes) = (false, false);
    let mut examples: Vec<(char, String)> = Vec::new();
    for token in tokens(text).iter().filter(|t| !t.in_a_date()) {
        let Some(mark) = evidence(&token.text) else {
            continue;
        };
        if mark == '.' {
            dot += 1;
        } else {
            comma += 1;
        }
        spaces |= token.text.chars().any(is_space);
        apostrophes |= token.text.chars().any(is_apostrophe);
        examples.push((mark, token.text.clone()));
    }
    let decimal = match dot.cmp(&comma) {
        std::cmp::Ordering::Greater => Some('.'),
        std::cmp::Ordering::Less => Some(','),
        std::cmp::Ordering::Equal => None,
    };
    let style = decimal.map(|d| match (d, spaces, apostrophes) {
        ('.', _, true) => SWISS,
        ('.', _, false) => DOT,
        (_, true, _) => SPACE,
        _ => COMMA,
    });
    let shown = examples
        .into_iter()
        .filter(|(mark, _)| decimal.is_none_or(|d| d == *mark) || dot.min(comma) > 0)
        .map(|(_, t)| t)
        .take(EXAMPLES)
        .collect();
    finding("style", style, decimal.is_some() && dot.min(comma) == 0, shown)
}

/// Every number a document writes, read in `style`, each once, in the order they first appear: parts of dates and
/// times of day are left out, and so is whatever does not fit the style.
pub fn amounts_in(text: &str, style: &str) -> Result<Vec<Decimal>, String> {
    let decimal = decimal_mark(style)?;
    let mut out: Vec<Decimal> = Vec::new();
    for token in tokens(text).iter().filter(|t| !t.in_a_date()) {
        let Some(n) = plain_digits(&token.text, decimal).and_then(|d| Decimal::from_str(&d).ok()) else {
            continue;
        };
        let minus = |c: Option<char>| matches!(c, Some('-' | '\u{2212}'));
        let stands_alone = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
        let negative = (minus(token.before) && stands_alone(token.before_that))
            || (token.before == Some('(') && token.after == Some(')'))
            || (minus(token.after) && stands_alone(token.after_that));
        let n = if negative { -n } else { n }.normalize();
        if !out.contains(&n) {
            if out.len() >= MAX_AMOUNTS {
                return Err(format!("more than {MAX_AMOUNTS} numbers"));
            }
            out.push(n);
        }
    }
    Ok(out)
}

/// A numeric date's parts as written, where it ends, and whether it is one this module does not read.
type DateAt = ((u32, u32, Option<u32>), usize, bool);

/// A numeric date's parts as written (`3/4/2026` is 3, 4 and 2026), and where it ends.
fn date_at(chars: &[char], start: usize) -> Option<DateAt> {
    let run = |from: usize| {
        let mut i = from;
        while chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        i
    };
    let number = |from: usize, to: usize| {
        chars
            .get(from..to)?
            .iter()
            .collect::<String>()
            .parse::<u32>()
            .ok()
    };
    let a_end = run(start);
    let sep = chars
        .get(a_end)
        .copied()
        .filter(|c| matches!(c, '/' | '.' | '-'))?;
    let b_end = run(a_end + 1);
    if b_end == a_end + 1 {
        return None;
    }
    // A year first is the international form, which has one order only.
    let iso = a_end - start == 4;
    let (a, b) = (number(start, a_end)?, number(a_end + 1, b_end)?);
    if chars.get(b_end) == Some(&sep) {
        let y_end = run(b_end + 1);
        if y_end > b_end + 1 {
            let fits = a_end - start <= 2 && b_end - a_end - 1 <= 2 && matches!(y_end - b_end - 1, 2 | 4);
            return Some(((a, b, number(b_end + 1, y_end)), y_end, iso || !fits));
        }
    }
    // Without a year only a slash makes a date: 3.04 is a number and 3-4 a range.
    let fits = sep == '/' && a_end - start <= 2 && b_end - a_end - 1 <= 2;
    Some(((a, b, None), b_end, iso || !fits))
}

/// The order of a document's numeric dates, from its own text: `{order, sure, examples}`. A first part over 12
/// is a day (`day_first`), a second part over 12 means `month_first`; with neither on the page, or both, the order
/// is `unknown` and `sure` is false. Dates with the year first are not looked at.
pub fn date_order(text: &str) -> Value {
    let chars: Vec<char> = text.chars().collect();
    let (mut day_first, mut month_first) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < chars.len() {
        let starts = chars.get(i).is_some_and(char::is_ascii_digit)
            && !i
                .checked_sub(1)
                .and_then(|k| chars.get(k))
                .is_some_and(|c| c.is_ascii_digit() || matches!(c, '/' | '.' | '-' | ','));
        let Some(((a, b, _), end, skip)) = starts.then(|| date_at(&chars, i)).flatten() else {
            i += 1;
            continue;
        };
        let written: String = chars.get(i..end).unwrap_or_default().iter().collect();
        let followed = chars
            .get(end)
            .is_some_and(|c| c.is_ascii_digit() || matches!(c, '/' | ','))
            || (chars.get(end) == Some(&'.') && chars.get(end + 1).is_some_and(char::is_ascii_digit));
        i = end.max(i + 1);
        if skip || followed {
            continue;
        }
        if (13..=31).contains(&a) && (1..=12).contains(&b) {
            day_first.push(written);
        } else if (13..=31).contains(&b) && (1..=12).contains(&a) {
            month_first.push(written);
        }
    }
    let (order, sure, examples) = match (day_first.is_empty(), month_first.is_empty()) {
        (false, true) => (DAY_FIRST, true, day_first),
        (true, false) => (MONTH_FIRST, true, month_first),
        (true, true) => ("unknown", false, Vec::new()),
        (false, false) => {
            day_first.extend(month_first);
            ("unknown", false, day_first)
        }
    };
    finding(
        "order",
        Some(order),
        sure,
        examples.into_iter().take(EXAMPLES).collect(),
    )
}

/// Whether `order` names one of the two orders of a numeric date.
#[must_use]
pub fn is_order(order: &str) -> bool {
    matches!(order.trim(), DAY_FIRST | MONTH_FIRST)
}

/// The date `text` holds, written in numbers in `order` (`day_first` or `month_first`) with `/`, `.` or `-`
/// between them: `03/04/2026`. A year of two digits is of this century.
pub fn read_date(text: &str, order: &str) -> Result<NaiveDate, String> {
    let day_first = match order.trim() {
        DAY_FIRST => true,
        MONTH_FIRST => false,
        other => return Err(format!("{other:?} is not an order: {DAY_FIRST} or {MONTH_FIRST}")),
    };
    let misfit = || format!("{text:?} is not a date written in numbers, as 03/04/2026");
    let chars: Vec<char> = text.trim().chars().collect();
    let ((a, b, year), end, skip) = date_at(&chars, 0).ok_or_else(misfit)?;
    let Some(year) = year.filter(|_| !skip && end == chars.len()) else {
        return Err(misfit());
    };
    let year = if year < 100 { 2000 + year } else { year };
    let (day, month) = if day_first { (a, b) } else { (b, a) };
    i32::try_from(year)
        .ok()
        .and_then(|y| NaiveDate::from_ymd_opt(y, month, day))
        .ok_or_else(|| {
            format!(
                "{text:?} is not a date with the {}",
                if day_first { "day first" } else { "month first" }
            )
        })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn n(text: &str) -> Decimal {
        Decimal::from_str(text).unwrap()
    }

    #[test]
    fn a_number_is_read_in_the_style_given() {
        for (text, style, want) in [
            ("1,250.00", DOT, "1250"),
            ("1.250,00", COMMA, "1250"),
            ("1 250,00", SPACE, "1250"),
            ("1\u{202f}250,00", SPACE, "1250"),
            ("1\u{a0}250,00", "fr-FR", "1250"),
            ("1'250.50", SWISS, "1250.5"),
            ("1\u{2019}250.50", "de-CH", "1250.5"),
            ("1.250", DOT, "1.25"),
            ("1.250", COMMA, "1250"),
            ("1,250", COMMA, "1.25"),
            ("1,250", DOT, "1250"),
            ("1.250,00", "de-DE", "1250"),
            ("1,250.00", "en-US", "1250"),
            ("1.250,00", "pt-BR", "1250"),
            ("1,250.00", "es-MX", "1250"),
            ("1.250,00", "es-ES", "1250"),
            // India groups by two after the first three.
            ("1,23,456.78", DOT, "123456.78"),
            ("12,34,567", "en-IN", "1234567"),
            ("€ 1.250,00", COMMA, "1250"),
            ("1.250,00 €", COMMA, "1250"),
            ("1,250.00 USD", DOT, "1250"),
            ("USD1,250.00", DOT, "1250"),
            ("$1,250.00", DOT, "1250"),
            ("CHF 1'250.00", SWISS, "1250"),
            ("1 250,00 kr", SPACE, "1250"),
            ("R$ 1.250,00", COMMA, "1250"),
            ("(120.00)", DOT, "-120"),
            ("($120.00)", DOT, "-120"),
            ("120.00-", DOT, "-120"),
            ("-120,00", COMMA, "-120"),
            ("\u{2212}120,00 €", COMMA, "-120"),
            ("-$5", DOT, "-5"),
            ("+7", DOT, "7"),
            ("0,5", COMMA, "0.5"),
            ("1250", COMMA, "1250"),
        ] {
            assert_eq!(read_number(text, style), Ok(n(want)), "{text} as {style}");
        }
    }

    #[test]
    fn a_text_that_does_not_fit_the_style_is_refused_not_guessed() {
        for (text, style) in [
            ("1.250,00", DOT),
            ("1,250.00", COMMA),
            ("1,25", DOT),
            ("1.25", COMMA),
            ("1,2345", DOT),
            ("1.250.00", DOT),
            ("1,250'000", DOT),
            ("12 34", DOT),
            ("", DOT),
            ("abc", DOT),
            ("12 apples", DOT),
            ("1250 EURO", DOT),
            ("--5", DOT),
            ("(5)-", DOT),
            (",5", COMMA),
            ("5,", COMMA),
        ] {
            let e = read_number(text, style).unwrap_err();
            assert!(e.contains("is not a number written as"), "{text} as {style}: {e}");
        }
        for style in ["", "comma", "xx-YY", "1234"] {
            assert!(
                read_number("1", style)
                    .unwrap_err()
                    .contains("is not a number style"),
                "{style}"
            );
        }
    }

    fn found(v: &Value) -> (String, bool, Vec<String>) {
        let Value::Record(r) = v else { panic!() };
        let first = r.get_index(0).unwrap().1;
        let Some(Value::List(examples)) = r.get("examples") else {
            panic!()
        };
        (
            if first.is_null() {
                String::new()
            } else {
                first.to_text()
            },
            matches!(r.get("sure"), Some(Value::Bool(true))),
            examples.iter().map(Value::to_text).collect(),
        )
    }

    #[test]
    fn a_documents_own_numbers_say_how_it_writes_them() {
        let german = "Rechnung Nr. 2026-0417 vom 03.04.2026\n2 x Lager 6204  à 625,00   1.250,00\nMwSt 19 %  237,50\n\
                      Gesamt 1.487,50 EUR";
        assert_eq!(
            found(&number_style(german)),
            (
                COMMA.to_owned(),
                true,
                vec![
                    "625,00".into(),
                    "1.250,00".into(),
                    "237,50".into(),
                    "1.487,50".into()
                ]
            )
        );
        let us =
            "Invoice 1042, due 04/03/2026\nBearings 2 @ 625.00  1,250.00\nTax 8.25%  103.13\nTotal $1,353.13";
        assert_eq!(found(&number_style(us)).0, DOT);
        assert!(found(&number_style(us)).1);
        let french = "Facture du 03/04/2026\nRoulements 2 x 625,00  1 250,00\nTVA 20 %  250,00\nTotal 1\u{202f}500,00 €";
        assert_eq!(
            found(&number_style(french)),
            (
                SPACE.to_owned(),
                true,
                vec![
                    "625,00".into(),
                    "1 250,00".into(),
                    "250,00".into(),
                    "1\u{202f}500,00".into()
                ]
            )
        );
        let swiss = "Rechnung 03.04.2026\nLager 2 x 625.00  1'250.00\nMWST 8.1%  101.25\nTotal CHF 1'351.25";
        assert_eq!(found(&number_style(swiss)).0, SWISS);
        let indian = "Tax invoice dated 03-04-2026\nBearings 2 x 61,728.39  1,23,456.78\nGST 18%  22,222.22";
        assert_eq!(found(&number_style(indian)).0, DOT);
        assert!(found(&number_style(indian)).1);
        // One mark several times groups: the decimal mark is the other.
        assert_eq!(found(&number_style("Umsatz 1.250.000")).0, COMMA);
        // Mixed: the more common, and not sure.
        let mixed = number_style("Total 1.250,00 and 99,50 but also 1,250.00");
        assert_eq!((found(&mixed).0.as_str(), found(&mixed).1), (COMMA, false));
        assert_eq!(found(&mixed).2.len(), 3);
        let even = found(&number_style("1.250,00 or 1,250.00"));
        assert_eq!((even.0.as_str(), even.1), ("", false));
        // Nothing that says: whole numbers, a lone mark with three digits, dates, times of day.
        for text in [
            "",
            "no amounts here",
            "Qty 12 of 2026",
            "1.250 Stück",
            "on 03.04.2026 at 12:30",
            "3/4/2026",
        ] {
            assert_eq!(
                found(&number_style(text)),
                (String::new(), false, vec![]),
                "{text}"
            );
        }
    }

    #[test]
    fn a_documents_own_dates_say_their_order() {
        let order = |text: &str| {
            let (order, sure, examples) = found(&date_order(text));
            (order, sure, examples.len())
        };
        assert_eq!(
            order("Issued 03/04/2026, due 25/04/2026"),
            ("day_first".into(), true, 1)
        );
        assert_eq!(order("Lieferung 25.03.2026"), ("day_first".into(), true, 1));
        assert_eq!(order("valid until 25/03"), ("day_first".into(), true, 1));
        assert_eq!(
            order("Issued 04/03/2026, due 04/25/2026"),
            ("month_first".into(), true, 1)
        );
        assert_eq!(order("due 4-25-26"), ("month_first".into(), true, 1));
        // Every date 12 or under: it cannot be told.
        assert_eq!(
            order("Issued 03/04/2026, due 05/06/2026"),
            ("unknown".into(), false, 0)
        );
        // Dates with the year first are not looked at, nor are numbers.
        assert_eq!(
            order("2026-03-25 and 2026/25/03, 25.03 EUR, 1.25.3, 13.250,00"),
            ("unknown".into(), false, 0)
        );
        assert_eq!(order("25/03/2026 but 03/25/2026"), ("unknown".into(), false, 2));
        assert_eq!(order(""), ("unknown".into(), false, 0));
    }

    #[test]
    fn every_amount_a_document_writes_is_found_and_a_slip_of_a_thousand_is_not() {
        let german = "Rechnung vom 03.04.2026 um 12:30\n2 x Lager à 625,00   1.250,00\nGutschrift -50,00\n\
                      Skonto (12,50)\nRabatt 5,00-\nGesamt 1.487,50 EUR";
        let all = amounts_in(german, COMMA).unwrap();
        assert_eq!(
            all,
            vec![
                n("2"),
                n("625"),
                n("1250"),
                n("-50"),
                n("-12.5"),
                n("-5"),
                n("1487.5")
            ]
        );
        assert!(all.contains(&n("1250")));
        assert!(!all.contains(&n("1.25")));
        assert!(!all.contains(&n("1250000")));
        // Read the other way, the same page does not hold 1250 at all.
        let wrong = amounts_in(german, DOT).unwrap();
        assert!(!wrong.contains(&n("1250")), "{wrong:?}");
        assert_eq!(
            amounts_in("Total 1,23,456.78 (twice: 1,23,456.78)", DOT).unwrap(),
            vec![n("123456.78")]
        );
        assert_eq!(amounts_in("pages 10-12", DOT).unwrap(), vec![n("10"), n("12")]);
        assert_eq!(amounts_in("", DOT).unwrap(), Vec::<Decimal>::new());
        assert!(amounts_in("1", "nope").is_err());
    }

    #[test]
    fn a_date_is_read_in_the_order_given() {
        let d = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        assert_eq!(read_date("03/04/2026", DAY_FIRST), Ok(d(2026, 4, 3)));
        assert_eq!(read_date("03/04/2026", MONTH_FIRST), Ok(d(2026, 3, 4)));
        assert_eq!(read_date(" 3.4.26 ", DAY_FIRST), Ok(d(2026, 4, 3)));
        assert_eq!(read_date("12-25-2026", MONTH_FIRST), Ok(d(2026, 12, 25)));
        for (text, order, says) in [
            ("25/03/2026", MONTH_FIRST, "month first"),
            ("31/02/2026", DAY_FIRST, "day first"),
            ("2026-03-25", DAY_FIRST, "written in numbers"),
            ("25/03", DAY_FIRST, "written in numbers"),
            ("3 April 2026", DAY_FIRST, "written in numbers"),
            ("03/04/2026 10:00", DAY_FIRST, "written in numbers"),
            ("03/04/2026", "sideways", "is not an order"),
        ] {
            let e = read_date(text, order).unwrap_err();
            assert!(e.contains(says), "{text}: {e}");
        }
    }
}
