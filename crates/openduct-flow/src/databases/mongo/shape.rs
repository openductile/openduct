// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A MongoDB document as a step writes it: a filter, a document, an update or a pipeline - operators (`$gt`, `$set`)
//! written in the step, values worked out in the run (`{{ value.id }}`). A value worked out is data, never an
//! operator: one that holds a `$` name is refused, so what a run is sent cannot change what a filter means. As in
//! MongoDB's Extended JSON, `{"$oid": "..."}` is an object id and `{"$date": "..."}` a date (ISO 8601, or
//! milliseconds since 1970).

use bson::{Bson, DateTime, Document, oid::ObjectId};
use openduct_expr::Env;
use serde_json::Value as Json;

use crate::template::{Template, is_worked_out};

/// How deep a written document, or a value worked out, goes.
const MAX_DEPTH: usize = 40;

/// A document as written in the step.
#[derive(Debug, Clone)]
pub enum Shape {
    /// As written: operators allowed.
    Literal(Json),
    /// Worked out in the run: data alone.
    Formula(Template),
    List(Vec<Shape>),
    Record(Vec<(String, Shape)>),
}

impl Shape {
    /// Reads what a step wrote, a formula wherever `{{ }}` is; `template` reads one as the workflow's other fields.
    pub(crate) fn read(
        source: &Json,
        at: &str,
        template: &dyn Fn(&Json, &str) -> Result<Template, String>,
    ) -> Result<Self, String> {
        read(source, at, template, 0)
    }

    /// Whether it is a document as written (a record), or a formula that will give one.
    pub(crate) fn is_document(&self) -> bool {
        matches!(self, Self::Record(_) | Self::Formula(_)) || matches!(self, Self::Literal(Json::Object(_)))
    }

    /// Whether it names `$` stage `name` anywhere at its top (a pipeline's `$out`, `$merge`).
    pub(crate) fn has_stage(&self, name: &str) -> bool {
        match self {
            Self::List(items) => items.iter().any(|s| match s {
                Self::Record(fields) => fields.iter().any(|(k, _)| k == name),
                Self::Literal(Json::Object(o)) => o.contains_key(name),
                _ => false,
            }),
            Self::Literal(Json::Array(items)) => items
                .iter()
                .any(|s| s.as_object().is_some_and(|o| o.contains_key(name))),
            _ => false,
        }
    }

    /// Its value in the run, as BSON.
    pub(crate) fn render(&self, env: &Env<'_>, at: &str) -> Result<Bson, String> {
        Ok(match self {
            Self::Literal(j) => special(written(j, at, 0)?),
            Self::Formula(t) => {
                let value = t.value(env).map_err(|e| format!("{at}: {e}"))?;
                let json: Json = serde_json::from_str(&value.to_json()).unwrap_or(Json::Null);
                data(&json, at, 0)?
            }
            Self::List(items) => Bson::Array(
                items
                    .iter()
                    .enumerate()
                    .map(|(i, s)| s.render(env, &format!("{at}[{i}]")))
                    .collect::<Result<_, _>>()?,
            ),
            Self::Record(fields) => {
                let mut d = Document::new();
                for (k, s) in fields {
                    d.insert(k.clone(), s.render(env, &format!("{at}.{k}"))?);
                }
                special(Bson::Document(d))
            }
        })
    }

    /// Its value in the run, as a document.
    pub(crate) fn document(&self, env: &Env<'_>, at: &str) -> Result<Document, String> {
        match self.render(env, at)? {
            Bson::Document(d) => Ok(d),
            _ => Err(format!("{at}: a document, as {{status: open}}")),
        }
    }
}

fn read(
    source: &Json,
    at: &str,
    template: &dyn Fn(&Json, &str) -> Result<Template, String>,
    depth: usize,
) -> Result<Shape, String> {
    if depth > MAX_DEPTH {
        return Err(format!("{at}: more than {MAX_DEPTH} levels deep"));
    }
    Ok(match source {
        Json::String(s) if is_worked_out(s) => Shape::Formula(template(source, at)?),
        Json::Array(items) => Shape::List(
            items
                .iter()
                .enumerate()
                .map(|(i, v)| read(v, &format!("{at}[{i}]"), template, depth + 1))
                .collect::<Result<_, _>>()?,
        ),
        Json::Object(fields) => {
            if let Some(k) = fields.keys().find(|k| is_worked_out(k.as_str())) {
                return Err(format!(
                    "{at}: {k:?}: a name is written as it is, never worked out"
                ));
            }
            Shape::Record(
                fields
                    .iter()
                    .map(|(k, v)| Ok((k.clone(), read(v, &format!("{at}.{k}"), template, depth + 1)?)))
                    .collect::<Result<_, String>>()?,
            )
        }
        other => Shape::Literal(other.clone()),
    })
}

