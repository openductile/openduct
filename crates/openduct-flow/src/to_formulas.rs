// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workflow file - or an app's definition - made before formulas, rewritten with formulas in its `{{ }}`
//! (`format: 2`): what `openduct workflow to-formulas` does to a file.
//!
//! The file is changed as text, so its comments, its order and its layout stay as they were: only what is between
//! `{{` and `}}` is rewritten, and `format: 2` is written at its top. A file is rewritten whole or not at all: what
//! cannot be converted surely is said, with its line and the reason, and then nothing is changed - `format: 2`
//! would have what was left read as something it is not. An expression outside braces (`where: value.total > 5`)
//! is CEL in both, and stays.

use openduct_expr::formula::from_cel;

/// What a conversion did.
#[derive(Debug, Default)]
pub struct Report {
    /// The file's text afterwards.
    pub text: String,
    /// How many fields were rewritten.
    pub converted: usize,
    /// The fields that cannot be rewritten: the line (from 1) and why. With any, the file is as it was.
    pub left: Vec<(usize, String)>,
    /// What was judged rather than known: the line and the note.
    pub notes: Vec<(usize, String)>,
}

/// A YAML double-quoted scalar's text; `None` for an escape this does not read.
fn unescaped(quoted: &str) -> Option<String> {
    let mut out = String::with_capacity(quoted.len());
    let mut chars = quoted.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        out.push(match chars.next()? {
            '"' => '"',
            '\\' => '\\',
            '/' => '/',
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            _ => return None,
        });
    }
    Some(out)
}

/// A field as a YAML scalar in quotes: double ones, with escapes, when it has a line break or the like in it.
fn in_quotes(field: &str) -> String {
    if field.chars().any(char::is_control) {
        serde_json::Value::from(field).to_string()
    } else {
        format!("'{}'", field.replace('\'', "''"))
    }
}

/// The end of the quoted scalar that opens at `open` (a byte index of `"` or `'`): the index of its closing quote.
fn closing(line: &str, open: usize) -> Option<usize> {
    let quote = line.get(open..)?.chars().next()?;
    let mut chars = line.get(open + 1..)?.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if quote == '"' && c == '\\' {
            chars.next();
        } else if c == quote {
            // In single quotes, two quotes are one.
            if quote == '\'' && chars.peek().is_some_and(|(_, next)| *next == '\'') {
                chars.next();
                continue;
            }
            return Some(open + 1 + i);
        }
    }
    None
}

/// One line's quoted fields that hold `{{`, rewritten.
fn line_converted(line: &str, number: usize, exact: bool, report: &mut Report) -> String {
    let mut out = String::with_capacity(line.len());
    let mut at = 0;
    while let Some(found) = line.get(at..).and_then(|rest| rest.find(['"', '\''])) {
        let open = at + found;
        // A comment's quotes are a comment's.
        if line
            .get(..open)
            .is_some_and(|before| before.trim_start().starts_with('#') || before.contains(" #"))
        {
            break;
        }
        let Some(close) = closing(line, open) else { break };
        let inner = line.get(open + 1..close).unwrap_or_default();
        out.push_str(line.get(at..open).unwrap_or_default());
        let whole = line.get(open..=close).unwrap_or_default();
        at = close + 1;
        if !inner.contains("{{") {
            out.push_str(whole);
            continue;
        }
        let text = if whole.starts_with('"') {
            unescaped(inner)
        } else {
            Some(inner.replace("''", "'"))
        };
        match text
            .ok_or_else(|| "an escape this does not read".to_owned())
            .and_then(|t| from_cel::field_as(&t, exact))
        {
            Ok(Some(converted)) => {
                out.push_str(&in_quotes(&converted.field));
                report.converted += 1;
                report
                    .notes
                    .extend(converted.notes.into_iter().map(|n| (number, n)));
            }
            Ok(None) => out.push_str(whole),
            Err(why) => {
                out.push_str(whole);
                report.left.push((number, why));
            }
        }
    }
    out.push_str(line.get(at..).unwrap_or_default());
    out
}

