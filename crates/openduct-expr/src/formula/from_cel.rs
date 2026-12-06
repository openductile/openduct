// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An expression written the older way, as a formula: what turns a file whose `{{ }}` hold CEL into the same file
//! whose `{{ }}` hold formulas (`format: 2`). The text around them stays as it was.
//!
//! It converts only what it is sure of. Anything else - a function it has no formula for, a loop it does not
//! know the shape of - is refused with the reason, and is left as it was for a person to look at: a workflow is
//! never rewritten into something that might answer differently without saying so.
//!
//! Two things are judged, not known, and said in [`Converted::notes`] when they were: whether a `+` joins text or
//! adds numbers (CEL has one sign for both; a formula has `&` and `+`), and `startsWith`/`endsWith`, which in a
//! formula do not mind the letters' case.

use cel::common::ast::{ComprehensionExpr, EntryExpr, Expr, IdedExpr, LiteralValue};

/// A conversion: what to write, and what a person should look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converted {
    /// The field: its text as it was, and each formula in its `{{ }}`.
    pub field: String,
    /// What was judged rather than known.
    pub notes: Vec<String>,
}

struct Writer {
    notes: Vec<String>,
    /// Whether a formula must be blank exactly when the older expression was ([`needed`]).
    exact: bool,
}

fn parse(cel: &str) -> Result<IdedExpr, String> {
    if cel.trim().is_empty() {
        return Err("{{ }} with nothing in it".to_owned());
    }
    // Said short: where it stops reading, not the reader's own account of itself.
    cel::Env::stdlib().parser().parse(cel).map_err(|e| {
        let at = e.errors.first().map(|e| e.pos.1).unwrap_or_default();
        format!("{cel} cannot be read as an expression (at character {at})")
    })
}

/// One CEL expression as a formula.
pub fn expression(cel: &str) -> Result<Converted, String> {
    expression_as(cel, false)
}

/// As [`expression`]; with `exact`, the formula is blank exactly when the older expression was - when a value it
/// needs is not there - which costs a guard around it (`If(IsBlank(x), Blank(), ...)`). An app's definition is
/// converted so, since what it sends must not change; a workflow's fields read better without.
pub fn expression_as(cel: &str, exact: bool) -> Result<Converted, String> {
    let tree = parse(cel)?;
    let mut writer = Writer {
        notes: Vec::new(),
        exact,
    };
    let formula = writer.rooted(&tree)?;
    Ok(Converted {
        field: format!("{{{{ {} }}}}", unwrapped(&formula)),
        notes: writer.notes,
    })
}

/// A field whose `{{ }}` hold CEL, with formulas in them: `None` when it has no `{{` (it is text, and stays so).
pub fn field(text: &str) -> Result<Option<Converted>, String> {
    field_as(text, false)
}

/// As [`field`]; with `exact`, see [`expression_as`].
pub fn field_as(text: &str, exact: bool) -> Result<Option<Converted>, String> {
    if !text.contains("{{") {
        return Ok(None);
    }
    let mut writer = Writer {
        notes: Vec::new(),
        exact,
    };
    let mut field = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        field.push_str(rest.get(..open).unwrap_or_default());
        let after = rest.get(open + 2..).unwrap_or_default();
        let close = after.find("}}").ok_or("a {{ with no }} after it")?;
        // An expression written over several lines of a text is one line by the time it is read.
        let inner = after
            .get(..close)
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let formula = writer.rooted(&parse(&inner)?)?;
        field.push_str(&format!("{{{{ {} }}}}", unwrapped(&formula)));
        rest = after.get(close + 2..).unwrap_or_default();
    }
    field.push_str(rest);
    Ok(Some(Converted {
        field,
        notes: writer.notes,
    }))
}

/// Without the brackets a whole expression does not need.
fn unwrapped(formula: &str) -> &str {
    let inner = formula.strip_prefix('(').and_then(|f| f.strip_suffix(')'));
    match inner {
        // Only when they are one pair: `(a) & (b)` keeps both.
        Some(inner) if balanced(inner) => inner,
        _ => formula,
    }
}

