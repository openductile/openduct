// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What the UBL and CII readers share: numbers and dates read as EN 16931 writes them, and what could not be read
//! noted as a problem instead of failing the whole invoice.

use std::str::FromStr;

use rust_decimal::Decimal;

use super::model::{Id, Num, Problem};
use super::xml::Element;

/// The problems met while reading an invoice.
#[derive(Debug, Default)]
pub(crate) struct Reading {
    pub(crate) problems: Vec<Problem>,
}

/// An identifier, with the scheme an attribute names.
pub(crate) fn id_of(element: Option<&Element>, scheme: &str) -> Option<Id> {
    let e = element?;
    Some(Id {
        id: e.own_text()?,
        scheme: e
            .attribute(scheme)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
    })
}

/// Text that is not empty.
pub(crate) fn some(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.is_empty())
}

impl Reading {
    /// A number as XML writes a decimal (`1234.50`, `-3`); anything else - `1,5`, `1e3` - is a problem.
    pub(crate) fn num(&mut self, element: Option<&Element>, field: &str, what: &str) -> Option<Num> {
        let text = element?.own_text()?;
        let plain = text
            .strip_prefix('+')
            .unwrap_or(&text)
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == '-');
        match Decimal::from_str(&text).ok().filter(|_| plain) {
            Some(n) => Some(Num(n)),
            None => {
                self.problems.push(Problem::new(
                    "number",
                    field,
                    format!("{what} is not a number: {text:?}"),
                ));
                None
            }
        }
    }

    /// A date as UBL writes it (`2026-12-13`, perhaps with a zone after it), checked to be a day of the calendar.
    pub(crate) fn date(&mut self, element: Option<&Element>, field: &str, what: &str) -> Option<String> {
        let text = element?.own_text()?;
        let day = text.get(..10).unwrap_or(&text);
        self.day(day, &text, field, what)
    }

    /// A date as CII writes it: `<DateTimeString format="102">20261213</DateTimeString>` - or, in the profiles that
    /// allow them, a month (`610`, `202612`) or a week (`616`, `202650`), given as written.
    pub(crate) fn cii_date(&mut self, holder: Option<&Element>, field: &str, what: &str) -> Option<String> {
        let string = holder?.child("DateTimeString")?;
        let text = string.own_text()?;
        match string.attribute("format").unwrap_or("102") {
            "102" => {
                let day = match (text.get(..4), text.get(4..6), text.get(6..8)) {
                    (Some(y), Some(m), Some(d)) if text.len() == 8 => format!("{y}-{m}-{d}"),
                    _ => String::new(),
                };
                self.day(&day, &text, field, what)
            }
            "610" | "616" => Some(text),
            other => {
                self.problems.push(Problem::new(
                    "date",
                    field,
                    format!("{what} is written in format {other}, not 102 (YYYYMMDD): {text:?}"),
                ));
                None
            }
        }
    }

    fn day(&mut self, day: &str, written: &str, field: &str, what: &str) -> Option<String> {
        if chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").is_ok() {
            return Some(day.to_owned());
        }
        self.problems.push(Problem::new(
            "date",
            field,
            format!("{what} is not a day of the calendar: {written:?}"),
        ));
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::einvoice::xml::parse;

    #[test]
    fn numbers_and_dates_read_as_written_and_others_are_problems() {
        let x = parse(
            "<x><a>1234.50</a><b>1,5</b><c>2026-02-30</c><d>2026-12-13+01:00</d>\
             <e><DateTimeString format=\"102\">20261213</DateTimeString></e>\
             <f><DateTimeString format=\"610\">202612</DateTimeString></f><g>1e3</g></x>",
        )
        .unwrap();
        let mut r = Reading::default();
        assert_eq!(
            r.num(x.child("a"), "BT-1", "a").unwrap().0,
            Decimal::new(123_450, 2)
        );
        assert!(r.num(x.child("b"), "BT-2", "b").is_none());
        assert!(r.num(x.child("g"), "BT-2", "g").is_none());
        assert!(r.date(x.child("c"), "BT-3", "c").is_none());
        assert_eq!(r.date(x.child("d"), "BT-4", "d").unwrap(), "2026-12-13");
        assert_eq!(r.cii_date(x.child("e"), "BT-5", "e").unwrap(), "2026-12-13");
        assert_eq!(r.cii_date(x.child("f"), "BT-6", "f").unwrap(), "202612");
        assert!(r.num(x.child("missing"), "BT-7", "m").is_none());
        let rules: Vec<&str> = r.problems.iter().map(|p| p.rule.as_str()).collect();
        assert_eq!(rules, ["number", "number", "date"]);
    }
}
