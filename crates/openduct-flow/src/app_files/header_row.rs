// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Rows by their columns' names (`header_row:` on an action). A service that keeps a row as a list of cells in its
//! columns' order - a spreadsheet's sheet, a workbook's table - is given a record of column names instead: the header
//! row is read first, and the record is put in its order. A column moved in the sheet then moves the value with it,
//! where a list written in order would land under the wrong heading with no error.
//!
//! A column is matched by its name exactly, else ignoring case and the spaces around it; a name the header does not
//! have is refused, naming it and the columns there are. A column the record does not name is null: left as it is
//! by a write that skips nulls (Google's), blank in a new row. A blank header cell is `column_<n>`, as the trigger
//! that reads rows by the header names it. A sheet with no header row gets one made of the record's names, in the
//! record's order. With `key:`, the rows read are searched for the first whose cell in that column is the record's
//! value (ignoring case and spaces, as a spreadsheet's own lookup does), and `found:` is sent in place of the
//! action's own request when one is: update the row, else add it.
//!
//! The requests after the read see it all as `input.header`: `columns`, `cells` (the record's values in the
//! columns' order), `made` (the header row was made), and with a key `row_number` (counting the header as 1; null
//! when no row has the key) and `matches`.

use openduct_expr::{Record, Value};
use serde::Deserialize;
use serde_json::{Map, Value as Json};

use super::definition::{Action, AppDef, Input};

/// The name the requests after the read see what it found under: `input.header`.
pub const NAME: &str = "header";

