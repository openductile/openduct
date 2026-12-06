// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an expression means where a message does not have what it names, and the order a record is gone through in.
//!
//! Reading a field a message does not have makes the whole answer null (see [`crate::cel`]): right for arithmetic,
//! wrong for the questions asked *about* absence. `a.b.c == null` is answered in [`crate::cel`]; two more questions
//! are answered here for what they ask, however deep the field and whether or not what holds it is there:
//!
//! - `has(a.b.c)`: false when the field, or anything on the way to it, is not there;
//! - `type(a.b.c)`: `null_type` for the same.
//!
//! The expression's tree is rewritten for them when it is compiled: in those places a field is read by functions
//! that answer null instead of failing. Their names cannot be written in an expression.
//!
//! A record's fields have no order of CEL's own, so going through one (`m.map(k, ...)`, `m.all(k, ...)`) goes
//! through its names in order - the same order every time, on every node - and `keys(m)` and `values(m)` give them
//! so.

use std::sync::Arc;

use cel::common::ast::{CallExpr, EntryExpr, Expr, IdedExpr, LiteralValue};
use cel::extractors::This;
use cel::objects::Key;
use cel::{Context, ExecutionError, FunctionContext, Value};

use crate::functions::{kind, null_given};

/// A field read, null when it or what holds it is not there.
const FIELD: &str = "@field";
/// An item read by its position or its key, null when it is not there.
pub(crate) const ITEM: &str = "@item";
/// Whether a field is there.
const THERE: &str = "@there";
/// A record's names in order, to go through; anything else as it is.
const ORDERED: &str = "@ordered";

/// The functions an expression may call by name.
pub(crate) const ADDED: &[&str] = &["keys", "values"];

fn call(func_name: &str, args: Vec<IdedExpr>, next_id: &mut u64) -> IdedExpr {
    *next_id += 1;
    IdedExpr {
        id: *next_id,
        expr: Expr::Call(CallExpr {
            func_name: func_name.to_owned(),
            target: None,
            args,
        }),
    }
}

fn text(value: &str, next_id: &mut u64) -> IdedExpr {
    *next_id += 1;
    IdedExpr {
        id: *next_id,
        expr: Expr::Literal(LiteralValue::String(value.to_owned().into())),
    }
}

/// The same reading of fields and items, answering null where something is not there.
fn safe(node: &mut IdedExpr, next_id: &mut u64) {
    let taken = std::mem::take(node);
    *node = match taken.expr {
        Expr::Select(select) if !select.test => {
            let mut operand = *select.operand;
            safe(&mut operand, next_id);
            let field = text(&select.field, next_id);
            call(FIELD, vec![operand, field], next_id)
        }
        Expr::Call(mut index) if index.func_name == "_[_]" && index.args.len() == 2 => {
            if let Some(held) = index.args.first_mut() {
                safe(held, next_id);
            }
            call(ITEM, index.args, next_id)
        }
        other => IdedExpr {
            id: taken.id,
            expr: other,
        },
    };
}

/// Rewrites the tree (see the module's description). The tree is bounded in depth before this is called.
pub(crate) fn rewrite(node: &mut IdedExpr, next_id: &mut u64) {
    // The children first, so a question inside a question is answered too.
    match &mut node.expr {
        Expr::Call(c) => {
            if let Some(target) = &mut c.target {
                rewrite(target, next_id);
            }
            c.args.iter_mut().for_each(|a| rewrite(a, next_id));
        }
        Expr::Comprehension(c) => {
            for e in [
                &mut c.iter_range,
                &mut c.accu_init,
                &mut c.loop_cond,
                &mut c.loop_step,
                &mut c.result,
            ] {
                rewrite(e, next_id);
            }
            let range = std::mem::take(&mut c.iter_range);
            c.iter_range = call(ORDERED, vec![range], next_id);
        }
        Expr::List(list) => list.elements.iter_mut().for_each(|e| rewrite(e, next_id)),
        Expr::Map(map) => map.entries.iter_mut().for_each(|e| entry(&mut e.expr, next_id)),
        Expr::Struct(s) => s.entries.iter_mut().for_each(|e| entry(&mut e.expr, next_id)),
        Expr::Select(select) => rewrite(&mut select.operand, next_id),
        Expr::Ident(_) | Expr::Literal(_) | Expr::Unspecified => {}
    }
    match &mut node.expr {
        Expr::Call(c) if c.func_name == "type" && c.target.is_none() => {
            c.args.iter_mut().for_each(|a| safe(a, next_id));
        }
        Expr::Select(select) if select.test => {
            let mut operand = std::mem::take(&mut *select.operand);
            safe(&mut operand, next_id);
            let field = text(&select.field, next_id);
            *node = call(THERE, vec![operand, field], next_id);
        }
        _ => {}
    }
}