/// A field written without quotes (`instructions: Due on {{ value.day }}.`): the text after the key, to the line's
/// end.
fn plain_converted(line: &str, number: usize, exact: bool, report: &mut Report) -> String {
    let start = match (line.find(": "), line.trim_start().strip_prefix("- ")) {
        (Some(colon), _) if line.get(..colon).is_some_and(|key| !key.contains("{{")) => colon + 2,
        (_, Some(rest)) => line.len() - rest.len(),
        _ => {
            report
                .left
                .push((number, "a field this cannot find the start of".to_owned()));
            return line.to_owned();
        }
    };
    let (head, text) = (
        line.get(..start).unwrap_or_default(),
        line.get(start..).unwrap_or_default().trim_end(),
    );
    match from_cel::field_as(text, exact) {
        Ok(Some(converted)) => {
            report.converted += 1;
            report
                .notes
                .extend(converted.notes.into_iter().map(|n| (number, n)));
            format!("{head}{}", in_quotes(&converted.field))
        }
        Ok(None) => line.to_owned(),
        Err(why) => {
            report.left.push((number, why));
            line.to_owned()
        }
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Whether a line opens text of several lines (`key: >-`, `- |`).
fn opens_block(line: &str) -> bool {
    let end = line.trim_end();
    let marker = end.rsplit([' ', '\t']).next().unwrap_or_default();
    let before = end.get(..end.len() - marker.len()).unwrap_or_default().trim_end();
    matches!(marker, ">" | "|" | ">+" | "|+" | ">-" | "|-")
        && (before.ends_with(':') || before.ends_with('-'))
}

/// Rewrites a workflow file's text - or an app's definition, whose formulas must be blank exactly when its
/// expressions were, since what it sends must not change.
pub fn convert(yaml: &str) -> Report {
    // One that says its format is written with formulas already.
    if !yaml.contains("{{") || yaml.lines().any(|line| line.starts_with("format:")) {
        return Report {
            text: yaml.to_owned(),
            ..Report::default()
        };
    }
    let exact = yaml.lines().any(|line| line.starts_with("app:"));
    let mut report = Report::default();
    let lines: Vec<&str> = yaml.split('\n').collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while let Some(line) = lines.get(i).copied() {
        if line.trim_start().starts_with('#') {
            out.push(line.to_owned());
            i += 1;
            continue;
        }
        if !opens_block(line) {
            out.push(if line.contains("{{") {
                let before = report.converted + report.left.len();
                let converted = line_converted(line, i + 1, exact, &mut report);
                // Braces outside quotes: text written plain after `key:` (or `- `), which is the field to its end.
                if report.converted + report.left.len() == before {
                    plain_converted(line, i + 1, exact, &mut report)
                } else {
                    converted
                }
            } else {
                line.to_owned()
            });
            i += 1;
            continue;
        }
        out.push(line.to_owned());
        // The text under it: every line indented more than the line that opened it, and the blank lines among them.
        let base = indent_of(line);
        let start = i + 1;
        let mut end = start;
        while let Some(next) = lines.get(end) {
            if !next.trim().is_empty() && indent_of(next) <= base {
                break;
            }
            end += 1;
        }
        // Blank lines at its end are the file's, not the text's.
        while end > start && lines.get(end - 1).is_some_and(|l| l.trim().is_empty()) {
            end -= 1;
        }
        let block = lines.get(start..end).unwrap_or_default();
        let text = block.join("\n");
        if !text.contains("{{") {
            out.extend(block.iter().map(|l| (*l).to_owned()));
            i = end;
            continue;
        }
        match from_cel::field_as(&text, exact) {
            Ok(Some(converted)) => {
                out.extend(converted.field.split('\n').map(str::to_owned));
                report.converted += 1;
                report
                    .notes
                    .extend(converted.notes.into_iter().map(|n| (start + 1, n)));
            }
            Ok(None) => out.extend(block.iter().map(|l| (*l).to_owned())),
            Err(why) => {
                out.extend(block.iter().map(|l| (*l).to_owned()));
                report.left.push((start + 1, why));
            }
        }
        i = end;
    }
    if report.left.is_empty() && report.converted > 0 {
        let top = out
            .iter()
            .position(|line| !line.trim().is_empty() && !line.starts_with('#') && line.trim() != "---")
            .unwrap_or_default();
        out.insert(top, "format: 2".to_owned());
        report.text = out.join("\n");
    } else {
        report.text = yaml.to_owned();
        report.converted = 0;
    }
    report
}

/// A workflow's definition with formulas in its `{{ }}` (`format: 2`), each blank exactly when its expression was:
/// whole, or not at all, with why. One that says its format is as it is. The sample is data, and is not touched.
pub fn definition(body: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::Value as Json;
    fn fields(value: &mut Json, at: &str) -> Result<(), String> {
        match value {
            Json::String(s) => {
                if let Some(converted) = from_cel::field_as(s, true).map_err(|e| format!("{at}: {e}"))? {
                    *s = converted.field;
                }
                Ok(())
            }
            Json::Array(items) => items
                .iter_mut()
                .enumerate()
                .try_for_each(|(i, v)| fields(v, &format!("{at}[{i}]"))),
            Json::Object(all) => all
                .iter_mut()
                .try_for_each(|(k, v)| fields(v, &format!("{at}.{k}"))),
            _ => Ok(()),
        }
    }
    let mut written = body.clone();
    let Some(top) = written.as_object_mut() else {
        return Ok(written);
    };
    if top.get("format").is_none_or(Json::is_null) {
        for (k, v) in top.iter_mut().filter(|(k, _)| k.as_str() != "sample") {
            fields(v, k)?;
        }
        top.insert("format".to_owned(), Json::from(2));
    }
    Ok(written)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_braces_becomes_a_formula_and_the_rest_stays() {
        let before = r#"# Ours.
name: Orders
# A comment with "{{ braces }}" stays a comment.
steps:
  - where: value.total > 5
  - name: tell
    http:
      url: "https://chat.example.com/hooks/{{ trigger.trigger }}"
      headers: { x-order: "{{ value.id }}", accept: "application/json" }
      json:
        text: "Order {{ value.id }} said \"{{ value.total > 9 ? 'big' : 'small' }}\""
        lines: '{{ value.lines }}'
        two: "a {{ value.id }}\nb"
        plain: no braces here
"#;
        let report = convert(before);
        assert_eq!(
            report.text,
            r#"# Ours.
format: 2
name: Orders
# A comment with "{{ braces }}" stays a comment.
steps:
  - where: value.total > 5
  - name: tell
    http:
      url: 'https://chat.example.com/hooks/{{ trigger.trigger }}'
      headers: { x-order: '{{ value.id }}', accept: "application/json" }
      json:
        text: 'Order {{ value.id }} said "{{ If((value.total > 9), "big", "small") }}"'
        lines: '{{ value.lines }}'
        two: "a {{ value.id }}\nb"
        plain: no braces here
"#
        );
        assert_eq!(report.converted, 5);
        assert!(report.left.is_empty() && report.notes.is_empty(), "{report:?}");
        // Done once, there is nothing more to do.
        let again = convert(&report.text);
        assert_eq!((again.text, again.converted), (report.text, 0));
    }

    #[test]
    fn text_of_several_lines_keeps_its_lines() {
        let report = convert(
            "steps:\n  - name: ask\n    ai:\n      prompt: >-\n        Question: {{ value.q\n          .trim() }}\n        Answer in one line.\n      model: m\n",
        );
        assert_eq!(
            report.text,
            "format: 2\nsteps:\n  - name: ask\n    ai:\n      prompt: >-\n        Question: {{ TrimEnds(value.q) }}\n        Answer in one line.\n      model: m\n"
        );
        // A field written without quotes is the text after its key.
        let plain = convert("instructions: Due on {{ value.day }}, no later.\n");
        assert_eq!(
            plain.text,
            "format: 2\ninstructions: 'Due on {{ value.day }}, no later.'\n"
        );
    }

    #[test]
    fn a_file_is_rewritten_whole_or_not_at_all() {
        let before = "a: \"{{ value.name.lastIndexOf('a') }}\"\nb: \"{{ value.first + value.last }}\"\n";
        let report = convert(before);
        assert_eq!(report.text, before);
        assert_eq!(report.converted, 0);
        assert_eq!(report.left, [(1, "lastIndexOf has no formula yet".to_owned())]);
        // What was judged is said with its line.
        assert_eq!(report.notes.len(), 1);
        assert_eq!(report.notes[0].0, 2);
        // Nothing in braces: nothing to say a format for.
        assert_eq!(convert("name: x\n").text, "name: x\n");
    }

    #[test]
    fn a_definition_is_converted_whole_or_not_at_all() {
        use serde_json::json;
        let body = |text: &str| json!({ "name": "x", "sample": { "t": "{{ a.b() }}" }, "steps": [{ "set": { "n": 2, "t": text } }] });
        let written = definition(&body("{{ value.n > 1 ? 'a' : 'b' }}")).unwrap();
        assert_eq!(written["format"], 2);
        assert_eq!(written["sample"]["t"], "{{ a.b() }}");
        assert!(
            written["steps"][0]["set"]["t"]
                .as_str()
                .unwrap()
                .starts_with("{{ If("),
            "{written}"
        );
        assert_eq!(definition(&written).unwrap(), written, "done already");
        assert_eq!(
            definition(&body("{{ value.x.lastIndexOf('a') }}")).unwrap_err(),
            "steps[0].set.t: lastIndexOf has no formula yet"
        );
    }
}