fn number(n: &serde_json::Number) -> Bson {
    match (n.as_i64(), n.as_f64()) {
        (Some(i), _) => i32::try_from(i).map_or(Bson::Int64(i), Bson::Int32),
        (None, Some(f)) => Bson::Double(f),
        _ => Bson::Null,
    }
}

/// JSON written in the step, as BSON: operators and all.
fn written(j: &Json, at: &str, depth: usize) -> Result<Bson, String> {
    if depth > MAX_DEPTH {
        return Err(format!("{at}: more than {MAX_DEPTH} levels deep"));
    }
    Ok(match j {
        Json::Null => Bson::Null,
        Json::Bool(b) => Bson::Boolean(*b),
        Json::Number(n) => number(n),
        Json::String(s) => Bson::String(s.clone()),
        Json::Array(items) => Bson::Array(
            items
                .iter()
                .map(|i| written(i, at, depth + 1))
                .collect::<Result<_, _>>()?,
        ),
        Json::Object(fields) => {
            let mut d = Document::new();
            for (k, v) in fields {
                d.insert(k.clone(), special(written(v, at, depth + 1)?));
            }
            Bson::Document(d)
        }
    })
}

/// A value worked out in the run, as BSON: data, with no `$` name anywhere in it.
fn data(j: &Json, at: &str, depth: usize) -> Result<Bson, String> {
    if depth > MAX_DEPTH {
        return Err(format!("{at}: a value more than {MAX_DEPTH} levels deep"));
    }
    if let Json::Object(fields) = j
        && let Some(k) = fields.keys().find(|k| k.starts_with('$'))
    {
        return Err(format!(
            "{at}: a value worked out in the run holds {k:?}: operators are written in the step, values in {{{{ }}}}"
        ));
    }
    Ok(match j {
        Json::Array(items) => Bson::Array(
            items
                .iter()
                .map(|i| data(i, at, depth + 1))
                .collect::<Result<_, _>>()?,
        ),
        Json::Object(fields) => {
            let mut d = Document::new();
            for (k, v) in fields {
                d.insert(k.clone(), data(v, at, depth + 1)?);
            }
            Bson::Document(d)
        }
        other => written(other, at, depth)?,
    })
}

/// `{"$oid": hex}` as an object id, `{"$date": text or number}` as a date; anything else as it is.
fn special(b: Bson) -> Bson {
    let Bson::Document(d) = &b else { return b };
    if d.len() != 1 {
        return b;
    }
    match (d.get("$oid"), d.get("$date")) {
        (Some(Bson::String(hex)), _) => ObjectId::parse_str(hex).map_or(b.clone(), Bson::ObjectId),
        (_, Some(Bson::String(text))) => DateTime::parse_rfc3339_str(text).map_or(b.clone(), Bson::DateTime),
        (_, Some(Bson::Int64(ms))) => Bson::DateTime(DateTime::from_millis(*ms)),
        (_, Some(Bson::Int32(ms))) => Bson::DateTime(DateTime::from_millis(i64::from(*ms))),
        _ => b,
    }
}

