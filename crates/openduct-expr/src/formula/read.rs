// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading a formula: text into a tree, with every place a mistake can be pointed at.
//!
//! ```text
//! expr       = or
//! or         = and ("or" and)*
//! and        = not ("and" not)*
//! not        = "not" not | comparison
//! comparison = additive (("==" | "!=" | "<" | "<=" | ">" | ">=") additive)?
//! additive   = term (("+" | "-") term)*
//! term       = unary (("*" | "/" | "%") unary)*
//! unary      = "-" unary | postfix
//! postfix    = primary ("." name | "[" expr "]")*
//! primary    = number | text | "true" | "false" | "null" | name | name "(" args? ")" | "(" expr ")"
//!            | "[" (expr ("," expr)*)? "]" | "{" (field ("," field)*)? "}"
//! args       = arg ("," arg)*        arg = name "->" expr | expr
//! field      = (name | text) ":" expr
//! ```

use rust_decimal::Decimal;

use openduct_value::{Value, parse_number};

use super::CompileError;

/// The longest formula accepted, in characters.
pub const MAX_LENGTH: usize = 10_000;
/// The deepest a formula may nest.
pub const MAX_DEPTH: usize = 64;

/// A place in the formula's text, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub node: Node,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
    /// `a & b`: the two as text, one after the other.
    Join,
    /// `a in b`: an item of the list, or part of the text - letters in either case.
    In,
    /// `a exactin b`: the same, letters as written.
    ExactIn,
}

#[derive(Debug, Clone)]
pub enum Node {
    Literal(Value),
    Name(String),
    Field(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Call(String, Vec<Arg>),
    Negate(Box<Expr>),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
    List(Vec<Expr>),
    Record(Vec<(String, Expr)>),
}

/// A function's argument: a value, or a rule for each item of a list (`line -> line.qty * line.price`).
#[derive(Debug, Clone)]
pub enum Arg {
    Value(Expr),
    Rule { name: String, body: Expr, span: Span },
}

// ------------------------------------------------------------------------------------------------------ tokens

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(Decimal),
    Text(String),
    Name(String),
    /// A name written in single quotes: never a word of the language, whatever it spells.
    Quoted(String),
    Symbol(&'static str),
    End,
}

const SYMBOLS: &[&str] = &[
    "->", "==", "!=", "<=", ">=", "<>", "&&", "||", "<", ">", "=", "&", "!", "+", "-", "*", "/", "%", "(",
    ")", "[", "]", "{", "}", ",", ".", ":",
];

/// The name a list function's row goes by when the formula gives it none: its fields are named directly
/// (`Sum(lines, qty * price)`). A rule whose name starts with this mark lets its item's fields be read so; what
/// follows the mark is the name the formula gave with `As`, if it gave one.
pub const ROW: char = '\u{1}';

fn tokens(source: &str) -> Result<Vec<(Token, Span)>, CompileError> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = source.get(at..).unwrap_or_default();
        let Some(c) = rest.chars().next() else { break };
        if c.is_whitespace() {
            at += c.len_utf8();
            continue;
        }
        let start = at;
        if c.is_ascii_digit() {
            let length = number_length(rest);
            let text = rest.get(..length).unwrap_or_default();
            let number = parse_number(text)
                .ok_or_else(|| CompileError::at(source, start, format!("{text} is too large a number")))?;
            at += length;
            out.push((Token::Number(number), Span { start, end: at }));
        } else if c == '"' {
            let (text, length) = text_literal(source, start)?;
            at += length;
            out.push((Token::Text(text), Span { start, end: at }));
        } else if c == '\'' {
            // A name that is not plain letters, in single quotes: 'cost-center', '@number'.
            let body = rest.get(1..).unwrap_or_default();
            let Some(close) = body.find('\'') else {
                return Err(CompileError::at(source, start, "this name has no closing quote"));
            };
            at += close + 2;
            out.push((
                Token::Quoted(body.get(..close).unwrap_or_default().to_owned()),
                Span { start, end: at },
            ));
        } else if c.is_alphabetic() || c == '_' {
            let length = rest
                .char_indices()
                .find(|(_, c)| !(c.is_alphanumeric() || *c == '_'))
                .map_or(rest.len(), |(i, _)| i);
            at += length;
            out.push((
                Token::Name(rest.get(..length).unwrap_or_default().to_owned()),
                Span { start, end: at },
            ));
        } else if let Some(symbol) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) {
            at += symbol.len();
            out.push((Token::Symbol(symbol), Span { start, end: at }));
        } else {
            return Err(CompileError::at(
                source,
                start,
                format!("'{c}' is not part of a formula"),
            ));
        }
    }
    out.push((
        Token::End,
        Span {
            start: source.len(),
            end: source.len(),
        },
    ));
    Ok(out)
}