fn balanced(text: &str) -> bool {
    let (mut depth, mut in_text) = (0i32, false);
    for c in text.chars() {
        match c {
            '"' => in_text = !in_text,
            '(' if !in_text => depth += 1,
            ')' if !in_text => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

/// Text as a formula writes it: `""` for a quote; a line break, a tab or another control character as `Char(n)`,
/// since a formula's text holds no escapes.
fn quoted(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut run = String::new();
    for c in text.chars() {
        if c.is_control() {
            if !run.is_empty() {
                parts.push(format!("\"{run}\""));
                run.clear();
            }
            parts.push(format!("Char({})", c as u32));
        } else if c == '"' {
            run.push_str("\"\"");
        } else {
            run.push(c);
        }
    }
    if !run.is_empty() || parts.is_empty() {
        parts.push(format!("\"{run}\""));
    }
    parts.join(" & ")
}

fn is_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
}

/// Whether an expression is surely text: what decides `&` or `+`.
fn is_text(node: &IdedExpr) -> bool {
    match &node.expr {
        Expr::Literal(LiteralValue::String(_)) => true,
        Expr::Call(call) => match call.func_name.as_str() {
            "string" | "trim" | "lowerAscii" | "upperAscii" | "substring" | "replace" | "join" | "format"
            | "charAt" => true,
            "_+_" => call.args.iter().any(is_text),
            "_?_:_" => call.args.iter().skip(1).any(is_text),
            _ => false,
        },
        _ => false,
    }
}

/// Whether a pattern written out has a group that catches (`(...)`, not `(?:...)`).
fn has_group(pattern: Option<&IdedExpr>) -> bool {
    let Some(Expr::Literal(LiteralValue::String(pattern))) = pattern.map(|p| &p.expr) else {
        return false;
    };
    let pattern: &str = pattern;
    let bytes = pattern.as_bytes();
    bytes.iter().enumerate().any(|(i, b)| {
        *b == b'(' && (i == 0 || bytes.get(i - 1) != Some(&b'\\')) && bytes.get(i + 1) != Some(&b'?')
    })
}

/// Whether a node only reads: a name, or fields of one (`input.customer.id`).
fn is_path(node: &IdedExpr) -> bool {
    match &node.expr {
        Expr::Ident(_) => true,
        Expr::Select(select) => !select.test && is_path(&select.operand),
        _ => false,
    }
}

/// The values an expression needs to have at all: the older expressions were blank, whole, when one of them was
/// not there. With each, whether it need only be there (`true`: a value compared with another, which may be
/// empty) or must hold something. Left out are those only asked about (`has(x)`, `x == null`), those behind `&&`
/// and `||` (a test before them may be what lets them be read), each branch of `a ? b : c` (worked out on its
/// own), and a loop's rule (it names the loop's own item).
fn needed<'n>(node: &'n IdedExpr, there: bool, out: &mut Vec<(&'n IdedExpr, bool)>) {
    if is_path(node) {
        // A name alone is always there; only a field of something may be missing.
        if !(there && matches!(node.expr, Expr::Ident(_))) {
            out.push((node, there));
        }
        return;
    }
    match &node.expr {
        Expr::Select(select) if !select.test => needed(&select.operand, false, out),
        Expr::List(list) => list.elements.iter().for_each(|e| needed(e, false, out)),
        Expr::Map(map) => {
            for entry in &map.entries {
                if let EntryExpr::MapEntry(pair) = &entry.expr {
                    needed(&pair.value, false, out);
                }
            }
        }
        Expr::Comprehension(loop_) => needed(&loop_.iter_range, false, out),
        Expr::Call(call) => match call.func_name.as_str() {
            "_&&_" | "_||_" => {}
            "_?_:_" => {
                if let Some(when) = call.args.first() {
                    needed(when, false, out);
                }
            }
            "_==_" | "_!=_"
                if call
                    .args
                    .iter()
                    .any(|a| matches!(a.expr, Expr::Literal(LiteralValue::Null))) => {}
            // type(x) == list asks what kind x is.
            "_==_" if kind_test(&call.args).is_some() => {}
            // Two values compared need only be there: one that is empty is simply not the same.
            "_==_" | "_!=_" => call.args.iter().for_each(|a| needed(a, true, out)),
            _ => {
                // `math.least`, `regex.replace`: the name's space is not a value.
                match call.target.as_deref() {
                    Some(target) if matches!(&target.expr, Expr::Ident(space) if matches!(space.as_str(), "math" | "regex" | "base64")) =>
                        {}
                    Some(target) => needed(target, false, out),
                    None => {}
                }
                call.args.iter().for_each(|a| needed(a, false, out));
            }
        },
        _ => {}
    }
}

impl Writer {
    /// An expression that stands on its own - a whole field, a part of a text, a branch - as a formula that is
    /// blank whenever the older expression was: when a value it needs is not there.
    fn rooted(&mut self, node: &IdedExpr) -> Result<String, String> {
        let written = self.expr(node)?;
        if !self.exact || is_path(node) || matches!(node.expr, Expr::Literal(_)) {
            return Ok(written);
        }
        let mut reads = Vec::new();
        needed(node, false, &mut reads);
        // A value that must hold something need not also be asked whether it is there.
        let mut tests: Vec<String> = Vec::new();
        let mut blank: Vec<String> = Vec::new();
        for (read, _) in reads.iter().filter(|(_, there)| !there) {
            let path = self.expr(read)?;
            if !blank.contains(&path) {
                tests.push(format!("IsBlank({path})"));
                blank.push(path);
            }
        }
        for (read, _) in reads.iter().filter(|(_, there)| *there) {
            let path = self.expr(read)?;
            let test = format!("IsMissing({path})");
            if !blank.contains(&path) && !tests.contains(&test) {
                tests.push(test);
            }
        }
        Ok(match tests.as_slice() {
            [] => written,
            [one] => format!("If({one}, Blank(), {})", unwrapped(&written)),
            many => format!("If(Or({}), Blank(), {})", many.join(", "), unwrapped(&written)),
        })
    }

    fn all(&mut self, nodes: &[IdedExpr]) -> Result<Vec<String>, String> {
        nodes.iter().map(|n| self.expr(n)).collect()
    }

    fn expr(&mut self, node: &IdedExpr) -> Result<String, String> {
        match &node.expr {
            Expr::Ident(name) => Ok(name.clone()),
            Expr::Literal(value) => Ok(match value {
                LiteralValue::String(s) => quoted(s),
                LiteralValue::Int(n) => n.inner().to_string(),
                LiteralValue::UInt(n) => n.inner().to_string(),
                LiteralValue::Double(n) => n.inner().to_string(),
                LiteralValue::Boolean(b) => b.inner().to_string(),
                LiteralValue::Null => "Blank()".to_owned(),
                LiteralValue::Bytes(_) => return Err("bytes have no formula".to_owned()),
            }),
            Expr::Select(select) => {
                let of = self.expr(&select.operand)?;
                let read = if is_name(&select.field) {
                    format!("{of}.{}", select.field)
                } else {
                    format!("{of}.'{}'", select.field)
                };
                // has(a.b): the field is there.
                Ok(if select.test {
                    format!("Not(IsMissing({read}))")
                } else {
                    read
                })
            }
            Expr::List(list) => Ok(format!("[{}]", self.all(&list.elements)?.join(", "))),
            Expr::Map(map) => {
                let mut fields = Vec::with_capacity(map.entries.len());
                for entry in &map.entries {
                    let EntryExpr::MapEntry(pair) = &entry.expr else {
                        return Err("this record has no formula".to_owned());
                    };
                    let Expr::Literal(LiteralValue::String(key)) = &pair.key.expr else {
                        return Err("a record's field names are text in a formula".to_owned());
                    };
                    let key = key.to_string();
                    let name = if is_name(&key) { key } else { format!("'{key}'") };
                    fields.push(format!("{name}: {}", self.expr(&pair.value)?));
                }
                Ok(format!("{{ {} }}", fields.join(", ")))
            }
            Expr::Comprehension(loop_) => self.comprehension(loop_),
            Expr::Call(call) => {
                let args = &call.args;
                let binary = |writer: &mut Self, sign: &str| -> Result<String, String> {
                    match args.as_slice() {
                        [a, b] => Ok(format!("({} {sign} {})", writer.expr(a)?, writer.expr(b)?)),
                        _ => Err(format!("{sign} takes two values")),
                    }
                };
                match (call.func_name.as_str(), &call.target) {
                    // Each branch is worked out on its own, and is blank on its own account.
                    ("_?_:_", None) => match args.as_slice() {
                        [when, then, otherwise] => Ok(format!(
                            "If({}, {}, {})",
                            self.expr(when)?,
                            self.rooted(then)?,
                            self.rooted(otherwise)?
                        )),
                        _ => Err("a ? b : c takes three values".to_owned()),
                    },
                    ("_&&_", None) => Ok(format!("And({})", self.all(args)?.join(", "))),
                    ("_||_", None) => Ok(format!("Or({})", self.all(args)?.join(", "))),
                    ("!_", None) => Ok(format!("Not({})", self.all(args)?.join(", "))),
                    ("-_", None) => Ok(format!("(-{})", self.all(args)?.join(", "))),
                    // type(x) == list: what kind of value it is.
                    ("_==_", None) if kind_test(args).is_some() => {
                        let (value, test) = kind_test(args).ok_or("this test has no formula")?;
                        Ok(format!("{test}({})", self.expr(value)?))
                    }
                    ("_==_", None) => binary(self, "="),
                    ("_!=_", None) => binary(self, "<>"),
                    ("_<_", None) => binary(self, "<"),
                    ("_<=_", None) => binary(self, "<="),
                    ("_>_", None) => binary(self, ">"),
                    ("_>=_", None) => binary(self, ">="),
                    // A time less so long: timestamp(x) - duration('24h').
                    ("_-_", None) if args.get(1).is_some_and(|d| duration(d).is_some()) => {
                        self.moved(args, true)
                    }
                    ("_-_", None) => binary(self, "-"),
                    ("_*_", None) => binary(self, "*"),
                    ("_/_", None) => binary(self, "/"),
                    ("_%_", None) => binary(self, "%"),
                    // CEL's `in` minds the letters' case; a formula's `exactin` is the one that does.
                    ("@in", None) => binary(self, "exactin"),
                    ("_+_", None) if args.get(1).is_some_and(|d| duration(d).is_some()) => {
                        self.moved(args, false)
                    }
                    ("_+_", None) => {
                        if args.iter().any(is_text) {
                            binary(self, "&")
                        } else {
                            let written = binary(self, "+")?;
                            if !args.iter().all(|a| matches!(a.expr, Expr::Literal(_))) {
                                self.notes.push(format!(
                                    "{written}: taken to add numbers; if it joins text, write & for +"
                                ));
                            }
                            Ok(written)
                        }
                    }
                    ("_[_]", None) => match self.all(args)?.as_slice() {
                        [of, at] => Ok(format!("{of}[{at}]")),
                        _ => Err("a[b] takes two values".to_owned()),
                    },
                    (name, target) => self.function(name, target.as_deref(), args),
                }
            }
            Expr::Struct(_) | Expr::Unspecified => Err("this has no formula".to_owned()),
        }
    }

    /// A function by its name: called on a value (`text.trim()`) or with its values (`size(list)`).
    fn function(
        &mut self,
        name: &str,
        target: Option<&IdedExpr>,
        args: &[IdedExpr],
    ) -> Result<String, String> {
        // `math.least(a, b)`: the function of a name's space.
        if let Some(Expr::Ident(space)) = target.map(|t| &t.expr)
            && space == "math"
        {
            let values = self.all(args)?.join(", ");
            return match name {
                "least" => Ok(format!("Min({values})")),
                "greatest" => Ok(format!("Max({values})")),
                "abs" => Ok(format!("Abs({values})")),
                "ceil" => Ok(format!("RoundUp({values}, 0)")),
                "floor" => Ok(format!("Int({values})")),
                "round" => Ok(format!("Round({values}, 0)")),
                other => Err(format!("math.{other} has no formula yet")),
            };
        }
        // `base64.encode(bytes(text))`: text as Base64. `size(bytes(text))`: how many bytes it is.
        let bytes_of = |node: &IdedExpr| -> Option<IdedExpr> {
            match &node.expr {
                Expr::Call(call) if call.func_name == "bytes" && call.target.is_none() => {
                    call.args.first().cloned()
                }
                _ => None,
            }
        };
        if let (Some(Expr::Ident(space)), "encode", [only]) = (target.map(|t| &t.expr), name, args)
            && space == "base64"
            && let Some(text) = bytes_of(only)
        {
            return Ok(format!("Base64Encode({})", self.expr(&text)?));
        }
        if let (None, "size", [only]) = (target, name, args)
            && let Some(text) = bytes_of(only)
        {
            return Ok(format!("LenB({})", self.expr(&text)?));
        }
        // `regex.replace(text, pattern, with)`, `regex.extract(text, pattern)`.
        if let Some(Expr::Ident(space)) = target.map(|t| &t.expr)
            && space == "regex"
        {
            let values = self.all(args)?;
            return match (name, values.as_slice()) {
                ("replace", [text, pattern, with]) => Ok(format!("RegexReplace({text}, {pattern}, {with})")),
                // With a group in the pattern, what the group caught; else the whole of what fitted.
                ("extract", [text, pattern]) => Ok(if has_group(args.get(1)) {
                    format!("Index(Match({text}, {pattern}).SubMatches, 1)")
                } else {
                    format!("Match({text}, {pattern}).FullMatch")
                }),
                (other, _) => Err(format!("regex.{other} has no formula yet")),
            };
        }
        // '%.2f'.format([amount]): a number with so many decimal places.
        if name == "format"
            && let (Some(Expr::Literal(LiteralValue::String(layout))), [list]) =
                (target.map(|t| &t.expr), args)
            && let Expr::List(values) = &list.expr
            && let [value] = values.elements.as_slice()
        {
            let layout: &str = layout;
            let places = layout
                .strip_prefix("%.")
                .and_then(|l| l.strip_suffix('f'))
                .and_then(|n| n.parse::<usize>().ok())
                .filter(|n| *n <= 12)
                .ok_or_else(|| format!("format('{layout}') has no formula yet"))?;
            let written = if places == 0 {
                "0".to_owned()
            } else {
                format!("0.{}", "0".repeat(places))
            };
            return Ok(format!("Text({}, \"{written}\")", self.expr(value)?));
        }
        let on = match target {
            Some(t) => Some(self.expr(t)?),
            None => None,
        };
        let given = self.all(args)?;
        // The value a function works on: what it is called on, else its first value.
        let (subject, rest): (String, &[String]) = match (&on, given.split_first()) {
            (Some(on), _) => (on.clone(), given.as_slice()),
            (None, Some((first, rest))) => (first.clone(), rest),
            (None, None) => (String::new(), &[]),
        };
        let one = |function: &str| -> Result<String, String> {
            if rest.is_empty() && !subject.is_empty() {
                Ok(format!("{function}({subject})"))
            } else {
                Err(format!("{name} takes one value"))
            }
        };
        match (name, rest) {
            ("size", _) => one("Len"),
            ("string", _) => one("Text"),
            ("int" | "double" | "uint", _) => one("Value"),
            ("timestamp", _) => one("DateTimeValue"),
            ("trim", _) => one("TrimEnds"),
            ("lowerAscii", _) => one("Lower"),
            ("upperAscii", _) => one("Upper"),
            ("sum", _) => one("Sum"),
            ("sha256", []) => Ok(format!("Hash({subject}, \"sha256\")")),
            // CEL's matches finds the pattern anywhere in the text.
            ("matches", [pattern]) => Ok(format!("IsMatch({subject}, {pattern}, \"Contains\")")),
            ("has", _) => one("Not(IsBlank").map(|f| format!("{f})")),
            ("round", [places]) => Ok(format!("Round({subject}, {places})")),
            ("round", []) => Ok(format!("Round({subject}, 0)")),
            ("replace", [old, new]) => Ok(format!("Substitute({subject}, {old}, {new})")),
            ("split", [by]) => Ok(format!("Split({subject}, {by})")),
            ("join", []) => Ok(format!("Concat({subject}, Value, \"\")")),
            ("join", [between]) => Ok(format!("Concat({subject}, Value, {between})")),
            ("contains", [part]) => Ok(format!("({part} exactin {subject})")),
            ("startsWith", [part]) => {
                self.notes.push(format!(
                    "StartsWith({subject}, {part}) does not mind the letters' case, as startsWith did"
                ));
                Ok(format!("StartsWith({subject}, {part})"))
            }
            ("endsWith", [part]) => {
                self.notes.push(format!(
                    "EndsWith({subject}, {part}) does not mind the letters' case, as endsWith did"
                ));
                Ok(format!("EndsWith({subject}, {part})"))
            }
            // Characters counted from 0 and an end not included, to characters counted from 1 and how many.
            ("substring", [from]) => Ok(format!("Mid({subject}, {})", plus_one(from))),
            ("substring", [from, to]) => {
                Ok(format!("Mid({subject}, {}, {})", plus_one(from), minus(to, from)))
            }
            ("charAt", [at]) => Ok(format!("Mid({subject}, {}, 1)", plus_one(at))),
            ("indexOf", [part]) => Ok(format!("(Find({part}, {subject}) - 1)")),
            (other, _) => Err(format!("{other} has no formula yet")),
        }
    }

    /// A time moved by a duration: DateAdd.
    fn moved(&mut self, args: &[IdedExpr], back: bool) -> Result<String, String> {
        let [time, by] = args else {
            return Err("a time and a duration".to_owned());
        };
        let (count, n, unit) = duration(by).ok_or("this duration has no formula")?;
        let when = self.expr(time)?;
        let many = match (count, back) {
            (Some(count), true) => format!("-({})", self.expr(count)?),
            (Some(count), false) => self.expr(count)?,
            (None, true) => (-n).to_string(),
            (None, false) => n.to_string(),
        };
        Ok(format!("DateAdd({when}, {many}, \"{unit}\")"))
    }

    /// A loop the older way (`list.map(x, ...)`, `filter`, `exists`, `all`), told by its shape.
    fn comprehension(&mut self, loop_: &ComprehensionExpr) -> Result<String, String> {
        let list = self.expr(&loop_.iter_range)?;
        let var = &loop_.iter_var;
        let is_accu = |node: &IdedExpr| matches!(&node.expr, Expr::Ident(name) if *name == loop_.accu_var);
        let Expr::Call(step) = &loop_.loop_step.expr else {
            return Err("this loop has no formula".to_owned());
        };
        // accu + [value]: one more item.
        let added = |node: &IdedExpr| -> Option<IdedExpr> {
            let Expr::Call(add) = &node.expr else { return None };
            match (add.func_name.as_str(), add.args.as_slice()) {
                ("_+_", [accu, more]) if is_accu(accu) => match &more.expr {
                    Expr::List(list) => match list.elements.as_slice() {
                        [only] => Some(only.clone()),
                        _ => None,
                    },
                    _ => None,
                },
                _ => None,
            }
        };
        match (step.func_name.as_str(), step.args.as_slice()) {
            // all: accu && rule
            ("_&&_", [accu, rule]) if is_accu(accu) => Ok(format!(
                "(CountIf({list} As {var}, Not({})) = 0)",
                self.expr(rule)?
            )),
            // exists: accu || rule
            ("_||_", [accu, rule]) if is_accu(accu) => {
                Ok(format!("(CountIf({list} As {var}, {}) > 0)", self.expr(rule)?))
            }
            // filter, or map with a condition: rule ? accu + [value] : accu
            ("_?_:_", [rule, then, otherwise]) if is_accu(otherwise) => {
                let value = added(then).ok_or("this loop has no formula")?;
                let kept = format!("Filter({list} As {var}, {})", self.expr(rule)?);
                Ok(match &value.expr {
                    Expr::Ident(name) if name == var => kept,
                    _ => format!("ForAll({kept} As {var}, {})", self.expr(&value)?),
                })
            }
            // map: accu + [value]
            ("_+_", _) => {
                let value = added(&loop_.loop_step).ok_or("this loop has no formula")?;
                Ok(format!("ForAll({list} As {var}, {})", self.expr(&value)?))
            }
            _ => Err("this loop has no formula".to_owned()),
        }
    }
}

/// `duration('24h')`, `duration(string(n) + 'h')`: how many, and of what unit.
fn duration(node: &IdedExpr) -> Option<(Option<&IdedExpr>, i64, &'static str)> {
    let Expr::Call(call) = &node.expr else { return None };
    if call.func_name != "duration" || call.target.is_some() {
        return None;
    }
    let unit_of = |text: &str| match text {
        "h" => Some("hours"),
        "m" => Some("minutes"),
        "s" => Some("seconds"),
        _ => None,
    };
    match call.args.first().map(|a| &a.expr)? {
        Expr::Literal(LiteralValue::String(text)) => {
            let text: &str = text;
            let split = text.find(|c: char| !c.is_ascii_digit())?;
            let (n, unit) = text.split_at(split);
            Some((None, n.parse().ok()?, unit_of(unit)?))
        }
        // string(count) + 'h'
        Expr::Call(add) if add.func_name == "_+_" => match add.args.as_slice() {
            [count, unit] => {
                let Expr::Literal(LiteralValue::String(unit)) = &unit.expr else {
                    return None;
                };
                let Expr::Call(text) = &count.expr else {
                    return None;
                };
                let unit: &str = unit;
                (text.func_name == "string").then_some(())?;
                Some((text.args.first(), 1, unit_of(unit)?))
            }
            _ => None,
        },
        _ => None,
    }
}

/// `type(x) == list`: the value, and the formula's test of its kind.
fn kind_test(args: &[IdedExpr]) -> Option<(&IdedExpr, &'static str)> {
    let [a, b] = args else { return None };
    let (Expr::Call(call), Expr::Ident(kind)) = (&a.expr, &b.expr) else {
        return None;
    };
    if call.func_name != "type" {
        return None;
    }
    let test = match kind.as_str() {
        "list" => "IsTable",
        "map" => "IsRecord",
        "string" => "IsText",
        "double" | "int" => "IsNumeric",
        _ => return None,
    };
    Some((call.args.first()?, test))
}

fn plus_one(written: &str) -> String {
    written
        .parse::<i64>()
        .map_or_else(|_| format!("{written} + 1"), |n| (n + 1).to_string())
}

fn minus(to: &str, from: &str) -> String {
    match (to.parse::<i64>(), from.parse::<i64>()) {
        (Ok(to), Ok(from)) => (to - from).to_string(),
        _ => format!("{to} - {from}"),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::{Env, Value};

    /// The formula an expression becomes, without its `{{ }}`.
    fn formula(cel: &str) -> String {
        inside(&expression(cel).unwrap().field)
    }

    fn inside(field: &str) -> String {
        super::super::braces::whole(field).unwrap().to_owned()
    }

    #[test]
    fn an_expression_is_written_as_a_formula() {
        assert_eq!(formula("value.customer.email"), "value.customer.email");
        assert_eq!(
            formula("steps.order.total > 500 ? 'big' : 'small'"),
            r#"If((steps.order.total > 500), "big", "small")"#
        );
        assert_eq!(
            formula("has(item.due) && item.due != null ? item.due : ''"),
            r#"If(And(Not(IsMissing(item.due)), (item.due <> Blank())), item.due, "")"#
        );
        assert_eq!(
            formula("value.email.trim().lowerAscii()"),
            "Lower(TrimEnds(value.email))"
        );
        assert_eq!(formula("value.at.substring(0, 10)"), "Mid(value.at, 1, 10)");
        assert_eq!(
            formula("value.countries.join(', ')"),
            r#"Concat(value.countries, Value, ", ")"#
        );
        assert_eq!(
            formula("value.lines.map(l, l.qty * l.price).sum()"),
            "Sum(ForAll(value.lines As l, (l.qty * l.price)))"
        );
        assert_eq!(
            formula("value.lines.filter(l, l.qty > 1)"),
            "Filter(value.lines As l, (l.qty > 1))"
        );
        assert_eq!(
            formula("value.lines.exists(l, l.qty > 9)"),
            "CountIf(value.lines As l, (l.qty > 9)) > 0"
        );
        assert_eq!(formula("size(steps.reviews) - 1"), "Len(steps.reviews) - 1");
        assert_eq!(formula("'a\\nb'"), r#""a" & Char(10) & "b""#);
    }

    #[test]
    fn a_field_keeps_its_text_and_has_formulas_in_its_braces() {
        let written = |text: &str| field(text).unwrap().map(|c| c.field);
        assert_eq!(written("plain text"), None);
        assert_eq!(written("= plain text too"), None);
        assert_eq!(written("{{value.lines}}").unwrap(), "{{ value.lines }}");
        assert_eq!(
            written("Order {{ value.id }}\nsaid \"{{ size(value.lines) > 1 ? 'many' : 'one' }}\"!").unwrap(),
            "Order {{ value.id }}\nsaid \"{{ If((Len(value.lines) > 1), \"many\", \"one\") }}\"!"
        );
        // Written over several lines, it is one line.
        assert_eq!(
            written("a {{ value.x\n   * 2 }} b").unwrap(),
            "a {{ value.x * 2 }} b"
        );
    }

    #[test]
    fn what_is_judged_is_said_and_what_is_not_known_is_refused() {
        let judged = expression("value.first + value.last").unwrap();
        assert_eq!(judged.field, "{{ value.first + value.last }}");
        assert!(
            judged.notes.iter().any(|n| n.contains("taken to add numbers")),
            "{judged:?}"
        );
        assert!(expression("'x' + value.last").unwrap().notes.is_empty());
        assert!(
            expression("value.name.startsWith('A')")
                .unwrap()
                .notes
                .iter()
                .any(|n| n.contains("case"))
        );
        assert_eq!(
            expression("value.name.lastIndexOf('a')").unwrap_err(),
            "lastIndexOf has no formula yet"
        );
        // A time moved by so long is DateAdd.
        assert_eq!(
            formula("string(timestamp(value.at) - duration('24h'))"),
            r#"Text(DateAdd(DateTimeValue(value.at), -24, "hours"))"#
        );
        assert_eq!(
            formula("'%.2f'.format([value.total])"),
            r#"Text(value.total, "0.00")"#
        );
        assert_eq!(formula("sha256(value.email)"), r#"Hash(value.email, "sha256")"#);
        assert_eq!(formula("type(value.rows) == list"), "IsTable(value.rows)");
        assert!(field("{{ value.x").is_err());
    }

    #[test]
    fn an_exact_conversion_is_blank_whenever_the_expression_was() {
        let exact = |cel: &str| inside(&expression_as(cel, true).unwrap().field);
        // A value alone needs no guard; anything worked out from one does.
        assert_eq!(exact("input.id"), "input.id");
        assert_eq!(
            exact("input.id.replace('-', '')"),
            r#"If(IsBlank(input.id), Blank(), Substitute(input.id, "-", ""))"#
        );
        // What is only asked about is not needed; each branch stands on its own.
        assert_eq!(
            exact("has(input.zone) && input.zone != null ? input.zone : credential.zone"),
            "If(And(Not(IsMissing(input.zone)), (input.zone <> Blank())), input.zone, credential.zone)"
        );
        assert_eq!(
            exact("regex.extract(input.url, r'/d/([A-Za-z0-9_-]+)')"),
            r#"If(IsBlank(input.url), Blank(), Index(Match(input.url, "/d/([A-Za-z0-9_-]+)").SubMatches, 1))"#
        );
        // The formula and the expression give the same, with the value and without it.
        for (cel, record) in [
            ("input.due + 'T00:00:00Z'", r#"{"input": {"due": "2026-12-01"}}"#),
            ("input.due + 'T00:00:00Z'", r#"{"input": {}}"#),
            ("[input.project]", r#"{"input": {}}"#),
            ("[input.project]", r#"{"input": {"project": "p1"}}"#),
            ("input.tags.split(',').map(t, t.trim())", r#"{"input": {}}"#),
            (
                "input.tags.split(',').map(t, t.trim())",
                r#"{"input": {"tags": "a, b"}}"#,
            ),
            (
                "regex.extract(input.url, r'/d/([A-Za-z0-9_-]+)')",
                r#"{"input": {"url": "https://x/d/abc/edit"}}"#,
            ),
        ] {
            let value = Value::parse_json(record).unwrap();
            let env = Env::of(&value);
            let was = crate::compile("cel", cel)
                .unwrap()
                .evaluate(&env)
                .unwrap()
                .to_json();
            let written = exact(cel);
            let is = crate::compile_formula(&written)
                .unwrap_or_else(|e| panic!("{cel} -> {written}: {e}"))
                .evaluate(&env)
                .unwrap_or_else(|e| panic!("{cel} -> {written}: {e}"))
                .to_json();
            assert_eq!(was, is, "{cel} on {record} -> {written}");
        }
    }

    #[test]
    fn the_formula_answers_as_the_expression_did() {
        let order = Value::parse_json(
            r#"{"id": "A-7", "email": "  Ada@Example.com ", "at": "2026-09-14T15:42:10Z",
                "lines": [{"sku": "TOTE", "qty": 3, "price": 70}, {"sku": "MUG", "qty": 1, "price": 9.5}],
                "tags": ["a", "b"], "note": null}"#,
        )
        .unwrap();
        let env = Env::of(&order);
        for cel in [
            "value.id",
            "value.lines.map(l, l.qty * l.price).sum()",
            "value.lines.filter(l, l.qty > 1).map(l, l.sku)",
            "value.lines.exists(l, l.qty > 2)",
            "value.lines.all(l, l.qty > 2)",
            "value.email.trim().lowerAscii()",
            "value.at.substring(0, 10)",
            "value.tags.join(', ')",
            "size(value.lines) > 1 ? 'many' : 'one'",
            "has(value.note) && value.note != null ? value.note : 'none'",
            "value.id.replace('-', '/')",
            "'Order ' + value.id",
            "size(value.tags) - 1",
            "value.email.contains('@')",
            "value.lines[0].sku",
        ] {
            let was = crate::compile("cel", cel)
                .unwrap()
                .evaluate(&env)
                .unwrap()
                .to_json();
            let written = formula(cel);
            let is = crate::compile_formula(&written)
                .unwrap_or_else(|e| panic!("{cel} -> {written}: {e}"))
                .evaluate(&env)
                .unwrap_or_else(|e| panic!("{cel} -> {written}: {e}"))
                .to_json();
            assert_eq!(was, is, "{cel} -> {written}");
        }
    }
}
