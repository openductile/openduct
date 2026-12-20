// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A condition's formula in words, for the shapes most conditions have: a comparison, `And`, `Or`, `Not`, `IsBlank`
//! and `Contains` over fields, numbers and text. No model is asked, so the same formula always reads the same. A
//! formula of any other shape gives nothing here, and is shown as it was written.

/// What is between a field's `{{` and `}}`, when the field is one formula and nothing else.
pub(super) fn formula(field: &str) -> Option<&str> {
    let inner = field.trim().strip_prefix("{{")?.strip_suffix("}}")?;
    (!inner.contains("{{") && !inner.contains("}}")).then_some(inner.trim())
}

/// A condition as a reader is shown it: in words where its shape is known, else as written.
pub(super) fn condition(field: &str) -> String {
    let source = formula(field).unwrap_or_else(|| field.trim());
    said(source).unwrap_or_else(|| format!("`{source}`"))
}

/// `source` cut wherever `at` (a comma, an operator) stands outside any quotes and brackets.
fn top_level<'a>(source: &'a str, at: &str) -> Vec<&'a str> {
    let (mut parts, mut depth, mut quote, mut start, mut skip) = (Vec::new(), 0_i32, None, 0, 0);
    for (i, c) in source.char_indices() {
        if i < skip {
            continue;
        }
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '(' || c == '[' => depth += 1,
            None if c == ')' || c == ']' => depth -= 1,
            None if depth == 0 && source[i..].starts_with(at) => {
                parts.push(&source[start..i]);
                start = i + at.len();
                skip = start;
            }
            None => {}
        }
    }
    parts.push(&source[start..]);
    parts
}

/// Where the bracket opened at `open` closes.
fn closes(source: &str, open: usize) -> Option<usize> {
    let (mut depth, mut quote) = (0_i32, None);
    for (i, c) in source.char_indices().skip_while(|(i, _)| *i < open) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '(' => depth += 1,
            None if c == ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            None => {}
        }
    }
    None
}

/// `Name(arguments)` taken apart, when `source` is one call and nothing else.
fn call(source: &str) -> Option<(&str, Vec<&str>)> {
    let open = source.find('(')?;
    let name = &source[..open];
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    // `A(x) > B(y)` also starts with a name and ends with a bracket: one call only when its bracket closes last.
    if closes(source, open)? != source.len() - 1 {
        return None;
    }
    let inside = &source[open + 1..source.len() - 1];
    Some((name, top_level(inside, ",").into_iter().map(str::trim).collect()))
}

/// A field, a number or a text, as a sentence names it; nothing for anything else.
fn operand(source: &str) -> Option<String> {
    let source = source.trim();
    if source.is_empty() {
        return None;
    }
    if source.parse::<f64>().is_ok() {
        return Some(source.to_owned());
    }
    for quote in ['"', '\''] {
        if let Some(text) = source
            .strip_prefix(quote)
            .and_then(|s| s.strip_suffix(quote))
            .filter(|s| !s.contains(quote))
        {
            return Some(format!("\"{text}\""));
        }
    }
    match source {
        "true" => return Some("yes".to_owned()),
        "false" => return Some("no".to_owned()),
        _ => {}
    }
    field(source)
}

