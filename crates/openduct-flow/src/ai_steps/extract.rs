// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! `extract` - named fields pulled out of a text - and an `ai` step with a `schema`: in both, the answer is JSON that
//! must meet the schema.

use serde_json::{Map, Value as Json, json};

use super::sources::{Reading, Unsupported};
use super::{Answered, Call, Did, result, shown};
use crate::apps::put;

/// The kinds of field `extract` takes, and the JSON schema each is.
pub(crate) const FIELD_TYPES: &[&str] = &["string", "number", "integer", "boolean", "date", "list"];

/// One field of an `extract` step, as its `fields` give it.
#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) kind: String,
    pub(crate) description: Option<String>,
    pub(crate) required: bool,
    /// The model copies the number or date as the text prints it, and the step reads it (see [`Written`]).
    pub(crate) as_written: bool,
    /// Worked out by the model (a tax from a rate), not printed: with sources, no quote is expected of it.
    pub(crate) derived: bool,
}

/// What the model is told about a field it copies rather than reads.
const AS_WRITTEN: &str =
    "Copy it exactly as the text prints it, character for character: do not reformat it.";

/// The fields of an `extract` step the model copies as the text prints them (`1.250,00`, `03/04/2026`), which the
/// step then reads itself: in the style and order given, or in those the text's own numbers and dates show. The
/// model's reading of a number is where a slip of a thousand comes from; this takes it out of the path.
#[derive(Debug, Clone, Default)]
pub(crate) struct Written {
    /// Each field's name and type (`number`, `integer` or `date`).
    pub(crate) fields: Vec<(String, String)>,
    pub(crate) number_style: Option<String>,
    pub(crate) date_order: Option<String>,
}

/// A number as printed, read in the style - or, the style not known, read only when both ways of reading it agree.
fn number_as_written(raw: &str, style: Option<&str>) -> Result<rust_decimal::Decimal, String> {
    use openduct_value::written::{COMMA, DOT, read_number};
    match style {
        Some(style) => read_number(raw, style),
        None => match (read_number(raw, DOT), read_number(raw, COMMA)) {
            (Ok(a), Ok(b)) if a == b => Ok(a),
            (Ok(a), Err(_)) | (Err(_), Ok(a)) => Ok(a),
            (Ok(_), Ok(_)) => Err(
                "it reads two ways, and the text's own numbers do not say which: give number_style"
                    .to_owned(),
            ),
            (Err(e), Err(_)) => Err(e),
        },
    }
}

/// A date as printed, as `2026-11-27`: one written year first is taken as it is; otherwise it is read in the order
/// - or, the order not known, only when both orders give the same day or only one gives a date.
fn date_as_written(raw: &str, order: Option<&str>) -> Result<String, String> {
    use openduct_value::written::{DAY_FIRST, MONTH_FIRST, read_date};
    let raw = raw.trim();
    if let Ok(iso) = chrono::NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        return Ok(iso.to_string());
    }
    let date = match order {
        Some(order) => read_date(raw, order)?,
        None => match (read_date(raw, DAY_FIRST), read_date(raw, MONTH_FIRST)) {
            (Ok(a), Ok(b)) if a == b => a,
            (Ok(a), Err(_)) | (Err(_), Ok(a)) => a,
            (Ok(_), Ok(_)) => {
                return Err(
                    "it is one day with the day first and another with the month first, and the text's own dates \
                     do not say which: give date_order"
                        .to_owned(),
                );
            }
            (Err(e), Err(_)) => return Err(e),
        },
    };
    Ok(date.to_string())
}

impl Written {
    /// Reads the copied fields of `answer` in place, each becoming its number or date - or null when it cannot be
    /// read for sure. Gives what goes beside the answer: `raw` (each as printed), `unread` (each that could not
    /// be read, and why) and `read_as` (the style and order used, and where they came from).
    fn read(&self, answer: &mut Json, text: &str) -> Json {
        use openduct_value::written::{date_order, is_order, number_style};
        let found =
            |v: openduct_expr::Value| serde_json::from_str::<Json>(&v.to_json()).unwrap_or(Json::Null);
        let (styles, orders) = (found(number_style(text)), found(date_order(text)));
        let sure = |f: &Json, name: &str| {
            (f["sure"] == true)
                .then(|| f[name].as_str().map(str::to_owned))
                .flatten()
        };
        let style = self.number_style.clone().or_else(|| sure(&styles, "style"));
        let order = self
            .date_order
            .clone()
            .or_else(|| sure(&orders, "order"))
            .filter(|o| is_order(o));
        let from = |given: bool, known: bool| match (given, known) {
            (true, _) => "the step",
            (false, true) => "the text",
            _ => "not known",
        };
        let (mut raw, mut unread) = (Map::new(), Vec::new());
        for (name, kind) in &self.fields {
            let Some(printed) = answer.get(name).and_then(Json::as_str).map(str::to_owned) else {
                continue;
            };
            let read = match kind.as_str() {
                "date" => date_as_written(&printed, order.as_deref()).map(Json::String),
                kind => number_as_written(&printed, style.as_deref()).and_then(|n| {
                    if kind == "integer" && !n.fract().is_zero() {
                        return Err("it is not a whole number".to_owned());
                    }
                    serde_json::from_str::<Json>(&n.normalize().to_string()).map_err(|e| e.to_string())
                }),
            };
            raw.insert(name.clone(), Json::String(printed.clone()));
            let value = read.unwrap_or_else(|why| {
                unread.push(json!({ "field": name, "raw": printed, "why": why }));
                Json::Null
            });
            put(answer, name, value);
        }
        json!({
            "raw": raw,
            "unread": unread,
            "read_as": {
                "number_style": style,
                "number_style_from": from(self.number_style.is_some(), style.is_some()),
                "date_order": order,
                "date_order_from": from(self.date_order.is_some(), order.is_some()),
            },
        })
    }
}

