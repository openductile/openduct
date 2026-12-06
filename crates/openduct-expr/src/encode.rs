// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What a service's API asks of a value before it is sent: `md5(text)` (Mailchimp names a subscriber by the MD5 of
//! the address), `json.encode(value)` (a field or a parameter that carries JSON as text; `json.decode` reads one),
//! `url.encode(text)` (text made safe as one part of an address, or one value of its query) and `merge(a, b)` (two
//! records as one, the second's fields over the first's).

use std::sync::Arc;

use cel::{Context, ExecutionError, FunctionContext, Value};
use md5::{Digest, Md5};

use crate::functions::{kind, null_given, text};

pub(crate) fn add(ctx: &mut Context<'_, '_>) -> Result<(), cel::DeclarationError> {
    ctx.add_function("md5", md5)?;
    ctx.add_function("json.encode", json_encode)?;
    ctx.add_function("url.encode", url_encode)?;
    ctx.add_function("merge", merge)?;
    ctx.add_function("uuid", uuid)?;
    Ok(())
}

/// `uuid()`: a new random identifier (a version 4 UUID, RFC 9562) each time it is worked out - what a service asks
/// for to tell one request from another. Its bytes are the system's own random ones.
fn uuid(ftx: &FunctionContext) -> Result<Value, ExecutionError> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| ftx.error("the system gave no random bytes"))?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(Value::String(Arc::new(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))))
}

/// `md5(text)`: the MD5 of text (as UTF-8) or bytes, in lowercase hexadecimal. A name a service asks for, not a
/// protection: MD5 hides nothing that can be guessed.
fn md5(ftx: &FunctionContext, v: Value) -> Result<Value, ExecutionError> {
    let digest = match &v {
        Value::String(s) => Md5::digest(s.as_bytes()),
        Value::Bytes(b) => Md5::digest(b.as_slice()),
        Value::Null => return Err(null_given("text")),
        other => return Err(ftx.error(format!("needs text, not {}", kind(other)))),
    };
    Ok(Value::String(Arc::new(
        digest.iter().map(|b| format!("{b:02x}")).collect(),
    )))
}

/// `json.encode(value)`: the value written as JSON text, a record's fields in name order - `null` for null, which
/// JSON can say.
fn json_encode(ftx: &FunctionContext, v: Value) -> Result<Value, ExecutionError> {
    let value =
        crate::convert::from_cel(v).map_err(|e| ftx.error(format!("cannot write it as JSON: {e}")))?;
    text(ftx, value.to_json()).map_err(qualified("json.encode"))
}

/// `url.encode(text)`: every byte but a letter, a digit, `-`, `.`, `_` and `~` written as `%XX` (RFC 3986's
/// unreserved characters stay), so the text is one part of an address's path or one value of its query whatever it
/// holds - a space is `%20`, a `/` is `%2F`.
fn url_encode(ftx: &FunctionContext, v: Value) -> Result<Value, ExecutionError> {
    let given = match &v {
        Value::String(s) => s.clone(),
        Value::Null => return Err(null_given("text")),
        other => {
            return Err(ExecutionError::function_error(
                "url.encode",
                format!(
                    "needs text, not {}: string(...) writes a number as text",
                    kind(other)
                ),
            ));
        }
    };
    let mut out = String::with_capacity(given.len());
    for b in given.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    text(ftx, out).map_err(qualified("url.encode"))
}

/// `merge(a, b)`: one record of both's fields; a field both have is the second's. The fields of a record inside are
/// not merged: the second's record takes the first's place.
fn merge(ftx: &FunctionContext, a: Value, b: Value) -> Result<Value, ExecutionError> {
    match (a, b) {
        (Value::Null, _) | (_, Value::Null) => Err(null_given("a record")),
        (Value::Map(a), Value::Map(b)) => {
            let mut all = (*a.map).clone();
            all.extend(b.map.iter().map(|(k, v)| (k.clone(), v.clone())));
            Ok(Value::Map(cel::objects::Map { map: Arc::new(all) }))
        }
        (a, b) => Err(ftx.error(format!("takes two records, not {} and {}", kind(&a), kind(&b)))),
    }
}

/// An error named by the function's whole name (`url.encode`, not `encode`).
fn qualified(name: &'static str) -> impl Fn(ExecutionError) -> ExecutionError {
    move |e| match e {
        ExecutionError::FunctionError { message, .. } => ExecutionError::function_error(name, &message),
        other => other,
    }
}
