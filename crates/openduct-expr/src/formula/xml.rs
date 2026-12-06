// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! XML in formulas: `parsexml` reads a document into a record, `xpath` finds parts of one, and `toxml` writes a
//! record as one. The reader is small on purpose. A DOCTYPE is passed over and never read, so no entity can grow a
//! document; only the five named entities and numbered characters are understood; a document is at most 200 levels
//! deep and 100,000 elements. Namespace prefixes are dropped, so `soap:Body` is `Body`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use openduct_value::{Record, Value};

use super::helpers::{Helper, MAX_LIST, arg, h, joinable, list_of, text_of};

pub(super) const XML: &[Helper] = &[
    h("parsexml", "fx_parsexml", 1, 1, parse_xml),
    h("xpath", "fx_xpath", 2, 2, xpath),
    h("toxml", "fx_toxml", 1, 1, to_xml),
];

const DEEPEST: usize = 200;

#[derive(Debug, Default)]
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Node>,
}

#[derive(Debug)]
enum Node {
    Element(Element),
    Text(String),
}

impl Element {
    fn elements(&self) -> impl Iterator<Item = &Element> {
        self.children.iter().filter_map(|n| match n {
            Node::Element(e) => Some(e),
            Node::Text(_) => None,
        })
    }

    fn text(&self) -> String {
        self.children
            .iter()
            .filter_map(|n| match n {
                Node::Text(t) => Some(t.as_str()),
                Node::Element(_) => None,
            })
            .collect()
    }

    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// As `parsexml` gives it: the text of an element with only text, otherwise a record.
    fn value(&self) -> Result<Value, String> {
        let text = self.text();
        if self.attributes.is_empty() && self.elements().next().is_none() {
            return text_of(text.trim().to_owned());
        }
        let mut record = Record::new();
        for (name, value) in &self.attributes {
            record.insert(format!("@{name}"), Value::text(value.as_str()));
        }
        let mut seen: HashMap<&str, usize> = HashMap::new();
        for child in self.elements() {
            *seen.entry(child.name.as_str()).or_default() += 1;
        }
        for child in self.elements() {
            let value = child.value()?;
            if seen.get(child.name.as_str()).copied().unwrap_or(0) < 2 {
                record.insert(child.name.clone(), value);
            } else if let Some(Value::List(list)) = record.get_mut(&child.name) {
                Arc::make_mut(list).push(value);
            } else {
                record.insert(child.name.clone(), Value::list(vec![value]));
            }
        }
        if !text.trim().is_empty() {
            record.insert("#text".to_owned(), Value::text(text.trim()));
        }
        Ok(Value::record(record))
    }
}

// ---------------------------------------------------------------------------------------------- reading

struct Reader<'a> {
    text: &'a str,
    at: usize,
    elements: usize,
}

fn local(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(_, local)| local)
}