/// An answer's BSON as JSON: an object id as its hex, a date as ISO 8601 text, a decimal as its text.
pub(crate) fn answer_json(b: &Bson) -> Json {
    match b {
        Bson::Null | Bson::Undefined => Json::Null,
        Bson::Boolean(v) => Json::Bool(*v),
        Bson::Int32(n) => Json::from(*n),
        Bson::Int64(n) => Json::from(*n),
        Bson::Double(d) => serde_json::Number::from_f64(*d).map_or(Json::Null, Json::Number),
        Bson::String(s) => Json::String(s.clone()),
        Bson::Array(items) => Json::Array(items.iter().map(answer_json).collect()),
        Bson::Document(d) => Json::Object(d.iter().map(|(k, v)| (k.clone(), answer_json(v))).collect()),
        Bson::ObjectId(id) => Json::String(id.to_hex()),
        Bson::DateTime(t) => t
            .try_to_rfc3339_string()
            .map_or_else(|_| Json::from(t.timestamp_millis()), Json::String),
        Bson::Decimal128(d) => Json::String(d.to_string()),
        other => Json::String(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use openduct_expr::Value;
    use serde_json::json;

    use super::*;

    fn template(source: &Json, at: &str) -> Result<Template, String> {
        Template::read(
            source.as_str().unwrap_or_default(),
            openduct_expr::DEFAULT,
            crate::template::Format::Formulas,
        )
        .map_err(|e| format!("{at}: {e}"))
    }

    fn render(written: Json, value: Json) -> Result<Bson, String> {
        let shape = Shape::read(&written, "filter", &template)?;
        let value = Value::from_json(&value);
        shape.render(&Env::of(&value), "filter")
    }

    #[test]
    fn operators_are_written_values_worked_out() {
        let b = render(
            json!({ "status": "open", "total": { "$gt": "{{ value.min }}" }, "tags": { "$in": ["{{ value.tag }}", "eu"] } }),
            json!({ "min": 100, "tag": "vip" }),
        )
        .unwrap();
        assert_eq!(
            b,
            Bson::Document(
                bson::doc! { "status": "open", "total": { "$gt": 100 }, "tags": { "$in": ["vip", "eu"] } }
            )
        );
    }

    #[test]
    fn a_value_never_brings_an_operator() {
        let why = render(
            json!({ "email": "{{ value.email }}" }),
            json!({ "email": { "$ne": null } }),
        )
        .unwrap_err();
        assert!(
            why.contains("\"$ne\"") && why.contains("operators are written in the step"),
            "{why}"
        );
        let deep = render(
            json!({ "a": "{{ value.a }}" }),
            json!({ "a": [{ "b": { "$where": "1" } }] }),
        );
        assert!(deep.is_err());
        assert!(
            render(json!({ "a": "{{ value.a }}" }), json!({ "a": { "b": 1 } })).is_ok(),
            "data is fine"
        );
        assert!(
            render(json!({ "{{ value.k }}": 1 }), json!({}))
                .unwrap_err()
                .contains("never worked out")
        );
    }

    #[test]
    fn object_ids_and_dates_are_their_own_types_both_ways() {
        let hex = "64b7f0c2a1b2c3d4e5f60718";
        let b = render(
            json!({ "_id": { "$oid": "{{ value.id }}" }, "at": { "$gte": { "$date": "2026-12-01T00:00:00Z" } } }),
            json!({ "id": hex }),
        )
        .unwrap();
        let d = b.as_document().unwrap();
        assert_eq!(d.get_object_id("_id").unwrap().to_hex(), hex);
        let at = d.get_document("at").unwrap().get_datetime("$gte").unwrap();
        assert_eq!(answer_json(&Bson::DateTime(*at)), json!("2026-12-01T00:00:00Z"));
        assert_eq!(
            answer_json(&Bson::ObjectId(ObjectId::parse_str(hex).unwrap())),
            json!(hex)
        );
        // Not a valid id: left as written, for MongoDB to say what it makes of it.
        let kept = render(json!({ "_id": { "$oid": "nope" } }), json!({})).unwrap();
        assert!(kept.as_document().unwrap().get_document("_id").is_ok());
    }

    #[test]
    fn numbers_keep_their_kinds_and_depth_is_bounded() {
        let b = render(json!({ "a": 1, "b": 5_000_000_000_i64, "c": 0.5 }), json!({})).unwrap();
        assert_eq!(
            b,
            Bson::Document(bson::doc! { "a": 1_i32, "b": 5_000_000_000_i64, "c": 0.5 })
        );
        let mut deep = json!(1);
        for _ in 0..50 {
            deep = json!({ "a": deep });
        }
        assert!(render(deep, json!({})).unwrap_err().contains("levels deep"));
    }

    #[test]
    fn a_pipeline_that_writes_is_known() {
        let p = Shape::read(
            &json!([{ "$match": { "a": 1 } }, { "$out": "copy" }]),
            "pipeline",
            &template,
        )
        .unwrap();
        assert!(p.has_stage("$out") && !p.has_stage("$merge"));
    }
}
