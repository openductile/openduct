// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The public API's table: requests found as the router finds them, scopes, the description made of it, and - so it
//! cannot drift - the table checked against the routes in the studio's source and the reference in the docs.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::Path;

use hyper::Method;
use serde_json::{Value, json};

use super::*;

#[test]
fn a_request_is_found_part_by_part() {
    let found = |m: Method, p: &str| find(&m, p).map(|r| r.id);
    assert_eq!(found(Method::GET, "/api/workflows"), Some("listWorkflows"));
    assert_eq!(
        found(Method::GET, "/api/workflows/w1/versions"),
        Some("listVersions")
    );
    assert_eq!(
        found(Method::PUT, "/api/workflows/w1/versions/3/name"),
        Some("nameVersion")
    );
    assert_eq!(
        found(Method::PUT, "/api/credentials/mail%20a/tags"),
        Some("tagCredential")
    );
    assert_eq!(found(Method::DELETE, "/api/workflows/w1/versions"), None);
    assert_eq!(found(Method::GET, "/api/workflows/w1/versions/extra"), None);
    assert_eq!(
        found(Method::GET, "/api/workflows//versions"),
        None,
        "a part given is never empty"
    );
    assert_eq!(
        found(Method::POST, "/api/credentials"),
        None,
        "a credential's secret is not public"
    );
    assert_eq!(found(Method::GET, "/api/tokens"), None);
}

#[test]
fn scopes_are_parts_of_the_api_read_or_changed() {
    assert_eq!(asked_scopes(None).unwrap(), None);
    assert_eq!(asked_scopes(Some(&Value::Null)).unwrap(), None);
    assert_eq!(
        asked_scopes(Some(&json!([
            "workflows:read",
            "runs",
            "workflows:read",
            "credentials:read"
        ])))
        .unwrap(),
        Some(vec![
            "workflows:read".to_owned(),
            "runs".to_owned(),
            "credentials:read".to_owned()
        ])
    );
    let refused = |v: Value| asked_scopes(Some(&v)).unwrap_err();
    assert!(refused(json!([])).contains("1 to 10"));
    assert!(refused(json!(["everything"])).contains("of workflows, runs"));
    assert!(refused(json!(["workflows:write"])).contains("workflows:read"));
    assert!(refused(json!(["credentials"])).contains("only read"));
    assert!(refused(json!(["embedding:read"])).contains("nothing to read"));
    assert_eq!(
        asked_scopes(Some(&json!(["embedding"]))).unwrap(),
        Some(vec!["embedding".to_owned()])
    );
    assert!(refused(json!("workflows")).starts_with("scopes"));
    assert!(refused(json!([1])).starts_with("scopes"));
}

#[test]
fn a_token_with_scopes_reaches_only_those() {
    let scopes = |s: &[&str]| s.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let reading = scopes(&["workflows:read"]);
    assert!(reaches(&reading, &Method::GET, "/api/workflows").is_ok());
    assert!(reaches(&reading, &Method::GET, "/api/workflows/w1/compare").is_ok());
    assert!(reaches(&reading, &Method::GET, "/api/openapi.json").is_ok());
    let why = reaches(&reading, &Method::POST, "/api/workflows").unwrap_err();
    assert!(why.contains("the scope workflows"), "{why}");
    assert!(
        reaches(&reading, &Method::GET, "/api/runs")
            .unwrap_err()
            .contains("runs:read")
    );
    assert!(
        reaches(&reading, &Method::GET, "/api/audit")
            .unwrap_err()
            .contains("public API")
    );
    assert!(
        reaches(&reading, &Method::POST, "/api/credentials").is_err(),
        "nor what is not public, whatever its scope"
    );
    let changing = scopes(&["workflows", "folders"]);
    assert!(
        reaches(&changing, &Method::GET, "/api/workflows/w1").is_ok(),
        "changing reads too"
    );
    assert!(reaches(&changing, &Method::PUT, "/api/workflows/w1").is_ok());
    assert!(reaches(&changing, &Method::DELETE, "/api/tags/eu").is_ok());
    assert!(
        reaches(&changing, &Method::POST, "/api/workflows/w1/run").is_err(),
        "a run is of runs"
    );
}

/// Every `$ref` in a value.
fn refs(value: &Value, into: &mut BTreeSet<String>) {
    match value {
        Value::Object(fields) => {
            if let Some(Value::String(r)) = fields.get("$ref") {
                into.insert(r.clone());
            }
            fields.values().for_each(|v| refs(v, into));
        }
        Value::Array(items) => items.iter().for_each(|v| refs(v, into)),
        _ => {}
    }
}

