// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A formula made into CEL: the tree the reader gives, written out as a CEL expression that answers the same.
//!
//! Three kinds of function: those CEL has (`If` is `? :`, `ForAll` is `map`, `Filter` is `filter`); those OpenDuct
//! adds to its CEL as helpers (`Mid`, `Proper`, `Coalesce`: [`super::helpers`]); and those not there yet, which are
//! refused by name when the formula is read - never when a message is being worked on.
//!
//! A row's fields named directly inside a list function (`Sum(lines, qty * price)`) are read from the row first,
//! and from outside it when the row has no such field: what the reader marks, and [`super::helpers`]' `fx_field`
//! does.
//!
//! A record is written as a call (`fx_record("sku", ..., "qty", ...)`), not as a CEL map, which keeps no order: its
//! fields stay in the order written. A name CEL cannot read as one (`'cost-center'`) is read as a field of the
//! message.

use super::CompileError;
use super::helpers;
use super::read::{Arg, BinaryOp, Expr, Node, ROW};
use openduct_value::Value;

/// Other names a function goes by.
const ALIASES: &[(&str, &str)] = &[
    ("forall", "map"),
    ("countrows", "count_rows"),
    ("countif", "count_rows"),
    ("average", "avg"),
    ("len", "length"),
    ("concatenate", "concat"),
    ("isempty", "is_empty"),
    // The shared formula language's names for what the spreadsheet names already do.
    ("case", "ifs"),
    ("title", "proper"),
    ("to_number", "value"),
    ("to_text", "text"),
    ("to_json", "json"),
    ("parse_json", "parsejson"),
    ("sha256", "hash"),
    ("url_encode", "encodeurl"),
    ("spreadsheet_safe", "spreadsheetsafe"),
    ("url_decode", "decodeurl"),
    ("guid", "uuid"),
    ("unique", "distinct"),
    ("canonical_json", "canonicaljson"),
];

/// The list functions that may work their second value out for each item.
const EACH_ITEM: &[&str] = &[
    "map",
    "filter",
    "sum",
    "count_rows",
    "avg",
    "any",
    "all",
    "with",
    "lookup",
    "sort",
    "distinct",
    "concat",
    "stdevp",
    "varp",
    "count",
    "counta",
    "min",
    "max",
];

fn known(name: &str) -> String {
    let lower = name.to_lowercase();
    ALIASES
        .iter()
        .find(|(from, _)| *from == lower)
        .map_or(lower.clone(), |(_, to)| (*to).to_owned())
}

/// Whether `function`, given this many values, works its second one out for each item of a list.
pub fn each_item(function: &str, given: usize) -> bool {
    let name = known(function);
    (given == 2 || (given == 3 && matches!(name.as_str(), "sort" | "concat" | "lookup")))
        && EACH_ITEM.contains(&name.as_str())
}

struct Scope {
    /// The name CEL knows the item by.
    var: String,
    /// The name the formula gave it; with [`ROW`] in front when its fields are also named directly.
    rule: String,
}

struct Writer<'a> {
    source: &'a str,
    scopes: Vec<Scope>,
    made: usize,
}

/// Reads `formula` (without its `{{ }}`) and writes it as CEL.
pub fn translate(formula: &str) -> Result<String, CompileError> {
    let tree = super::read::parse(formula, &each_item)?;
    let mut writer = Writer {
        source: formula,
        scopes: Vec::new(),
        made: 0,
    };
    writer.expr(&tree)
}

/// The operands of a run of one sign, left to right: `(a & b) & c` is a, b, c.
fn run_of<'e>(op: BinaryOp, e: &'e Expr, out: &mut Vec<&'e Expr>) {
    match &e.node {
        Node::Binary(same, a, b) if *same == op => {
            run_of(op, a, out);
            run_of(op, b, out);
        }
        _ => out.push(e),
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Whether CEL reads `name` as a name: letters, digits and `_`, not starting with a digit, and not a word CEL keeps
/// for a value. Any other name (`'cost-center'`, `'@number'`) is read as a field of the message.
fn cel_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !matches!(name, "true" | "false" | "null")
}