/// The JSON schema of `fields`: a record of them, each one null when the text does not give it - unless required.
pub(crate) fn schema_of(fields: &[Field]) -> Json {
    let mut properties = Map::new();
    for field in fields {
        let mut one = match field.kind.as_str() {
            _ if field.as_written => json!({ "type": "string" }),
            "date" => json!({ "type": "string", "format": "date" }),
            "list" => json!({ "type": "array", "items": { "type": "string" } }),
            other => json!({ "type": other }),
        };
        if !field.required
            && let Some(kind) = one.get("type").cloned()
        {
            put(&mut one, "type", json!([kind, "null"]));
        }
        let about = field
            .description
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty());
        if field.as_written {
            let told = about.map_or_else(|| AS_WRITTEN.to_owned(), |d| format!("{d}. {AS_WRITTEN}"));
            put(&mut one, "description", json!(told));
        } else if let Some(d) = about {
            put(&mut one, "description", json!(d));
        }
        if field.derived {
            put(&mut one, "x-derived", json!(true));
        }
        if field.as_written {
            // What the copied text is read as: a value's quote is held to that, not to the copy.
            put(&mut one, "x-read-as", json!(field.kind));
        }
        properties.insert(field.name.clone(), one);
    }
    let names: Vec<&String> = fields.iter().map(|f| &f.name).collect();
    json!({ "type": "object", "properties": properties, "required": names, "additionalProperties": false })
}

