// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An action's query parameters as they are sent. Text, a number and true or false are one parameter. A list is one
//! for each of its values, under the same name (`ids=1&ids=2`; a name written `ids[]` gives `ids[]=1&ids[]=2`, as in
//! a form). A record is one for each of its fields, the field's name in brackets after the parameter's
//! (`filters[status][$eq]=open`), so a name can come from an input. Null, empty text, an empty list and an empty
//! record send nothing. Names and values are plain text here: they are encoded as the address is made.

use serde_json::{Map, Value as Json};

/// The deepest a record in the query is opened: `a[b][c][d][e]`.
const DEEPEST: usize = 4;

/// Adds to `out` the parameters `value` is under `name`.
pub(super) fn pairs(name: &str, value: &Json, out: &mut Vec<(String, String)>) -> Result<(), String> {
    add(name, value, 0, out)
}

fn add(name: &str, value: &Json, depth: usize, out: &mut Vec<(String, String)>) -> Result<(), String> {
    match value {
        Json::Null => {}
        Json::String(s) if s.is_empty() => {}
        Json::String(s) => out.push((name.to_owned(), s.clone())),
        Json::Array(items) => {
            for item in items {
                match item {
                    // A list in a list has no one way to be written: said, not guessed.
                    Json::Array(_) => {
                        return Err(format!(
                            "query.{name}: a list in a list cannot be a query parameter"
                        ));
                    }
                    other => add(name, other, depth, out)?,
                }
            }
        }
        Json::Object(fields) => {
            if depth == DEEPEST {
                return Err(format!(
                    "query.{name}: a record more than {DEEPEST} deep cannot be a query parameter"
                ));
            }
            for (k, v) in fields {
                add(&format!("{name}[{k}]"), v, depth + 1, out)?;
            }
        }
        other => out.push((name.to_owned(), other.to_string())),
    }
    Ok(())
}

/// A query as it is shown and recorded: each name's value, or (a name given more than once) the list of them.
pub(crate) fn shown(query: &[(String, String)]) -> Map<String, Json> {
    let mut out = Map::new();
    for (k, v) in query {
        match out.get_mut(k) {
            Some(Json::Array(list)) => list.push(Json::String(v.clone())),
            Some(first) => *first = Json::Array(vec![first.take(), Json::String(v.clone())]),
            None => {
                out.insert(k.clone(), Json::String(v.clone()));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    fn of(name: &str, value: &Json) -> Vec<(String, String)> {
        let mut out = Vec::new();
        pairs(name, value, &mut out).unwrap();
        out
    }

    fn pair(k: &str, v: &str) -> (String, String) {
        (k.to_owned(), v.to_owned())
    }

    #[test]
    fn a_list_is_sent_once_for_each_value_and_nothing_for_none() {
        assert_eq!(
            of("ids", &json!(["1", 2, true])),
            [pair("ids", "1"), pair("ids", "2"), pair("ids", "true")]
        );
        assert_eq!(
            of("ids[]", &json!(["a", "b"])),
            [pair("ids[]", "a"), pair("ids[]", "b")]
        );
        assert_eq!(
            of("ids", &json!(["a", null, "", "b"])),
            [pair("ids", "a"), pair("ids", "b")]
        );
        for nothing in [json!(null), json!([]), json!(""), json!({}), json!([null])] {
            assert!(of("ids", &nothing).is_empty(), "{nothing}");
        }
        assert_eq!(of("limit", &json!(100)), [pair("limit", "100")]);
    }

    #[test]
    fn a_record_is_sent_field_by_field_its_names_in_brackets() {
        assert_eq!(
            of(
                "filters",
                &json!({ "status": { "$eq": "open" }, "tag": ["a", "b"], "none": null })
            ),
            [
                pair("filters[status][$eq]", "open"),
                pair("filters[tag]", "a"),
                pair("filters[tag]", "b")
            ]
        );
        assert_eq!(
            of("filter_query", &json!({ "a b": { "in": "x&y=z" } })),
            [pair("filter_query[a b][in]", "x&y=z")]
        );
    }

    #[test]
    fn what_has_no_one_way_to_be_written_is_refused() {
        let mut out = Vec::new();
        let e = pairs("ids", &json!([["a"]]), &mut out).unwrap_err();
        assert!(e.contains("a list in a list"), "{e}");
        let deep = json!({ "a": { "b": { "c": { "d": { "e": 1 } } } } });
        let e = pairs("f", &deep, &mut out).unwrap_err();
        assert!(e.contains("more than 4 deep"), "{e}");
        assert!(pairs("f", &json!({ "a": { "b": { "c": { "d": 1 } } } }), &mut out).is_ok());
    }

    #[test]
    fn a_name_given_more_than_once_is_shown_as_a_list() {
        let q = [pair("a", "1"), pair("b", "x"), pair("a", "2"), pair("a", "3")];
        assert_eq!(Json::Object(shown(&q)), json!({ "a": ["1", "2", "3"], "b": "x" }));
    }
}
