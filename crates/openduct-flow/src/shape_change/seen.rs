// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a path is in an answer: there and of which kind, null, absent - or, under a list with no items, not to be
//! told. One pass over the paths watched, never over the whole answer.

use openduct_expr::Value;

use super::watch::Part;

/// What a path is in one answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seen {
    /// There, and of this kind.
    Kind(&'static str),
    Null,
    Absent,
    /// Under a list that has no items: this answer says nothing of it.
    NoItems,
}

impl Seen {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Kind(kind) => kind,
            Self::Null => "null",
            Self::Absent | Self::NoItems => "absent",
        }
    }

    /// Of two sightings of one path - in two items of a list, or two times a step ran - the one that says more:
    /// there before null, null before absent.
    pub(crate) fn with(self, other: Self) -> Self {
        let rank = |s: Self| match s {
            Self::Kind(_) => 3,
            Self::Null => 2,
            Self::Absent => 1,
            Self::NoItems => 0,
        };
        if rank(other) > rank(self) { other } else { self }
    }
}

fn kind_of(value: &Value) -> Seen {
    Seen::Kind(match value {
        Value::Null => return Seen::Null,
        Value::Bool(_) => "boolean",
        Value::Number(_) | Value::BigNumber(_) => "number",
        Value::Text(_) => "text",
        Value::List(_) => "list",
        Value::Record(_) => "record",
        Value::Time(_) => "time",
    })
}

/// What the path `parts` is in `answer`. For a list's items: there when any item has it.
pub(crate) fn seen(answer: &Value, parts: &[Part]) -> Seen {
    let Some((part, rest)) = parts.split_first() else {
        return kind_of(answer);
    };
    let Value::Record(fields) = answer else {
        return Seen::Absent;
    };
    let Some(under) = fields.get(&part.name) else {
        return Seen::Absent;
    };
    if !part.each {
        return seen(under, rest);
    }
    match under {
        Value::List(items) if items.is_empty() => Seen::NoItems,
        Value::List(items) => items
            .iter()
            .map(|item| seen(item, rest))
            .fold(Seen::NoItems, Seen::with),
        Value::Null => Seen::Null,
        _ => Seen::Absent,
    }
}

/// The names of the fields beside where the path `parts` would be in `answer` (in the first item, under a list).
pub(crate) fn beside(answer: &Value, parts: &[Part]) -> Vec<String> {
    let Some((part, rest)) = parts.split_first() else {
        return Vec::new();
    };
    let Value::Record(fields) = answer else {
        return Vec::new();
    };
    if rest.is_empty() {
        return fields.iter().map(|(name, _)| name.clone()).collect();
    }
    match (fields.get(&part.name), part.each) {
        (Some(Value::List(items)), true) => items.first().map(|item| beside(item, rest)).unwrap_or_default(),
        (Some(under), false) => beside(under, rest),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parts(path: &str) -> Vec<Part> {
        path.split('.')
            .map(|name| Part {
                name: name.trim_end_matches("[]").to_owned(),
                each: name.ends_with("[]"),
            })
            .collect()
    }

    fn of(answer: serde_json::Value, path: &str) -> Seen {
        seen(&Value::from_json(&answer), &parts(path))
    }

    #[test]
    fn a_path_is_there_null_or_absent() {
        let answer = json!({ "body": { "amount": 12.5, "note": null, "tags": ["a"], "who": { "id": 1 } } });
        assert_eq!(of(answer.clone(), "body.amount"), Seen::Kind("number"));
        assert_eq!(of(answer.clone(), "body.note"), Seen::Null);
        assert_eq!(of(answer.clone(), "body.amount_eur"), Seen::Absent);
        assert_eq!(of(answer.clone(), "body.tags"), Seen::Kind("list"));
        assert_eq!(of(answer.clone(), "body.who"), Seen::Kind("record"));
        assert_eq!(of(answer.clone(), "body.who.id"), Seen::Kind("number"));
        assert_eq!(of(answer, "body.amount.cents"), Seen::Absent);
        assert_eq!(of(json!({ "amount": "1,234.00" }), "amount"), Seen::Kind("text"));
    }

    #[test]
    fn under_a_list_it_is_there_when_any_item_has_it() {
        let rows = json!({ "rows": [{ "amount": null }, { "amount": 3 }, {}] });
        assert_eq!(of(rows, "rows[].amount"), Seen::Kind("number"));
        assert_eq!(
            of(json!({ "rows": [{ "amount": null }, {}] }), "rows[].amount"),
            Seen::Null
        );
        assert_eq!(
            of(json!({ "rows": [{ "amount_eur": 1 }] }), "rows[].amount"),
            Seen::Absent
        );
        // A list with no items says nothing of its items' fields.
        assert_eq!(of(json!({ "rows": [] }), "rows[].amount"), Seen::NoItems);
        assert_eq!(of(json!({}), "rows[].amount"), Seen::Absent);
    }

    #[test]
    fn the_fields_beside_a_path_are_named() {
        let answer = Value::from_json(&json!({ "rows": [{ "amount_eur": 1, "date": "x" }] }));
        assert_eq!(beside(&answer, &parts("rows[].amount")), ["amount_eur", "date"]);
        assert!(beside(&answer, &parts("body.amount")).is_empty());
    }
}
