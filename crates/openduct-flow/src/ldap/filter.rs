// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A search filter as LDAP writes it (RFC 4515: `(&(objectClass=person)(mail=*@example.com))`), read into BER; and
//! text with values worked out in the run (`uid={{ value.uid }},ou=people,dc=example,dc=com`), each value escaped
//! for where it goes - a filter (RFC 4515) or a distinguished name (RFC 4514) - so a value is only ever a value:
//! `*)(uid=*` sent as someone's name matches that name, never every entry.

use openduct_expr::Env;
use serde_json::Value as Json;

use super::ber::Ber;
use crate::template::Template;

/// The longest filter, and how deep its `&`, `|` and `!` go.
const MAX_FILTER: usize = 16 * 1024;
const MAX_NESTING: usize = 16;
/// The most `{{ }}` in one text.
const MAX_VALUES: usize = 50;

/// Where a text's values go, and so how they are escaped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goes {
    Filter,
    Dn,
}

#[derive(Debug, Clone)]
enum Piece {
    Text(String),
    Value(Template),
}

/// A text with values in `{{ }}`, each escaped where it is put.
#[derive(Debug, Clone)]
pub struct Pieces {
    pieces: Vec<Piece>,
    into: Goes,
}

impl Pieces {
    /// Reads `source`; `template` reads one `{{ }}` as the workflow's other fields.
    pub(crate) fn read(
        source: &str,
        into: Goes,
        at: &str,
        template: &dyn Fn(&Json, &str) -> Result<Template, String>,
    ) -> Result<Self, String> {
        let mut pieces = Vec::new();
        let mut rest = source;
        while let Some(open) = rest.find("{{") {
            if open > 0 {
                pieces.push(Piece::Text(rest.get(..open).unwrap_or_default().to_owned()));
            }
            let after = rest.get(open + 2..).unwrap_or_default();
            let close = openduct_expr::formula::braces::end(after)
                .or_else(|| after.find("}}"))
                .ok_or_else(|| format!("{at}: a {{{{ with no }}}} after it"))?;
            let inner = after.get(..close).unwrap_or_default();
            pieces.push(Piece::Value(template(
                &Json::String(format!("{{{{{inner}}}}}")),
                at,
            )?));
            if pieces.len() > 2 * MAX_VALUES {
                return Err(format!("{at}: more than {MAX_VALUES} {{{{ }}}}"));
            }
            rest = after.get(close + 2..).unwrap_or_default();
        }
        if !rest.is_empty() {
            pieces.push(Piece::Text(rest.to_owned()));
        }
        let read = Self { pieces, into };
        if into == Goes::Filter {
            // Checked now, each value standing in as a plain one.
            parse(&read.sample()).map_err(|e| format!("{at}: {e}"))?;
        }
        Ok(read)
    }

    /// The text with a stand-in for each value.
    fn sample(&self) -> String {
        self.pieces
            .iter()
            .map(|p| match p {
                Piece::Text(t) => t.as_str(),
                Piece::Value(_) => "x",
            })
            .collect()
    }

    /// The text the run makes, each value escaped.
    pub(crate) fn render(&self, env: &Env<'_>) -> Result<String, String> {
        let mut out = String::new();
        for p in &self.pieces {
            match p {
                Piece::Text(t) => out.push_str(t),
                Piece::Value(t) => {
                    let v = t.render(env)?;
                    match self.into {
                        Goes::Filter => out.push_str(&escape_filter(&v)),
                        Goes::Dn => out.push_str(&escape_dn(&v)),
                    }
                }
            }
        }
        Ok(out)
    }
}

/// A value in a filter: `*`, `(`, `)`, `\` and NUL as `\2a`, `\28`, `\29`, `\5c`, `\00`.
pub(crate) fn escape_filter(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '*' => out.push_str("\\2a"),
            '(' => out.push_str("\\28"),
            ')' => out.push_str("\\29"),
            '\\' => out.push_str("\\5c"),
            '\0' => out.push_str("\\00"),
            c => out.push(c),
        }
    }
    out
}

/// A value in a distinguished name: `,` `+` `"` `\` `<` `>` `;` `=` after a `\`, a `#` or space it starts with, a
/// space it ends with, and NUL as `\00`.
pub(crate) fn escape_dn(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 4);
    let last = value.chars().count().saturating_sub(1);
    for (i, c) in value.chars().enumerate() {
        match c {
            ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=' => {
                out.push('\\');
                out.push(c);
            }
            '#' if i == 0 => out.push_str("\\#"),
            ' ' if i == 0 || i == last => out.push_str("\\ "),
            '\0' => out.push_str("\\00"),
            c => out.push(c),
        }
    }
    out
}

