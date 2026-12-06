// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An HTTP step that reads an API's list page after page (`pages:`), and one that sends its requests in batches with
//! a pause between (`batch:`).
//!
//! After each page, formulas read `page` - `{status, headers, body, links, number}`: the answer just read, the
//! addresses its `Link` header gives by their rel, and how many pages have been read - and say what comes next:
//!
//! - `next`: the next page's whole address (in the answer's body, or `page.links.next`); blank when there is none.
//! - `query`, `headers`, `json`: values for the next request in place of the step's own (an offset, a page number, a
//!   cursor); when every one of them comes out blank, there is no next page.
//!
//! Reading stops after a page for which `until` holds, a page with no items, an empty answer, a next page that is
//! the same as the one just read, and at `max` pages (the result then says `more: true`). The next page's address
//! stays on the first page's host. The result is the last page's `status` and `headers`, `body` - every page's items
//! (`items`, else each page's body) in one list - and `pages`, how many were read.

use std::time::Duration;

use openduct_expr::{Compiled, Record, Value};
use serde_json::{Value as Json, json};

use crate::run::HttpRequest;
use crate::template::Template;

/// The most pages a step reads, and when it does not say.
pub const MAX_PAGES: u32 = 1_000;
pub const DEFAULT_PAGES: u32 = 100;
/// The longest pause between pages, and between batches.
pub const MAX_PAGE_WAIT: Duration = Duration::from_secs(60);
pub const MAX_BATCH_WAIT: Duration = Duration::from_secs(600);
/// The largest batch.
pub const MAX_BATCH: u32 = 1_000;
/// The most bytes of items all the pages give, as JSON.
pub const MAX_PAGES_BYTES: usize = 16 * 1024 * 1024;

/// How a step reads page after page.
#[derive(Debug, Clone)]
pub struct Pages {
    /// The next page's whole address, from the page just read; blank when there is none.
    pub next: Option<Compiled>,
    /// Values for the next request, in place of the step's own of the same name.
    pub query: Vec<(String, Template)>,
    pub headers: Vec<(String, Template)>,
    pub json: Vec<(String, Template)>,
    /// Each page's records, joined into one list; without it, each page's body.
    pub items: Option<Compiled>,
    /// Stops after a page for which this holds (a page of 400 or more is then left out, not failed).
    pub until: Option<Compiled>,
    pub max: u32,
    /// A pause before each page after the first.
    pub wait: Duration,
}

/// After each `size` requests a step sends in a run, a pause of `wait`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    pub size: u32,
    pub wait: Duration,
}

impl Batch {
    /// The pause before a step's `sent`-th request of the run (counted from 1): after each full batch, `wait`.
    #[must_use]
    pub fn pause_before(&self, sent: u32) -> Option<Duration> {
        (sent > 1 && (sent - 1).is_multiple_of(self.size.max(1)) && !self.wait.is_zero()).then_some(self.wait)
    }
}

/// A Link header's addresses by their rel (RFC 8288): `<https://x/orders?page=2>; rel="next"` gives
/// `{next: "https://x/orders?page=2"}`.
fn links_of(header: Option<&str>) -> Json {
    let mut out = serde_json::Map::new();
    let mut rest = header.unwrap_or("");
    while let Some(open) = rest.find('<') {
        let Some(close) = rest.get(open..).and_then(|r| r.find('>')) else {
            break;
        };
        let url = rest.get(open + 1..open + close).unwrap_or_default();
        let after = rest.get(open + close + 1..).unwrap_or_default();
        let end = after.find('<').unwrap_or(after.len());
        for param in after.get(..end).unwrap_or_default().split(';') {
            let param = param.trim().trim_end_matches(',').trim();
            if let Some(rels) = param
                .get(..4)
                .filter(|p| p.eq_ignore_ascii_case("rel="))
                .and_then(|_| param.get(4..))
            {
                for rel in rels.trim_matches('"').split_whitespace() {
                    out.entry(rel.to_ascii_lowercase())
                        .or_insert_with(|| Json::String(url.to_owned()));
                }
            }
        }
        rest = after.get(end..).unwrap_or_default();
    }
    Json::Object(out)
}

