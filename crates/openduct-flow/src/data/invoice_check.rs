// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `invoice_check` step: an invoice read by a model or by OCR, checked by rules - its arithmetic to the cent,
//! and the traps arithmetic alone does not catch. A model that drops a factor of a thousand from the price, the
//! line and the total alike leaves every sum in balance; all zeros add up; a buyer taken for the supplier and US
//! dollars taken for Canadian ones pass any sum. Each rule has a name, so a workflow and a reviewer can say which
//! one an invoice failed.
//!
//! The step reads no file and asks no model: it is given the record (`invoice`), and optionally the document's
//! text, the sources an `extract` step gave, the workspace's own companies and its suppliers' currencies.

use std::str::FromStr;

use openduct_value::written;
use rust_decimal::{Decimal, RoundingStrategy};
use serde_json::{Map, Value as Json, json};

use crate::model::Tree;
use crate::template::Template;

/// How an invoice rounds its tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rounding {
    /// Each line's tax rounded, then added.
    PerLine,
    /// The tax worked out on the sum, then rounded.
    PerTotal,
    /// Either of them.
    Either,
}

/// An `invoice_check` step.
#[derive(Debug, Clone)]
pub struct InvoiceCheckStep {
    /// The invoice as read: supplier, supplier_tax_id, number, date, due, currency, subtotal, tax_lines, total, lines.
    pub invoice: Tree,
    /// The document's text: for how it writes numbers and dates, and whether its amounts are in it.
    pub text: Option<Template>,
    /// What an `extract` step with `sources: true` gave as `sources`.
    pub sources: Option<Tree>,
    /// The fields worked out rather than printed, as that step's `calculated` names them.
    pub calculated: Option<Tree>,
    /// The workspace's own companies: tax ids and names.
    pub own_companies: Option<Tree>,
    /// Each supplier's currency, by tax id or name.
    pub supplier_currencies: Option<Tree>,
    /// The invoice's file, for its hash.
    pub file: Option<Tree>,
    /// The order of the invoice's dates, when the workflow knows it (`day_first`, `month_first`).
    pub date_order: Option<String>,
    pub rounding: Rounding,
    /// How far a sum may be off: 0, to the cent.
    pub tolerance: Decimal,
}

/// What the step is given, worked out.
#[derive(Debug)]
pub(crate) struct Given<'a> {
    pub(crate) invoice: &'a Json,
    pub(crate) text: Option<&'a str>,
    pub(crate) sources: &'a Json,
    pub(crate) calculated: &'a [String],
    pub(crate) own_companies: &'a [String],
    pub(crate) supplier_currencies: &'a Json,
    pub(crate) date_order: Option<&'a str>,
    pub(crate) rounding: Rounding,
    pub(crate) tolerance: Decimal,
}

/// The words that end a company's name without being part of it, as the key leaves them out.
const LEGAL: &[&str] = &[
    "gmbh",
    "mbh",
    "ag",
    "kg",
    "ug",
    "ohg",
    "gbr",
    "se",
    "ev",
    "ltd",
    "limited",
    "llc",
    "llp",
    "lp",
    "plc",
    "inc",
    "incorporated",
    "corp",
    "corporation",
    "co",
    "company",
    "sa",
    "sas",
    "sasu",
    "sarl",
    "eurl",
    "snc",
    "srl",
    "srls",
    "spa",
    "sl",
    "slu",
    "bv",
    "nv",
    "vof",
    "ab",
    "as",
    "asa",
    "aps",
    "oy",
    "oyj",
    "lda",
    "ltda",
    "pvt",
    "pte",
    "pty",
    "kk",
    "sp",
    "zoo",
    "sro",
    "kft",
    "doo",
    "and",
];

/// What in a text says it is a credit note.
const CREDIT_WORDS: &[&str] = &[
    "credit note",
    "credit memo",
    "avoir",
    "gutschrift",
    "rechnungskorrektur",
    "nota di credito",
    "nota de crédito",
    "nota de credito",
    "creditnota",
];

