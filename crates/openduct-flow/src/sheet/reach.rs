// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The steps of a workflow that reach outside it, read from its file without running it: which service each one
//! talks to, through which credential, and which fields its settings name.
//!
//! **Fields** are the paths between a setting's `{{` and `}}` (`value.email`, `steps.lead.json.name`). A field
//! **looks personal** by its name alone, or because the trigger's form declares it an e-mail address or a phone
//! number: nothing is run and no content is looked at, so the same file always reads the same.

use std::collections::BTreeSet;

use serde_json::Value as Json;

use super::steps::{Seen, app, asks_a_model, does};

/// One step that reaches outside.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Reach {
    pub step: String,
    /// What it reaches, by kind: `app`, `model`, `http`, `email`, `database`, `storage`, `server`, `other`.
    pub kind: &'static str,
    /// The service in plain words: an app's name, an address's host, "a model".
    pub service: String,
    /// The hosts it talks to, where the file or the app's definition names them.
    pub hosts: Vec<String>,
    /// What the step does there.
    pub does: String,
    /// The credential it signs in with, by name.
    pub credential: Option<String>,
    /// The model it asks, where it names one.
    pub model: Option<String>,
    /// The fields its settings name, in the order of their names.
    pub fields: Vec<Field>,
}

/// A field a step's settings name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
pub struct Field {
    pub path: String,
    /// It looks personal: by its name, or by what the trigger's form says it is.
    pub personal: bool,
}

/// Words in a field's name that mark it personal.
const PERSONAL: &[&str] = &[
    "email",
    "phone",
    "mobile",
    "telephone",
    "address",
    "street",
    "postcode",
    "zip",
    "birth",
    "birthday",
    "birthdate",
    "dob",
    "ssn",
    "passport",
    "iban",
    "salary",
    "patient",
    "diagnosis",
    "medication",
    "prescription",
    "allergy",
    "allergies",
    "symptom",
    "symptoms",
    "health",
    "medical",
];
/// A person's name, as a field is called.
const NAMES: &[&str] = &[
    "first_name",
    "last_name",
    "full_name",
    "given_name",
    "family_name",
    "surname",
    "customer_name",
    "contact_name",
    "patient_name",
];

/// Whether a field looks personal by its name. `name` alone counts only for a field of what started the run: a
/// step's `name` is most often a thing's.
pub(super) fn personal(path: &str) -> bool {
    let from_step = path.starts_with("steps.");
    path.split('.').any(|part| {
        let part = part.to_ascii_lowercase();
        NAMES.contains(&part.as_str())
            || (part == "name" && !from_step)
            || part.split('_').any(|word| PERSONAL.contains(&word))
    })
}

/// The fields of the trigger's form that are declared an e-mail address or a phone number.
pub(super) fn declared_personal(definition: &Json) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut forms: Vec<&Json> = definition
        .get("trigger")
        .and_then(|t| t.get("form"))
        .into_iter()
        .collect();
    if let Some(list) = definition.get("triggers").and_then(Json::as_array) {
        forms.extend(list.iter().filter_map(|t| t.get("form")));
    }
    for form in forms {
        for field in form.get("fields").and_then(Json::as_array).into_iter().flatten() {
            let kind = field.get("type").and_then(Json::as_str).unwrap_or_default();
            if let Some(name) = field.get("name").and_then(Json::as_str)
                && matches!(kind, "email" | "phone" | "tel")
            {
                out.insert(name.to_owned());
            }
        }
    }
    out
}

/// The paths a formula names: runs of letters, digits, `_` and `.` that are not a function's name, a text, a number
/// or a keyword. A path whose first part starts with a capital is a formula's own word, not a field.
pub(super) fn paths_in(formula: &str, into: &mut BTreeSet<String>) {
    let mut chars = formula.chars().peekable();
    // The character before the one being read: a path that follows a `.` is a field of what a function gave.
    let mut before = ' ';
    while let Some(c) = chars.next() {
        if c == '"' || c == '\'' {
            for inside in chars.by_ref() {
                if inside == c {
                    break;
                }
            }
        } else if c.is_ascii_alphabetic() || c == '_' {
            let mut path = String::from(c);
            while let Some(next) = chars.next_if(|n| n.is_ascii_alphanumeric() || *n == '_' || *n == '.') {
                path.push(next);
            }
            let path = path.trim_end_matches('.');
            while chars.next_if(|n| n.is_whitespace()).is_some() {}
            let called = chars.peek() == Some(&'(');
            let first = path.split('.').next().unwrap_or_default();
            let own_word = first.starts_with(|c: char| c.is_ascii_uppercase())
                || matches!(first, "true" | "false" | "null" | "credential" | "links");
            // `First(steps.found).id` reads a field of what a function gave: not a path of its own.
            if !called && !own_word && before != '.' {
                into.insert(path.to_owned());
            }
        } else if c.is_ascii_digit() {
            // A number's digits and its decimal point are skipped whole, so `1.e` is never read as a path.
            while chars
                .next_if(|n| n.is_ascii_alphanumeric() || *n == '.')
                .is_some()
            {}
        }
        before = c;
    }
}

/// The paths named between `{{` and `}}` anywhere in `value`: its texts, and those of its lists and records.
pub(super) fn paths_of(value: &Json, into: &mut BTreeSet<String>) {
    match value {
        Json::String(text) => {
            let mut rest = text.as_str();
            while let Some(open) = rest.find("{{") {
                let after = &rest[open + 2..];
                let Some(close) = after.find("}}") else {
                    break;
                };
                paths_in(&after[..close], into);
                rest = &after[close + 2..];
            }
        }
        Json::Array(items) => items.iter().for_each(|v| paths_of(v, into)),
        Json::Object(fields) => fields.values().for_each(|v| paths_of(v, into)),
        _ => {}
    }
}