fn entry(entry: &mut EntryExpr, next_id: &mut u64) {
    match entry {
        EntryExpr::MapEntry(m) => {
            rewrite(&mut m.key, next_id);
            rewrite(&mut m.value, next_id);
        }
        EntryExpr::StructField(f) => rewrite(&mut f.value, next_id),
    }
}

fn field(held: Value, name: Arc<String>) -> Value {
    match held {
        Value::Map(map) => map.map.get(&Key::String(name)).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn item(held: Value, at: Value) -> Value {
    match (held, at) {
        (Value::Map(map), Value::String(name)) => {
            map.map.get(&Key::String(name)).cloned().unwrap_or(Value::Null)
        }
        (Value::Map(map), Value::Int(n)) => map.map.get(&Key::Int(n)).cloned().unwrap_or(Value::Null),
        (Value::Map(map), Value::UInt(n)) => map.map.get(&Key::Uint(n)).cloned().unwrap_or(Value::Null),
        (Value::Map(map), Value::Bool(b)) => map.map.get(&Key::Bool(b)).cloned().unwrap_or(Value::Null),
        (Value::List(list), at) => {
            let position = match at {
                Value::Int(n) => usize::try_from(n).ok(),
                Value::UInt(n) => usize::try_from(n).ok(),
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // whole and not below 0
                Value::Float(f) if f >= 0.0 && f.fract() == 0.0 && f < 1e15 => Some(f as usize),
                _ => None,
            };
            position.and_then(|p| list.get(p).cloned()).unwrap_or(Value::Null)
        }
        _ => Value::Null,
    }
}

fn there(held: Value, name: Arc<String>) -> bool {
    match held {
        Value::Map(map) => map.map.contains_key(&Key::String(name)),
        _ => false,
    }
}

/// A record's names, in order: numbers by size, then text by its letters, then false and true.
fn names(map: &cel::objects::Map) -> Vec<Key> {
    let mut keys: Vec<Key> = map.map.keys().cloned().collect();
    let rank = |k: &Key| match k {
        Key::Int(_) | Key::Uint(_) => 0,
        Key::String(_) => 1,
        Key::Bool(_) => 2,
    };
    keys.sort_by(|a, b| match (a, b) {
        (Key::Int(x), Key::Int(y)) => x.cmp(y),
        (Key::Uint(x), Key::Uint(y)) => x.cmp(y),
        (Key::Int(x), Key::Uint(y)) => i128::from(*x).cmp(&i128::from(*y)),
        (Key::Uint(x), Key::Int(y)) => i128::from(*x).cmp(&i128::from(*y)),
        (Key::String(x), Key::String(y)) => x.cmp(y),
        (Key::Bool(x), Key::Bool(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    });
    keys
}

fn key_value(key: Key) -> Value {
    match key {
        Key::Int(n) => Value::Int(n),
        Key::Uint(n) => Value::UInt(n),
        Key::Bool(b) => Value::Bool(b),
        Key::String(s) => Value::String(s),
    }
}

fn ordered(v: Value) -> Value {
    match v {
        Value::Map(map) => Value::List(Arc::new(names(&map).into_iter().map(key_value).collect())),
        other => other,
    }
}

/// `keys(record)`: its fields' names, in order.
fn keys(ftx: &FunctionContext, This(v): This<Value>) -> Result<Value, ExecutionError> {
    match v {
        Value::Map(map) => Ok(Value::List(Arc::new(
            names(&map).into_iter().map(key_value).collect(),
        ))),
        Value::Null => Err(null_given("a record")),
        other => Err(ftx.error(format!("needs a record, not {}", kind(&other)))),
    }
}

/// `values(record)`: its fields' values, in the order of their names.
fn values(ftx: &FunctionContext, This(v): This<Value>) -> Result<Value, ExecutionError> {
    match v {
        Value::Map(map) => Ok(Value::List(Arc::new(
            names(&map)
                .iter()
                .filter_map(|k| map.map.get(k).cloned())
                .collect(),
        ))),
        Value::Null => Err(null_given("a record")),
        other => Err(ftx.error(format!("needs a record, not {}", kind(&other)))),
    }
}

/// Adds the functions to a root context.
pub(crate) fn add(ctx: &mut Context<'_, '_>) -> Result<(), cel::DeclarationError> {
    ctx.add_function(FIELD, field)?;
    ctx.add_function(ITEM, item)?;
    ctx.add_function(THERE, there)?;
    ctx.add_function(ORDERED, ordered)?;
    ctx.add_function("keys", keys)?;
    ctx.add_function("values", values)?;
    Ok(())
}