/// What formulas read as `page`: the answer just read (`{status, headers, body}`), the addresses its Link header
/// gives, and how many pages have been read.
#[must_use]
pub(crate) fn page_value(answer: &Value, number: u32) -> Value {
    let json: Json = serde_json::from_str(&answer.to_json()).unwrap_or(Json::Null);
    let headers: serde_json::Map<String, Json> = json
        .get("headers")
        .and_then(Json::as_object)
        .map(|h| {
            h.iter()
                .map(|(k, v)| (k.to_ascii_lowercase(), v.clone()))
                .collect()
        })
        .unwrap_or_default();
    let links = links_of(headers.get("link").and_then(Json::as_str));
    Value::from_json(&json!({
        "status": json.get("status").cloned().unwrap_or(Json::Null),
        "headers": headers,
        "body": json.get("body").cloned().unwrap_or(Json::Null),
        "links": links,
        "number": number,
    }))
}

/// A page's items as `items` gave them: a list's items, nothing for null, one item for anything else.
#[must_use]
pub(crate) fn items_of(value: Value) -> Vec<Value> {
    match value {
        Value::List(l) => l.to_vec(),
        Value::Null => Vec::new(),
        other => vec![other],
    }
}

/// Whether an answer's body is empty: nothing, blank text, an empty list or record.
#[must_use]
pub(crate) fn empty(body: &Value) -> bool {
    match body {
        Value::Null => true,
        Value::Text(t) => t.trim().is_empty(),
        Value::List(l) => l.is_empty(),
        Value::Record(r) => r.is_empty(),
        _ => false,
    }
}

/// The request for the page whose whole address `next` is (relative to the page just read): its query is in the
/// address. None when it is blank or the page just read; refused when it leaves the first page's host.
pub(crate) fn next_by_address(
    current: &HttpRequest,
    first_host: &str,
    next: &Value,
) -> Result<Option<HttpRequest>, String> {
    let text = match next {
        Value::Null => return Ok(None),
        other => crate::template::as_text(other).trim().to_owned(),
    };
    if text.is_empty() {
        return Ok(None);
    }
    let base = reqwest::Url::parse(&current.url).map_err(|e| format!("{:?}: {e}", current.url))?;
    let url = base
        .join(&text)
        .map_err(|e| format!("pages.next: {text:?} is not an address: {e}"))?;
    let host = url.host_str().unwrap_or_default();
    if !host.eq_ignore_ascii_case(first_host) || (base.scheme() == "https" && url.scheme() != "https") {
        return Err(format!(
            "pages.next: the next page's address goes to {}://{host}, not {first_host}: pages stay on the first \
             page's host",
            url.scheme()
        ));
    }
    let mut asked = current.clone();
    asked.url = url.to_string();
    asked.query.clear();
    let same = asked.url == current.url && current.query.is_empty();
    Ok((!same).then_some(asked))
}

/// Puts `value` in `pairs` under `name`, in place of any of that name (a header's in any case); a blank value takes
/// it out.
fn set(pairs: &mut Vec<(String, String)>, name: &str, value: String, any_case: bool) {
    pairs.retain(|(k, _)| {
        if any_case {
            !k.eq_ignore_ascii_case(name)
        } else {
            k != name
        }
    });
    if !value.is_empty() {
        pairs.push((name.to_owned(), value));
    }
}

