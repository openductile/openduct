// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a field holds: text, with values in it between `{{` and `}}` - `New order {{ value.id }}`. The rest is text
//! as written. A field that is one `{{ }}` and nothing else gives its value as it is - a number, a list, a record -
//! so a field can carry any value.
//!
//! What is between the braces depends on the file ([`Format`]): a formula in one that says `format: 2`
//! (`{{ If(value.total > 500, "big", "small") }}`), and an expression of the file's language in one that does not.
//! The two can look the same and answer differently (`first + last` joins two texts in CEL and adds two numbers in
//! a formula, which joins with `&`), so a file made before formulas is read as it always was, and is never rewritten by itself.

use openduct_expr::formula::{as_text as joined_text, braces};
use openduct_expr::{Compiled, Env, Value};

/// The most `{{ }}` one field holds.
const MAX_PARTS: usize = 64;

/// What is between a file's `{{` and `}}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    /// An expression of the file's language: a file that says no `format`, as every one made before formulas.
    #[default]
    Expressions,
    /// A formula: `format: 2`.
    Formulas,
}

impl Format {
    /// Reads a file's `format`.
    pub fn read(source: Option<&serde_json::Value>) -> Result<Self, String> {
        match source {
            None | Some(serde_json::Value::Null) => Ok(Self::Expressions),
            Some(v) if v.as_u64() == Some(2) => Ok(Self::Formulas),
            Some(_) => Err("format: 2 (what is between {{ and }} is a formula), or none".to_owned()),
        }
    }
}

#[derive(Debug, Clone)]
enum Part {
    Text(String),
    Value(Compiled),
}

/// A compiled field.
#[derive(Debug, Clone)]
pub struct Template {
    parts: Vec<Part>,
    format: Format,
}

impl Template {
    /// Reads `source`, whose `{{ }}` hold expressions of `language`; a mistake in one says where it is.
    pub fn compile(source: &str, language: &str) -> Result<Self, String> {
        Self::read(source, language, Format::Expressions)
    }

    /// Reads `source` as a file of `format` holds it.
    pub fn read(source: &str, language: &str, format: Format) -> Result<Self, String> {
        let formulas = format == Format::Formulas;
        let mut parts = Vec::new();
        let mut rest = source;
        while let Some(open) = rest.find("{{") {
            if open > 0 {
                parts.push(Part::Text(rest.get(..open).unwrap_or_default().to_owned()));
            }
            let after = rest.get(open + 2..).unwrap_or_default();
            let close = if formulas {
                braces::end(after).ok_or("a {{ with no }} after it, or a quote in it that is not closed")?
            } else {
                after.find("}}").ok_or("a {{ with no }} after it")?
            };
            let inner = after.get(..close).unwrap_or_default().trim();
            if inner.is_empty() {
                return Err("{{ }} with nothing in it".to_owned());
            }
            let compiled = if formulas && language == openduct_expr::DEFAULT {
                openduct_expr::compile_formula(inner)
            } else {
                openduct_expr::compile(language, inner)
            }
            .map_err(|e| {
                // Said where a formula is written in a file that does not say it has them.
                let hint = if !formulas
                    && language == openduct_expr::DEFAULT
                    && openduct_expr::compile_formula(inner).is_ok()
                {
                    "\nThis reads as a formula: to write formulas between {{ and }}, add format: 2 at the top"
                } else {
                    ""
                };
                format!("in {{{{ {inner} }}}}: {e}{hint}")
            })?;
            parts.push(Part::Value(compiled));
            if parts.len() > MAX_PARTS {
                return Err(format!("more than {MAX_PARTS} {{{{ }}}} in one text"));
            }
            rest = after.get(close + 2..).unwrap_or_default();
        }
        if !rest.is_empty() {
            parts.push(Part::Text(rest.to_owned()));
        }
        Ok(Self { parts, format })
    }

    /// A template of text alone.
    pub fn text(text: &str) -> Self {
        Self {
            parts: vec![Part::Text(text.to_owned())],
            format: Format::default(),
        }
    }

    /// The names its expressions read from what they are given (see [`openduct_expr::Expression::names`]).
    pub fn names(&self) -> Vec<String> {
        self.parts
            .iter()
            .flat_map(|p| match p {
                Part::Text(_) => Vec::new(),
                Part::Value(e) => e.names(),
            })
            .collect()
    }