impl Writer<'_> {
    fn refuse(&self, at: &Expr, why: impl Into<String>) -> CompileError {
        CompileError::at(self.source, at.span.start, why)
    }

    fn name(&self, name: &str) -> String {
        // The innermost first: an item by the name its rule gave it, or - in a list function written without one -
        // a field of the item, or the item itself.
        let mut read = if cel_name(name) {
            name.to_owned()
        } else {
            format!("fx_field(value, {}, null)", quoted(name))
        };
        let mut wraps: Vec<&Scope> = Vec::new();
        for scope in self.scopes.iter().rev() {
            match scope.rule.strip_prefix(ROW) {
                None if scope.rule == name => {
                    read.clone_from(&scope.var);
                    break;
                }
                None => {}
                Some(given) if given == name || matches!(name, "Value" | "ThisRecord" | "ThisItem") => {
                    read.clone_from(&scope.var);
                    break;
                }
                Some(_) => wraps.push(scope),
            }
        }
        // Outermost wrap first, so the innermost row is asked first.
        for scope in wraps.iter().rev() {
            read = format!("fx_field({}, {}, {read})", scope.var, quoted(name));
        }
        read
    }

    fn truth(&mut self, e: &Expr) -> Result<String, CompileError> {
        let written = self.expr(e)?;
        // What is already true or false needs nothing more asked of it.
        let certain = match &e.node {
            Node::Not(_) | Node::And(..) | Node::Or(..) | Node::Literal(Value::Bool(_)) => true,
            Node::Binary(op, ..) => !matches!(
                op,
                BinaryOp::Add
                    | BinaryOp::Subtract
                    | BinaryOp::Multiply
                    | BinaryOp::Divide
                    | BinaryOp::Remainder
                    | BinaryOp::Join
            ),
            Node::Call(name, _) => matches!(
                known(name).as_str(),
                "and"
                    | "or"
                    | "not"
                    | "isblank"
                    | "is_empty"
                    | "ismissing"
                    | "istext"
                    | "isnumeric"
                    | "isrecord"
                    | "istable"
                    | "ismatch"
                    | "startswith"
                    | "endswith"
                    | "istoday"
            ),
            _ => false,
        };
        Ok(if certain {
            written
        } else {
            format!("fx_true({written})")
        })
    }

    fn expr(&mut self, e: &Expr) -> Result<String, CompileError> {
        Ok(match &e.node {
            Node::Literal(Value::Null) => "null".to_owned(),
            Node::Literal(Value::Bool(b)) => b.to_string(),
            Node::Literal(Value::Number(n)) => {
                let text = n.to_string();
                if text.contains('.') {
                    text
                } else {
                    format!("{text}.0")
                }
            }
            Node::Literal(other) => quoted(&other.to_text()),
            Node::Name(name) => self.name(name),
            // `steps.order.total` is one read of a path, not reads inside reads: a long path stays a shallow tree.
            Node::Field(..) => {
                let mut names = Vec::new();
                let mut root = e;
                while let Node::Field(of, name) = &root.node {
                    names.push(quoted(name));
                    root = of;
                }
                names.reverse();
                match names.as_slice() {
                    [one] => format!("fx_field({}, {one}, null)", self.expr(root)?),
                    many => format!("fx_path({}, [{}])", self.expr(root)?, many.join(", ")),
                }
            }
            Node::Index(of, at) => format!("fx_index({}, {})", self.expr(of)?, self.expr(at)?),
            Node::Negate(x) => format!("(-({}))", self.expr(x)?),
            Node::Not(x) => format!("(!{})", self.truth(x)?),
            Node::And(a, b) => format!("({} && {})", self.truth(a)?, self.truth(b)?),
            Node::Or(a, b) => format!("({} || {})", self.truth(a)?, self.truth(b)?),
            // A run of the same sign (`a & b & c`, `a + b + c`, `a * b * c`) is one call of many values, not calls
            // inside calls: a long text joined of many parts stays a shallow tree.
            Node::Binary(op @ (BinaryOp::Join | BinaryOp::Add | BinaryOp::Multiply), _, _) => {
                let mut operands = Vec::new();
                run_of(*op, e, &mut operands);
                let written = operands
                    .iter()
                    .map(|o| self.expr(o))
                    .collect::<Result<Vec<_>, _>>()?;
                let function = match op {
                    BinaryOp::Join => "fx_join",
                    BinaryOp::Add => "fx_add",
                    _ => "fx_multiply",
                };
                format!("{function}({})", written.join(", "))
            }
            Node::Binary(op, a, b) => {
                let (a, b) = (self.expr(a)?, self.expr(b)?);
                match op {
                    BinaryOp::Add => format!("fx_add({a}, {b})"),
                    BinaryOp::Subtract => format!("fx_subtract({a}, {b})"),
                    BinaryOp::Multiply => format!("fx_multiply({a}, {b})"),
                    BinaryOp::Divide => format!("fx_divide({a}, {b})"),
                    BinaryOp::Remainder => format!("fx_remainder({a}, {b})"),
                    BinaryOp::Equal => format!("fx_equal({a}, {b})"),
                    BinaryOp::NotEqual => format!("(!fx_equal({a}, {b}))"),
                    BinaryOp::Less => format!("fx_less({a}, {b}, false)"),
                    BinaryOp::LessOrEqual => format!("fx_less({a}, {b}, true)"),
                    BinaryOp::Greater => format!("fx_less({b}, {a}, false)"),
                    BinaryOp::GreaterOrEqual => format!("fx_less({b}, {a}, true)"),
                    BinaryOp::Join => format!("fx_join({a}, {b})"),
                    BinaryOp::In => format!("fx_in({a}, {b}, false)"),
                    BinaryOp::ExactIn => format!("fx_in({a}, {b}, true)"),
                }
            }
            Node::List(items) => {
                let items = items
                    .iter()
                    .map(|i| self.expr(i))
                    .collect::<Result<Vec<_>, _>>()?;
                format!("[{}]", items.join(", "))
            }
            Node::Record(fields) => {
                // A name, then its value: the fields stay in the order they are written (a CEL map has none).
                let mut out = Vec::with_capacity(fields.len());
                for (name, value) in fields {
                    out.push(format!("{}, {}", quoted(name), self.expr(value)?));
                }
                format!("fx_record({})", out.join(", "))
            }
            Node::Call(function, args) => self.call(e, function, args)?,
        })
    }

    /// A value given where a value is wanted.
    fn value(&mut self, at: &Expr, function: &str, arg: &Arg) -> Result<String, CompileError> {
        match arg {
            Arg::Value(v) => self.expr(v),
            Arg::Rule { .. } => {
                Err(self.refuse(at, format!("{function} takes no rule (`item -> ...`) there")))
            }
        }
    }

    /// A list function's rule, written for each item: the name CEL knows the item by, and the rule's body.
    fn rule(&mut self, at: &Expr, function: &str, arg: &Arg) -> Result<(String, String), CompileError> {
        let Arg::Rule { name, body, .. } = arg else {
            return Err(self.refuse(at, format!("{function} needs what to work out for each item")));
        };
        self.made += 1;
        let var = format!("fx_item_{}", self.made);
        self.scopes.push(Scope {
            var: var.clone(),
            rule: name.clone(),
        });
        let body = self.expr(body);
        self.scopes.pop();
        Ok((var, body?))
    }

    /// A value worked out for a row whose fields it names directly, as a rule of the name `rule` would be: the name
    /// CEL knows the row by, and the value written.
    fn for_row(
        &mut self,
        at: &Expr,
        function: &str,
        rule: &str,
        value: &Arg,
    ) -> Result<(String, String), CompileError> {
        self.made += 1;
        let var = format!("fx_item_{}", self.made);
        self.scopes.push(Scope {
            var: var.clone(),
            rule: rule.to_owned(),
        });
        let written = self.value(at, function, value);
        self.scopes.pop();
        Ok((var, written?))
    }

    /// `AddColumns(rows, "name", value, ...)`: each row with the new columns, each worked out from the row as it is
    /// by then - a column added earlier is in reach of the next. What is not a record is left as it is, and no table
    /// (a blank) stays blank. The table is gone through once for each column, one pass after the other: never a
    /// list inside a list.
    fn add_columns(&mut self, at: &Expr, function: &str, args: &[Arg]) -> Result<String, CompileError> {
        let [list, columns @ ..] = args else {
            return Err(self.refuse(at, format!("{function} needs a table")));
        };
        let (pairs, odd) = columns.as_chunks::<2>();
        if pairs.is_empty() || !odd.is_empty() {
            return Err(self.refuse(
                at,
                format!("{function} takes a table, then a column's name and its value, as often as needed"),
            ));
        }
        if pairs.len() > helpers::ANY / 2 {
            return Err(self.refuse(
                at,
                format!("{function} adds at most {} columns at once", helpers::ANY / 2),
            ));
        }
        let list = self.value(at, function, list)?;
        let mut made = format!("fx_rows({list})");
        for [name, value] in pairs {
            let name = self.value(at, function, name)?;
            let (row, value) = self.for_row(at, function, &ROW.to_string(), value)?;
            made = format!(
                "{made}.map({row}, (fx_isrecord({row}) ? fx_with_column({row}, {name}, {value}) : {row}))"
            );
        }
        Ok(format!("(fx_is_null({list}) ? null : {made})"))
    }

    fn call(&mut self, at: &Expr, function: &str, args: &[Arg]) -> Result<String, CompileError> {
        let name = known(function);
        let (source, start, given) = (self.source, at.span.start, args.len());
        let takes = move |least: usize, most: usize| -> Result<(), CompileError> {
            if (least..=most).contains(&given) {
                Ok(())
            } else if least == most {
                Err(CompileError::at(
                    source,
                    start,
                    format!("{function} takes {least} value(s), not {given}"),
                ))
            } else {
                Err(CompileError::at(
                    source,
                    start,
                    format!("{function} takes {least} to {most} values, not {given}"),
                ))
            }
        };
        match (name.as_str(), args) {
            ("if", [when, then, rest @ ..]) if rest.len() <= 1 => {
                let when = self.condition(at, function, when)?;
                let then = self.value(at, function, then)?;
                let otherwise = match rest.first() {
                    Some(a) => self.value(at, function, a)?,
                    None => "null".to_owned(),
                };
                Ok(format!("({when} ? {then} : {otherwise})"))
            }
            ("if", _) => takes(2, 3).map(|()| String::new()),
            ("ifs", _) => {
                if args.len() < 2 {
                    return Err(self.refuse(at, "Ifs takes a condition and a value, as often as needed"));
                }
                // Pairs of a condition and its value; a last value alone is what it gives when none holds.
                let (pairs, last) = args.as_chunks::<2>();
                let mut out = match last.first() {
                    Some(last) => self.value(at, function, last)?,
                    None => "null".to_owned(),
                };
                for [when, then] in pairs.iter().rev() {
                    {
                        let when = self.condition(at, function, when)?;
                        let then = self.value(at, function, then)?;
                        out = format!("({when} ? {then} : {out})");
                    }
                }
                Ok(out)
            }
            ("switch", [subject, rest @ ..]) if rest.len() >= 2 => {
                let subject = self.value(at, function, subject)?;
                let (pairs, last) = rest.as_chunks::<2>();
                let mut out = match last.first() {
                    Some(last) => self.value(at, function, last)?,
                    None => "null".to_owned(),
                };
                for [is, then] in pairs.iter().rev() {
                    {
                        let (is, then) = (self.value(at, function, is)?, self.value(at, function, then)?);
                        out = format!("(fx_equal(fx_subject, {is}) ? {then} : {out})");
                    }
                }
                Ok(format!("cel.bind(fx_subject, {subject}, {out})"))
            }
            ("switch", _) => Err(self.refuse(
                at,
                "Switch takes a value, then a match and its result, as often as needed",
            )),
            ("and" | "or", _) => {
                if args.is_empty() {
                    return Err(self.refuse(at, format!("{function} needs at least one value")));
                }
                let mut parts = Vec::with_capacity(args.len());
                for a in args {
                    parts.push(self.condition(at, function, a)?);
                }
                Ok(format!(
                    "({})",
                    parts.join(if name == "and" { " && " } else { " || " })
                ))
            }
            ("not", [value]) => Ok(format!("(!{})", self.condition(at, function, value)?)),
            ("not", _) => takes(1, 1).map(|()| String::new()),
            ("map" | "filter" | "any" | "all", [list, rule]) => {
                let list = self.value(at, function, list)?;
                let (var, body) = self.rule(at, function, rule)?;
                Ok(match name.as_str() {
                    "map" => format!("fx_list({list}).map({var}, {body})"),
                    "filter" => format!("fx_list({list}).filter({var}, fx_true({body}))"),
                    "any" => format!("fx_list({list}).exists({var}, fx_true({body}))"),
                    _ => format!("fx_list({list}).all({var}, fx_true({body}))"),
                })
            }
            ("map" | "filter" | "any" | "all", _) => takes(2, 2).map(|()| String::new()),
            // With({ sub: Sum(lines, qty * price) }, sub - discount): the record's fields are names in what follows.
            ("with", [record, rule]) => {
                let record = self.value(at, function, record)?;
                let (var, body) = self.rule(at, function, rule)?;
                Ok(format!("cel.bind({var}, {record}, {body})"))
            }
            ("with", _) => takes(2, 2).map(|()| String::new()),
            // Lookup(reps, region = lead.region): the first row the condition holds for. Find with a rule is the same:
            // find(users, u -> u.role = "owner"); without one, Find is where a part of a text starts.
            ("lookup", [list, rule]) | ("find", [list, rule @ Arg::Rule { .. }]) => {
                let list = self.value(at, function, list)?;
                let (var, body) = self.rule(at, function, rule)?;
                Ok(format!(
                    "fx_first(fx_list({list}).filter({var}, fx_true({body})))"
                ))
            }
            // Lookup(rates, state = "NY", rate): what the third value is for that row.
            ("lookup", [list, rule @ Arg::Rule { name: row, .. }, result]) => {
                let list = self.value(at, function, list)?;
                let (var, body) = self.rule(at, function, rule)?;
                let (found, result) = self.for_row(at, function, row, result)?;
                Ok(format!(
                    "fx_first(fx_firstn(fx_list({list}).filter({var}, fx_true({body})), 1.0).map({found}, {result}))"
                ))
            }
            ("lookup", _) => takes(2, 3).map(|()| String::new()),
            ("addcolumns", _) => self.add_columns(at, function, args),
            // Sort(invoices, amount, "desc"): by what the rule gives for each row.
            ("sort", [list, rule @ Arg::Rule { .. }, order @ ..]) if order.len() <= 1 => {
                let list = self.value(at, function, list)?;
                let (var, body) = self.rule(at, function, rule)?;
                let order = match order.first() {
                    Some(o) => self.value(at, function, o)?,
                    None => "\"asc\"".to_owned(),
                };
                Ok(format!(
                    "fx_sort_by(fx_list({list}), fx_list({list}).map({var}, {body}), {order})"
                ))
            }
            // Distinct(invoices, region): the different values the rule gives.
            ("distinct", [list, rule @ Arg::Rule { .. }]) => {
                let list = self.value(at, function, list)?;
                let (var, body) = self.rule(at, function, rule)?;
                Ok(format!("fx_distinct(fx_list({list}).map({var}, {body}))"))
            }
            // IsMissing(a.b): whether the field is not there at all - a field that is there and blank is not missing.
            ("ismissing", [Arg::Value(value)]) => Ok(match &value.node {
                Node::Field(of, name) => format!("fx_missing({}, {})", self.expr(of)?, quoted(name)),
                Node::Index(of, name) => format!("fx_missing({}, {})", self.expr(of)?, self.expr(name)?),
                Node::Name(name) if self.scopes.is_empty() && cel_name(name) => {
                    format!("(!has(value.{name}))")
                }
                Node::Name(name) if self.scopes.is_empty() => format!("fx_missing(value, {})", quoted(name)),
                _ => format!("fx_isblank({})", self.expr(value)?),
            }),
            ("count_rows", [list, rule @ Arg::Rule { .. }]) => {
                let list = self.value(at, function, list)?;
                let (var, body) = self.rule(at, function, rule)?;
                Ok(format!(
                    "fx_count(fx_list({list}).filter({var}, fx_true({body})))"
                ))
            }
            // Concat(rows, name, ", "): what the rule gives for each row, joined.
            ("concat", [list, rule @ Arg::Rule { .. }, between @ ..]) if between.len() <= 1 => {
                let list = self.value(at, function, list)?;
                let (var, body) = self.rule(at, function, rule)?;
                let between = match between.first() {
                    Some(b) => self.value(at, function, b)?,
                    None => "\"\"".to_owned(),
                };
                Ok(format!(
                    "fx_join_all(fx_list({list}).map({var}, {body}), {between})"
                ))
            }
            // Sum(lines, qty * price) is of a list and a rule; Sum(a, b) is of two values. Which, is known only
            // when the first value is: a list, or not.
            (
                "sum" | "avg" | "min" | "max" | "stdevp" | "varp" | "count" | "counta",
                [first, Arg::Rule { body, .. }],
            ) => {
                let helper = helpers::named(&name).map_or("fx_sum", |h| h.cel);
                let list = self.value(at, function, first)?;
                let (var, each) = self.rule(at, function, args.get(1).unwrap_or(first))?;
                let second = self.expr(body)?;
                Ok(format!(
                    "(fx_istable({list}) ? {helper}(fx_list({list}).map({var}, {each})) : {helper}({list}, {second}))"
                ))
            }
            _ => {
                let Some(helper) = helpers::named(&name) else {
                    return Err(self.refuse(at, format!("OpenDuct does not have {function} yet")));
                };
                let mut values = Vec::with_capacity(args.len());
                for a in args {
                    values.push(self.value(at, function, a)?);
                }
                takes(helper.least, helper.most)?;
                Ok(format!("{}({})", helper.cel, values.join(", ")))
            }
        }
    }

    /// A value given where a condition is wanted: true, false, or blank (which is false).
    fn condition(&mut self, at: &Expr, function: &str, arg: &Arg) -> Result<String, CompileError> {
        Ok(format!("fx_true({})", self.value(at, function, arg)?))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_formula_is_written_as_cel() {
        assert_eq!(
            translate("If(total > 500, \"big\", \"small\")").unwrap(),
            "(fx_true(fx_less(500.0, total, false)) ? \"big\" : \"small\")"
        );
        assert_eq!(
            translate("customer.name").unwrap(),
            "fx_field(customer, \"name\", null)"
        );
        // A row's fields named directly: the row first, then outside it. Sum of a list and a rule, or of two values:
        // which, is told when the first value is known.
        assert_eq!(
            translate("Sum(lines, qty * price)").unwrap(),
            "(fx_istable(lines) ? fx_sum(fx_list(lines).map(fx_item_1, fx_multiply(fx_field(fx_item_1, \"qty\", qty), \
             fx_field(fx_item_1, \"price\", price)))) : fx_sum(lines, fx_multiply(qty, price)))"
        );
        assert_eq!(
            translate("ForAll(lines As line, line.sku)").unwrap(),
            "fx_list(lines).map(fx_item_1, fx_field(fx_item_1, \"sku\", null))"
        );
    }

    #[test]
    fn a_function_not_there_yet_is_refused_by_name_where_it_is_written() {
        let e = translate("Trim(NoSuchThing(name))").unwrap_err();
        assert_eq!(e.message, "OpenDuct does not have NoSuchThing yet");
        assert_eq!(e.position, 5);
    }
}
