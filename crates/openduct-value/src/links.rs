// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The web addresses a text holds, each with where it is: [`links_in`]. A service that takes plain text and is told
//! apart which part of it is a link (Bluesky's posts) counts the place in UTF-8 bytes, others in characters, so each
//! address comes with both. Both formula engines call this, so they answer alike.

use rust_decimal::Decimal;

use crate::{Record, Value};

/// The most addresses [`links_in`] gives: a post or a message, not a crawl of a document.
pub const MAX_LINKS: usize = 100;
/// The longest address taken as one: longer than any a browser's bar is asked to hold.
const MAX_ADDRESS: usize = 2_048;

/// A web address in a text and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub url: String,
    /// Where it starts, in characters, the text's first being 1.
    pub start: usize,
    /// How many characters it is.
    pub length: usize,
    /// Where it starts and ends in the text's UTF-8 bytes, the first being 0 and the end not included.
    pub byte_start: usize,
    pub byte_end: usize,
}

/// Whether an address may go on with this character: it stops at a space, a control character, and the marks that
/// people and markup put around an address rather than in it.
fn in_address(c: char) -> bool {
    !(c.is_whitespace()
        || c.is_control()
        || matches!(c, '<' | '>' | '"' | '`' | '|' | '\\' | '^' | '{' | '}'))
}

/// An address as it was meant: a sentence's full stop or comma after it is not its last character, nor is a bracket
/// that closes one opened before the address began.
fn without_what_follows(address: &str) -> &str {
    let mut kept = address;
    loop {
        let Some(last) = kept.chars().next_back() else {
            return kept;
        };
        let opener = match last {
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '…' => None,
            ')' => Some('('),
            ']' => Some('['),
            _ => return kept,
        };
        // A bracket the address itself opened stays: en.wikipedia.org/wiki/Rust_(programming_language).
        if let Some(open) = opener
            && kept.matches(open).count() >= kept.matches(last).count()
        {
            return kept;
        }
        kept = &kept[..kept.len() - last.len_utf8()];
    }
}

/// Every `http://` and `https://` address the text holds, in order, the first [`MAX_LINKS`] of them. One must
/// start the text or follow something that is not a letter or a digit, and have a host after its `://`.
#[must_use]
pub fn links_in(text: &str) -> Vec<Link> {
    let mut found = Vec::new();
    let mut from = 0;
    // Characters before `from`, kept as the text is walked so a long text is counted once.
    let (mut counted_to, mut characters) = (0, 0);
    while found.len() < MAX_LINKS {
        let Some(at) = text[from..].find("http").map(|i| from + i) else {
            break;
        };
        let rest = &text[at..];
        let scheme = if rest.starts_with("https://") {
            "https://".len()
        } else if rest.starts_with("http://") {
            "http://".len()
        } else {
            from = at + 4;
            continue;
        };
        let joined = text[..at].chars().next_back().is_some_and(char::is_alphanumeric);
        let run: usize = rest
            .chars()
            .take_while(|c| in_address(*c))
            .map(char::len_utf8)
            .sum();
        let address = without_what_follows(&rest[..run]);
        let host = &address[scheme.min(address.len())..];
        if joined || address.len() > MAX_ADDRESS || !host.chars().next().is_some_and(char::is_alphanumeric) {
            from = at + scheme;
            continue;
        }
        characters += text[counted_to..at].chars().count();
        counted_to = at;
        found.push(Link {
            url: address.to_owned(),
            start: characters + 1,
            length: address.chars().count(),
            byte_start: at,
            byte_end: at + address.len(),
        });
        from = at + address.len();
    }
    found
}

/// [`links_in`] as a formula gives it: a list of `{url, start, length, byte_start, byte_end}`.
#[must_use]
pub fn links_value(text: &str) -> Value {
    let number = |n: usize| Value::number(Decimal::from(n));
    Value::list(
        links_in(text)
            .into_iter()
            .map(|link| {
                let mut out = Record::new();
                out.insert("url".to_owned(), Value::text(link.url));
                out.insert("start".to_owned(), number(link.start));
                out.insert("length".to_owned(), number(link.length));
                out.insert("byte_start".to_owned(), number(link.byte_start));
                out.insert("byte_end".to_owned(), number(link.byte_end));
                Value::record(out)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    // A test: a failed step should stop it where it failed.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn urls(text: &str) -> Vec<String> {
        links_in(text).into_iter().map(|l| l.url).collect()
    }

    #[test]
    fn an_address_is_found_with_its_place_in_characters_and_in_bytes() {
        // Accents and an emoji before the address: é is 2 bytes, the rocket 4.
        let text = "Café 🚀 lire https://example.com/a?b=1 demain";
        let all = links_in(text);
        assert_eq!(all.len(), 1);
        let link = &all[0];
        assert_eq!(link.url, "https://example.com/a?b=1");
        assert_eq!((link.start, link.length), (13, 25));
        assert_eq!((link.byte_start, link.byte_end), (16, 41));
        assert_eq!(&text[link.byte_start..link.byte_end], link.url);
        let by_character: String = text.chars().skip(link.start - 1).take(link.length).collect();
        assert_eq!(by_character, link.url);
    }

    #[test]
    fn what_follows_an_address_is_not_part_of_it() {
        assert_eq!(urls("See https://example.com/a."), ["https://example.com/a"]);
        assert_eq!(urls("(see https://example.com/a)"), ["https://example.com/a"]);
        assert_eq!(urls("[https://example.com/a], then"), ["https://example.com/a"]);
        assert_eq!(urls("Really https://example.com/a?!"), ["https://example.com/a"]);
        assert_eq!(urls("<https://example.com/a>"), ["https://example.com/a"]);
        assert_eq!(urls("\"https://example.com/a\""), ["https://example.com/a"]);
        // A bracket the address opened is its own.
        assert_eq!(
            urls("https://example.org/wiki/Rust_(language)."),
            ["https://example.org/wiki/Rust_(language)"]
        );
    }

    #[test]
    fn several_are_found_in_order_and_what_is_not_an_address_is_left() {
        let text = "a http://example.com b https://example.org/x?y=1&z=2#top, c";
        let all = links_in(text);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].url, "http://example.com");
        assert_eq!(all[1].url, "https://example.org/x?y=1&z=2#top");
        for link in &all {
            assert_eq!(&text[link.byte_start..link.byte_end], link.url);
        }
        assert!(links_in("no address, only example.com and http alone").is_empty());
        assert!(links_in("https:// and https://. and xhttps://example.com").is_empty());
        assert!(links_in("").is_empty());
        // An address in another alphabet is kept as written.
        assert_eq!(
            urls("см. https://пример.example/путь"),
            ["https://пример.example/путь"]
        );
    }

    #[test]
    fn no_more_than_the_most_are_given() {
        let text = "https://example.com/x ".repeat(MAX_LINKS + 20);
        assert_eq!(links_in(&text).len(), MAX_LINKS);
    }

    #[test]
    fn a_formula_gets_a_list_of_records() {
        assert_eq!(
            links_value("é https://example.com").to_json(),
            r#"[{"url":"https://example.com","start":3,"length":19,"byte_start":3,"byte_end":22}]"#
        );
        assert_eq!(links_value("none").to_json(), "[]");
    }
}