/// The request for the next page from values worked out from the page just read: `query` and `headers` (text) and
/// `json` (values set in the JSON body) in place of the request's own. None when every one came out blank, or when
/// the request would be the one just sent.
pub(crate) fn next_by_values(
    current: &HttpRequest,
    query: &[(String, String)],
    headers: &[(String, String)],
    json: &[(String, Value)],
) -> Result<Option<HttpRequest>, String> {
    let blank = |v: &Value| matches!(v, Value::Null) || crate::template::as_text(v).trim().is_empty();
    let all_blank = query.iter().all(|(_, v)| v.trim().is_empty())
        && headers.iter().all(|(_, v)| v.trim().is_empty())
        && json.iter().all(|(_, v)| blank(v));
    if all_blank {
        return Ok(None);
    }
    let mut next = current.clone();
    for (k, v) in query {
        set(&mut next.query, k, v.trim().to_owned(), false);
    }
    for (k, v) in headers {
        set(&mut next.headers, k, v.trim().to_owned(), true);
    }
    if !json.is_empty() {
        let Some((kind, bytes)) = &next.body else {
            return Err("pages.json: the step sends no JSON body".to_owned());
        };
        let mut body: Json = serde_json::from_slice(bytes)
            .map_err(|_| "pages.json: the step's body is not JSON".to_owned())?;
        let fields = body
            .as_object_mut()
            .ok_or("pages.json: the step's JSON body is not a record")?;
        for (k, v) in json {
            if blank(v) {
                fields.remove(k);
            } else {
                fields.insert(
                    k.clone(),
                    serde_json::from_str(&v.to_json()).unwrap_or(Json::Null),
                );
            }
        }
        next.body = Some((kind.clone(), body.to_string().into_bytes()));
    }
    let same = next.url == current.url
        && next.query == current.query
        && next.headers == current.headers
        && next.body == current.body;
    Ok((!same).then_some(next))
}