/// The host a written address names, when it is written out rather than worked out in the run.
pub(super) fn host_of(url: &str) -> Option<String> {
    let rest = url
        .trim()
        .strip_prefix("https://")
        .or_else(|| url.trim().strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    (!host.is_empty() && !host.contains("{{")).then(|| host.to_owned())
}

/// What `seen` reaches, when it reaches outside the workflow's own data.
pub(super) fn of(seen: &Seen<'_>, declared: &BTreeSet<String>) -> Option<Reach> {
    let text = |key: &str| seen.body.get(key).and_then(Json::as_str).map(str::to_owned);
    let url_host = || text("url").as_deref().and_then(host_of);
    let (kind, service, hosts): (&'static str, String, Vec<String>) = if let Some(app) = app(seen.kind) {
        let hosts = if app.hosts.is_empty() {
            host_of(&app.base_url).into_iter().collect()
        } else {
            app.hosts.clone()
        };
        ("app", app.name.clone(), hosts)
    } else if asks_a_model(seen.kind) {
        ("model", "a model".to_owned(), Vec::new())
    } else {
        match seen.kind {
            "http" | "web" | "browser" => {
                let host = url_host();
                let service = host
                    .clone()
                    .unwrap_or_else(|| "an address worked out in the run".to_owned());
                ("http", service, host.into_iter().collect())
            }
            "email" => ("email", "a mail server (SMTP)".to_owned(), Vec::new()),
            "mailbox" => ("email", "a mailbox (IMAP)".to_owned(), Vec::new()),
            "postgres" => ("database", "a PostgreSQL database".to_owned(), Vec::new()),
            "mysql" => ("database", "a MySQL database".to_owned(), Vec::new()),
            "sqlserver" => ("database", "a SQL Server database".to_owned(), Vec::new()),
            "mongodb" => ("database", "a MongoDB database".to_owned(), Vec::new()),
            "redis" => ("database", "a Redis server".to_owned(), Vec::new()),
            "vector_store" => ("database", "a vector store".to_owned(), Vec::new()),
            "ldap" => ("server", "a directory (LDAP)".to_owned(), Vec::new()),
            "ssh" => ("server", "a server over SSH".to_owned(), Vec::new()),
            "mcp" => ("server", "an MCP server".to_owned(), Vec::new()),
            "device_connect" => ("server", "a device".to_owned(), Vec::new()),
            "storage" => ("storage", "file storage".to_owned(), Vec::new()),
            _ => return None,
        }
    };
    let mut paths = BTreeSet::new();
    paths_of(seen.body, &mut paths);
    let fields = paths
        .into_iter()
        .map(|path| {
            let own = path.strip_prefix("value.").unwrap_or(&path);
            Field {
                personal: personal(&path) || declared.contains(own),
                path,
            }
        })
        .collect();
    Some(Reach {
        step: seen.name.clone(),
        kind,
        service,
        hosts,
        does: does(seen),
        credential: text("credential").filter(|c| !c.contains("{{")),
        model: text("model").filter(|_| kind == "model"),
        fields,
    })
}

/// Every step of `definition` that reaches outside, in the file's order.
pub fn reaches(definition: &Json) -> Vec<Reach> {
    let declared = declared_personal(definition);
    let mut out = Vec::new();
    let steps = definition
        .get("steps")
        .and_then(Json::as_array)
        .map_or(&[][..], Vec::as_slice);
    super::steps::each(steps, &mut |seen| out.extend(of(seen, &declared)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(formula: &str) -> Vec<String> {
        let mut out = BTreeSet::new();
        paths_in(formula, &mut out);
        out.into_iter().collect()
    }

    #[test]
    fn a_formulas_paths_are_its_fields_not_its_functions_or_texts() {
        assert_eq!(
            paths(
                "If(IsBlank(value.email), \"none: a.b\", steps.lead.json.name & \" \" & order_number) + 1.5"
            ),
            ["order_number", "steps.lead.json.name", "value.email"]
        );
        assert_eq!(
            paths("Concat(steps.lines, Value, Char(10)) & credential.shop & links.decide"),
            ["steps.lines"]
        );
        assert_eq!(
            paths("First(steps.found).id & rows[0].email"),
            ["rows", "steps.found"]
        );
    }

    #[test]
    fn a_field_looks_personal_by_its_name() {
        for path in [
            "value.email",
            "email",
            "steps.lead.json.work_email",
            "value.name",
            "steps.crm.first_name",
            "value.home_address.city",
            "value.date_of_birth",
            "steps.form.allergies",
        ] {
            assert!(personal(path), "{path}");
        }
        for path in [
            "steps.order.name",
            "value.amount",
            "steps.settings.shop_name",
            "value.emailed",
            "value.file_name",
        ] {
            assert!(!personal(path), "{path}");
        }
    }

    #[test]
    fn an_address_written_out_names_its_host() {
        assert_eq!(
            host_of("https://api.example.com/v1/x?y=1").as_deref(),
            Some("api.example.com")
        );
        assert_eq!(host_of("http://10.0.0.5:8080").as_deref(), Some("10.0.0.5:8080"));
        assert_eq!(host_of("{{ steps.settings.url }}"), None);
        assert_eq!(host_of("https://{{ credential.shop }}.example.com/x"), None);
    }
}
