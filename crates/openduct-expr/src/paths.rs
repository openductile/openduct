// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The field paths an expression reads from what it is given, worked out from its tree when it is compiled:
//! `steps.bank.amount`, or `value.lines[].qty` for a field of a list's items.
//!
//! - A name an expression binds itself is followed to where it comes from: in `lines.map(l, l.qty)`, `l.qty` is
//!   `lines[].qty`. A formula's list functions are read the same way (`Sum(lines, qty * price)` reads `lines[].qty`).
//! - A read with a key taken from the data (`m[key]`) gives the path up to that key, and the key's own reads.
//! - A path read only inside `has()`, `type()` or a comparison with `null` is **optional**: the expression asks
//!   whether it is there, so its absence is an answer, not a surprise.
//! - The longest path is the read: `steps.bank.amount` is one read, not three.
//!
//! What is not a path - a function's result, a list written out - is passed by, and what is read inside it is found.

use cel::common::ast::{CallExpr, EntryExpr, Expr, IdedExpr, LiteralValue};

/// One path an expression reads.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PathRead {
    /// Its parts joined by `.`, an item of a list as `[]` after the list's name: `value.lines[].qty`.
    pub path: String,
    /// Read only where the expression asks whether it is there.
    pub optional: bool,
}

/// A name the expression binds, and the path it stands for (none: something that is not a path).
type Scope = Vec<(String, Option<String>)>;

struct Walk {
    found: Vec<PathRead>,
    scope: Scope,
}

/// A text written out in the tree.
fn text(node: &IdedExpr) -> Option<String> {
    match &node.expr {
        Expr::Literal(LiteralValue::String(s)) => Some(s.inner().to_owned()),
        _ => None,
    }
}

/// What ends a path, while it is worked out, that was read by a key taken from the data: nothing under it is a
/// name the expression writes.
const BY_KEY: &str = "[?]";

/// The field `name` of `of`; `of` itself when it was read by a key taken from the data.
fn under(of: String, name: &str) -> String {
    if of.ends_with(BY_KEY) {
        of
    } else {
        format!("{of}.{name}")
    }
}

fn is_null(node: &IdedExpr) -> bool {
    matches!(&node.expr, Expr::Literal(LiteralValue::Null))
}

impl Walk {
    fn read(&mut self, path: String, optional: bool) {
        // An item read whole (`rows[0]`, the `r` of `rows.filter(r, ...)`) is a read of its list.
        let path = path.trim_end_matches(BY_KEY).trim_end_matches("[]").to_owned();
        match self.found.iter_mut().find(|p| p.path == path) {
            // Asked for in one place and read outright in another: it is read.
            Some(had) => had.optional &= optional,
            None => self.found.push(PathRead { path, optional }),
        }
    }

