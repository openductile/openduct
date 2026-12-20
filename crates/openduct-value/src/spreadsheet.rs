// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Values made safe for a spreadsheet cell: text a spreadsheet would run as a formula is written as plain text.
//!
//! A sheet reads a cell "as typed": text starting with `=` is a formula, and so is `@`, and `+` or `-` followed by
//! anything but an amount. A value from a form or from anyone outside, written as it is, can therefore run when the
//! sheet or CSV file is opened (`=IMPORTXML(...)`, `=HYPERLINK(...)`: formula or CSV injection). A `'` in front makes
//! the sheet keep the text as it is and hide the mark. Amounts (`-12.50`, `+3%`, `-$1,200`) are left alone, so the
//! sheet still reads them as numbers. Both formula engines call [`spreadsheet_safe`], so they answer alike.

use crate::Value;

/// `value` with every text a spreadsheet would run as a formula (or whose own leading `'` it would eat) given a `'`
/// in front. Lists and records are gone through; other values stay as they are.
pub fn spreadsheet_safe(value: &Value) -> Value {
    match value {
        Value::Text(t) if runs_as_formula(t) => Value::text(format!("'{t}")),
        Value::List(items) => Value::list(items.iter().map(spreadsheet_safe).collect()),
        Value::Record(fields) => Value::record(
            fields
                .iter()
                .map(|(name, v)| (name.clone(), spreadsheet_safe(v)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Whether a spreadsheet, reading `text` as typed, would take it for a formula, or eat its first `'`.
pub fn runs_as_formula(text: &str) -> bool {
    match text.chars().next() {
        Some('=' | '@' | '\'' | '\t' | '\r' | '\n') => true,
        Some('+' | '-') => !is_amount(&text[1..]),
        _ => false,
    }
}

/// Whether what follows a `+` or `-` is an amount a sheet reads as a number: one space at most, a currency sign at
/// most, digits (in groups of three after commas, or not), a fraction, an exponent, a `%`.
fn is_amount(after_sign: &str) -> bool {
    let rest = after_sign.strip_prefix(' ').unwrap_or(after_sign);
    let rest = match rest.chars().next() {
        Some(c @ ('$' | '€' | '£' | '¥' | '₹')) => &rest[c.len_utf8()..],
        _ => rest,
    };
    let rest = rest.strip_suffix('%').unwrap_or(rest);
    let (mantissa, exponent) = match rest.find(['e', 'E']) {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    if let Some(e) = exponent
        && !digits(e.strip_prefix(['+', '-']).unwrap_or(e))
    {
        return false;
    }
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (mantissa, None),
    };
    if fraction.is_some_and(|f| !digits(f)) {
        return false;
    }
    if whole.is_empty() {
        return fraction.is_some();
    }
    let mut groups = whole.split(',');
    let first = groups.next().unwrap_or_default();
    if !whole.contains(',') {
        return digits(first);
    }
    digits(first) && first.len() <= 3 && groups.all(|g| g.len() == 3 && digits(g))
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_marked_and_amounts_are_not() {
        for formula in [
            "=1+1", "@SUM(A1)", "+A1", "-SUM(A1)", "-1+2", "+", "-", "-$", "'x", "\t=1", "-1,23", "-1e",
        ] {
            assert!(runs_as_formula(formula), "{formula}");
        }
        for kept in [
            "-12.50",
            "+3",
            "-5%",
            "+3.2e4",
            "-$1,200",
            "-€40",
            "- 7",
            "-.5",
            "-1,234,567.89",
            "Ada",
            "",
        ] {
            assert!(!runs_as_formula(kept), "{kept}");
        }
    }
}