/// A company's name as it compares: lower case, no marks between its words, its legal form left off the end.
pub(crate) fn plain_name(name: &str) -> String {
    let lower = name.to_lowercase().replace('.', "");
    let mut words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    while words.len() > 1 && words.last().is_some_and(|w| LEGAL.contains(w)) {
        words.pop();
    }
    words.concat()
}

/// A tax id as it compares: its letters and digits, capitals.
fn plain_id(id: &str) -> String {
    id.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

fn text_of<'a>(record: &'a Json, name: &str) -> Option<&'a str> {
    record
        .get(name)
        .and_then(Json::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn cents(n: Decimal) -> Decimal {
    n.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

fn shown(n: Decimal) -> String {
    n.normalize().to_string()
}

/// The currency a code or a sign names: `Ok` when it names one, `Err(true)` when it could be several, `Err(false)`
/// when it is neither.
fn currency_of(written: &str) -> Result<String, bool> {
    let w = written.trim();
    let upper = w.to_uppercase();
    let code = match upper.as_str() {
        "€" => "EUR",
        "£" => "GBP",
        "₹" => "INR",
        "₩" => "KRW",
        "₽" => "RUB",
        "₺" => "TRY",
        "₪" => "ILS",
        "₫" => "VND",
        "฿" => "THB",
        "₴" => "UAH",
        "₦" => "NGN",
        "₱" => "PHP",
        "ZŁ" => "PLN",
        "KČ" => "CZK",
        "US$" => "USD",
        "C$" | "CA$" => "CAD",
        "A$" | "AU$" => "AUD",
        "NZ$" => "NZD",
        "HK$" => "HKD",
        "S$" => "SGD",
        "R$" => "BRL",
        // One sign, several currencies: dollars of many countries, yen or yuan, crowns, rand or rupees or reais.
        "$" | "¥" | "KR" | "KR." | "R" | "RS" | "RS." | "FR" | "FR." => return Err(true),
        _ if upper.len() == 3 && upper.bytes().all(|b| b.is_ascii_uppercase()) => return Ok(upper),
        _ => return Err(false),
    };
    Ok(code.to_owned())
}

struct Check<'a> {
    g: &'a Given<'a>,
    problems: Vec<Json>,
    notes: Vec<String>,
    /// The amounts the document writes, when its text is given.
    printed: Option<Vec<Decimal>>,
}

impl Check<'_> {
    fn problem(&mut self, rule: &str, field: &str, message: String) {
        self.problems
            .push(json!({ "rule": rule, "field": field, "message": message }));
    }

    /// A field's number: a JSON number, or a plain one as text. Anything else is a problem of its own.
    fn number(&mut self, record: &Json, name: &str, path: &str) -> Option<Decimal> {
        let read = match record.get(name) {
            None | Some(Json::Null) => return None,
            Some(Json::Number(n)) => Decimal::from_str(&n.to_string())
                .or_else(|_| Decimal::from_scientific(&n.to_string()))
                .ok(),
            Some(Json::String(t)) if t.trim().is_empty() => return None,
            Some(Json::String(t)) => Decimal::from_str(t.trim()).ok(),
            Some(_) => None,
        };
        if read.is_none() {
            self.problem(
                "not_a_number",
                path,
                format!("{path} is not a number: read it first (value(text, style))"),
            );
        }
        read
    }

    fn within(&self, a: Decimal, b: Decimal) -> bool {
        (a - b).abs() <= self.g.tolerance
    }

    /// `in_text`: an amount the invoice gives is one the document writes.
    fn in_text(&mut self, amount: Decimal, path: &str) {
        if self.g.calculated.iter().any(|c| c == path) {
            self.notes
                .push(format!("{path}: calculated, not on the document"));
            return;
        }
        let Some(printed) = &self.printed else { return };
        let n = amount.normalize();
        if !printed.iter().any(|p| *p == n || *p == -n) {
            self.problem(
                "in_text",
                path,
                format!("{path}: {} is not an amount the document writes", shown(amount)),
            );
        }
    }

    /// The lines: each one's own arithmetic, and their sum. Gives the sum, when every line has an amount.
    fn lines(&mut self, lines: &[Json]) -> Option<Decimal> {
        let mut sum = Some(Decimal::ZERO);
        for (i, line) in lines.iter().enumerate() {
            let at = format!("lines[{i}]");
            let amount = self.number(line, "amount", &format!("{at}.amount"));
            let qty = self.number(line, "qty", &format!("{at}.qty"));
            let rate = self.number(line, "rate", &format!("{at}.rate"));
            let Some(amount) = amount else {
                sum = None;
                continue;
            };
            sum = sum.map(|s| s + amount);
            // What the extract step found of this amount's quote: not in the text, or no quote at all.
            let source = self.g.sources.pointer(&format!("/lines/{i}/amount"));
            let unsupported =
                source.is_some_and(|s| s.get("found") == Some(&Json::Bool(false)) || s["quote"].is_null());
            if unsupported {
                self.problem(
                    "line_blank",
                    &format!("{at}.amount"),
                    format!(
                        "line {}: its amount {} is not in the text: a blank filled in, or a row made up",
                        i + 1,
                        shown(amount)
                    ),
                );
            } else {
                self.in_text(amount, &format!("{at}.amount"));
            }
            match (qty, rate) {
                (Some(qty), Some(rate)) => {
                    let made = cents(qty * rate);
                    if !self.within(made, amount) {
                        self.problem(
                            "line_math",
                            &format!("{at}.amount"),
                            format!(
                                "line {}: {} x {} is {}, not {}",
                                i + 1,
                                shown(qty),
                                shown(rate),
                                shown(made),
                                shown(amount)
                            ),
                        );
                    }
                }
                _ => self.notes.push(format!(
                    "line {}: its amount is taken as given: it has no quantity and rate to check it by",
                    i + 1
                )),
            }
            if amount.is_sign_negative() && !amount.is_zero() {
                self.problem(
                    "credit_note",
                    &format!("{at}.amount"),
                    format!(
                        "line {}: a negative amount ({}): for a person to look at",
                        i + 1,
                        shown(amount)
                    ),
                );
            }
        }
        sum
    }

    /// The tax: each tax line's own arithmetic. Gives the tax in all, when it can be told.
    fn tax(&mut self, invoice: &Json, subtotal: Option<Decimal>, lines: &[Json]) -> Option<Decimal> {
        let given: Vec<Json> = match invoice.get("tax_lines") {
            Some(Json::Array(all)) if !all.is_empty() => all.clone(),
            _ => {
                // One tax for the whole invoice: an amount, a rate, or both.
                let mut one = Map::new();
                for (from, to) in [("tax", "amount"), ("tax_rate", "rate")] {
                    if let Some(v) = invoice.get(from).filter(|v| !v.is_null()) {
                        one.insert(to.to_owned(), v.clone());
                    }
                }
                if one.is_empty() {
                    return Some(Decimal::ZERO);
                }
                vec![Json::Object(one)]
            }
        };
        let own_field = invoice.get("tax_lines").is_none_or(|t| !t.is_array());
        let alone = given.len() == 1;
        let mut total = Some(Decimal::ZERO);
        for (i, line) in given.iter().enumerate() {
            let at = if own_field {
                "tax".to_owned()
            } else {
                format!("tax_lines[{i}]")
            };
            let path = |name: &str| {
                if own_field {
                    (if name == "rate" { "tax_rate" } else { "tax" }).to_owned()
                } else {
                    format!("{at}.{name}")
                }
            };
            let rate = self.number(line, "rate", &path("rate"));
            let amount = self.number(line, "amount", &path("amount"));
            // One tax with no base of its own is on the subtotal.
            let base = self
                .number(line, "base", &path("base"))
                .or(if alone { subtotal } else { None });
            let amount = match (amount, rate, base) {
                (Some(amount), Some(rate), Some(base)) => {
                    let exact = base * rate / Decimal::ONE_HUNDRED;
                    if !self.tax_fits(exact, amount, rate, lines) {
                        self.problem(
                            "tax_lines",
                            &path("amount"),
                            format!(
                                "{}% of {} is {}, not {}",
                                shown(rate),
                                shown(base),
                                shown(cents(exact)),
                                shown(amount)
                            ),
                        );
                    }
                    self.in_text(amount, &path("amount"));
                    Some(amount)
                }
                (Some(amount), _, _) => {
                    self.in_text(amount, &path("amount"));
                    Some(amount)
                }
                (None, Some(rate), Some(base)) => {
                    let made = cents(base * rate / Decimal::ONE_HUNDRED);
                    self.notes.push(format!(
                        "tax calculated from rate: {}% of {} is {}",
                        shown(rate),
                        shown(base),
                        shown(made)
                    ));
                    Some(made)
                }
                _ => {
                    self.problem(
                        "tax_lines",
                        &at,
                        "a tax with no amount, and no rate and base to work it out from".to_owned(),
                    );
                    None
                }
            };
            total = match (total, amount) {
                (Some(t), Some(a)) => Some(t + a),
                _ => None,
            };
        }
        total
    }

    /// Whether a tax amount is what its rate gives: rounded on the base, or rounded line by line.
    fn tax_fits(&self, exact: Decimal, amount: Decimal, rate: Decimal, lines: &[Json]) -> bool {
        let per_total = self.within(cents(exact), amount);
        let per_line = || {
            let rated: Vec<(Decimal, Decimal)> = lines
                .iter()
                .filter_map(|l| {
                    let n = |name: &str| l.get(name).and_then(|v| Decimal::from_str(&v.to_string()).ok());
                    Some((n("tax_rate")?, n("amount")?))
                })
                .collect();
            if rated.len() == lines.len() && !lines.is_empty() {
                // Every line says its own rate: the tax of this rate's lines, each rounded.
                let made: Decimal = rated
                    .iter()
                    .filter(|(r, _)| *r == rate)
                    .map(|(r, a)| cents(*a * *r / Decimal::ONE_HUNDRED))
                    .sum();
                self.within(made, amount)
            } else {
                // Rounding each line moves the tax by half a cent a line at most.
                let room = Decimal::new(5, 3) * Decimal::from(lines.len().max(1));
                (exact - amount).abs() <= room + self.g.tolerance
            }
        };
        match self.g.rounding {
            Rounding::PerTotal => per_total,
            Rounding::PerLine => per_line(),
            Rounding::Either => per_total || per_line(),
        }
    }

    /// The currency the invoice is in, when it can be told.
    fn currency(&mut self, invoice: &Json) -> Option<String> {
        let known = {
            let by = |key: Option<&str>, plain: &dyn Fn(&str) -> String| {
                let key = key?;
                let map = self.g.supplier_currencies.as_object()?;
                map.iter()
                    .find(|(k, _)| k.as_str() == key || plain(k) == plain(key))
                    .and_then(|(_, v)| v.as_str())
                    .and_then(|c| currency_of(c).ok())
            };
            by(text_of(invoice, "supplier_tax_id"), &plain_id)
                .or_else(|| by(text_of(invoice, "supplier"), &plain_name))
        };
        let Some(written) = text_of(invoice, "currency") else {
            if known.is_none() {
                self.problem(
                    "currency",
                    "currency",
                    "the invoice names no currency, and none is known for this supplier".to_owned(),
                );
            }
            return known;
        };
        match (currency_of(written), known) {
            (Ok(code), Some(known)) if code != known => {
                self.problem(
                    "currency",
                    "currency",
                    format!("the invoice is in {code}, and this supplier's are in {known}"),
                );
                Some(code)
            }
            (Ok(code), _) => Some(code),
            (Err(true), Some(known)) => Some(known),
            (Err(several), None) => {
                self.problem(
                    "currency",
                    "currency",
                    if several {
                        format!(
                            "{written:?} is the sign of more than one currency, and none is known for this supplier"
                        )
                    } else {
                        format!("{written:?} is not a currency's code or sign")
                    },
                );
                None
            }
            (Err(false), Some(_)) => {
                self.problem(
                    "currency",
                    "currency",
                    format!("{written:?} is not a currency's code or sign"),
                );
                None
            }
        }
    }

    /// A date as `2026-04-03`: written so, or read in the order known, or in the only order it reads.
    fn date(&mut self, invoice: &Json, name: &str, order: Option<&str>) -> Option<chrono::NaiveDate> {
        let raw = text_of(invoice, name)?;
        let day = raw.get(..10).unwrap_or(raw);
        if let Ok(iso) = chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
            return Some(iso);
        }
        let read = match order {
            Some(order) => written::read_date(raw, order),
            None => match (
                written::read_date(raw, written::DAY_FIRST),
                written::read_date(raw, written::MONTH_FIRST),
            ) {
                (Ok(a), Ok(b)) if a == b => Ok(a),
                (Ok(a), Err(_)) | (Err(_), Ok(a)) => Ok(a),
                (Ok(_), Ok(_)) => Err(format!(
                    "{raw} is one day with the day first and another with the month first, and the document does \
                     not say which"
                )),
                (Err(e), Err(_)) => Err(e),
            },
        };
        match read {
            Ok(date) => Some(date),
            Err(why) => {
                self.problem("dates", name, format!("{name}: {why}"));
                None
            }
        }
    }
}

