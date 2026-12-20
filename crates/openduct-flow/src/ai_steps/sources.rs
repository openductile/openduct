// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Where each value of an `extract` step (or an `ai` step with a schema) came from: with `sources: true` the model
//! gives, beside its values, the shortest exact quote from the text for each, and the step checks every quote
//! itself - that it is in the text, and that the value is in the quote. A value the text does not support (a row
//! invented to make a sum balance, an amount read a thousand times too small) is named under `unsupported`.
//!
//! The quotes come from the text the model was already given: nothing more is sent anywhere. Only white space and
//! capitals are forgiven when a quote is looked for: a looser match would let invented text pass.

use std::str::FromStr;

use openduct_value::written;
use serde_json::{Map, Value as Json, json};

/// The longest quote taken: a line, not a paragraph.
const MAX_QUOTE: usize = 300;
/// The most values checked, and so named in a result.
const MAX_VALUES: usize = 5_000;

/// What a value the text does not support does to the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unsupported {
    /// The step succeeds, with `needs_review: true`.
    Review,
    /// The step fails, as an answer that misses its schema does.
    Fail,
    /// Reported only.
    Keep,
}

impl Unsupported {
    pub(crate) fn of(name: Option<&str>) -> Option<Self> {
        match name {
            None | Some("review") => Some(Self::Review),
            Some("fail") => Some(Self::Fail),
            Some("keep") => Some(Self::Keep),
            Some(_) => None,
        }
    }
}

/// What the model is told, after the schema.
pub(crate) const TOLD: &str = "Answer as {\"values\": ..., \"quotes\": ...}. \"values\" meets the schema above. \
    \"quotes\" has the same shape and, in place of each value, the shortest exact quote from the text that gives it: \
    copied character for character, at most one line. A quote is null where the value is null, and where the \
    value is worked out rather than printed (a field marked x-derived).";

fn has_fields(schema: &Json) -> bool {
    schema.get("properties").is_some_and(Json::is_object)
}

fn derived(schema: &Json) -> bool {
    schema.get("x-derived") == Some(&Json::Bool(true))
}

/// The shape of the quotes for `schema`: a text or null where it has a value, records and lists of records as it
/// has them.
fn mirror(schema: &Json) -> Json {
    if has_fields(schema) {
        let mut properties = Map::new();
        for (name, sub) in schema["properties"].as_object().into_iter().flatten() {
            if !derived(sub) {
                properties.insert(name.clone(), mirror(sub));
            }
        }
        return json!({ "type": ["object", "null"], "properties": properties });
    }
    match schema.get("items") {
        Some(items) if has_fields(items) => json!({ "type": ["array", "null"], "items": mirror(items) }),
        _ => json!({ "type": ["string", "null"] }),
    }
}

/// The schema the model's answer is held to with sources: its values, and a quote for each.
pub(crate) fn asked(schema: &Json) -> Json {
    json!({
        "type": "object",
        "properties": { "values": schema, "quotes": mirror(schema) },
        "required": ["values", "quotes"],
        "additionalProperties": false,
    })
}

/// An answer with its quotes there even when the model left them all out: values with no quote are then named as
/// unsupported, rather than the answer refused.
pub(crate) fn tidy(answer: &mut Json) {
    if let Some(fields) = answer.as_object_mut()
        && fields.contains_key("values")
    {
        fields.entry("quotes").or_insert_with(|| json!({}));
    }
}

/// The text quotes are looked for in, and the same text with each run of white space as one space.
struct Haystack {
    text: String,
    collapsed: String,
    /// For each character of `collapsed`, the place (in characters) of the one it stands for in `text`.
    places: Vec<usize>,
}

fn collapse(text: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut places = Vec::new();
    let mut gap = false;
    for (i, c) in text.chars().enumerate() {
        if c.is_whitespace() || c == '\u{a0}' {
            gap = !out.is_empty();
            continue;
        }
        if gap {
            out.push(' ');
            places.push(i.saturating_sub(1));
            gap = false;
        }
        out.push(c);
        places.push(i);
    }
    (out, places)
}

impl Haystack {
    fn new(text: &str) -> Self {
        let (collapsed, places) = collapse(text);
        Self {
            text: text.to_owned(),
            collapsed,
            places,
        }
    }