/// A filter's text, read into BER.
pub(crate) fn parse(text: &str) -> Result<Ber, String> {
    let text = text.trim();
    if text.len() > MAX_FILTER {
        return Err(format!("a filter of at most {MAX_FILTER} characters"));
    }
    // A filter written without its outer brackets, as `objectClass=person`, is read as if it had them.
    let wrapped;
    let text = if text.starts_with('(') {
        text
    } else {
        wrapped = format!("({text})");
        &wrapped
    };
    let mut p = Parser {
        s: text.as_bytes(),
        at: 0,
    };
    let f = p.filter(0)?;
    if p.at != p.s.len() {
        return Err(format!(
            "the filter goes on after its last bracket, at character {}",
            p.at + 1
        ));
    }
    Ok(f)
}

struct Parser<'a> {
    s: &'a [u8],
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.at).copied()
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        if self.peek() == Some(b) {
            self.at += 1;
            Ok(())
        } else {
            Err(format!(
                "a filter needs a {} at character {}",
                b as char,
                self.at + 1
            ))
        }
    }

    fn filter(&mut self, depth: usize) -> Result<Ber, String> {
        if depth > MAX_NESTING {
            return Err(format!("a filter nested more than {MAX_NESTING} deep"));
        }
        self.expect(b'(')?;
        let f = match self.peek() {
            Some(b'&') => {
                self.at += 1;
                Ber::Constructed(0xa0, self.list(depth)?)
            }
            Some(b'|') => {
                self.at += 1;
                Ber::Constructed(0xa1, self.list(depth)?)
            }
            Some(b'!') => {
                self.at += 1;
                Ber::Constructed(0xa2, vec![self.filter(depth + 1)?])
            }
            _ => self.item()?,
        };
        self.expect(b')')?;
        Ok(f)
    }

    fn list(&mut self, depth: usize) -> Result<Vec<Ber>, String> {
        let mut items = Vec::new();
        while self.peek() == Some(b'(') {
            items.push(self.filter(depth + 1)?);
        }
        if items.is_empty() {
            return Err(format!(
                "& and | need at least one filter after them, at character {}",
                self.at + 1
            ));
        }
        Ok(items)
    }

    /// Up to the `)` that ends the item.
    fn item(&mut self) -> Result<Ber, String> {
        let start = self.at;
        while let Some(b) = self.peek() {
            if b == b')' || b == b'(' {
                break;
            }
            self.at += 1;
        }
        let item = self.s.get(start..self.at).unwrap_or_default();
        let text = std::str::from_utf8(item).map_err(|_| "a filter that is not UTF-8".to_owned())?;
        item_ber(text).map_err(|e| format!("{e}, in ({text})"))
    }
}

fn attribute(name: &str) -> Result<Vec<u8>, String> {
    if super::attribute_ok(name) {
        Ok(name.as_bytes().to_vec())
    } else {
        Err(format!("{name:?} is not an attribute's name"))
    }
}

/// An assertion value: `\XX` as the byte XX.
fn value(text: &str) -> Result<Vec<u8>, String> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        if c == b'\\' {
            let hex = b
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or("a \\ in a value must be followed by two hex digits (\\2a for *)")?;
            out.push(hex);
            i += 3;
        } else {
            out.push(c);
            i += 1;
        }
    }
    Ok(out)
}

fn item_ber(text: &str) -> Result<Ber, String> {
    if let Some((left, right)) = text.split_once(":=") {
        return extensible(left, right);
    }
    let (name, kind, rest) = if let Some((n, r)) = text.split_once("~=") {
        (n, 0xa8, r)
    } else if let Some((n, r)) = text.split_once(">=") {
        (n, 0xa5, r)
    } else if let Some((n, r)) = text.split_once("<=") {
        (n, 0xa6, r)
    } else if let Some((n, r)) = text.split_once('=') {
        (n, 0xa3, r)
    } else {
        return Err(
            "a filter item is name=value, name>=value, name<=value, name~=value or name=*".to_owned(),
        );
    };
    let name = attribute(name)?;
    if kind != 0xa3 || !rest.contains('*') {
        return Ok(Ber::Constructed(
            kind,
            vec![Ber::octets(name), Ber::octets(value(rest)?)],
        ));
    }
    if rest == "*" {
        return Ok(Ber::Primitive(0x87, name));
    }
    // Substrings: initial*any*...*final.
    let parts: Vec<&str> = rest.split('*').collect();
    let last = parts.len() - 1;
    let mut subs = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        let tag = match i {
            0 => 0x80,
            _ if i == last => 0x82,
            _ => 0x81,
        };
        subs.push(Ber::Primitive(tag, value(part)?));
    }
    Ok(Ber::Constructed(
        0xa4,
        vec![Ber::octets(name), Ber::sequence(subs)],
    ))
}