    /// The field paths its expressions read (see [`openduct_expr::Expression::paths`]).
    pub fn paths(&self) -> Vec<openduct_expr::PathRead> {
        self.parts
            .iter()
            .flat_map(|p| match p {
                Part::Text(_) => Vec::new(),
                Part::Value(e) => e.paths(),
            })
            .collect()
    }

    /// The text it starts with, before any `{{ }}`: an address's fixed part (the send guard reads its host).
    pub fn leading_text(&self) -> Option<&str> {
        match self.parts.first() {
            Some(Part::Text(t)) => Some(t),
            _ => None,
        }
    }

    /// The formula it is, as written, when it is one `{{ }}` alone.
    pub fn formula(&self) -> Option<&str> {
        match self.parts.as_slice() {
            [Part::Value(only)] => Some(only.source()),
            _ => None,
        }
    }

    /// Its value: the value of its `{{ }}` when it is one alone, else the text it makes.
    pub fn value(&self, env: &Env<'_>) -> Result<Value, String> {
        if let [Part::Value(only)] = self.parts.as_slice() {
            return only.evaluate(env);
        }
        self.render(env).map(|t| Value::text(t.as_str()))
    }

    /// The text it makes: nothing for null; another value as `&` joins it to a text in a formula, and as JSON
    /// where the braces hold expressions.
    pub fn render(&self, env: &Env<'_>) -> Result<String, String> {
        let mut out = String::new();
        for part in &self.parts {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Value(e) if self.format == Format::Formulas => {
                    out.push_str(&joined_text(&e.evaluate(env)?));
                }
                Part::Value(e) => out.push_str(&as_text(&e.evaluate(env)?)),
            }
        }
        Ok(out)
    }
}

/// Whether a field's text is worked out when the workflow runs, not text as written: it has `{{ }}` in it.
pub fn is_worked_out(text: impl AsRef<str>) -> bool {
    text.as_ref().contains("{{")
}