/// The key a duplicate is found by: the supplier - its tax id, or its name without its legal form - and the
/// invoice's number without spaces, its leading zeros kept. Never the number alone: two suppliers use the same one.
pub(crate) fn key_of(invoice: &Json) -> Option<String> {
    let number: String = text_of(invoice, "number")?
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect();
    let supplier = match text_of(invoice, "supplier_tax_id").map(plain_id) {
        Some(id) if !id.is_empty() => id,
        _ => plain_name(text_of(invoice, "supplier")?),
    };
    (!supplier.is_empty() && !number.is_empty()).then(|| format!("{supplier}|{number}"))
}

/// Checks an invoice: `{ok, document_type, problems, notes, currency, style, date_order, date, due, key}`.
pub(crate) fn check(g: &Given<'_>) -> Result<Json, String> {
    let invoice = g.invoice;
    if !invoice.is_object() {
        return Err("invoice: the invoice's record, as an extract step gives it".to_owned());
    }
    // How the document writes numbers and dates, from its own text.
    let found = |v: openduct_expr::Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
    let sure = |f: &Json, name: &str| {
        (f.get("sure") == Some(&Json::Bool(true)))
            .then(|| f.get(name).and_then(Json::as_str).map(str::to_owned))
            .flatten()
    };
    let style = g
        .text
        .and_then(|t| sure(&found(written::number_style(t)), "style"));
    let order = g
        .date_order
        .map(str::to_owned)
        .or_else(|| g.text.and_then(|t| sure(&found(written::date_order(t)), "order")));
    let printed = g.text.map(|t| {
        // The style not settled, an amount may be among those of either reading.
        let styles: Vec<&str> = match style.as_deref() {
            Some(s) => vec![s],
            None => vec![written::DOT, written::COMMA],
        };
        styles
            .iter()
            .flat_map(|s| written::amounts_in(t, s).unwrap_or_default())
            .collect::<Vec<Decimal>>()
    });
    let mut c = Check {
        g,
        problems: Vec::new(),
        notes: Vec::new(),
        printed,
    };
    for name in ["supplier", "number"] {
        if text_of(invoice, name).is_none()
            && !(name == "supplier" && text_of(invoice, "supplier_tax_id").is_some())
        {
            c.problem("missing", name, format!("the invoice has no {name}"));
        }
    }
    let no_lines = Vec::new();
    let lines = invoice.get("lines").and_then(Json::as_array).unwrap_or(&no_lines);
    if lines.is_empty() {
        c.problem("has_lines", "lines", "the invoice has no lines".to_owned());
    }
    let lines_sum = c.lines(lines);
    let subtotal = c.number(invoice, "subtotal", "subtotal");
    let total = c.number(invoice, "total", "total");
    if let (Some(sum), Some(subtotal)) = (lines_sum.filter(|_| !lines.is_empty()), subtotal)
        && !c.within(sum, subtotal)
    {
        c.problem(
            "lines_sum",
            "subtotal",
            format!(
                "the lines come to {}, and the subtotal is {}",
                shown(sum),
                shown(subtotal)
            ),
        );
    }
    // With no subtotal given, the lines are it.
    let net = subtotal.or(lines_sum.filter(|_| !lines.is_empty()));
    if let Some(subtotal) = subtotal {
        c.in_text(subtotal, "subtotal");
    }
    let tax = c.tax(invoice, net, lines);
    match total {
        None => c.problem("not_zero", "total", "the invoice has no total".to_owned()),
        Some(total) => {
            c.in_text(total, "total");
            if total.is_zero() || subtotal.is_some_and(|s| s.is_zero()) {
                // Nothing at all adds up as well as anything: 0 + 0 = 0.
                c.problem(
                    "not_zero",
                    if total.is_zero() { "total" } else { "subtotal" },
                    "the total and the subtotal must not be 0".to_owned(),
                );
            }
            if let (Some(net), Some(tax)) = (net, tax)
                && !c.within(net + tax, total)
            {
                c.problem(
                    "total_sum",
                    "total",
                    if tax.is_zero() {
                        format!(
                            "the subtotal is {} and the total {}, and no tax is given",
                            shown(net),
                            shown(total)
                        )
                    } else {
                        format!(
                            "{} + tax {} is {}, not {}",
                            shown(net),
                            shown(tax),
                            shown(net + tax),
                            shown(total)
                        )
                    },
                );
            }
        }
    }
    // A credit note is for a person: its sign is never changed to make a sum pass.
    let says_credit = g.text.is_some_and(|t| {
        let lower = t.to_lowercase();
        CREDIT_WORDS.iter().any(|w| lower.contains(w))
    });
    let negative = total.is_some_and(|t| t.is_sign_negative() && !t.is_zero());
    let document_type = if says_credit || negative {
        c.problem(
            "credit_note",
            "total",
            "a credit note: for a person to look at; its amounts are left as they are".to_owned(),
        );
        "credit_note"
    } else {
        "invoice"
    };
    let currency = c.currency(invoice);
    let own = |plain: &dyn Fn(&str) -> String, value: Option<&str>| {
        value
            .map(plain)
            .filter(|v| !v.is_empty())
            .is_some_and(|v| g.own_companies.iter().any(|o| plain(o) == v))
    };
    if own(&plain_id, text_of(invoice, "supplier_tax_id")) || own(&plain_name, text_of(invoice, "supplier")) {
        c.problem(
            "own_company",
            "supplier",
            "the supplier is one of your own companies: the buyer was taken for the supplier".to_owned(),
        );
    }
    let date = c.date(invoice, "date", order.as_deref());
    let due = c.date(invoice, "due", order.as_deref());
    if let (Some(date), Some(due)) = (date, due)
        && due < date
    {
        c.problem(
            "dates",
            "due",
            format!("due on {due}, before the invoice's date {date}"),
        );
    }
    Ok(json!({
        "ok": c.problems.is_empty(),
        "document_type": document_type,
        "problems": c.problems,
        "notes": c.notes,
        "currency": currency,
        "style": style,
        "date_order": order,
        "date": date.map(|d| d.to_string()),
        "due": due.map(|d| d.to_string()),
        "key": key_of(invoice),
    }))
}

#[cfg(test)]
#[path = "invoice_check_tests.rs"]
mod tests;