    /// Where `quote` is: its line (the first is 1) and its place in characters (the first is 0).
    fn find(&self, quote: &str) -> Option<(usize, usize)> {
        let at = match self.text.find(quote) {
            Some(byte) => self.text.get(..byte)?.chars().count(),
            None => {
                let (wanted, _) = collapse(quote);
                if wanted.is_empty() {
                    return None;
                }
                let byte = self.collapsed.find(&wanted)?;
                *self.places.get(self.collapsed.get(..byte)?.chars().count())?
            }
        };
        let line = 1 + self.text.chars().take(at).filter(|c| *c == '\n').count();
        Some((line, at))
    }
}

/// How the text writes numbers and dates: as the step says, or as the text's own show; `None` when neither does.
#[derive(Debug, Clone, Default)]
pub(crate) struct Reading {
    pub(crate) number_style: Option<String>,
    pub(crate) date_order: Option<String>,
}

impl Reading {
    /// What the step gives, and for the rest what `text` itself settles.
    pub(crate) fn of(given: &Self, text: Option<&str>) -> Self {
        let sure = |found: openduct_expr::Value, name: &str| {
            let found: Json = serde_json::from_str(&found.to_json()).unwrap_or(Json::Null);
            (found.get("sure") == Some(&Json::Bool(true)))
                .then(|| found.get(name).and_then(Json::as_str).map(str::to_owned))
                .flatten()
        };
        Self {
            number_style: given
                .number_style
                .clone()
                .or_else(|| text.and_then(|t| sure(written::number_style(t), "style"))),
            date_order: given
                .date_order
                .clone()
                .or_else(|| text.and_then(|t| sure(written::date_order(t), "order"))),
        }
    }
}

fn squeezed(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '\u{a0}')
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether the number is among those the quote writes: read in the text's style, or - the style not known - in
/// either.
fn number_in(quote: &str, value: &Json, reading: &Reading) -> bool {
    let Ok(wanted) = rust_decimal::Decimal::from_str(&value.to_string()) else {
        return false;
    };
    let wanted = wanted.normalize();
    let styles: Vec<&str> = match reading.number_style.as_deref() {
        Some(style) => vec![style],
        None => vec![written::DOT, written::COMMA],
    };
    styles.iter().any(|style| {
        written::amounts_in(quote, style).is_ok_and(|all| all.iter().any(|n| *n == wanted || *n == -wanted))
    })
}

/// Whether the date (`2026-04-03`) is the one the quote writes: as it is, in numbers in the text's order, or - the
/// month written as a word - by its day and its year.
fn date_in(quote: &str, value: &str, reading: &Reading) -> bool {
    use chrono::Datelike;
    let Ok(date) = chrono::NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d") else {
        return squeezed(quote).contains(&squeezed(value));
    };
    if quote.contains(value.trim()) {
        return true;
    }
    let orders: Vec<&str> = match reading.date_order.as_deref() {
        Some(order) if written::is_order(order) => vec![order],
        _ => vec![written::DAY_FIRST, written::MONTH_FIRST],
    };
    let mut numeric = false;
    for word in quote.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')')) {
        let word = word.trim_matches(|c: char| !c.is_ascii_digit());
        for order in [written::DAY_FIRST, written::MONTH_FIRST] {
            if let Ok(read) = written::read_date(word, order) {
                numeric = true;
                if read == date && orders.contains(&order) {
                    return true;
                }
            }
        }
    }
    if numeric {
        return false;
    }
    let numbers: Vec<u32> = quote
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect();
    let year = u32::try_from(date.year()).unwrap_or(0);
    numbers.contains(&date.day()) && (numbers.contains(&year) || numbers.contains(&(year % 100)))
}

/// What a value's schema says it is: `number`, `date`, `boolean`, `string` or `list`.
fn kind_of(schema: &Json, value: &Json) -> &'static str {
    let named = match schema.get("type") {
        // A field copied as printed and read by the step is what it was read as.
        _ if schema.get("x-read-as").is_some() => match schema["x-read-as"].as_str() {
            Some("date") => return "date",
            _ => return "number",
        },
        Some(Json::String(t)) => Some(t.as_str()),
        Some(Json::Array(all)) => all.iter().filter_map(Json::as_str).find(|t| *t != "null"),
        _ => None,
    };
    match (named, value) {
        (Some("number" | "integer"), _) | (None, Json::Number(_)) => "number",
        (Some("boolean"), _) | (None, Json::Bool(_)) => "boolean",
        (Some("array"), _) | (None, Json::Array(_)) => "list",
        (Some("string"), _) if schema.get("format").and_then(Json::as_str) == Some("date") => "date",
        _ => "string",
    }
}