/// `12`, `3.14`, `1.5e3`: digits, an optional fraction, an optional exponent.
fn number_length(text: &str) -> usize {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes
            .get(from..)
            .map_or(0, |b| b.iter().take_while(|b| b.is_ascii_digit()).count())
    };
    let mut at = digits(0);
    if bytes.get(at) == Some(&b'.') && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
        at += 1 + digits(at + 1);
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
        let exponent = digits(at + 1 + sign);
        if exponent > 0 {
            at += 1 + sign + exponent;
        }
    }
    at
}

/// A text literal starting at `start` (its opening quote): the text and how many bytes it took.
fn text_literal(source: &str, start: usize) -> Result<(String, usize), CompileError> {
    let body = source.get(start + 1..).unwrap_or_default();
    let mut text = String::new();
    let mut chars = body.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            // Two quotes are one quote inside the text; a backslash is a backslash (a pattern is written as it is).
            '"' if body.get(i + 1..).is_some_and(|rest| rest.starts_with('"')) => {
                text.push('"');
                chars.next();
            }
            '"' => return Ok((text, i + 2)),
            c => text.push(c),
        }
    }
    Err(CompileError::at(source, start, "this text has no closing quote"))
}

// ------------------------------------------------------------------------------------------------------ parser

/// Whether a function, given this many values, works its second one out for each item of a list: the engine
/// that runs the formula says, since it is its list of functions.
pub type EachItem<'a> = &'a dyn Fn(&str, usize) -> bool;

struct Parser<'a> {
    each_item: EachItem<'a>,
    source: &'a str,
    tokens: Vec<(Token, Span)>,
    at: usize,
    depth: usize,
}

/// Read a formula into a tree, or say what is wrong with it and where.
pub fn parse(source: &str, each_item: EachItem<'_>) -> Result<Expr, CompileError> {
    if source.chars().count() > MAX_LENGTH {
        return Err(CompileError::at(
            source,
            0,
            format!("a formula may be at most {MAX_LENGTH} characters"),
        ));
    }
    if source.trim().is_empty() {
        return Err(CompileError::at(source, 0, "the formula is empty"));
    }
    let mut parser = Parser {
        each_item,
        source,
        tokens: tokens(source)?,
        at: 0,
        depth: 0,
    };
    let expr = parser.expr()?;
    match parser.peek() {
        Token::End => Ok(expr),
        Token::Symbol(s) if ["==", "!=", "<", "<=", ">", ">="].contains(s) => {
            Err(parser.error("a comparison cannot be followed by another one: write a < b and b < c"))
        }
        _ => Err(parser.error("this does not belong here: is an operator or a comma missing?")),
    }
}