fn refused(why: &str) -> String {
    format!("this is not an XML document: {why}")
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Moves past `end`, which must come.
    fn past(&mut self, end: &str, what: &str) -> Result<&'a str, String> {
        let rest = self.rest();
        let found = rest
            .find(end)
            .ok_or_else(|| refused(&format!("{what} is not closed")))?;
        let inside = rest.get(..found).unwrap_or_default();
        self.at += found + end.len();
        Ok(inside)
    }

    /// The prolog, comments, processing instructions and a DOCTYPE, which say nothing a formula reads.
    fn skip_markup(&mut self) -> Result<bool, String> {
        let rest = self.rest();
        if rest.starts_with("<?") {
            self.past("?>", "a <? instruction")?;
        } else if rest.starts_with("<!--") {
            self.past("-->", "a comment")?;
        } else if rest.starts_with("<!DOCTYPE") || rest.starts_with("<!doctype") {
            // Passed over unread, with any declarations in [ ], so no entity is ever defined.
            let mut depth = 0_i32;
            let mut end = None;
            for (i, c) in rest.char_indices() {
                match c {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    '>' if depth <= 0 => {
                        end = Some(i);
                        break;
                    }
                    _ => {}
                }
            }
            self.at += end.ok_or_else(|| refused("the DOCTYPE is not closed"))? + 1;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn name(&mut self) -> Result<String, String> {
        let rest = self.rest();
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '>' | '/' | '=' | '<'))
            .unwrap_or(rest.len());
        let name = rest.get(..end).unwrap_or_default();
        if name.is_empty() {
            return Err(refused("a name is missing"));
        }
        self.at += end;
        Ok(name.to_owned())
    }

    fn element(&mut self, depth: usize) -> Result<Element, String> {
        if depth > DEEPEST {
            return Err(refused(&format!("it is more than {DEEPEST} levels deep")));
        }
        self.elements += 1;
        if self.elements > MAX_LIST {
            return Err(refused(&format!("it has more than {MAX_LIST} elements")));
        }
        self.at += 1; // <
        let full = self.name()?;
        let mut element = Element {
            name: local(&full).to_owned(),
            ..Element::default()
        };
        loop {
            self.skip_space();
            let rest = self.rest();
            if rest.starts_with("/>") {
                self.at += 2;
                return Ok(element);
            }
            if rest.starts_with('>') {
                self.at += 1;
                break;
            }
            let name = self.name()?;
            self.skip_space();
            if !self.rest().starts_with('=') {
                return Err(refused(&format!("the attribute {name} has no value")));
            }
            self.at += 1;
            self.skip_space();
            let quote = self
                .rest()
                .chars()
                .next()
                .filter(|q| matches!(q, '"' | '\''))
                .ok_or_else(|| refused(&format!("the value of {name} is not in quotes")))?;
            self.at += 1;
            let value = unescape(self.past(&quote.to_string(), "an attribute's value")?);
            if name != "xmlns" && !name.starts_with("xmlns:") {
                element.attributes.push((local(&name).to_owned(), value));
            }
        }
        loop {
            let rest = self.rest();
            if rest.is_empty() {
                return Err(refused(&format!("<{full}> is not closed")));
            }
            if let Some(after) = rest.strip_prefix("</") {
                let end = after.find('>').ok_or_else(|| refused("a closing tag has no >"))?;
                let closing = after.get(..end).unwrap_or_default().trim();
                if closing != full {
                    return Err(refused(&format!("<{full}> is closed by </{closing}>")));
                }
                self.at += 2 + end + 1;
                return Ok(element);
            }
            if self.skip_markup()? {
                continue;
            }
            if rest.starts_with("<![CDATA[") {
                self.at += "<![CDATA[".len();
                let text = self.past("]]>", "a CDATA section")?.to_owned();
                element.children.push(Node::Text(text));
            } else if rest.starts_with('<') {
                element.children.push(Node::Element(self.element(depth + 1)?));
            } else {
                let end = rest.find('<').unwrap_or(rest.len());
                let text = unescape(rest.get(..end).unwrap_or_default());
                self.at += end;
                element.children.push(Node::Text(text));
            }
        }
    }
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let after = rest.get(at + 1..).unwrap_or_default();
        let entity = after.find(';').filter(|e| *e <= 10).and_then(|e| {
            let name = after.get(..e)?;
            let c = match name {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => name
                    .strip_prefix("#x")
                    .or_else(|| name.strip_prefix("#X"))
                    .map(|hex| u32::from_str_radix(hex, 16))
                    .or_else(|| name.strip_prefix('#').map(str::parse))
                    .and_then(Result::ok)
                    .and_then(char::from_u32),
            }?;
            Some((c, e))
        });
        match entity {
            Some((c, e)) => {
                out.push(c);
                rest = after.get(e + 1..).unwrap_or_default();
            }
            // Any other entity is left as it is written.
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn read(value: &Value) -> Result<Option<Element>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let text = value.to_text();
    let mut reader = Reader {
        text: text.trim_start_matches('\u{feff}'),
        at: 0,
        elements: 0,
    };
    loop {
        reader.skip_space();
        if !reader.skip_markup()? {
            break;
        }
    }
    if !reader.rest().starts_with('<') {
        return Err(refused("it does not start with an element"));
    }
    let root = reader.element(1)?;
    // The document holds the top element as its one child, so a path starting at `/` finds it.
    Ok(Some(Element {
        children: vec![Node::Element(root)],
        ..Element::default()
    }))
}