/// A value as text in a message: text as it is, nothing for null, anything else as JSON.
pub fn as_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Text(t) => t.to_string(),
        other => other.to_json(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order() -> Value {
        Value::parse_json(r#"{"id": "A-1", "total": 24.5, "lines": [1, 2], "note": null}"#).unwrap()
    }

    #[test]
    fn text_with_values_in_it() {
        let t = Template::compile("Order {{ id }} for {{ total * 2 }}{{ note }}!", "cel").unwrap();
        assert_eq!(t.render(&Env::of(&order())).unwrap(), "Order A-1 for 49!");
        let only = Template::compile("{{ lines }}", "cel").unwrap();
        assert_eq!(
            only.value(&Env::of(&order())).unwrap().to_json(),
            "[1,2]",
            "one expression keeps its value"
        );
        assert_eq!(
            Template::compile("plain", "cel")
                .unwrap()
                .value(&Env::of(&order()))
                .unwrap()
                .to_json(),
            r#""plain""#
        );
    }

    fn formulas(source: &str) -> Result<Template, String> {
        Template::read(source, "cel", Format::Formulas)
    }

    #[test]
    fn in_format_2_what_is_in_braces_is_a_formula() {
        let order = order();
        let env = Env::of(&order);
        let value = |source: &str| formulas(source).unwrap().value(&env).unwrap().to_json();
        assert_eq!(
            value(r#"Order {{ Upper(id) }}: {{ If(total > 20, "big", "small") }}{{ note }}!"#),
            r#""Order A-1: big!""#
        );
        // One alone gives its value as it is: a list, a number, a record - not their text.
        assert_eq!(value("{{ lines }}"), "[1,2]");
        assert_eq!(value("{{ Sum(lines) + total }}"), "27.5");
        assert_eq!(
            value("{{ { id: id, in: { big: total > 20 }} }}"),
            r#"{"id":"A-1","in":{"big":true}}"#
        );
        // Braces in a formula's own text are that text.
        assert_eq!(value(r#"{{ "}}" & id }} {{ "{{" }}"#), r#""}}A-1 {{""#);
        // = is a letter like any other, wherever it is.
        for text in ["=id", "= id", "'=id", "=If(total > 20, 1, 2)", "a = b"] {
            assert_eq!(value(text), format!("{text:?}"));
        }
        let wrong = formulas("a {{ Trim(NoSuch(id)) }}").unwrap_err();
        assert!(wrong.starts_with("in {{ Trim(NoSuch(id)) }}:"), "{wrong}");
        assert!(wrong.contains("OpenDuct does not have NoSuch yet"), "{wrong}");
        assert!(formulas(r#"a {{ "id }}"#).unwrap_err().contains("not closed"));
        assert!(formulas("a {{ }}").unwrap_err().contains("nothing in it"));
    }

    #[test]
    fn text_with_a_formula_in_it_is_the_text_that_joining_makes() {
        for json in [
            "null",
            "true",
            "false",
            "0",
            "-3",
            "24.50",
            "1e21",
            "12345678901234567890123",
            r#""a \"b\"""#,
            r#""""#,
            "[1, 2.50]",
            r#"{"b": 1, "a": null}"#,
        ] {
            let record = Value::parse_json(&format!(r#"{{"x": {json}}}"#)).unwrap();
            let env = Env::of(&record);
            let written = formulas("<{{ x }}>").unwrap().value(&env).unwrap().to_json();
            let joined = openduct_expr::compile_formula(r#""<" & x & ">""#)
                .unwrap()
                .evaluate(&env)
                .unwrap();
            assert_eq!(written, joined.to_json(), "{json}");
        }
    }

    #[test]
    fn a_file_that_says_no_format_is_read_as_it_always_was() {
        // The same field, where they differ.
        let value = |t: Template, json: &str| {
            let record = Value::parse_json(json).unwrap();
            t.value(&Env::of(&record)).map(|v| v.to_json())
        };
        for (field, json, before, now) in [
            ("{{ a + b }}", r#"{"a": "1", "b": "2"}"#, r#""12""#, "3"),
            ("{{ total > 5 }}", "{}", "null", "false"),
        ] {
            let old = value(Template::compile(field, "cel").unwrap(), json);
            let new = value(formulas(field).unwrap(), json);
            assert_eq!(
                (old.as_deref(), new.as_deref()),
                (Ok(before), Ok(now)),
                "{field} on {json}"
            );
        }
        assert!(value(formulas("{{ a + b }}").unwrap(), r#"{"a": "Ada", "b": "L"}"#).is_err());
        // CEL is CEL, and a formula's own functions are not there.
        let people = Value::parse_json(r#"{"first": "Ada", "last": "L"}"#).unwrap();
        let joined = Template::compile("{{ first + ' ' + last }}", "cel").unwrap();
        assert_eq!(joined.value(&Env::of(&people)).unwrap().to_json(), r#""Ada L""#);
        // Written there, a formula is refused, and what to do is said; what is neither is only refused.
        let forgot = Template::compile("{{ If(a, b, c) }}", "cel").unwrap_err();
        assert!(forgot.ends_with("add format: 2 at the top"), "{forgot}");
        assert!(
            !Template::compile("{{ a ( }}", "cel")
                .unwrap_err()
                .contains("format: 2")
        );
        assert!(!formulas("{{ NoSuch(a) }}").unwrap_err().contains("format: 2"));
        assert_eq!(
            value(Template::compile("=first", "cel").unwrap(), "{}").as_deref(),
            Ok(r#""=first""#)
        );
    }

    #[test]
    fn a_file_says_its_format_or_nothing() {
        use serde_json::json;
        assert_eq!(Format::read(None), Ok(Format::Expressions));
        assert_eq!(Format::read(Some(&json!(null))), Ok(Format::Expressions));
        assert_eq!(Format::read(Some(&json!(2))), Ok(Format::Formulas));
        for wrong in [json!(1), json!(3), json!("2"), json!(2.5), json!(true)] {
            assert!(
                Format::read(Some(&wrong)).unwrap_err().starts_with("format: 2"),
                "{wrong}"
            );
        }
    }

    #[test]
    fn a_mistake_says_which_expression() {
        assert!(Template::compile("a {{ id", "cel").unwrap_err().contains("no }}"));
        assert!(
            Template::compile("a {{ }}", "cel")
                .unwrap_err()
                .contains("nothing in it")
        );
        assert!(
            Template::compile("{{ nosuch(1) }}", "cel")
                .unwrap_err()
                .starts_with("in {{ nosuch(1) }}:")
        );
    }
}