/// The step's result: the last page's status and headers, every page's items, how many pages, and whether there
/// were more than it read.
#[must_use]
pub(crate) fn result(last: &Value, items: Vec<Value>, pages: u32, more: bool) -> Value {
    let field = |name: &str| match last {
        Value::Record(r) => r.get(name).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let mut out = Record::new();
    out.insert("status".to_owned(), field("status"));
    out.insert("headers".to_owned(), field("headers"));
    out.insert("body".to_owned(), Value::list(items));
    out.insert("pages".to_owned(), Value::from_json(&json!(pages)));
    out.insert("more".to_owned(), Value::Bool(more));
    Value::record(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn get(url: &str) -> HttpRequest {
        HttpRequest {
            read: true,
            method: "GET".to_owned(),
            url: url.to_owned(),
            headers: Vec::new(),
            query: vec![("limit".to_owned(), "2".to_owned())],
            body: None,
            timeout: Duration::from_secs(30),
        }
    }

    #[test]
    fn a_link_header_gives_its_addresses_by_rel() {
        let both = r#"<https://api.example.com/items?page=1>; rel="prev", <https://api.example.com/items?page=3>; rel="next""#;
        let page = page_value(
            &Value::from_json(&json!({ "status": 200, "headers": { "Link": both }, "body": [1] })),
            2,
        );
        let page: Json = serde_json::from_str(&page.to_json()).unwrap();
        assert_eq!(page["links"]["next"], "https://api.example.com/items?page=3");
        assert_eq!(page["links"]["prev"], "https://api.example.com/items?page=1");
        assert_eq!(page["number"], 2);
        assert_eq!(page["headers"]["link"], both);
        assert_eq!(
            links_of(Some("<https://x.example/1>; REL=next last")),
            json!({ "next": "https://x.example/1", "last": "https://x.example/1" })
        );
        assert_eq!(links_of(Some("<broken")), json!({}));
        assert_eq!(links_of(None), json!({}));
    }

    #[test]
    fn the_next_page_by_its_address_stays_on_the_first_page_s_host() {
        let current = get("https://api.example.com/v1/items");
        let next = next_by_address(&current, "api.example.com", &Value::text("/v1/items?page=2"))
            .unwrap()
            .unwrap();
        assert_eq!(next.url, "https://api.example.com/v1/items?page=2");
        assert!(next.query.is_empty(), "the address says what it asks");
        // Relative to the page just read.
        let next = next_by_address(&next, "api.example.com", &Value::text("?page=3"))
            .unwrap()
            .unwrap();
        assert_eq!(next.url, "https://api.example.com/v1/items?page=3");
        // Blank or null: no more pages; the same page: no more either.
        for none in [Value::Null, Value::text(""), Value::text("  ")] {
            assert!(
                next_by_address(&current, "api.example.com", &none)
                    .unwrap()
                    .is_none()
            );
        }
        let same = get("https://api.example.com/v1/items?page=3");
        let same = HttpRequest {
            query: Vec::new(),
            ..same
        };
        assert!(
            next_by_address(&same, "api.example.com", &Value::text("?page=3"))
                .unwrap()
                .is_none()
        );
        // Another host, or from https to http: refused.
        for away in [
            "https://evil.example/items",
            "http://api.example.com/v1/items?page=2",
            "//evil.example/x",
        ] {
            let e = next_by_address(&current, "api.example.com", &Value::text(away)).unwrap_err();
            assert!(e.contains("stay on the first page's host"), "{away}: {e}");
        }
    }

    #[test]
    fn the_next_page_by_values_replaces_the_step_s_own_and_ends_when_all_are_blank() {
        let current = get("https://api.example.com/items");
        let next = next_by_values(
            &current,
            &[
                ("limit".to_owned(), "2".to_owned()),
                ("offset".to_owned(), "2".to_owned()),
            ],
            &[("X-Cursor".to_owned(), "c2".to_owned())],
            &[],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            next.query,
            [
                ("limit".to_owned(), "2".to_owned()),
                ("offset".to_owned(), "2".to_owned())
            ]
        );
        assert_eq!(next.headers, [("X-Cursor".to_owned(), "c2".to_owned())]);
        // Every value blank: no next page.
        assert!(
            next_by_values(&current, &[("cursor".to_owned(), String::new())], &[], &[])
                .unwrap()
                .is_none()
        );
        // The same request again: no next page.
        assert!(
            next_by_values(&current, &[("limit".to_owned(), "2".to_owned())], &[], &[])
                .unwrap()
                .is_none()
        );
        // A cursor in a JSON body; a blank one taken out.
        let post = HttpRequest {
            body: Some((
                "application/json".to_owned(),
                br#"{"query":"x","start":null}"#.to_vec(),
            )),
            ..current.clone()
        };
        let next = next_by_values(&post, &[], &[], &[("start".to_owned(), Value::text("c9"))])
            .unwrap()
            .unwrap();
        let body: Json = serde_json::from_slice(&next.body.unwrap().1).unwrap();
        assert_eq!(body, json!({ "query": "x", "start": "c9" }));
        let e = next_by_values(&current, &[], &[], &[("start".to_owned(), Value::text("c9"))]).unwrap_err();
        assert!(e.contains("no JSON body"), "{e}");
    }

    #[test]
    fn items_empty_answers_and_the_result() {
        assert_eq!(items_of(Value::Null).len(), 0);
        assert_eq!(items_of(Value::from_json(&json!([1, 2]))).len(), 2);
        assert_eq!(items_of(Value::text("one")).len(), 1);
        for blank in [json!(null), json!(""), json!([]), json!({})] {
            assert!(empty(&Value::from_json(&blank)), "{blank}");
        }
        assert!(!empty(&Value::from_json(&json!({ "data": [] }))));
        let last = Value::from_json(&json!({ "status": 200, "headers": { "a": "b" }, "body": [3] }));
        let got: Json =
            serde_json::from_str(&result(&last, vec![Value::text("x")], 3, true).to_json()).unwrap();
        assert_eq!(
            got,
            json!({ "status": 200, "headers": { "a": "b" }, "body": ["x"], "pages": 3, "more": true })
        );
    }

    #[test]
    fn a_batch_pauses_after_each_full_batch() {
        let batch = Batch {
            size: 3,
            wait: Duration::from_secs(2),
        };
        let paused: Vec<u32> = (1..=10).filter(|n| batch.pause_before(*n).is_some()).collect();
        assert_eq!(paused, [4, 7, 10]);
        let none = Batch {
            size: 3,
            wait: Duration::ZERO,
        };
        assert!((1..=10).all(|n| none.pause_before(n).is_none()));
    }
}
