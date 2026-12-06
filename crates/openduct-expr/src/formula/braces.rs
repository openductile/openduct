// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Formulas between `{{` and `}}`: where one ends, and whether a setting is one formula and nothing else.

/// Where the formula that starts `after` a `{{` ends: the index of its `}}`. One inside text (`"}}"`), a quoted
/// name or a record (`{ a: { b: 1 }}`) does not end it. `None` when it has no end.
pub fn end(after: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote = None;
    let mut chars = after.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        match (quote, c) {
            // Two quotes in a text are one quote of it: it ends and opens again, which comes to the same.
            (Some(open), c) if c == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '{') => depth += 1,
            (None, '}') if depth > 0 => depth -= 1,
            (None, '}') if chars.peek().is_some_and(|(_, next)| *next == '}') => return Some(at),
            (None, _) => {}
        }
    }
    None
}

/// The formula of a setting that is one `{{ }}` and nothing else.
pub fn whole(source: &str) -> Option<&str> {
    let after = source.trim().strip_prefix("{{")?;
    let at = end(after)?;
    (after.get(at..) == Some("}}")).then(|| after.get(..at).unwrap_or_default().trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_ends_at_its_own_braces() {
        for (source, formula) in [
            ("{{ id }}", "id"),
            ("  {{id}}\n", "id"),
            (r#"{{ "}}" & id }}"#, r#""}}" & id"#),
            (r#"{{ "say ""}}"" now" }}"#, r#""say ""}}"" now""#),
            ("{{ '}} odd name' }}", "'}} odd name'"),
            ("{{ { a: { b: 1 }} }}", "{ a: { b: 1 }}"),
            ("{{ {a: {b: 1}}}}", "{a: {b: 1}}"),
            ("{{}}", ""),
        ] {
            assert_eq!(whole(source), Some(formula), "{source}");
        }
    }

    #[test]
    fn anything_beside_it_or_no_end_is_not_one_formula() {
        for source in [
            "id",
            "",
            "a {{ id }}",
            "{{ id }}!",
            "{{ a }}{{ b }}",
            "{{ id",
            r#"{{ "}} "#,
            "{ id }",
        ] {
            assert_eq!(whole(source), None, "{source}");
        }
    }
}