#[test]
fn the_description_is_whole() {
    let d = description();
    assert_eq!(d["openapi"], "3.1.0");
    assert_eq!(d["info"]["version"], VERSION);
    let mut ids = BTreeSet::new();
    let mut count = 0;
    for (path, methods) in d["paths"].as_object().unwrap() {
        for (method, op) in methods.as_object().unwrap() {
            count += 1;
            assert!(
                ids.insert(op["operationId"].as_str().unwrap().to_owned()),
                "{method} {path}: one name each"
            );
            let given: BTreeSet<&str> = op["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|p| p["in"] == "path")
                .map(|p| p["name"].as_str().unwrap())
                .collect();
            let in_path: BTreeSet<&str> = path
                .split('/')
                .filter_map(|p| p.strip_prefix('{').and_then(|p| p.strip_suffix('}')))
                .collect();
            assert_eq!(
                given, in_path,
                "{method} {path}: every part of its path described"
            );
            let scope = op["security"][0]["token"][0].as_str().unwrap();
            assert!(
                d["x-openduct-scopes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|s| s["scope"] == scope),
                "{method} {path}: {scope} is a scope"
            );
            assert!(
                op["responses"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .any(|k| k.starts_with('2'))
            );
        }
    }
    assert_eq!(count, PUBLIC.len(), "each request once");
    let mut all = BTreeSet::new();
    refs(d, &mut all);
    for r in all {
        let name = r.rsplit('/').next().unwrap();
        let kind = if r.contains("/responses/") {
            "responses"
        } else {
            "schemas"
        };
        assert!(d["components"][kind].get(name).is_some(), "{r} is described");
    }
}

/// A route as the studio's source writes it: `GET /api/workflows/{}/versions`, a part given as `{}`.
fn route_of(method: &str, path: &str) -> String {
    let parts: Vec<&str> = path
        .trim_matches('/')
        .split('/')
        .map(|p| if p.starts_with('{') { "{}" } else { p })
        .collect();
    format!("{method} /{}", parts.join("/"))
}

/// Every route in a file of the studio's source: `(&Method::GET, "/api/x")` and `(&Method::GET, ["api", "x", id])`.
fn routes_in(source: &str, into: &mut BTreeSet<String>) {
    let mut rest = source;
    while let Some(at) = rest.find("(&Method::") {
        rest = &rest[at + "(&Method::".len()..];
        let method: String = rest.chars().take_while(char::is_ascii_uppercase).collect();
        let after = rest[method.len()..].trim_start();
        let Some(after) = after.strip_prefix(',') else {
            continue;
        };
        let after = after.trim_start();
        // An arm of a router's match: `=> ...` after it, not a request a test makes.
        let arm = |tail: &str| {
            tail.strip_prefix(')')
                .is_some_and(|t| t.trim_start().starts_with("=>"))
        };
        if let Some(quoted) = after.strip_prefix('"') {
            if let Some(end) = quoted.find('"')
                && arm(&quoted[end + 1..])
            {
                into.insert(route_of(&method, &quoted[..end]));
            }
        } else if let Some(listed) = after.strip_prefix('[')
            && let Some(end) = listed.find(']')
            && arm(&listed[end + 1..])
        {
            let parts: Vec<String> = listed[..end]
                .split(',')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(|p| {
                    p.strip_prefix('"')
                        .and_then(|p| p.strip_suffix('"'))
                        .map_or_else(|| "{}".to_owned(), str::to_owned)
                })
                .collect();
            if !parts.iter().any(|p| p.contains("..")) {
                into.insert(format!("{method} /{}", parts.join("/")));
            }
        }
    }
}

fn sources(dir: &Path, into: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("public_api/tests.rs") {
            routes_in(&std::fs::read_to_string(&path).unwrap(), into);
        }
    }
}

/// The parts of the studio's API the public one is made of: the second part of a path.
const AREAS: &[&str] = &[
    "workflows",
    "runs",
    "credentials",
    "credential-kinds",
    "variables",
    "folders",
    "tags",
    "dependencies",
    "check",
    "embed",
];

#[test]
fn the_description_is_the_studio_s_own_routes_both_ways() {
    let mut routed = BTreeSet::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut routed);
    assert!(routed.contains("GET /api/workflows/{}/versions") && routed.contains("GET /api/variables"));
    let described: BTreeSet<String> = PUBLIC
        .iter()
        .map(|r| route_of(r.method, r.path))
        .chain(NOT_PUBLIC.iter().map(|(m, p, _)| route_of(m, p)))
        .collect();
    for d in &described {
        assert!(
            routed.contains(d),
            "{d} is in the public API's table, but the studio routes no such request"
        );
    }
    for r in &routed {
        let area = r.split('/').nth(2).unwrap_or_default();
        if r.split(' ').nth(1).is_some_and(|p| p.starts_with("/api/")) && AREAS.contains(&area) {
            assert!(
                described.contains(r),
                "{r} is a request of the studio in a part of the public API: add it to PUBLIC (public_api/mod.rs) \
                 or to NOT_PUBLIC, saying why"
            );
        }
    }
}

/// The reference's table of requests, as docs/api.md has it.
fn reference() -> String {
    let mut out = String::from("| Request | Scope | Role | What it does |\n|---|---|---|---|\n");
    for area in Area::ALL {
        for r in PUBLIC.iter().filter(|r| r.area == area) {
            let role = match r.role {
                Role::Viewer => "viewer",
                Role::Editor => "editor",
                Role::Admin => "admin",
            };
            out.push_str(&format!(
                "| `{} {}` | `{}` | {role} | {} |\n",
                r.method,
                r.path,
                r.scope(),
                r.summary
            ));
        }
    }
    out
}

#[test]
fn the_docs_list_every_request() {
    let docs =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/api.md")).unwrap();
    // The table under "## Requests": from its header row to the first line that is not one of its rows.
    let header = "| Request | Scope | Role | What it does |\n";
    let shown = docs.find(header).map_or("", |start| {
        let table = &docs[start..];
        let mut end = 0;
        for line in table.split_inclusive('\n') {
            if !line.starts_with('|') {
                break;
            }
            end += line.len();
        }
        &table[..end]
    });
    assert_eq!(
        shown,
        reference(),
        "docs/api.md's table of requests (under \"## Requests\") should be:\n{}",
        reference()
    );
}