impl Parser<'_> {
    fn peek(&self) -> &Token {
        self.tokens.get(self.at).map_or(&Token::End, |(t, _)| t)
    }

    fn peek_at(&self, ahead: usize) -> &Token {
        self.tokens.get(self.at + ahead).map_or(&Token::End, |(t, _)| t)
    }

    fn span(&self) -> Span {
        self.tokens.get(self.at).map_or(
            Span {
                start: self.source.len(),
                end: self.source.len(),
            },
            |(_, s)| *s,
        )
    }

    fn previous_end(&self) -> usize {
        self.at
            .checked_sub(1)
            .and_then(|i| self.tokens.get(i))
            .map_or(0, |(_, s)| s.end)
    }

    fn advance(&mut self) -> Token {
        let token = self.peek().clone();
        self.at += 1;
        token
    }

    fn error(&self, message: impl Into<String>) -> CompileError {
        CompileError::at(self.source, self.span().start, message)
    }

    fn is_symbol(&self, symbol: &str) -> bool {
        matches!(self.peek(), Token::Symbol(s) if *s == symbol)
    }

    fn is_word(&self, word: &str) -> bool {
        matches!(self.peek(), Token::Name(n) if n == word)
    }

    fn expect(&mut self, symbol: &str, what: &str) -> Result<(), CompileError> {
        if self.is_symbol(symbol) {
            self.at += 1;
            Ok(())
        } else {
            Err(self.error(format!("expected {what}")))
        }
    }

    fn nested<T>(&mut self, f: impl FnOnce(&mut Self) -> Result<T, CompileError>) -> Result<T, CompileError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.error(format!("a formula may nest at most {MAX_DEPTH} deep")));
        }
        let result = f(self);
        self.depth -= 1;
        result
    }

    fn make(&self, node: Node, start: usize) -> Expr {
        Expr {
            node,
            span: Span {
                start,
                end: self.previous_end(),
            },
        }
    }

    fn expr(&mut self) -> Result<Expr, CompileError> {
        self.nested(Self::or)
    }

    fn or(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        let mut left = self.and()?;
        while self.is_word("or") || self.is_symbol("||") {
            self.at += 1;
            let right = self.and()?;
            left = self.make(Node::Or(Box::new(left), Box::new(right)), start);
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        let mut left = self.not()?;
        while self.is_word("and") || self.is_symbol("&&") {
            self.at += 1;
            let right = self.not()?;
            left = self.make(Node::And(Box::new(left), Box::new(right)), start);
        }
        Ok(left)
    }

    fn not(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        if self.is_word("not") || self.is_symbol("!") {
            self.at += 1;
            let operand = self.nested(Self::not)?;
            return Ok(self.make(Node::Not(Box::new(operand)), start));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        let left = self.joined()?;
        let op = match self.peek() {
            Token::Symbol("==" | "=") => BinaryOp::Equal,
            Token::Symbol("!=" | "<>") => BinaryOp::NotEqual,
            Token::Name(word) if word == "in" => BinaryOp::In,
            Token::Name(word) if word == "exactin" => BinaryOp::ExactIn,
            Token::Symbol("<") => BinaryOp::Less,
            Token::Symbol("<=") => BinaryOp::LessOrEqual,
            Token::Symbol(">") => BinaryOp::Greater,
            Token::Symbol(">=") => BinaryOp::GreaterOrEqual,
            _ => return Ok(left),
        };
        self.at += 1;
        let right = self.joined()?;
        Ok(self.make(Node::Binary(op, Box::new(left), Box::new(right)), start))
    }

    /// `a & b & c`: looser than arithmetic, tighter than a comparison, as in a spreadsheet.
    fn joined(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        let mut left = self.additive()?;
        while self.is_symbol("&") {
            self.at += 1;
            let right = self.additive()?;
            left = self.make(
                Node::Binary(BinaryOp::Join, Box::new(left), Box::new(right)),
                start,
            );
        }
        Ok(left)
    }

    fn additive(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        let mut left = self.term()?;
        loop {
            let op = match self.peek() {
                Token::Symbol("+") => BinaryOp::Add,
                Token::Symbol("-") => BinaryOp::Subtract,
                _ => return Ok(left),
            };
            self.at += 1;
            let right = self.term()?;
            left = self.make(Node::Binary(op, Box::new(left), Box::new(right)), start);
        }
    }

    fn term(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        let mut left = self.unary()?;
        loop {
            let op = match self.peek() {
                Token::Symbol("*") => BinaryOp::Multiply,
                Token::Symbol("/") => BinaryOp::Divide,
                Token::Symbol("%") => BinaryOp::Remainder,
                _ => return Ok(left),
            };
            self.at += 1;
            let right = self.unary()?;
            left = self.make(Node::Binary(op, Box::new(left), Box::new(right)), start);
        }
    }

    fn unary(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        if self.is_symbol("-") {
            self.at += 1;
            let operand = self.nested(Self::unary)?;
            return Ok(self.make(Node::Negate(Box::new(operand)), start));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        let mut expr = self.primary()?;
        loop {
            if self.is_symbol(".") {
                self.at += 1;
                match self.advance() {
                    Token::Name(name) | Token::Quoted(name) => {
                        expr = self.make(Node::Field(Box::new(expr), name), start);
                    }
                    _ => {
                        self.at -= 1;
                        return Err(self.error("expected a field name after '.'"));
                    }
                }
            } else if self.is_symbol("[") {
                self.at += 1;
                let index = self.expr()?;
                self.expect("]", "']' to close the '['")?;
                expr = self.make(Node::Index(Box::new(expr), Box::new(index)), start);
            } else {
                return Ok(expr);
            }
        }
    }

    fn primary(&mut self) -> Result<Expr, CompileError> {
        let start = self.span().start;
        match self.advance() {
            Token::Number(n) => Ok(self.make(Node::Literal(Value::number(n)), start)),
            Token::Text(t) => Ok(self.make(Node::Literal(Value::text(t)), start)),
            Token::Quoted(name) => Ok(self.make(Node::Name(name), start)),
            Token::Name(name) => match name.as_str() {
                "true" => Ok(self.make(Node::Literal(Value::Bool(true)), start)),
                "false" => Ok(self.make(Node::Literal(Value::Bool(false)), start)),
                "null" => Ok(self.make(Node::Literal(Value::Null), start)),
                // Where a value is expected, `and(` and `or(` are the functions of those names.
                "and" | "or" | "not" if !(self.is_symbol("(") && name != "not") => {
                    self.at -= 1;
                    Err(self.error(format!("'{name}' needs a value before it")))
                }
                _ if self.is_symbol("(") => {
                    self.at += 1;
                    let args = self.arguments(&name)?;
                    Ok(self.make(Node::Call(name, args), start))
                }
                _ => Ok(self.make(Node::Name(name), start)),
            },
            Token::Symbol("(") => {
                let inner = self.expr()?;
                self.expect(")", "')' to close the '('")?;
                Ok(Expr {
                    node: inner.node,
                    span: Span {
                        start,
                        end: self.previous_end(),
                    },
                })
            }
            Token::Symbol("[") => {
                let mut items = Vec::new();
                if !self.is_symbol("]") {
                    loop {
                        items.push(self.expr()?);
                        if !self.is_symbol(",") {
                            break;
                        }
                        self.at += 1;
                    }
                }
                self.expect("]", "',' or ']' in the list")?;
                Ok(self.make(Node::List(items), start))
            }
            Token::Symbol("{") => {
                let mut fields = Vec::new();
                if !self.is_symbol("}") {
                    loop {
                        let name = match self.advance() {
                            Token::Name(n) | Token::Quoted(n) | Token::Text(n) => n,
                            _ => {
                                self.at -= 1;
                                return Err(self.error("expected a field name"));
                            }
                        };
                        self.expect(":", "':' after the field name")?;
                        fields.push((name, self.expr()?));
                        if !self.is_symbol(",") {
                            break;
                        }
                        self.at += 1;
                    }
                }
                self.expect("}", "',' or '}' in the record")?;
                Ok(self.make(Node::Record(fields), start))
            }
            Token::End => {
                self.at -= 1;
                Err(self.error("the formula ends where a value is expected"))
            }
            Token::Symbol(s) => {
                self.at -= 1;
                Err(self.error(format!("expected a value, not '{s}'")))
            }
        }
    }

    fn arguments(&mut self, function: &str) -> Result<Vec<Arg>, CompileError> {
        let mut args = Vec::new();
        // The name `list As name` gives a list function's items.
        let mut alias: Option<String> = None;
        if self.is_symbol(")") {
            self.at += 1;
            return Ok(args);
        }
        loop {
            let start = self.span().start;
            let rule =
                matches!(self.peek(), Token::Name(_)) && matches!(self.peek_at(1), Token::Symbol("->"));
            if rule {
                let Token::Name(name) = self.advance() else {
                    unreachable_name()
                };
                self.at += 1;
                let body = self.expr()?;
                let span = Span {
                    start,
                    end: self.previous_end(),
                };
                args.push(Arg::Rule { name, body, span });
            } else {
                args.push(Arg::Value(self.expr()?));
                if args.len() == 1 && (self.is_word("As") || self.is_word("as")) {
                    self.at += 1;
                    match self.advance() {
                        Token::Name(n) | Token::Quoted(n) => alias = Some(n),
                        _ => {
                            self.at -= 1;
                            return Err(self.error("expected a name for the items after As"));
                        }
                    }
                }
            }
            if self.is_symbol(",") {
                self.at += 1;
                continue;
            }
            self.expect(")", "',' or ')' after the value")?;
            // In a list function the second value is worked out for each item, whose fields it names directly:
            // Filter(invoices, status = "open"), Sum(lines, qty * price).
            if (self.each_item)(function, args.len())
                && let Some(slot) = args.get_mut(1)
                && let Arg::Value(body) = slot
            {
                let (body, span) = (body.clone(), body.span);
                *slot = Arg::Rule {
                    name: format!("{ROW}{}", alias.take().unwrap_or_default()),
                    body,
                    span,
                };
            }
            if alias.is_some() {
                return Err(self.error(format!(
                    "{function} does not go through a list: As has no items to name"
                )));
            }
            return Ok(args);
        }
    }
}

/// The token was checked to be a name one line above.
fn unreachable_name() -> ! {
    // Only reachable if `peek` and `advance` disagree, which they cannot.
    std::process::abort()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list functions these tests use.
    fn lists(function: &str, given: usize) -> bool {
        given == 2
            && matches!(
                function.to_lowercase().as_str(),
                "filter" | "sum" | "forall" | "map" | "count" | "countif" | "any" | "all"
            )
    }

    fn err(source: &str) -> String {
        parse(source, &lists).unwrap_err().to_string()
    }

    #[test]
    fn precedence_and_spans_follow_the_grammar() {
        let e = parse("a + b * c == 7 and not d", &lists).unwrap();
        let Node::And(left, right) = &e.node else {
            panic!("{e:?}")
        };
        assert!(matches!(left.node, Node::Binary(BinaryOp::Equal, _, _)));
        assert!(matches!(right.node, Node::Not(_)));
        let e = parse("sum(lines, line -> line.qty * line.price)", &lists).unwrap();
        let Node::Call(name, args) = &e.node else { panic!() };
        assert_eq!(name, "sum");
        assert!(matches!(&args[1], Arg::Rule { name, .. } if name == "line"));
        let e = parse("value[\"line-items\"][-1].sku", &lists).unwrap();
        assert_eq!((e.span.start, e.span.end), (0, 27));
    }

    #[test]
    fn mistakes_point_at_the_place() {
        assert!(err("round(total, 2").starts_with("expected ',' or ')' after the value"));
        assert!(err("a < b < c").contains("write a < b and b < c"));
        assert!(err("'x").contains("this name has no closing quote"));
        assert!(err("upper(names As n)").contains("As has no items to name"));
        let shown = err("upper(name) name");
        assert!(shown.ends_with("  upper(name) name\n              ^"), "{shown}");
    }

    #[test]
    fn a_formula_is_written_as_in_a_spreadsheet() {
        // `=` and `<>` compare, `&` joins text (looser than `+`, tighter than a comparison), `in` looks inside.
        let e = parse(r#"first & " " & last = "Ada Lovelace""#, &lists).unwrap();
        let Node::Binary(BinaryOp::Equal, left, _) = &e.node else {
            panic!("{e:?}")
        };
        assert!(matches!(left.node, Node::Binary(BinaryOp::Join, _, _)));
        assert!(matches!(
            parse("a <> b", &lists).unwrap().node,
            Node::Binary(BinaryOp::NotEqual, _, _)
        ));
        assert!(matches!(
            parse(r#""x" in tags"#, &lists).unwrap().node,
            Node::Binary(BinaryOp::In, _, _)
        ));
        assert!(matches!(
            parse("a && !b || c", &lists).unwrap().node,
            Node::Or(_, _)
        ));
        // Two quotes are one inside text; a backslash is a backslash; a name of other characters is in single quotes.
        let Node::Literal(Value::Text(t)) = parse(r#""say ""hi"" \d+""#, &lists).unwrap().node else {
            panic!()
        };
        assert_eq!(&*t, r#"say "hi" \d+"#);
        assert!(
            matches!(parse("order.'cost-center'", &lists).unwrap().node, Node::Field(_, name) if name == "cost-center")
        );
        // In a list function the second value is for each item, by its fields or by the name `As` gives.
        let Node::Call(_, args) = parse("Sum(lines, qty * price)", &lists).unwrap().node else {
            panic!()
        };
        assert!(matches!(&args[1], Arg::Rule { name, .. } if name == &ROW.to_string()));
        let Node::Call(_, args) = parse("ForAll(lines As li, li.sku)", &lists).unwrap().node else {
            panic!()
        };
        assert!(matches!(&args[1], Arg::Rule { name, .. } if name == &format!("{ROW}li")));
        let Node::Call(_, args) = parse("max(a, b)", &lists).unwrap().node else {
            panic!()
        };
        assert!(matches!(&args[1], Arg::Value(_)));
    }

    #[test]
    fn hostile_formulas_are_refused_not_followed() {
        assert!(err(&"(".repeat(100)).contains("nest at most 64"));
        assert!(err(&"-".repeat(100)).contains("nest at most 64"));
        assert!(err(&"a".repeat(MAX_LENGTH + 1)).contains("at most 10000 characters"));
        assert!(err("99999999999999999999999999999999999").contains("too large"));
    }
}