/// Pulls the fields of `schema` out of `text`.
pub(crate) async fn extract(
    call: &Call<'_>,
    text: &str,
    schema: &Json,
    simple: bool,
    written: &Written,
    sources: Option<Unsupported>,
) -> Result<Did, String> {
    let system = format!(
        "Pull the fields of this JSON schema out of the text the user gives:\n{}\nTake every value from the text \
         and invent none{}. Answer with JSON only: one value that meets the schema.{}",
        serde_json::to_string_pretty(schema).unwrap_or_default(),
        if simple {
            "; a field the text does not give is null"
        } else {
            ""
        },
        if sources.is_some() {
            format!(" {}", super::sources::TOLD)
        } else {
            String::new()
        }
    );
    let wrapped = sources.map(|_| super::sources::asked(schema));
    // A field left out is one the text does not give, and one the step does not name is dropped.
    let tidy = |answer: &mut Json| {
        // With sources, the fields are under `values`.
        let answer = if wrapped.is_some() {
            super::sources::tidy(answer);
            match answer.get_mut("values") {
                Some(values) => values,
                None => return,
            }
        } else {
            answer
        };
        if !simple {
            return;
        }
        let Some(properties) = schema.get("properties").and_then(Json::as_object) else {
            return;
        };
        if let Some(fields) = answer.as_object_mut() {
            fields.retain(|k, _| properties.contains_key(k));
            for name in properties.keys() {
                fields.entry(name.clone()).or_insert(Json::Null);
            }
        }
    };
    match call
        .ask_json(
            call.fields(&system, text, true),
            wrapped.as_ref().unwrap_or(schema),
            &tidy,
        )
        .await?
    {
        Answered::Shown(request) => Ok(Did {
            result: shown(json!({ "json": crate::schema::blank(schema) }), request),
            routes: Vec::new(),
        }),
        Answered::Json {
            mut json,
            result: answer,
        } => {
            let quotes = match sources {
                Some(_) => {
                    let quotes = json.get_mut("quotes").map(Json::take).unwrap_or(Json::Null);
                    json = json.get_mut("values").map(Json::take).unwrap_or(Json::Null);
                    Some(quotes)
                }
                None => None,
            };
            let mut fields = json!({});
            if !written.fields.is_empty() {
                fields = written.read(&mut json, text);
            }
            if let (Some(mode), Some(quotes)) = (sources, quotes) {
                // What a quote is looked for in: the step's text, and the text of the documents given with it.
                let documents = crate::ai_media::document_text(&call.given).await;
                let own = (text != super::IN_THE_FILES).then_some(text);
                let all = match (own, documents) {
                    (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
                    (Some(a), None) => Some(a.to_owned()),
                    (None, b) => b,
                };
                let given = Reading {
                    number_style: written.number_style.clone(),
                    date_order: written.date_order.clone(),
                };
                let reading = Reading::of(&given, all.as_deref());
                let checked = super::sources::check(schema, &json, &quotes, all.as_deref(), &reading);
                for (name, value) in super::sources::report(checked, mode, all.is_some())? {
                    put(&mut fields, &name, value);
                }
            }
            put(&mut fields, "json", json);
            Ok(Did {
                result: result(fields, &answer),
                routes: Vec::new(),
            })
        }
    }
}

/// An `ai` step with a `schema`: its own fields, its answer held to the schema; its result the `ai` step's, `json`
/// the answer.
pub(crate) async fn ask(call: &Call<'_>, schema: &Json, sources: Option<Unsupported>) -> Result<Did, String> {
    let plain = schema;
    let wrapped = sources.map(|_| super::sources::asked(plain));
    let schema = wrapped.as_ref().unwrap_or(plain);
    let mut fields = call.fields.clone();
    let system = fields
        .get("system")
        .map(crate::template::as_text)
        .unwrap_or_default();
    let rule = match sources {
        None => format!(
            "Answer with JSON only: one value that meets this JSON schema:\n{}",
            serde_json::to_string_pretty(plain).unwrap_or_default()
        ),
        Some(_) => format!(
            "Answer with JSON only, from this JSON schema:\n{}\n{}",
            serde_json::to_string_pretty(plain).unwrap_or_default(),
            super::sources::TOLD
        ),
    };
    // What a quote is looked for in: what the model was asked, and the text of the documents given with it.
    let prompt = fields.get("prompt").map(crate::template::as_text);
    let said = if system.trim().is_empty() {
        rule
    } else {
        format!("{}\n\n{rule}", system.trim_end())
    };
    fields.insert("system".to_owned(), openduct_expr::Value::text(said.as_str()));
    fields.insert("json".to_owned(), openduct_expr::Value::Bool(true));
    let tidy = |answer: &mut Json| {
        if wrapped.is_some() {
            super::sources::tidy(answer);
        }
    };
    match call.ask_json(fields, schema, &tidy).await? {
        Answered::Shown(request) => Ok(Did {
            result: shown(
                json!({ "text": "(the model's answer, in a real run)", "json": crate::schema::blank(plain) }),
                request,
            ),
            routes: Vec::new(),
        }),
        Answered::Json {
            mut json,
            result: mut answer,
        } => {
            if let Some(mode) = sources {
                let quotes = json.get_mut("quotes").map(Json::take).unwrap_or(Json::Null);
                json = json.get_mut("values").map(Json::take).unwrap_or(Json::Null);
                let documents = crate::ai_media::document_text(&call.given).await;
                let all = match (prompt.filter(|p| !p.trim().is_empty()), documents) {
                    (Some(a), Some(b)) => Some(format!("{a}\n{b}")),
                    (a, b) => a.or(b),
                };
                let reading = Reading::of(&Reading::default(), all.as_deref());
                let checked = super::sources::check(plain, &json, &quotes, all.as_deref(), &reading);
                for (name, value) in super::sources::report(checked, mode, all.is_some())? {
                    put(&mut answer, &name, value);
                }
            }
            put(&mut answer, "json", json);
            Ok(Did {
                result: openduct_expr::Value::from_json(&answer),
                routes: Vec::new(),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_make_a_schema_where_only_the_required_ones_may_not_be_null() {
        let field = |name: &str, kind: &str, required: bool| Field {
            name: name.to_owned(),
            kind: kind.to_owned(),
            description: Some(format!("the {name}")),
            required,
            as_written: false,
            derived: false,
        };
        let schema = schema_of(&[
            field("email", "string", true),
            field("employees", "integer", false),
            field("since", "date", false),
            field("tags", "list", false),
        ]);
        crate::schema::check(&schema).unwrap();
        assert_eq!(
            schema["properties"]["email"],
            json!({ "type": "string", "description": "the email" })
        );
        assert_eq!(
            schema["properties"]["employees"]["type"],
            json!(["integer", "null"])
        );
        assert_eq!(schema["properties"]["since"]["format"], "date");
        assert_eq!(schema["properties"]["tags"]["items"], json!({ "type": "string" }));
        assert_eq!(schema["required"], json!(["email", "employees", "since", "tags"]));
        let ok = json!({ "email": "a@b.example", "employees": null, "since": "2020-01-31", "tags": ["x"] });
        assert_eq!(crate::schema::validate(&schema, &ok), Ok(()));
        let missing = json!({ "email": null, "employees": 4, "since": null, "tags": null });
        assert_eq!(
            crate::schema::validate(&schema, &missing),
            Err(vec!["$.email: string, not null".to_owned()])
        );
    }
}