/// A path as a sentence names it: `value.order_total` is "the order total", `steps.decide.choice` "the choice from
/// decide".
pub(super) fn field(path: &str) -> Option<String> {
    let ok = |part: &str| {
        part.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let parts: Vec<&str> = path.split('.').collect();
    if !parts.iter().all(|p| ok(p)) {
        return None;
    }
    let spaced = |parts: &[&str]| parts.join(" ").replace('_', " ");
    Some(match parts.as_slice() {
        ["steps", step] => format!("the result of {step}"),
        ["steps", step, rest @ ..] => format!("the {} from {step}", spaced(rest)),
        ["value", rest @ ..] if !rest.is_empty() => format!("the {}", spaced(rest)),
        all => format!("the {}", spaced(all)),
    })
}

/// The comparisons, longest first so `>=` is not read as `>`.
const COMPARISONS: &[(&str, &str)] = &[
    (">=", "is at least"),
    ("<=", "is at most"),
    ("<>", "is not"),
    ("!=", "is not"),
    ("==", "is"),
    (">", "is over"),
    ("<", "is under"),
    ("=", "is"),
];

fn comparison(source: &str) -> Option<String> {
    for (sign, words) in COMPARISONS {
        match top_level(source, sign).as_slice() {
            [left, right] => {
                let (left, right) = (operand(left)?, operand(right)?);
                return Some(format!("{left} {words} {right}"));
            }
            [_] => {}
            _ => return None,
        }
    }
    None
}

/// `source` in words, or nothing when its shape is not one of those read here.
pub(super) fn said(source: &str) -> Option<String> {
    let source = source.trim();
    if let Some((name, arguments)) = call(source) {
        return match (name.to_ascii_lowercase().as_str(), arguments.as_slice()) {
            ("and" | "or", parts) if parts.len() >= 2 => {
                let joiner = if name.eq_ignore_ascii_case("and") {
                    " and "
                } else {
                    " or "
                };
                let each: Option<Vec<String>> = parts
                    .iter()
                    .map(|p| {
                        // One joined inside another is set in brackets, so "a and (b or c)" is read one way.
                        let joined = call(p).is_some_and(|(inner, _)| {
                            inner.eq_ignore_ascii_case("and") || inner.eq_ignore_ascii_case("or")
                        });
                        said(p).map(|s| if joined { format!("({s})") } else { s })
                    })
                    .collect();
                Some(each?.join(joiner))
            }
            ("not", [inner]) => negated(inner),
            ("isblank", [inner]) => Some(format!("{} is empty", operand(inner)?)),
            ("contains", [whole, part]) => Some(format!("{} contains {}", operand(whole)?, operand(part)?)),
            _ => None,
        };
    }
    if let Some(words) = comparison(source) {
        return Some(words);
    }
    // A field alone: a yes or no.
    field(source).map(|f| format!("{f} is yes"))
}

fn negated(inner: &str) -> Option<String> {
    let inner = inner.trim();
    if let Some((name, arguments)) = call(inner) {
        return match (name.to_ascii_lowercase().as_str(), arguments.as_slice()) {
            ("isblank", [x]) => Some(format!("{} is filled in", operand(x)?)),
            ("contains", [whole, part]) => {
                Some(format!("{} does not contain {}", operand(whole)?, operand(part)?))
            }
            _ => None,
        };
    }
    field(inner).map(|f| format!("{f} is no"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_common_shapes_read_in_words() {
        for (formula, words) in [
            ("{{ value.amount > 500 }}", "the amount is over 500"),
            ("{{ amount >= 500 }}", "the amount is at least 500"),
            (
                "{{ steps.decide.choice <> \"Decline\" }}",
                "the choice from decide is not \"Decline\"",
            ),
            ("{{ IsBlank(value.phone) }}", "the phone is empty"),
            ("{{ Not(IsBlank(phone)) }}", "the phone is filled in"),
            (
                "{{ And(value.amount > 500, Not(steps.decide.timed_out)) }}",
                "the amount is over 500 and the timed out from decide is no",
            ),
            (
                "{{ Or(Contains(subject, \"refund\"), And(total > 10, paid = false)) }}",
                "the subject contains \"refund\" or (the total is over 10 and the paid is no)",
            ),
            ("{{ steps.checks.eligible }}", "the eligible from checks is yes"),
            ("{{ steps.found }}", "the result of found is yes"),
        ] {
            assert_eq!(condition(formula), words, "{formula}");
        }
    }

    #[test]
    fn any_other_shape_is_shown_as_written() {
        for formula in [
            "{{ CountRows(Coalesce(steps.found, [])) > 0 }}",
            "{{ Len(steps.number.digits) > 0 }}",
            "{{ a + b > 3 }}",
            "{{ And(a > 1) }}",
            "{{ Lower(a) = \"x\" }}",
            "{{ a > 1 > 2 }}",
            "{{ note = \"a, b\" & c }}",
        ] {
            let inner = formula.trim_start_matches("{{").trim_end_matches("}}").trim();
            assert_eq!(condition(formula), format!("`{inner}`"), "{formula}");
        }
    }

    #[test]
    fn a_sign_inside_a_text_is_not_a_comparison() {
        assert_eq!(condition("{{ kind = \"a > b\" }}"), "the kind is \"a > b\"");
    }
}
