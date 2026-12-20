// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Money as the `price` step works with it: exact decimals, rounded half away from zero to the currency's smallest
//! unit, and written the way an example shows (`R$ 1.234,56`, `1,234.56 EUR`, `¥1,234`).

use rust_decimal::{Decimal, RoundingStrategy};

/// How amounts are written: read from an example of one thousand two hundred and thirty-four and a bit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Money {
    before: String,
    after: String,
    thousands: Option<char>,
    decimal: char,
    /// The digits after the decimal mark: what amounts are rounded to.
    pub places: u32,
}

impl Default for Money {
    fn default() -> Self {
        Self {
            before: String::new(),
            after: String::new(),
            thousands: Some(','),
            decimal: '.',
            places: 2,
        }
    }
}

impl Money {
    /// Reads the way amounts are written from `example`: `1234.56` written out, with what stands before and after
    /// it - `R$ 1.234,56`, `1,234.56`, `1 234,56 kr`, `¥1,234`.
    pub fn read(example: &str) -> Result<Self, String> {
        let wanted = || {
            format!(
                "{example:?}: an example of how 1234.56 is written, as \"R$ 1.234,56\", \"1,234.56\" or \"¥1,234\""
            )
        };
        let first = example.find(|c: char| c.is_ascii_digit()).ok_or_else(wanted)?;
        let last = example.rfind(|c: char| c.is_ascii_digit()).ok_or_else(wanted)?;
        let (before, rest) = example.split_at(first);
        let (number, after) = rest.split_at(last - first + 1);
        let digits: String = number.chars().filter(char::is_ascii_digit).collect();
        let marks: Vec<char> = number.chars().filter(|c| !c.is_ascii_digit()).collect();
        let (thousands, decimal, places) = match (digits.as_str(), marks.as_slice()) {
            ("1234", []) => (None, '.', 0),
            ("1234", [t]) => (Some(*t), '.', 0),
            ("123456", [d]) => (None, *d, 2),
            ("123456", [t, d]) if t != d => (Some(*t), *d, 2),
            ("1234567", [t, d]) if t != d => (Some(*t), *d, 3),
            _ => return Err(wanted()),
        };
        Ok(Self {
            before: before.to_owned(),
            after: after.to_owned(),
            thousands,
            decimal,
            places,
        })
    }

    /// `amount` rounded to the currency's smallest unit, a half away from zero.
    pub fn round(&self, amount: Decimal) -> Decimal {
        amount.round_dp_with_strategy(self.places, RoundingStrategy::MidpointAwayFromZero)
    }

    /// `amount` as the example writes amounts; a negative one with `-` before everything.
    pub fn written(&self, amount: Decimal) -> String {
        let rounded = self.round(amount);
        let plain = format!("{:.*}", self.places as usize, rounded.abs());
        let (whole, part) = plain.split_once('.').unwrap_or((plain.as_str(), ""));
        let mut grouped = String::new();
        for (i, digit) in whole.chars().enumerate() {
            if i > 0
                && (whole.len() - i) % 3 == 0
                && let Some(mark) = self.thousands
            {
                grouped.push(mark);
            }
            grouped.push(digit);
        }
        let sign = if rounded.is_sign_negative() && !rounded.is_zero() {
            "-"
        } else {
            ""
        };
        let part = if part.is_empty() {
            String::new()
        } else {
            format!("{}{part}", self.decimal)
        };
        format!("{sign}{}{grouped}{part}{}", self.before, self.after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(text: &str) -> Decimal {
        text.parse().unwrap_or_default()
    }

    #[test]
    fn amounts_are_written_as_the_example_writes_them() {
        for (example, amount, written) in [
            ("R$ 1.234,56", "12.9", "R$ 12,90"),
            ("R$ 1.234,56", "-1234567.891", "-R$ 1.234.567,89"),
            ("1,234.56", "1000", "1,000.00"),
            ("1 234,56 kr", "98765.4", "98 765,40 kr"),
            ("¥1,234", "1234.5", "¥1,235"),
            ("1234.56", "1234.5", "1234.50"),
            ("1.234,567 KWD", "1.0005", "1,001 KWD"),
        ] {
            let money = Money::read(example).unwrap_or_default();
            assert_eq!(money.written(d(amount)), written, "{example} {amount}");
        }
        assert_eq!(Money::default().written(d("0.005")), "0.01");
        assert_eq!(Money::default().written(d("-0.004")), "0.00");
    }

    #[test]
    fn an_example_that_is_not_1234_56_is_refused() {
        for example in ["", "R$", "12.50", "1.234.56", "one thousand"] {
            assert!(Money::read(example).is_err(), "{example}");
        }
    }
}
