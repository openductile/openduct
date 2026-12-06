// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An action's request body: what `send` writes (or the step's inputs), as JSON, a form, a multipart form or the
//! bytes as they are, with what the sign-in puts in every body - and a field left empty left out, unless the
//! definition writes it empty on purpose.

use openduct_expr::Value;
use serde_json::Value as Json;

use super::definition::{Action, BodyKind, Override, SignIn};
use super::engine::{plain, render, tree_value};
use crate::model::Tree;

/// The body of `action`'s request, with its content type: none for an action that sends none.
pub(super) fn body(
    action: &Action,
    way: Option<&Override>,
    sign_in: &SignIn,
    names: &[(String, Value)],
    inputs: &Value,
    page: &Value,
) -> Result<Option<(String, Vec<u8>)>, String> {
    // The records `send` writes empty on purpose: sent as they are, where one left empty is left out.
    let mut kept_empty = Vec::new();
    if let Some(written) = way.and_then(|w| w.send.as_ref()).or(action.send.as_ref()) {
        written_empty(written, &mut Vec::new(), &mut kept_empty);
    }
    let send = match (way.and_then(|w| w.send.as_ref()), &action.send) {
        (Some(s), _) | (None, Some(s)) => Some(tree_value(s, names)?),
        // The step's inputs are the body of a method that sends one; WebDAV's MKCOL with a body is refused (415).
        (None, None) if matches!(action.method.as_str(), "POST" | "PUT" | "PATCH") => Some(inputs.clone()),
        (None, None) => None,
    };
    // What the sign-in puts in each body (a key a service takes there), in a JSON record or a form's fields.
    let mut signed_body: Vec<(String, Json)> = Vec::new();
    for (k, t) in &sign_in.body {
        let v = render(t, names)?;
        if !v.is_empty() {
            signed_body.push((k.clone(), Json::String(v)));
        }
    }
    Ok(match (action.body, send) {
        (BodyKind::None, _) | (_, None) => None,
        // messaging: sent as it is - text's bytes, or a run's file (its bytes loaded before it goes).
        (BodyKind::Raw, Some(v)) => Some(match &v {
            Value::Text(t) => ("application/octet-stream".to_owned(), t.as_bytes().to_vec()),
            file if crate::files::is_file(file) => (
                super::follow_ups::FILE_BODY.to_owned(),
                file.to_json().into_bytes(),
            ),
            other => (
                "application/octet-stream".to_owned(),
                other.to_json().into_bytes(),
            ),
        }),
        // A form's parts: named here, the files' bytes read as it goes (see `uploads`).
        (BodyKind::Multipart, Some(v)) => Some((
            super::uploads::MULTIPART_BODY.to_owned(),
            v.to_json().into_bytes(),
        )),
        (BodyKind::Json, Some(v)) => {
            let mut json: Json = serde_json::from_str(&v.to_json()).unwrap_or(Json::Null);
            // A next page's values in the body, for a service that takes them there.
            if let (true, Value::Record(params), Json::Object(fields)) =
                (action.page_in_body, page, &mut json)
            {
                for (k, v) in params.iter() {
                    fields.insert(
                        k.clone(),
                        serde_json::from_str(&v.to_json()).unwrap_or(Json::Null),
                    );
                }
            }
            // A field the action keeps: an empty record when it comes empty (Dify's `inputs: {}`, which it requires).
            for path in &action.keep_empty {
                emptied(&mut json, path);
                kept_empty.push(path.clone());
            }
            without_nulls_but(&mut json, &mut Vec::new(), &kept_empty);
            if let Json::Object(fields) = &mut json {
                fields.extend(signed_body);
            }
            Some(("application/json".to_owned(), json.to_string().into_bytes()))
        }
        (BodyKind::Form, Some(v)) => {
            let mut json: Json = serde_json::from_str(&v.to_json()).unwrap_or(Json::Null);
            // A next page's values among the form's fields, for a service that takes them there.
            if let (true, Value::Record(params), Json::Object(fields)) =
                (action.page_in_body, page, &mut json)
            {
                for (k, v) in params.iter() {
                    fields.insert(
                        k.clone(),
                        serde_json::from_str(&v.to_json()).unwrap_or(Json::Null),
                    );
                }
            }
            if let Json::Object(fields) = &mut json {
                fields.extend(signed_body);
            }
            let mut form = reqwest::Url::parse("http://form/").map_err(|e| e.to_string())?;
            if let Json::Object(fields) = json {
                let mut pairs = form.query_pairs_mut();
                for (k, v) in &fields {
                    match v {
                        Json::Null => {}
                        // A list is one pair for each of its items: `events[]=a&events[]=b`.
                        Json::Array(items) => {
                            for item in items.iter().filter(|i| !i.is_null()) {
                                pairs.append_pair(k, &plain(item));
                            }
                        }
                        v => {
                            pairs.append_pair(k, &plain(v));
                        }
                    }
                }
            }
            Some((
                "application/x-www-form-urlencoded".to_owned(),
                form.query().unwrap_or_default().as_bytes().to_vec(),
            ))
        }
    })
}