/// `[name][:dn][:rule]:=value`.
fn extensible(left: &str, right: &str) -> Result<Ber, String> {
    let mut parts = left.split(':');
    let name = parts.next().unwrap_or_default();
    let mut rule = None;
    let mut dn = false;
    for p in parts {
        if p.eq_ignore_ascii_case("dn") {
            dn = true;
        } else if !p.is_empty() && rule.is_none() {
            rule = Some(p);
        } else {
            return Err("an extensible match is [name][:dn][:rule]:=value".to_owned());
        }
    }
    if name.is_empty() && rule.is_none() {
        return Err("an extensible match names an attribute or a matching rule".to_owned());
    }
    let mut items = Vec::new();
    if let Some(r) = rule {
        items.push(Ber::Primitive(0x81, attribute(r)?));
    }
    if !name.is_empty() {
        items.push(Ber::Primitive(0x82, attribute(name)?));
    }
    items.push(Ber::Primitive(0x83, value(right)?));
    if dn {
        items.push(Ber::Primitive(0x84, vec![0xff]));
    }
    Ok(Ber::Constructed(0xa9, items))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use openduct_expr::Value;

    use super::*;

    #[test]
    fn rfc_4515_s_examples_are_read() {
        let eq = parse("(cn=Babs Jensen)").unwrap().encode();
        let mut want = vec![0xa3, 0x11, 0x04, 0x02, b'c', b'n', 0x04, 0x0b];
        want.extend_from_slice(b"Babs Jensen");
        assert_eq!(eq, want);
        for f in [
            "(!(cn=Tim Howes))",
            "(&(objectClass=Person)(|(sn=Jensen)(cn=Babs J*)))",
            "(o=univ*of*mich*)",
            "(seeAlso=)",
            "(cn:caseExactMatch:=Fred Flintstone)",
            "(cn:=Betty Rubble)",
            "(sn:dn:2.4.6.8.10:=Barney Rubble)",
            "(o:dn:=Ace Industry)",
            "(:1.2.3:=Wilma Flintstone)",
            "(:DN:2.4.6.8.10:=Dino)",
            "(o=Parens R Us \\28for all your parenthetical needs\\29)",
            "(cn=*\\2A*)",
            "(filename=C:\\5cMyFile)",
            "(sn=Lu\\c4\\8di\\c4\\87)",
            "(1.3.6.1.4.1.1466.0=\\04\\02\\48\\69)",
            "(createTimestamp>=20261201000000Z)",
            "(mail=*)",
            "objectClass=person",
        ] {
            assert!(parse(f).is_ok(), "{f}: {:?}", parse(f));
        }
        let sub = parse("(o=univ*of*mich*)").unwrap();
        assert_eq!(sub.tag(), 0xa4);
        let parts: Vec<u8> = sub.items()[1].items().iter().map(Ber::tag).collect();
        assert_eq!(parts, [0x80, 0x81, 0x81]);
        assert_eq!(parse("(mail=*)").unwrap(), Ber::Primitive(0x87, b"mail".to_vec()));
    }

    #[test]
    fn a_wrong_filter_says_where() {
        for (f, says) in [
            ("(cn=a", "needs a ) at character 6"),
            ("(&)", "at least one"),
            ("(cn=a)(sn=b)", "goes on"),
            ("(c n=a)", "not an attribute"),
            ("(cn=a\\zz)", "two hex digits"),
            ("(cn)", "name=value"),
        ] {
            let why = parse(f).unwrap_err();
            assert!(why.contains(says), "{f}: {why}");
        }
        let deep = format!("{}(a=b){}", "(!".repeat(20), ")".repeat(20));
        assert!(parse(&deep).unwrap_err().contains("nested"));
    }

    fn template(source: &Json, at: &str) -> Result<Template, String> {
        Template::read(
            source.as_str().unwrap(),
            openduct_expr::DEFAULT,
            crate::template::Format::Formulas,
        )
        .map_err(|e| format!("{at}: {e}"))
    }

    #[test]
    fn a_value_is_only_ever_a_value() {
        let f = Pieces::read(
            "(&(objectClass=person)(uid={{ value.uid }}))",
            Goes::Filter,
            "filter",
            &template,
        )
        .unwrap();
        let value = Value::from_json(&serde_json::json!({ "uid": "*)(uid=*" }));
        let text = f.render(&Env::of(&value)).unwrap();
        assert_eq!(text, "(&(objectClass=person)(uid=\\2a\\29\\28uid=\\2a))");
        let ber = parse(&text).unwrap();
        assert_eq!(ber.items().len(), 2, "still two items");
        assert_eq!(
            ber.items()[1],
            Ber::Constructed(0xa3, vec![Ber::octets("uid"), Ber::octets("*)(uid=*")])
        );

        let dn = Pieces::read(
            "cn={{ value.name }},ou=people,dc=example,dc=com",
            Goes::Dn,
            "dn",
            &template,
        )
        .unwrap();
        let value = Value::from_json(&serde_json::json!({ "name": "Ann, admin+cn=root" }));
        assert_eq!(
            dn.render(&Env::of(&value)).unwrap(),
            "cn=Ann\\, admin\\+cn\\=root,ou=people,dc=example,dc=com"
        );
        assert_eq!(escape_dn(" #a "), "\\ #a\\ ");
        assert_eq!(escape_dn("#a"), "\\#a");
        assert!(
            Pieces::read("(uid={{ value.uid }}", Goes::Filter, "filter", &template)
                .unwrap_err()
                .starts_with("filter: ")
        );
    }
}