    /// The path `node` stands for, when it is a path and nothing else. `keys` takes the parts of it that are worked
    /// out from the data, to be walked for their own reads.
    fn path_of<'t>(&self, node: &'t IdedExpr, keys: &mut Vec<&'t IdedExpr>) -> Option<String> {
        match &node.expr {
            Expr::Ident(name) => match self.scope.iter().rev().find(|(bound, _)| bound == name) {
                Some((_, stands_for)) => stands_for.clone(),
                None => Some(name.clone()),
            },
            Expr::Select(select) => {
                let of = self.path_of(&select.operand, keys)?;
                Some(under(of, &select.field))
            }
            Expr::Call(call) => self.call_path(call, keys),
            _ => None,
        }
    }

    /// The path a call stands for: an index, or one of the helpers a formula's field reads are written with.
    fn call_path<'t>(&self, call: &'t CallExpr, keys: &mut Vec<&'t IdedExpr>) -> Option<String> {
        if call.target.is_some() {
            return None;
        }
        match (call.func_name.as_str(), call.args.as_slice()) {
            // What a formula wraps a list in before it goes over it: the list itself.
            ("fx_list" | "fx_rows", [list]) => self.path_of(list, keys),
            ("fx_field", [of, name, _]) => {
                let of = self.path_of(of, keys)?;
                Some(under(of, &text(name)?))
            }
            ("fx_path", [of, names]) => {
                let mut path = self.path_of(of, keys)?;
                let Expr::List(list) = &names.expr else {
                    return None;
                };
                for name in &list.elements {
                    path = under(path, &text(name)?);
                }
                Some(path)
            }
            ("_[_]" | "fx_index", [of, at]) => {
                let of = self.path_of(of, keys)?;
                match &at.expr {
                    Expr::Literal(LiteralValue::String(key)) => Some(under(of, key.inner())),
                    Expr::Literal(_) if of.ends_with(BY_KEY) => Some(of),
                    Expr::Literal(_) => Some(format!("{of}[]")),
                    // A key taken from the data: the path up to it, and nothing under it.
                    _ => {
                        keys.push(at);
                        Some(if of.ends_with(BY_KEY) {
                            of
                        } else {
                            format!("{of}{BY_KEY}")
                        })
                    }
                }
            }
            _ => None,
        }
    }

    fn walk(&mut self, node: &IdedExpr, optional: bool) {
        let mut keys = Vec::new();
        if let Some(path) = self.path_of(node, &mut keys) {
            // `has(a.b)` is a select that only tests.
            let tested = matches!(&node.expr, Expr::Select(s) if s.test);
            self.read(path, optional || tested);
            if let Expr::Call(call) = &node.expr
                && call.func_name == "fx_field"
                && let [_, _, otherwise] = call.args.as_slice()
            {
                // What a row's field falls back to outside the row: read only when the row has no such field.
                self.walk(otherwise, true);
            }
            for key in keys {
                self.walk(key, false);
            }
            return;
        }
        match &node.expr {
            Expr::Call(call) => self.call(call, optional),
            Expr::Comprehension(c) => {
                self.walk(&c.iter_range, false);
                let items = self
                    .path_of(&c.iter_range, &mut Vec::new())
                    .filter(|list| !list.ends_with(BY_KEY))
                    .map(|list| format!("{list}[]"));
                self.walk(&c.accu_init, false);
                let before = self.scope.len();
                self.scope.push((c.iter_var.clone(), items));
                if let Some(second) = &c.iter_var2 {
                    self.scope.push((second.clone(), None));
                }
                self.scope.push((c.accu_var.clone(), None));
                for part in [&c.loop_cond, &c.loop_step, &c.result] {
                    self.walk(part, false);
                }
                self.scope.truncate(before);
            }
            Expr::List(list) => list.elements.iter().for_each(|e| self.walk(e, false)),
            Expr::Map(map) => self.entries(&map.entries),
            Expr::Struct(s) => self.entries(&s.entries),
            Expr::Select(select) => self.walk(&select.operand, optional || select.test),
            Expr::Ident(_) | Expr::Literal(_) | Expr::Unspecified => {}
        }
    }

    fn entries(&mut self, entries: &[cel::common::ast::IdedEntryExpr]) {
        for entry in entries {
            match &entry.expr {
                EntryExpr::MapEntry(m) => {
                    self.walk(&m.key, false);
                    self.walk(&m.value, false);
                }
                EntryExpr::StructField(f) => self.walk(&f.value, false),
            }
        }
    }

    fn call(&mut self, call: &CallExpr, optional: bool) {
        let asks = match (call.func_name.as_str(), call.args.as_slice()) {
            ("type", [_]) => true,
            ("_==_" | "_!=_", [a, b]) => is_null(a) || is_null(b),
            _ => false,
        };
        // A field's fallback stays what its place made it.
        let inside = asks || (optional && call.func_name == "fx_field");
        if let Some(target) = &call.target {
            self.walk(target, inside);
        }
        for arg in &call.args {
            self.walk(arg, inside);
        }
    }
}

/// The paths `tree` reads, in the order of their names.
pub(crate) fn of(tree: &IdedExpr) -> Vec<PathRead> {
    let mut walk = Walk {
        found: Vec::new(),
        scope: Vec::new(),
    };
    walk.walk(tree, false);
    walk.found.sort();
    walk.found
}