/// An action's rows by column names: how the header is read, which input holds the record, and how a row is found.
#[derive(Debug)]
pub struct HeaderRow {
    /// The request that reads the rows, the header row first: its result is the rows, each a list of cells.
    pub read: Action,
    /// The input holding the record of column names and values.
    pub record: String,
    /// The input naming the column a row is found by.
    pub key: Option<String>,
    /// The request sent in place of the action's own when a row has the key.
    pub found: Option<Action>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeaderRowFile {
    read: Json,
    #[serde(default)]
    record: Option<String>,
    #[serde(default)]
    key: Option<String>,
    #[serde(default)]
    found: Option<Json>,
}

/// What an action's definition says under `header_row:`, checked against its inputs.
pub(super) fn read(
    json: Option<&Json>,
    at: &str,
    (label, write): (&str, bool),
    inputs: &[Input],
    sign_ins: &[String],
    format: crate::template::Format,
) -> Result<Option<HeaderRow>, String> {
    let Some(json) = json else {
        return Ok(None);
    };
    let at = format!("{at}.header_row");
    let file: HeaderRowFile = serde_json::from_value(json.clone()).map_err(|e| format!("{at}: {e}"))?;
    if inputs.iter().any(|i| i.name == NAME) {
        return Err(format!(
            "{at}: the requests after the read see what it found as input.{NAME}, so no input is called {NAME}"
        ));
    }
    let record = file.record.unwrap_or_else(|| "row".to_owned());
    if !inputs.iter().any(|i| i.name == record && i.kind == "record") {
        return Err(format!(
            "{at}.record: {record} is an input of kind record, the column names and their values"
        ));
    }
    if let Some(key) = &file.key
        && !inputs.iter().any(|i| &i.name == key)
    {
        return Err(format!(
            "{at}.key: {key} is an input, the name of the column a row is found by"
        ));
    }
    if file.found.is_some() && file.key.is_none() {
        return Err(format!(
            "{at}.found: sent when a row has the key, so it needs key"
        ));
    }
    let request = |json: &Json, here: &str, write: bool| -> Result<Action, String> {
        let Json::Object(fields) = json else {
            return Err(format!("{here}: a request, written as an action is"));
        };
        if let Some(k) = [
            "label",
            "inputs",
            "then",
            "items",
            "next",
            "by",
            "mcp",
            "write",
            "header_row",
            "base_url",
        ]
        .iter()
        .find(|k| fields.contains_key(**k))
        {
            return Err(format!(
                "{here}.{k}: a request of the action's, taking its inputs and giving one answer"
            ));
        }
        let mut own: Map<String, Json> = fields.clone();
        own.insert("label".to_owned(), Json::String(label.to_owned()));
        own.insert("write".to_owned(), Json::Bool(write));
        super::definition::action_of(&Json::Object(own), here, sign_ins, format)
    };
    Ok(Some(HeaderRow {
        read: request(&file.read, &format!("{at}.read"), false)?,
        found: file
            .found
            .as_ref()
            .map(|f| request(f, &format!("{at}.found"), write))
            .transpose()?,
        record,
        key: file.key,
    }))
}

impl HeaderRow {
    /// The request sent after the read: `found` when a row has the key, else the action's own.
    #[must_use]
    pub fn chosen<'a>(&'a self, action: &'a Action, inputs: &Value) -> &'a Action {
        let found = match inputs {
            Value::Record(r) => match r.get(NAME) {
                Some(Value::Record(h)) => !matches!(h.get("row_number"), None | Some(Value::Null)),
                _ => false,
            },
            _ => false,
        };
        match &self.found {
            Some(f) if found => f,
            _ => action,
        }
    }
}

/// The step's inputs with what the read found (`input.header`), given the rows it read (`rows`, header first): or why
/// the record cannot be written, in plain words naming the app.
pub fn given(app: &AppDef, h: &HeaderRow, inputs: &Value, rows: &Value) -> Result<Value, String> {
    let found = header(h, inputs, rows).map_err(|e| format!("{}: {e}", app.name))?;
    let mut record = match inputs {
        Value::Record(r) => (**r).clone(),
        _ => Record::new(),
    };
    record.insert(NAME.to_owned(), found);
    Ok(Value::record(record))
}

/// A cell or a name as it is compared: its text, without the spaces around it, in lowercase.
fn loose(text: &str) -> String {
    text.trim().to_lowercase()
}

/// Where `name` is among `columns`: exactly, else ignoring case and the spaces around it.
fn place(columns: &[String], name: &str) -> Option<usize> {
    columns
        .iter()
        .position(|c| c == name)
        .or_else(|| columns.iter().position(|c| loose(c) == loose(name)))
}

fn unknown(what: &str, name: &str, columns: &[String]) -> String {
    format!(
        "{what} names a column the header row does not have: \"{name}\" (its columns: {})",
        columns.join(", ")
    )
}

/// What the read found: the columns, the record's values in their order, whether the header was made, and with a
/// key the row that has it.
pub(super) fn header(h: &HeaderRow, inputs: &Value, rows: &Value) -> Result<Value, String> {
    let input = |name: &str| match inputs {
        Value::Record(r) => r.get(name).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let Value::Record(given) = input(&h.record) else {
        return Err(format!(
            "{}: a record of column names and their values, such as {{\"Email\": \"...\"}}",
            h.record
        ));
    };
    if given.is_empty() {
        return Err(format!("{}: names no column", h.record));
    }
    let rows: Vec<Value> = match rows {
        Value::List(l) => l.to_vec(),
        Value::Null => Vec::new(),
        _ => return Err("the rows read are not a list of rows".to_owned()),
    };
    let row_cells = |row: Option<&Value>| -> Vec<String> {
        match row {
            Some(Value::List(cells)) => cells.iter().map(crate::template::as_text).collect(),
            _ => Vec::new(),
        }
    };
    let read = row_cells(rows.first());
    let made = read.iter().all(|c| c.trim().is_empty());
    // A blank header cell is named as the trigger reading rows by the header names it.
    let columns: Vec<String> = if made {
        given.keys().cloned().collect()
    } else {
        read.iter()
            .enumerate()
            .map(|(i, c)| match c.trim() {
                "" => format!("column_{}", i + 1),
                _ => c.clone(),
            })
            .collect()
    };
    let mut cells = vec![Value::Null; columns.len()];
    let mut named: Vec<Option<&String>> = vec![None; columns.len()];
    for (name, value) in given.iter() {
        let at = place(&columns, name).ok_or_else(|| unknown(&h.record, name, &columns))?;
        if let Some(Some(before)) = named.get(at) {
            let column = columns.get(at).map_or("", String::as_str);
            return Err(format!(
                "{} names the column {column} twice: as \"{before}\" and as \"{name}\"",
                h.record
            ));
        }
        if let (Some(slot), Some(n)) = (cells.get_mut(at), named.get_mut(at)) {
            *slot = value.clone();
            *n = Some(name);
        }
    }
    let mut out = Record::new();
    out.insert(
        "columns".to_owned(),
        Value::list(columns.iter().map(|c| Value::text(c.as_str())).collect()),
    );
    out.insert("cells".to_owned(), Value::list(cells.clone()));
    out.insert("made".to_owned(), Value::Bool(made));
    if let Some(key) = &h.key {
        let column = crate::template::as_text(&input(key));
        if column.trim().is_empty() {
            return Err(format!(
                "{key}: the name of the column a row is found by came empty"
            ));
        }
        let at = place(&columns, &column).ok_or_else(|| unknown(key, &column, &columns))?;
        let wanted = cells.get(at).map(crate::template::as_text).unwrap_or_default();
        if loose(&wanted).is_empty() {
            return Err(format!(
                "{}: has no value for {column}, the column a row is found by",
                h.record
            ));
        }
        let mut found = rows
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, row)| {
                row_cells(Some(row))
                    .get(at)
                    .is_some_and(|c| loose(c) == loose(&wanted))
            })
            .map(|(i, _)| i + 1);
        let first = found.next();
        let matches = first.map_or(0, |_| 1 + found.count());
        out.insert(
            "row_number".to_owned(),
            first.map_or(Value::Null, |n| Value::number(n.into())),
        );
        out.insert("matches".to_owned(), Value::number(matches.into()));
    }
    Ok(Value::record(out))
}

/// The first request an action sends: the header read when it reads one - after the action's own inputs are checked,
/// as its own request's would be - else its own request.
pub fn first_request(
    app: &AppDef,
    action: &Action,
    credential: &crate::apps::Credential,
    inputs: &Value,
) -> Result<crate::run::HttpRequest, String> {
    first_request_at(app, action, credential, inputs, chrono::Utc::now())
}

/// [`first_request`], made at `now` (a recording's own time).
pub(super) fn first_request_at(
    app: &AppDef,
    action: &Action,
    credential: &crate::apps::Credential,
    inputs: &Value,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<crate::run::HttpRequest, String> {
    let Some(h) = &action.header_row else {
        return super::engine::request_at(app, action, credential, inputs, &Value::Null, now);
    };
    let sign_in = super::engine::sign_in_of(app, credential)?;
    let inputs = super::refuse::before_sending(app, action, &sign_in.id, inputs)?;
    super::engine::request_at(app, &h.read, credential, &inputs, &Value::Null, now)
}
