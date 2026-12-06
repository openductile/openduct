// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Markdown written as HTML (CommonMark, with tables, strikethrough and task lists, on `pulldown-cmark`), and HTML
//! written as Markdown (with the web step's own reader of pages). HTML inside Markdown is shown as text unless a step
//! keeps it; a link or a picture to a script (`javascript:`, `vbscript:`, `data:`) never becomes one.

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag};

/// The longest text either way.
pub(crate) const MAX_TEXT: usize = 2 * 1024 * 1024;

/// What becomes of HTML written inside Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawHtml {
    /// Shown as the text it is: `<b>` reads `&lt;b&gt;`.
    Escape,
    /// Kept as HTML: for Markdown of one's own making only.
    Keep,
}

/// Whether an address would run a script, as a browser reads it: spaces and control characters inside the scheme are
/// left out first (a tab inside `javascript:` leaves it `javascript:`).
fn runs_a_script(url: &str) -> bool {
    let scheme: String = url
        .chars()
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .take(12)
        .collect::<String>()
        .to_ascii_lowercase();
    ["javascript:", "vbscript:", "data:"]
        .iter()
        .any(|s| scheme.starts_with(s))
}

fn safe(url: CowStr<'_>) -> CowStr<'_> {
    if runs_a_script(&url) {
        CowStr::Borrowed("#")
    } else {
        url
    }
}

/// Markdown written as HTML.
pub(crate) fn to_html(markdown: &str, raw: RawHtml) -> Result<String, String> {
    if markdown.len() > MAX_TEXT {
        return Err(format!("a text of at most {} MiB", MAX_TEXT / 1024 / 1024));
    }
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let events = Parser::new_ext(markdown, options).map(|event| match event {
        Event::Html(h) | Event::InlineHtml(h) if raw == RawHtml::Escape => Event::Text(h),
        Event::Start(Tag::Link {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Link {
            link_type,
            dest_url: safe(dest_url),
            title,
            id,
        }),
        Event::Start(Tag::Image {
            link_type,
            dest_url,
            title,
            id,
        }) => Event::Start(Tag::Image {
            link_type,
            dest_url: safe(dest_url),
            title,
            id,
        }),
        other => other,
    });
    let mut out = String::with_capacity(markdown.len() + markdown.len() / 4);
    pulldown_cmark::html::push_html(&mut out, events);
    Ok(out)
}

/// HTML written as Markdown: what a reader sees of it.
pub(crate) fn to_markdown(html: &str) -> Result<String, String> {
    if html.len() > MAX_TEXT {
        return Err(format!("a text of at most {} MiB", MAX_TEXT / 1024 / 1024));
    }
    Ok(crate::web::html_to_markdown(html))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn html(md: &str) -> String {
        to_html(md, RawHtml::Escape).unwrap()
    }

    #[test]
    fn markdown_becomes_html_with_tables_and_lists() {
        assert_eq!(
            html("# Order 41\n\nThanks, **Ada**!"),
            "<h1>Order 41</h1>\n<p>Thanks, <strong>Ada</strong>!</p>\n"
        );
        assert_eq!(
            html("- [x] paid\n- [ ] sent\n"),
            "<ul>\n<li><input disabled=\"\" type=\"checkbox\" checked=\"\"/>\npaid</li>\n<li><input disabled=\"\" type=\"checkbox\"/>\nsent</li>\n</ul>\n"
        );
        assert_eq!(
            html("| item | qty |\n|---|--:|\n| hat | 2 |\n"),
            "<table><thead><tr><th>item</th><th style=\"text-align: right\">qty</th></tr></thead><tbody>\n<tr><td>hat</td><td style=\"text-align: right\">2</td></tr>\n</tbody></table>\n"
        );
        assert_eq!(html("~~old~~ new"), "<p><del>old</del> new</p>\n");
        assert_eq!(html(""), "");
    }

    #[test]
    fn html_inside_is_text_unless_kept_and_scripts_never_become_links() {
        assert_eq!(
            html("Hi <script>alert(1)</script>"),
            "<p>Hi &lt;script&gt;alert(1)&lt;/script&gt;</p>\n"
        );
        assert_eq!(
            to_html("Hi <b>there</b>", RawHtml::Keep).unwrap(),
            "<p>Hi <b>there</b></p>\n"
        );
        assert_eq!(
            html("[pay](javascript:alert(1))"),
            "<p><a href=\"#\">pay</a></p>\n"
        );
        assert_eq!(
            html(concat!("[pay](<jav", "a\tscript:alert(1)>)")),
            "<p><a href=\"#\">pay</a></p>\n"
        );
        assert_eq!(
            html("![x](data:text/html;base64,AAAA)"),
            "<p><img src=\"#\" alt=\"x\" /></p>\n"
        );
        assert_eq!(
            html("[shop](https://shop.example/a?b=1&c=2 \"Our shop\")"),
            "<p><a href=\"https://shop.example/a?b=1&amp;c=2\" title=\"Our shop\">shop</a></p>\n"
        );
        assert!(
            to_html(&"a".repeat(MAX_TEXT + 1), RawHtml::Escape)
                .unwrap_err()
                .contains("2 MiB")
        );
    }

    #[test]
    fn html_becomes_markdown_as_a_reader_sees_it() {
        let md = to_markdown(
            "<html><head><style>p{color:red}</style></head><body><h2>Your order</h2><p>Thanks, <b>Ada</b>. \
             <a href=\"/orders/41\">See it</a></p><ul><li>hat</li><li>scarf</li></ul><script>x()</script></body></html>",
        )
        .unwrap();
        assert_eq!(
            md,
            "## Your order\n\nThanks, **Ada**. [See it](/orders/41)\n\n- hat\n- scarf"
        );
        assert_eq!(to_markdown("plain words").unwrap(), "plain words");
        assert_eq!(to_markdown("<a href=\"javascript:x()\">no</a>").unwrap(), "no");
        // There and back: what Markdown said, it says again.
        let back = to_markdown(&html("# Hello\n\n- one\n- two\n\n**bold** and *slanted*")).unwrap();
        assert_eq!(back, "# Hello\n\n- one\n- two\n\n**bold** and *slanted*");
    }
}