/// Where `send` writes a record empty (`{}`): the places a service is meant to be sent one, by their names (and
/// their places in lists) from the top.
fn written_empty(tree: &Tree, at: &mut Vec<String>, found: &mut Vec<Vec<String>>) {
    match tree {
        Tree::Record(fields) if fields.is_empty() => found.push(at.clone()),
        Tree::Literal(Json::Object(fields)) if fields.is_empty() => found.push(at.clone()),
        Tree::Record(fields) => {
            for (name, inner) in fields {
                at.push(name.clone());
                written_empty(inner, at, found);
                at.pop();
            }
        }
        Tree::List(items) => {
            for (i, inner) in items.iter().enumerate() {
                at.push(i.to_string());
                written_empty(inner, at, found);
                at.pop();
            }
        }
        _ => {}
    }
}

/// As [`without_nulls`], but a record the definition writes empty (at one of `kept`) is sent as it is.
fn without_nulls_but(json: &mut Json, at: &mut Vec<String>, kept: &[Vec<String>]) {
    match json {
        Json::Object(fields) => {
            fields.retain(|name, v| {
                at.push(name.clone());
                without_nulls_but(v, at, kept);
                let keep = !v.is_null()
                    && (!matches!(v, Json::Object(o) if o.is_empty()) || kept.iter().any(|k| k == at));
                at.pop();
                keep
            });
        }
        Json::Array(items) => {
            for (i, v) in items.iter_mut().enumerate() {
                at.push(i.to_string());
                without_nulls_but(v, at, kept);
                at.pop();
            }
        }
        _ => {}
    }
}

/// `keep_empty` as the definition writes it, checked: names of fields of a JSON body (`inputs`, or
/// `options.inputs` for one inside another), each one `send` writes when it writes the body.
pub(super) fn keep_empty(written: &[String], action: &Action, at: &str) -> Result<Vec<Vec<String>>, String> {
    if !written.is_empty() && action.body != BodyKind::Json {
        return Err(format!("{at}: only a JSON body keeps a field empty"));
    }
    let mut paths = Vec::new();
    for field in written {
        let path: Vec<String> = field.split('.').map(str::to_owned).collect();
        if path.iter().any(String::is_empty) {
            return Err(format!(
                "{at}: {field:?} is a field's name, or names joined by '.'"
            ));
        }
        if let Some(send) = &action.send
            && !writes(send, &path)
        {
            return Err(format!("{at}: send writes no field {field}"));
        }
        paths.push(path);
    }
    Ok(paths)
}

/// Whether `tree` writes the field at `path`.
fn writes(tree: &Tree, path: &[String]) -> bool {
    match (path.split_first(), tree) {
        (None, _) => true,
        (Some((first, rest)), Tree::Record(fields)) => {
            fields.iter().any(|(k, t)| k == first && writes(t, rest))
        }
        (Some((first, rest)), Tree::Literal(Json::Object(fields))) => {
            rest.is_empty() && fields.contains_key(first.as_str())
        }
        _ => false,
    }
}

/// The field at `path` of `json` as an empty record when it is not there, null or an empty record; the records it
/// is in made too, when the body has none.
fn emptied(json: &mut Json, path: &[String]) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    let Json::Object(fields) = json else {
        return;
    };
    let field = fields.entry(first.clone()).or_insert(Json::Null);
    if rest.is_empty() {
        if field.is_null() {
            *field = Json::Object(serde_json::Map::new());
        }
        return;
    }
    if field.is_null() {
        *field = Json::Object(serde_json::Map::new());
    }
    emptied(field, rest);
}

/// Whether `method` is one an action may name: an HTTP method as the registry writes them - capital letters, and
/// `-` between words (VERSION-CONTROL) - but CONNECT, which opens a tunnel, and TRACE, which echoes the request.
pub(super) fn method_named(method: &str) -> bool {
    !method.is_empty()
        && method.len() <= 20
        && method.starts_with(|c: char| c.is_ascii_uppercase())
        && method.chars().all(|c| c.is_ascii_uppercase() || c == '-')
        && !matches!(method, "CONNECT" | "TRACE")
}