/// `parsexml(text)`: `{ top: ... }`, with attributes as fields starting with `@` and repeated elements a list.
fn parse_xml(args: &[Value]) -> Result<Value, String> {
    let Some(document) = read(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    let mut record = Record::new();
    for top in document.elements() {
        record.insert(top.name.clone(), top.value()?);
    }
    Ok(Value::record(record))
}

// ---------------------------------------------------------------------------------------------- xpath

enum Found<'a> {
    Element(&'a Element),
    Text(String),
}

enum Test {
    Position(usize),
    Last,
    Attribute(String, Option<String>),
    Child(String, String),
    Text(String),
}

struct Step {
    anywhere: bool,
    name: String,
    tests: Vec<Test>,
}

fn unquote(text: &str) -> Option<String> {
    let text = text.trim();
    let inner = text
        .strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .or_else(|| text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')))?;
    Some(inner.to_owned())
}

fn test_of(inside: &str, path: &str) -> Result<Test, String> {
    let inside = inside.trim();
    let wrong = || {
        format!(
            "this path cannot be read: {path} (a [ ] holds a number, last(), @name, @name='v' or name='v')"
        )
    };
    if let Ok(n) = inside.parse::<usize>() {
        return if n == 0 {
            Err(wrong())
        } else {
            Ok(Test::Position(n))
        };
    }
    if inside == "last()" {
        return Ok(Test::Last);
    }
    let (left, right) = match inside.split_once('=') {
        Some((l, r)) => (l.trim(), Some(unquote(r).ok_or_else(wrong)?)),
        None => (inside, None),
    };
    if let Some(attribute) = left.strip_prefix('@') {
        return Ok(Test::Attribute(local(attribute).to_owned(), right));
    }
    match (left, right) {
        ("text()" | ".", Some(r)) => Ok(Test::Text(r)),
        (name, Some(r)) if !name.is_empty() => Ok(Test::Child(local(name).to_owned(), r)),
        _ => Err(wrong()),
    }
}

fn steps_of(path: &str) -> Result<Vec<Step>, String> {
    if path.len() > 1000 {
        return Err("a path is at most 1,000 characters".to_owned());
    }
    let mut steps = Vec::new();
    let mut rest = path.trim();
    while !rest.is_empty() {
        let anywhere = rest.starts_with("//");
        rest = rest.trim_start_matches('/');
        let end = rest
            .char_indices()
            .scan(0_i32, |depth, (i, c)| {
                match c {
                    '[' => *depth += 1,
                    ']' => *depth -= 1,
                    _ => {}
                }
                Some((i, c, *depth))
            })
            .find(|(_, c, depth)| *c == '/' && *depth == 0)
            .map_or(rest.len(), |(i, _, _)| i);
        let step = rest.get(..end).unwrap_or_default();
        rest = rest.get(end..).unwrap_or_default();
        let (name, tests) = match step.split_once('[') {
            Some((name, rest)) => {
                let inside = rest
                    .trim_end()
                    .strip_suffix(']')
                    .ok_or_else(|| format!("this path cannot be read: {path} (a [ is not closed)"))?;
                let tests = inside
                    .split("][")
                    .map(|t| test_of(t, path))
                    .collect::<Result<Vec<_>, _>>()?;
                (name, tests)
            }
            None => (step, Vec::new()),
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(format!("this path cannot be read: {path} (a step has no name)"));
        }
        steps.push(Step {
            anywhere,
            name: if name.starts_with('@') || name.ends_with("()") {
                name.to_owned()
            } else {
                local(name).to_owned()
            },
            tests,
        });
    }
    Ok(steps)
}

fn passes(element: &Element, test: &Test) -> bool {
    match test {
        Test::Attribute(name, want) => element
            .attribute(name)
            .is_some_and(|v| want.as_deref().is_none_or(|w| v == w)),
        Test::Child(name, want) => element
            .elements()
            .any(|c| c.name == *name && c.text().trim() == want),
        Test::Text(want) => element.text().trim() == want,
        Test::Position(_) | Test::Last => true,
    }
}

/// The children of one element a step finds, its tests counting places among them.
fn matching<'a>(parent: &'a Element, step: &Step) -> Vec<&'a Element> {
    let mut found: Vec<&Element> = parent
        .elements()
        .filter(|e| step.name == "*" || e.name == step.name)
        .collect();
    for test in &step.tests {
        found = match test {
            Test::Position(n) => n
                .checked_sub(1)
                .and_then(|i| found.get(i))
                .map(|e| vec![*e])
                .unwrap_or_default(),
            Test::Last => found.last().map(|e| vec![*e]).unwrap_or_default(),
            other => found.into_iter().filter(|e| passes(e, other)).collect(),
        };
    }
    found
}

fn with_descendants<'a>(element: &'a Element, out: &mut Vec<&'a Element>) {
    out.push(element);
    for child in element.elements() {
        with_descendants(child, out);
    }
}