/// What the check found.
#[derive(Debug, Default)]
pub(crate) struct Checked {
    /// Shaped as the values are: for each, `{quote, line, at, found, matches}` and, unsupported, `why`.
    pub(crate) sources: Json,
    pub(crate) unsupported: Vec<String>,
    /// Fields marked as worked out, not printed: no quote is expected of them.
    pub(crate) calculated: Vec<String>,
}

struct Checker<'a> {
    text: Option<Haystack>,
    reading: &'a Reading,
    out: Checked,
    seen: usize,
}

impl Checker<'_> {
    fn leaf(&mut self, schema: &Json, value: &Json, quote: Option<&Json>, path: &str) -> Json {
        self.seen += 1;
        let quote = quote
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|q| !q.is_empty());
        let unsupported = |out: &mut Checked, mut source: Json, why: &str| {
            out.unsupported.push(path.to_owned());
            crate::apps::put(&mut source, "why", json!(why));
            source
        };
        let Some(quote) = quote else {
            let none = json!({ "quote": null, "line": null, "at": null, "found": false, "matches": false });
            return unsupported(&mut self.out, none, "the model gave no quote for it");
        };
        if quote.chars().count() > MAX_QUOTE {
            let long: String = quote.chars().take(MAX_QUOTE).collect();
            let source = json!({ "quote": long, "line": null, "at": null, "found": false, "matches": false });
            return unsupported(
                &mut self.out,
                source,
                &format!("its quote is longer than {MAX_QUOTE} characters"),
            );
        }
        let place = self.text.as_ref().map(|t| t.find(quote));
        let matches = match kind_of(schema, value) {
            "number" => Some(number_in(quote, value, self.reading)),
            "date" => Some(date_in(quote, value.as_str().unwrap_or_default(), self.reading)),
            "boolean" => None,
            "list" => Some(value.as_array().is_some_and(|items| {
                let quote = squeezed(quote);
                items.iter().all(|i| {
                    quote.contains(&squeezed(
                        &i.as_str().map_or_else(|| i.to_string(), str::to_owned),
                    ))
                })
            })),
            _ => Some(squeezed(quote).contains(&squeezed(
                &value.as_str().map_or_else(|| value.to_string(), str::to_owned),
            ))),
        };
        let source = json!({
            "quote": quote,
            "line": place.flatten().map(|(line, _)| line),
            "at": place.flatten().map(|(_, at)| at),
            // With no text to look in, whether the quote is there is not known: null, not false.
            "found": place.map(|p| p.is_some()),
            "matches": matches,
        });
        match (place, matches) {
            (Some(None), _) => unsupported(&mut self.out, source, "its quote is not in the text"),
            (_, Some(false)) => unsupported(&mut self.out, source, "its quote does not give this value"),
            _ => source,
        }
    }

    fn walk(&mut self, schema: &Json, value: &Json, quote: Option<&Json>, path: &str) -> Json {
        if self.seen >= MAX_VALUES {
            return Json::Null;
        }
        if has_fields(schema)
            && let Some(fields) = value.as_object()
        {
            let mut out = Map::new();
            for (name, sub) in schema["properties"].as_object().into_iter().flatten() {
                let Some(v) = fields.get(name).filter(|v| !v.is_null()) else {
                    continue;
                };
                let at = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };
                if derived(sub) {
                    self.out.calculated.push(at);
                    continue;
                }
                let found = self.walk(sub, v, quote.and_then(|q| q.get(name)), &at);
                out.insert(name.clone(), found);
            }
            return Json::Object(out);
        }
        if let (Some(items), Some(list)) = (schema.get("items").filter(|i| has_fields(i)), value.as_array()) {
            return Json::Array(
                list.iter()
                    .enumerate()
                    .map(|(i, v)| self.walk(items, v, quote.and_then(|q| q.get(i)), &format!("{path}[{i}]")))
                    .collect(),
            );
        }
        self.leaf(schema, value, quote, path)
    }
}