fn find<'a>(document: &'a Element, steps: &[Step]) -> Vec<Found<'a>> {
    let mut at: Vec<&Element> = vec![document];
    let mut out = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let places: Vec<&Element> = if step.anywhere {
            let mut all = Vec::new();
            for e in &at {
                with_descendants(e, &mut all);
            }
            let mut seen = HashSet::new();
            all.retain(|e| seen.insert(std::ptr::from_ref::<Element>(*e)));
            all
        } else {
            at.clone()
        };
        let last = i + 1 == steps.len();
        if let Some(name) = step.name.strip_prefix('@') {
            if last {
                out.extend(
                    places
                        .iter()
                        .filter_map(|e| e.attribute(local(name)))
                        .map(|v| Found::Text(v.to_owned())),
                );
            }
            return out;
        }
        if step.name == "text()" {
            if last {
                out.extend(places.iter().map(|e| Found::Text(e.text().trim().to_owned())));
            }
            return out;
        }
        let mut next: Vec<&Element> = Vec::new();
        let mut seen = HashSet::new();
        for place in places {
            for e in matching(place, step) {
                if seen.insert(std::ptr::from_ref::<Element>(e)) {
                    next.push(e);
                }
            }
        }
        at = next;
    }
    out.extend(at.into_iter().map(Found::Element));
    out
}

/// `xpath(text, path)`: what the path finds; nothing is null, one thing is itself, several are a list.
fn xpath(args: &[Value]) -> Result<Value, String> {
    let steps = steps_of(&joinable(arg(args, 1)))?;
    let Some(document) = read(arg(args, 0))? else {
        return Ok(Value::Null);
    };
    let mut values = Vec::new();
    for found in find(&document, &steps) {
        values.push(match found {
            Found::Element(e) => e.value()?,
            Found::Text(t) => text_of(t)?,
        });
    }
    match values.len() {
        0 => Ok(Value::Null),
        1 => Ok(values.pop().unwrap_or(Value::Null)),
        _ => list_of(values),
    }
}

// ---------------------------------------------------------------------------------------------- writing

fn escaped(text: &str, attribute: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' if attribute => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

/// A field's name as an element's: what XML does not allow in a name becomes `_`.
fn element_name(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !out.starts_with(|c: char| c.is_alphabetic() || c == '_') {
        out.insert(0, '_');
    }
    out
}

fn write_element(out: &mut String, name: &str, value: &Value, depth: usize) -> Result<(), String> {
    if depth > DEEPEST {
        return Err(format!("a document is at most {DEEPEST} levels deep"));
    }
    if out.len() > super::helpers::MAX_TEXT {
        return Err("the document would be more than a text may hold".to_owned());
    }
    let name = element_name(name);
    match value {
        Value::Null => out.push_str(&format!("<{name}/>")),
        Value::List(items) => {
            for item in items.iter() {
                write_element(out, &name, item, depth + 1)?;
            }
        }
        Value::Record(record) => {
            out.push('<');
            out.push_str(&name);
            for (key, v) in record.iter() {
                if let Some(attribute) = key.strip_prefix('@') {
                    out.push_str(&format!(
                        " {}=\"{}\"",
                        element_name(attribute),
                        escaped(&joinable(v), true)
                    ));
                }
            }
            out.push('>');
            for (key, v) in record.iter() {
                if key == "#text" {
                    out.push_str(&escaped(&joinable(v), false));
                } else if !key.starts_with('@') {
                    write_element(out, key, v, depth + 1)?;
                }
            }
            out.push_str(&format!("</{name}>"));
        }
        other => out.push_str(&format!("<{name}>{}</{name}>", escaped(&other.to_text(), false))),
    }
    Ok(())
}

/// `toxml(record)`: a record of one field as a document, that field its top element. A record of several fields is
/// written inside `<root>`.
fn to_xml(args: &[Value]) -> Result<Value, String> {
    let record = match arg(args, 0) {
        Value::Null => return Ok(Value::Null),
        Value::Record(r) => r,
        other => {
            return Err(format!(
                "{} is not a record: toxml writes a record",
                other.describe()
            ));
        }
    };
    let mut out = String::from(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    match record.iter().next() {
        Some((name, value)) if record.len() == 1 => write_element(&mut out, name, value, 1)?,
        _ => write_element(&mut out, "root", arg(args, 0), 1)?,
    }
    text_of(out)
}