/// Checks each of `values` against its quote and the quote against `text` (`None`: there was no text to look in,
/// as with a picture).
pub(crate) fn check(
    schema: &Json,
    values: &Json,
    quotes: &Json,
    text: Option<&str>,
    reading: &Reading,
) -> Checked {
    let mut checker = Checker {
        text: text.map(Haystack::new),
        reading,
        out: Checked::default(),
        seen: 0,
    };
    let sources = checker.walk(schema, values, Some(quotes), "");
    checker.out.sources = sources;
    checker.out
}

/// What goes beside `json` in the step's result - or, with `unsupported: fail`, the step's failure.
pub(crate) fn report(checked: Checked, mode: Unsupported, text: bool) -> Result<Map<String, Json>, String> {
    if mode == Unsupported::Fail && !checked.unsupported.is_empty() {
        return Err(format!(
            "not supported by the text: {}",
            checked.unsupported.join(", ")
        ));
    }
    let mut out = Map::new();
    out.insert(
        "needs_review".to_owned(),
        Json::Bool(mode == Unsupported::Review && !checked.unsupported.is_empty()),
    );
    out.insert("sources".to_owned(), checked.sources);
    out.insert("unsupported".to_owned(), json!(checked.unsupported));
    out.insert("calculated".to_owned(), json!(checked.calculated));
    if !text {
        out.insert(
            "sources_note".to_owned(),
            json!("no text to check against: the quotes are the model's own, and found is not known"),
        );
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    const PAGE: &str = "ACME Lager GmbH\nRechnung R-417 vom 03.04.2026\nan: Nordwind Handel AG\n\nPos  Artikel            Menge   Betrag\n1    Kugellager 6204        2   1.250,00\n2    Versand\n\nNetto          1.250,00\nGesamt   1.487,50 EUR\nzahlbar bis 25. April 2026";

    fn schema() -> Json {
        json!({ "type": "object", "properties": {
            "supplier": { "type": "string" },
            "issued": { "type": "string", "format": "date" },
            "due": { "type": ["string", "null"], "format": "date" },
            "total": { "type": "number" },
            "tax": { "type": "number", "x-derived": true },
            "paid": { "type": ["boolean", "null"] },
            "lines": { "type": "array", "items": { "type": "object", "properties": {
                "item": { "type": "string" }, "amount": { "type": ["number", "null"] } } } },
        }})
    }

    fn checked(values: Json, quotes: Json, text: Option<&str>) -> Checked {
        let reading = Reading::of(&Reading::default(), text);
        check(&schema(), &values, &quotes, text, &reading)
    }

    #[test]
    fn the_model_is_asked_for_a_quote_beside_each_value() {
        let asked = asked(&schema());
        crate::schema::check(&asked).unwrap();
        let quotes = &asked["properties"]["quotes"]["properties"];
        assert_eq!(quotes["total"], json!({ "type": ["string", "null"] }));
        assert_eq!(
            quotes["lines"]["items"]["properties"]["amount"],
            json!({ "type": ["string", "null"] })
        );
        assert!(quotes.get("tax").is_none(), "no quote for what is worked out");
        let mut answer = json!({ "values": {} });
        tidy(&mut answer);
        assert_eq!(answer, json!({ "values": {}, "quotes": {} }));
    }

    #[test]
    fn every_quote_found_and_matching_supports_its_value() {
        let c = checked(
            json!({ "supplier": "ACME Lager GmbH", "issued": "2026-04-03", "due": "2026-04-25", "total": 1487.5, "tax": 237.5,
                    "paid": null, "lines": [{ "item": "Kugellager 6204", "amount": 1250 }] }),
            json!({ "supplier": "ACME Lager GmbH", "issued": "vom 03.04.2026", "due": "zahlbar bis 25. April 2026",
                    "total": "Gesamt 1.487,50 EUR", "lines": [{ "item": "Kugellager 6204", "amount": "1.250,00" }] }),
            Some(PAGE),
        );
        assert_eq!(c.unsupported, Vec::<String>::new(), "{}", c.sources);
        assert_eq!(c.calculated, ["tax"]);
        assert_eq!(
            c.sources["supplier"],
            json!({ "quote": "ACME Lager GmbH", "line": 1, "at": 0, "found": true, "matches": true })
        );
        // Found across the run of spaces the page has between the word and the amount.
        assert_eq!(c.sources["total"]["line"], 10);
        assert_eq!(c.sources["total"]["found"], true);
        assert_eq!(c.sources["lines"][0]["amount"]["line"], 6);
        assert!(c.sources.get("paid").is_none() && c.sources.get("tax").is_none());
    }

    #[test]
    fn what_the_text_does_not_support_is_named() {
        let c = checked(
            json!({ "supplier": "Nordwind Handel AG", "issued": "2026-03-04", "total": 1.4875,
                    "lines": [
                        { "item": "Kugellager 6204", "amount": 1.25 },
                        { "item": "Versand", "amount": 237.5 },
                        { "item": "Rundung", "amount": 0.5 },
                    ] }),
            json!({ "supplier": "ACME Lager GmbH", "issued": "vom 03.04.2026", "total": "Gesamt 1.487,50 EUR",
                    "lines": [
                        { "item": "Kugellager 6204", "amount": "1.250,00" },
                        { "item": "Versand" },
                        { "item": "Rundung", "amount": "Rundung 0,50" },
                    ] }),
            Some(PAGE),
        );
        assert_eq!(
            c.unsupported,
            [
                // The buyer taken as the supplier: the quote is the supplier's line, the value is not in it.
                "supplier",
                // An amount a thousand times too small: the quote says 1.487,50.
                "total",
                "lines[0].amount",
                "lines[1].amount",
                "lines[2].item",
                "lines[2].amount",
            ],
            "{}",
            c.sources
        );
        assert_eq!(c.sources["total"]["why"], "its quote does not give this value");
        assert_eq!(c.sources["total"]["found"], true);
        // A blank amount the model filled in has no quote.
        assert_eq!(
            c.sources["lines"][1]["amount"]["why"],
            "the model gave no quote for it"
        );
        // A row made up to fit the gap quotes words that are not on the page.
        assert_eq!(
            c.sources["lines"][2]["amount"]["why"],
            "its quote is not in the text"
        );
        assert_eq!(c.sources["lines"][2]["amount"]["found"], false);
    }

    #[test]
    fn a_date_is_held_to_the_order_the_text_shows() {
        let page = "Issued 03/04/2026, due 25/04/2026";
        let schema =
            json!({ "type": "object", "properties": { "issued": { "type": "string", "format": "date" } } });
        let reading = Reading::of(&Reading::default(), Some(page));
        assert_eq!(reading.date_order.as_deref(), Some("day_first"));
        let ok = check(
            &schema,
            &json!({ "issued": "2026-04-03" }),
            &json!({ "issued": "Issued 03/04/2026" }),
            Some(page),
            &reading,
        );
        assert!(ok.unsupported.is_empty());
        let swapped = check(
            &schema,
            &json!({ "issued": "2026-03-04" }),
            &json!({ "issued": "Issued 03/04/2026" }),
            Some(page),
            &reading,
        );
        assert_eq!(swapped.unsupported, ["issued"]);
    }

    #[test]
    fn with_no_text_found_is_not_known_and_a_long_quote_is_refused() {
        let c = checked(
            json!({ "supplier": "ACME Lager GmbH", "total": 1487.5, "issued": "2026-04-03" }),
            json!({ "supplier": "ACME Lager GmbH", "total": "1,487.50", "issued": "x".repeat(301) }),
            None,
        );
        assert_eq!(
            c.sources["supplier"],
            json!({ "quote": "ACME Lager GmbH", "line": null, "at": null, "found": null, "matches": true })
        );
        assert_eq!(c.unsupported, ["issued"]);
        assert_eq!(
            c.sources["issued"]["why"],
            "its quote is longer than 300 characters"
        );
        let fail = report(c, Unsupported::Fail, false).unwrap_err();
        assert_eq!(fail, "not supported by the text: issued");
        let kept = report(
            checked(json!({ "total": 1 }), json!({}), None),
            Unsupported::Keep,
            false,
        )
        .unwrap();
        assert_eq!(kept["needs_review"], false);
        assert_eq!(kept["unsupported"], json!(["total"]));
        assert!(
            kept["sources_note"]
                .as_str()
                .unwrap()
                .contains("no text to check against")
        );
        let review = report(
            checked(json!({ "total": 1 }), json!({}), Some("x")),
            Unsupported::Review,
            true,
        )
        .unwrap();
        assert_eq!(review["needs_review"], true);
        assert!(review.get("sources_note").is_none());
    }
}
