// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Apps defined by files: `apps/<id>/app.yaml` - data, not code - run by one engine. A workflow step names the app
//! (`stripe: {action: create_customer, credential: shop, email: ...}`); the engine builds the request from the app's
//! definition, the credential and the step's inputs, sends it through the workflow's effects (so the private-network
//! rule and previews hold as for any HTTP step), and reads the answer. The apps OpenDuct comes with are built in; a
//! folder of one's own adds more ([`add_dir`]).

pub(crate) mod again;
mod aws_sign; // a sign-in that signs each request for AWS (Signature Version 4)
#[cfg(test)]
mod aws_tests; // a sign-in to AWS
mod body; // an action's request body
#[cfg(test)]
mod credential_tests; // what an app's text reads of a credential
pub mod custom; // app generator: the apps a workspace adds itself
mod definition;
mod digests; // webhook checks: HMAC-MD5 and plain digests
mod engine;
mod examples; // test runs
pub(crate) mod follow_ups; // messaging
pub mod generate; // app generator: apps made from an API description or an MCP server
pub mod header_row; // rows by column names
#[cfg(test)]
mod header_row_tests;
pub mod hook; // app triggers
mod http_sign; // an HTTP step with an app's credential
mod jwt; // a signed token a sign-in makes itself
#[cfg(test)]
mod jwt_tests;
mod keys; // the header a service honours a request's key in
mod login; // a token asked for with a name and a password
pub(crate) mod mcp_action; // app generator
mod none_found; // a refusal that means a list is empty
pub mod oauth;
pub(crate) mod one_line; // an input its service reads as one line
pub mod poll; // app triggers
pub mod quality; // app generator
pub(crate) mod query; // lists and records in an action's query
mod reads; // the names an expression may read where it is
pub mod recorded;
mod recorded_triggers; // app triggers
mod refuse; // what an action refuses before anything is sent
mod request_sign; // a signature of each request's query
#[cfg(test)]
mod request_tests;
mod sign_in_def; // an app's sign-ins as the definition writes them
#[cfg(test)]
mod sign_in_tests;
#[cfg(test)]
mod sign_tests; // the signatures a delivery is checked against
mod signature_def; // a webhook's signature as the definition writes it
#[cfg(test)]
mod signature_tests;
mod signatures; // webhook checks: keys and signed tokens
mod signing; // app triggers: a delivery's signature, checked
#[cfg(test)]
mod trigger_tests; // app triggers
pub mod triggers; // app triggers
pub(crate) mod uploads; // files in an action's request and answer
mod xml_answer; // an answer in XML, read into records

use std::sync::RwLock;

pub(crate) use definition::host_matches; // the send guard: a messaging service's hosts
pub use definition::{Action, AppDef, BodyKind, Field, Grant, Input, OAuth2, SignIn, TOKEN_FIELDS, Wait};
pub use engine::{Answer, answer, request};
pub use examples::example; // test runs
pub(crate) use http_sign::sign_http;
pub use jwt::Jwt;
pub use keys::KeyHeader;

mod built_in {
    include!(concat!(env!("OUT_DIR"), "/apps.rs"));
}

/// Step kinds that are not apps: an app may not take their names.
const STEPS: &[&str] = &[
    "set",
    "where",
    "if",
    "for_each",
    "http",
    "lookup",
    "postgres",
    "javascript",
    "python",
    "email",
    "switch",
    "merge",
    "list",
    "group",
    "respond",
    "run_workflow",
    "datetime",
    "topic",
    "wait",
    "stop",
    "ai",
    "embed",
    // more AI steps
    "classify",
    "extract",
    "summarise",
    "sentiment",
    "split_text",    // retrieval
    "vector_store",  // retrieval
    "ask_documents", // retrieval
    // The other steps added beside them: no app may take a step's name.
    "agent",
    "mcp",
    "form",
    "approval",
    "table",
    "state",
    "extract_file",
    "convert",
    "file_details",
    "picture",
    "read_einvoice",
    "intake",
    "mysql",     // sql databases
    "sqlserver", // sql databases
];
/// Credential kinds that are not apps': no app's sign-in may take their names.
const CREDENTIALS: &[&str] = &[
    "bearer",
    "header",
    "basic",
    "ai",
    "postgres",
    "smtp",
    "test",
    "mysql",     // sql databases
    "sqlserver", // sql databases
    "nats",      // devices
    // storage places
    "azure_blob",
    "gcs",
    "box_token",
];

fn apps() -> &'static RwLock<Vec<&'static AppDef>> {
    static APPS: RwLock<Vec<&'static AppDef>> = RwLock::new(Vec::new());
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        let mut loaded: Vec<&'static AppDef> = Vec::new();
        for (source, text) in built_in::BUILT_IN {
            match AppDef::parse(text, source).and_then(|a| fits(&a, &loaded).map(|()| a)) {
                Ok(app) => loaded.push(Box::leak(Box::new(app))),
                // A built-in app is checked by its own tests: one that does not read is left out, and said.
                Err(e) => tracing::error!(error = e, "a built-in app cannot be read"),
            }
        }
        if let Ok(mut all) = APPS.write() {
            *all = loaded;
        }
    });
    &APPS
}

/// Why `app` cannot join `others`: its name, or a sign-in's, is taken.
fn fits(app: &AppDef, others: &[&AppDef]) -> Result<(), String> {
    if STEPS.contains(&app.id.as_str()) {
        return Err(format!("{}: {} is a step of OpenDuct's own", app.source, app.id));
    }
    for s in &app.sign_ins {
        if CREDENTIALS.contains(&s.id.as_str()) {
            return Err(format!(
                "{}: sign-in {} is a credential kind of OpenDuct's own",
                app.source, s.id
            ));
        }
        // A kind OpenDuct's own steps sign in with too (a vector store's): one credential serves both, so its fields
        // are the same.
        if let Some(own) = crate::apps::CREDENTIALS.iter().find(|c| c.kind == s.id) {
            let fields: Vec<(&str, bool)> = own
                .fields
                .iter()
                .map(|f| (f.trim_end_matches('?'), f.ends_with('?')))
                .collect();
            let given: Vec<(&str, bool)> = s.fields.iter().map(|f| (f.name.as_str(), f.optional)).collect();
            if fields != given {
                return Err(format!(
                    "{}: sign-in {} is a credential OpenDuct's own steps use too: its fields are {} (? when optional)",
                    app.source,
                    s.id,
                    own.fields.join(", ")
                ));
            }
        }
    }
    for other in others.iter().filter(|o| o.id != app.id) {
        if let Some(s) = app.sign_ins.iter().find(|s| other.sign_in(&s.id).is_some()) {
            return Err(format!(
                "{}: sign-in {} is {}'s already",
                app.source, s.id, other.id
            ));
        }
    }
    Ok(())
}

/// Every app: built in, and added.
pub fn all() -> Vec<&'static AppDef> {
    apps().read().map(|a| a.clone()).unwrap_or_default()
}

/// The app called `id`: one OpenDuct carries or the installation adds, else (while a workflow of a workspace is
/// read, see [`custom::within`]) one of that workspace's own.
pub fn find(id: &str) -> Option<&'static AppDef> {
    shipped(id).or_else(|| custom::scoped(id)) // app generator: a workspace's custom apps
}

/// The app called `id` that OpenDuct carries or the installation adds.
fn shipped(id: &str) -> Option<&'static AppDef> {
    apps().read().ok()?.iter().copied().find(|a| a.id == id)
}

/// The app a credential kind (a sign-in's id) belongs to, and that sign-in.
pub fn by_credential(kind: &str) -> Option<(&'static AppDef, &'static SignIn)> {
    let all = apps().read().ok()?;
    all.iter()
        .copied()
        .find_map(|a| a.sign_in(kind).map(|s| (a, s)))
        .or_else(|| custom::by_kind(kind)) // app generator: a custom app's sign-in
}

/// The credential an app's step names: its name, or - for an app with no sign-in, when the step names none -
/// nothing. `at` is where the step is, for the message.
pub(crate) fn credential_named(def: &AppDef, given: Option<&str>, at: &str) -> Result<String, String> {
    match given {
        Some(name) => Ok(name.to_owned()),
        None if def.open => Ok(String::new()),
        None => {
            let kinds: Vec<&str> = def.sign_ins.iter().map(|s| s.id.as_str()).collect();
            Err(format!(
                "{at}.credential: the credential to use (a {} one)",
                kinds.join(" or ")
            ))
        }
    }
}

/// Adds an app read from `text` (`source` is where it came from); one of the same id replaces it. Refused when its
/// name or a sign-in's is taken by something else.
pub fn add(text: &str, source: &str) -> Result<&'static AppDef, String> {
    let app = AppDef::parse(text, source)?;
    let mut all = apps()
        .write()
        .map_err(|_| "the apps cannot be changed now".to_owned())?;
    fits(&app, &all)?;
    let app: &'static AppDef = Box::leak(Box::new(app));
    all.retain(|o| o.id != app.id);
    all.push(app);
    Ok(app)
}

/// Adds every `<dir>/<id>/app.yaml`: the apps of one's own (`--apps-dir`). What cannot be read is said, with where.
pub fn add_dir(dir: &std::path::Path) -> Result<Vec<&'static AppDef>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut added = Vec::new();
    let mut files: Vec<std::path::PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path().join("app.yaml"))
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    for file in files {
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let app = add(&text, &file.display().to_string())?;
        // test runs: its recorded exchanges, whose results a test run answers with.
        if let Some(dir) = file.parent() {
            examples::add_dir(&app.id, &dir.join("tests"));
        }
        added.push(app);
    }
    Ok(added)
}

/// An app's sign-in as a kind of credential: its label, its fields (`?` after an optional one), and which are
/// secret. Made once for each, and kept.
pub fn credential_kind(kind: &str) -> Option<&'static crate::apps::CredentialKind> {
    static MADE: RwLock<Vec<&'static crate::apps::CredentialKind>> = RwLock::new(Vec::new());
    let (app, sign_in) = by_credential(kind)?;
    // app generator: a custom app's sign-in may change its fields, so one made before is taken only while they hold.
    let same = |k: &crate::apps::CredentialKind| {
        k.kind == kind
            && k.fields.len() == sign_in.fields.len()
            && k.fields
                .iter()
                .zip(&sign_in.fields)
                .all(|(a, f)| a.trim_end_matches('?') == f.name && a.ends_with('?') == f.optional)
            && k.secrets.len() == sign_in.fields.iter().filter(|f| f.secret).count()
    };
    if let Some(found) = MADE.read().ok()?.iter().copied().find(|k| same(k)) {
        return Some(found);
    }
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let fields: Vec<&'static str> = sign_in
        .fields
        .iter()
        .map(|f| {
            leak(if f.optional {
                format!("{}?", f.name)
            } else {
                f.name.clone()
            })
        })
        .collect();
    let secrets: Vec<&'static str> = sign_in
        .fields
        .iter()
        .filter(|f| f.secret)
        .map(|f| leak(f.name.clone()))
        .collect();
    let made: &'static crate::apps::CredentialKind = Box::leak(Box::new(crate::apps::CredentialKind {
        kind: leak(sign_in.id.clone()),
        label: leak(format!("{}: {}", app.name, sign_in.label)),
        fields: Box::leak(fields.into_boxed_slice()),
        secrets: Box::leak(secrets.into_boxed_slice()),
    }));
    let mut all = MADE.write().ok()?;
    if let Some(found) = all.iter().copied().find(|k| same(k)) {
        return Some(found);
    }
    all.push(made);
    Some(made)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;
    use crate::apps::Credential;
    use openduct_expr::Value;
    use serde_json::json;

    const SHOP: &str = r#"
app: shop_test
name: Shop
hosts: [api.shop.example, "*.shop.example"]
base_url: https://api.shop.example/v1
sign_in:
  - id: shop_test_key
    label: An API key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  add_customer:
    label: Add a customer
    write: true
    method: POST
    path: /customers
    body: form
    inputs:
      - { name: email, label: Email, required: true }
      - { name: note, label: A note }
  orders:
    label: Orders
    method: GET
    path: /orders
    query: { limit: "2" }
    items: value.data
    next: "value.more ? {'after': value.data[1].id} : null"
error: value.error.message
"#;

    fn key() -> Credential {
        Credential {
            kind: "shop_test_key".to_owned(),
            fields: [("key".to_owned(), "k1".to_owned())].into_iter().collect(),
        }
    }

    #[test]
    fn the_example_apps_read_and_their_recorded_exchanges_hold() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/apps");
        let mut ran = 0;
        // Read, not added: an example may share its id with a built-in app (ntfy), which other tests read.
        let mut examples: Vec<AppDef> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.path().join("app.yaml"))
            .filter(|p| p.is_file())
            .map(|p| AppDef::parse(&std::fs::read_to_string(&p).unwrap(), &p.display().to_string()).unwrap())
            .collect();
        examples.sort_by(|a, b| a.id.cmp(&b.id));
        for app in &examples {
            for entry in std::fs::read_dir(dir.join(&app.id).join("tests"))
                .unwrap()
                .flatten()
            {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "yaml") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    recorded::check(app, &text, &path.display().to_string()).unwrap();
                    ran += 1;
                }
            }
        }
        assert!(
            ran >= 3,
            "only {ran} recorded exchanges of the example apps found"
        );
    }

    #[test]
    fn every_app_s_recorded_exchanges_hold() {
        let apps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
        let mut ran = 0;
        for app in all() {
            let tests = apps.join(&app.id).join("tests");
            let Ok(entries) = std::fs::read_dir(&tests) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "yaml") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    recorded::check(app, &text, &path.display().to_string()).unwrap();
                    ran += 1;
                }
            }
        }
        assert!(ran >= 9, "only {ran} recorded exchanges found");
    }

    #[test]
    fn every_built_in_app_reads() {
        let ids: Vec<&str> = all().iter().map(|a| a.id.as_str()).collect();
        // Each one is read and joins the others: one left out would have its recorded exchanges go unchecked.
        for (source, text) in built_in::BUILT_IN {
            let app = AppDef::parse(text, source).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                shipped(&app.id).is_some(),
                "{source}: left out - its name or a sign-in's is taken"
            );
        }
        for id in ["telegram", "slack", "discord", "teams", "google_chat", "whatsapp"] {
            assert!(ids.contains(&id), "{id} missing from {ids:?}");
        }
        assert!(by_credential("slack_webhook").is_some());
        assert_eq!(
            crate::apps::credential_kind("whatsapp").unwrap().secrets,
            ["access_token", "app_secret"] // app triggers: the app's secret signs what Meta sends
        );
    }

    #[test]
    fn a_link_header_gives_its_addresses_by_rel() {
        let both = r#"<https://s.myshopify.com/admin/api/2025-01/orders.json?limit=2&page_info=a>; rel="previous", <https://s.myshopify.com/admin/api/2025-01/orders.json?limit=2&page_info=b>; rel="next""#;
        assert_eq!(
            engine::links_of(Some(both)),
            json!({
                "previous": "https://s.myshopify.com/admin/api/2025-01/orders.json?limit=2&page_info=a",
                "next": "https://s.myshopify.com/admin/api/2025-01/orders.json?limit=2&page_info=b",
            })
        );
        assert_eq!(
            engine::links_of(Some("<https://x/1>; REL=next last")),
            json!({ "next": "https://x/1", "last": "https://x/1" })
        );
        assert_eq!(engine::links_of(None), json!({}));
    }

    #[test]
    fn an_action_s_answer_may_be_a_file_but_not_pages_of_files() {
        let with = |action: &str| {
            AppDef::parse(
                &SHOP.replace("actions:\n", &format!("actions:\n{action}")),
                "shop.yaml",
            )
        };
        let receipt =
            "  receipt:\n    label: A receipt\n    method: GET\n    path: /receipt\n    response: file\n";
        let app = with(receipt).unwrap();
        assert!(app.action(Some("receipt")).unwrap().1.file);
        assert!(!app.action(Some("orders")).unwrap().1.file);
        let paged = "  receipts:\n    label: Receipts\n    method: GET\n    path: /receipts\n    items: value.data\n    response: file\n";
        assert!(
            with(paged)
                .unwrap_err()
                .contains("response: a file is one answer")
        );
        let other = receipt.replace("response: file", "response: pdf");
        assert!(
            with(&other)
                .unwrap_err()
                .contains("response: file, xml or text, not \"pdf\"")
        );
    }

    #[test]
    fn a_test_run_s_stand_in_gives_a_self_hosted_app_an_address_of_its_own() {
        let stand_in = Credential {
            kind: "test".to_owned(),
            fields: std::collections::BTreeMap::new(),
        };
        let entity = Value::from_json(&json!({ "entity_id": "binary_sensor.back_door" }));
        // No address but the owner's: one stands in.
        let home = find("home_assistant").unwrap();
        let (_, get_state) = home.action(Some("get_state")).unwrap();
        let r = request(home, get_state, &stand_in, &entity, &Value::Null).unwrap();
        assert_eq!(
            r.url,
            "https://home-assistant.example/api/states/binary_sensor.back_door"
        );
        // An address made of a field the stand-in does not have: one stands in too.
        let zammad = find("zammad").unwrap();
        let (_, list) = zammad.action(Some("list_tickets")).unwrap();
        let r = request(zammad, list, &stand_in, &Value::Null, &Value::Null).unwrap();
        assert!(r.url.starts_with("https://zammad.example/"), "{}", r.url);
        // An address whose host is a field (Salesforce's instance) the stand-in does not have: one stands in.
        let salesforce = find("salesforce").unwrap();
        let (_, query) = salesforce.action(Some("query")).unwrap();
        let soql = Value::from_json(&json!({ "soql": "SELECT Id FROM Contract" }));
        let r = request(salesforce, query, &stand_in, &soql, &Value::Null).unwrap();
        assert!(r.url.starts_with("https://salesforce.example/query"), "{}", r.url);
        // A real credential's address is kept, and checked against the app's hosts.
        let real = Credential {
            kind: "salesforce".to_owned(),
            fields: [
                ("instance".to_owned(), "acme.my.salesforce.com".to_owned()),
                ("access_token".to_owned(), "t".to_owned()),
            ]
            .into_iter()
            .collect(),
        };
        let r = request(salesforce, query, &real, &soql, &Value::Null).unwrap();
        assert!(
            r.url.starts_with("https://acme.my.salesforce.com/services/data/"),
            "{}",
            r.url
        );
        let elsewhere = Credential {
            kind: "salesforce".to_owned(),
            fields: [
                ("instance".to_owned(), "evil.example".to_owned()),
                ("access_token".to_owned(), "t".to_owned()),
            ]
            .into_iter()
            .collect(),
        };
        assert!(request(salesforce, query, &elsewhere, &soql, &Value::Null).is_err());
        // An app with an address of its own keeps it.
        let telegram = find("telegram").unwrap();
        let (_, send) = telegram.action(Some("send")).unwrap();
        let text = Value::from_json(&json!({ "chat_id": "1", "text": "hi" }));
        let r = request(telegram, send, &stand_in, &text, &Value::Null).unwrap();
        assert!(r.url.starts_with("https://api.telegram.org/bot"), "{}", r.url);
    }

    #[test]
    fn an_action_s_request_and_answer_follow_its_definition() {
        let app = AppDef::parse(SHOP, "shop.yaml").unwrap();
        let (_, add) = app.action(Some("add_customer")).unwrap();
        let inputs = Value::from_json(&json!({ "email": "a@b.example" }));
        let r = request(&app, add, &key(), &inputs, &Value::Null).unwrap();
        assert_eq!(
            (r.method.as_str(), r.url.as_str(), r.read),
            ("POST", "https://api.shop.example/v1/customers", false)
        );
        assert!(
            r.headers
                .contains(&("authorization".to_owned(), "Bearer k1".to_owned()))
        );
        let (kind, body) = r.body.unwrap();
        assert_eq!(
            (kind.as_str(), String::from_utf8(body).unwrap().as_str()),
            ("application/x-www-form-urlencoded", "email=a%40b.example")
        );

        // A list: page after page, each page's records, and where the next one is.
        let (_, orders) = app.action(Some("orders")).unwrap();
        let first = request(&app, orders, &key(), &Value::Null, &Value::Null).unwrap();
        assert_eq!(first.query, [("limit".to_owned(), "2".to_owned())]);
        let page = Value::from_json(
            &json!({ "status": 200, "body": { "data": [{ "id": "o1" }, { "id": "o2" }], "more": true } }),
        );
        let got = answer(&app, orders, &key(), &Value::Null, &page, &Value::Null).unwrap();
        assert_eq!(got.items.len(), 2);
        let second = request(&app, orders, &key(), &Value::Null, &got.next).unwrap();
        assert!(
            second.query.contains(&("after".to_owned(), "o2".to_owned())),
            "{:?}",
            second.query
        );

        // A refusal, in the app's own words.
        let refused =
            Value::from_json(&json!({ "status": 402, "body": { "error": { "message": "card declined" } } }));
        assert_eq!(
            answer(&app, add, &key(), &inputs, &refused, &Value::Null).unwrap_err(),
            "Shop answered 402: card declined"
        );
        // An input it needs that came empty is said, not sent as nothing.
        for empty in [json!({ "email": "" }), json!({ "email": null }), json!({})] {
            let e = request(&app, add, &key(), &Value::from_json(&empty), &Value::Null).unwrap_err();
            assert!(e.contains("needs email") && e.contains("came empty"), "{e}");
        }
        // A credential of another app is refused.
        let other = Credential {
            kind: "slack".to_owned(),
            ..key()
        };
        assert!(
            request(&app, add, &other, &inputs, &Value::Null)
                .unwrap_err()
                .contains("takes shop_test_key")
        );
    }

    #[test]
    fn a_definition_s_mistakes_are_found_with_where_they_are() {
        let wrong = |from: &str, to: &str| AppDef::parse(&SHOP.replace(from, to), "shop.yaml").unwrap_err();
        assert!(
            wrong(
                "base_url: https://api.shop.example/v1",
                "base_url: https://elsewhere.example"
            )
            .contains("is not among its hosts")
        );
        assert!(wrong("base_url: https://api", "base_url: http://api").contains("https://"));
        assert!(wrong("method: GET", "method: GET IT").contains("actions.orders.method"));
        assert!(wrong("items: value.data", "items: value.data +").contains("actions.orders.items"));
        assert!(
            wrong("label: Orders\n", "label: Orders\n    colour: red\n").contains("unknown field `colour`")
        );
        assert!(wrong("app: shop_test", "app: Shop Test").contains("lowercase"));
        // A next page's address that leaves the app's hosts is refused.
        let app = AppDef::parse(SHOP, "shop.yaml").unwrap();
        let (_, orders) = app.action(Some("orders")).unwrap();
        let away = Value::text("https://evil.example/orders");
        assert!(
            request(&app, orders, &key(), &Value::Null, &away)
                .unwrap_err()
                .contains("not one of the app's hosts")
        );
        let sub = Value::text("https://eu.shop.example/orders?page=2");
        assert!(request(&app, orders, &key(), &Value::Null, &sub).is_ok());
    }

    #[test]
    fn a_list_s_next_page_reads_the_step_s_inputs() {
        let paged = SHOP.replace(
            "next: \"value.more ? {'after': value.data[1].id} : null\"",
            "inputs:\n      - { name: most, label: At most, kind: number }\n    \
             next: \"value.more && size(value.data) < input.most ? {'after': value.data[1].id} : null\"",
        );
        let app = AppDef::parse(&paged, "shop.yaml").unwrap();
        let (_, orders) = app.action(Some("orders")).unwrap();
        let page = Value::from_json(
            &json!({ "status": 200, "body": { "data": [{ "id": "o1" }, { "id": "o2" }], "more": true } }),
        );
        let next = |inputs: serde_json::Value| {
            let inputs = Value::from_json(&inputs);
            answer(&app, orders, &key(), &inputs, &page, &Value::Null)
                .unwrap()
                .next
                .to_json()
        };
        assert_eq!(next(json!({ "most": 5 })), r#"{"after":"o2"}"#);
        assert_eq!(next(json!({ "most": 2 })), "null", "enough were listed");
        // An input not given is not there: the expression is null as a whole, as in a request's own text.
        assert_eq!(next(json!({})), "null");
    }

    #[test]
    fn a_result_and_a_list_s_items_read_the_step_s_inputs() {
        let more = SHOP.replace(
            "    items: value.data\n",
            "    inputs:\n      - { name: status, label: A status }\n    \
             items: \"value.data.filter(o, o.status == input.status)\"\n",
        )
        .replace(
            "error: value.error.message",
            "  forget:\n    label: Forget a customer\n    write: true\n    method: DELETE\n    \
             path: \"/customers/{{ input.id }}\"\n    inputs:\n      - { name: id, label: Id, required: true }\n    \
             result: \"{'id': input.id, 'forgotten': status == 204}\"\nerror: value.error.message",
        );
        let app = AppDef::parse(&more, "shop.yaml").unwrap();
        // A service that answers a deletion with nothing: the result says which one it was, from the input.
        let (_, forget) = app.action(Some("forget")).unwrap();
        let gone = Value::from_json(&json!({ "status": 204, "body": null }));
        let got = answer(
            &app,
            forget,
            &key(),
            &Value::from_json(&json!({ "id": "c9" })),
            &gone,
            &Value::Null,
        );
        assert_eq!(got.unwrap().result.to_json(), r#"{"forgotten":true,"id":"c9"}"#);
        // A list's items, as the step asked for them.
        let (_, orders) = app.action(Some("orders")).unwrap();
        let page = Value::from_json(&json!({ "status": 200, "body": { "data": [
            { "id": "o1", "status": "paid" }, { "id": "o2", "status": "open" }
        ] } }));
        let inputs = Value::from_json(&json!({ "status": "open" }));
        let items = answer(&app, orders, &key(), &inputs, &page, &Value::Null)
            .unwrap()
            .items;
        assert_eq!(Value::list(items).to_json(), r#"[{"id":"o2","status":"open"}]"#);
    }

    #[test]
    fn a_name_that_means_nothing_where_it_is_read_is_refused() {
        let wrong = |from: &str, to: &str| AppDef::parse(&SHOP.replace(from, to), "shop.yaml").unwrap_err();
        // A request's own text reads input, credential and page: the answer is not there yet.
        let e = wrong(
            "query: { limit: \"2\" }",
            "query: { limit: \"{{ value.limit }}\" }",
        );
        assert!(
            e.contains("actions.orders.query.limit: reads value") && e.contains("input, credential and page"),
            "{e}"
        );
        assert!(wrong("path: /orders", "path: \"/orders/{{ inputs.id }}\"").contains("reads inputs"));
        assert!(
            wrong(
                "label: Add a customer\n",
                "label: Add a customer\n    send: { tags: [{ name: \"{{ item.name }}\" }] }\n"
            )
            .contains("actions.add_customer.send.tags[0].name: reads item")
        );
        // What reads an answer is never given the credential.
        let e = wrong(
            "items: value.data",
            "items: \"value.data.filter(o, o.owner == credential.key)\"",
        );
        assert!(e.contains("actions.orders.items: reads credential"), "{e}");
        // A sign-in's text reads the credential alone.
        let e = wrong("Bearer {{ credential.key }}", "Bearer {{ input.key }}");
        assert!(e.contains("sign_in[0].headers.Authorization: reads input"), "{e}");
        // What an expression binds itself is its own, and an answer's fields are read by their names.
        for fine in [
            ("items: value.data", "items: \"data.map(o, o)\""),
            ("items: value.data", "items: \"cel.bind(d, value.data, d)\""),
            (
                "path: /orders",
                "path: \"/orders{{ page == null ? '' : '/next' }}\"",
            ),
        ] {
            AppDef::parse(&SHOP.replace(fine.0, fine.1), "shop.yaml").unwrap();
        }
    }

    #[test]
    fn a_list_in_the_query_is_sent_once_for_each_value_and_a_record_field_by_field() {
        let listed = SHOP.replace(
            "query: { limit: \"2\" }",
            "inputs:\n      - { name: ids, label: Ids, kind: list }\n      \
             - { name: field, label: A field }\n      - { name: is, label: Its value }\n    \
             query:\n      limit: \"2\"\n      ids: \"{{ input.ids }}\"\n      \
             \"tags[]\": \"{{ has(input.ids) ? input.ids : null }}\"\n      \
             filters: \"{{ {input.field: {'$eq': input.is} } }}\"",
        );
        let app = AppDef::parse(&listed, "shop.yaml").unwrap();
        let (_, orders) = app.action(Some("orders")).unwrap();
        let query = |inputs: serde_json::Value| {
            request(&app, orders, &key(), &Value::from_json(&inputs), &Value::Null).map(|r| r.query)
        };
        let pair = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        assert_eq!(
            query(json!({ "ids": ["a", 7], "field": "status", "is": "paid & sent" })).unwrap(),
            [
                pair("filters[status][$eq]", "paid & sent"),
                pair("ids", "a"),
                pair("ids", "7"),
                pair("limit", "2"),
                pair("tags[]", "a"),
                pair("tags[]", "7"),
            ]
        );
        // Nothing given, an empty list, a field left empty: nothing is sent for them.
        assert_eq!(query(json!({})).unwrap(), [pair("limit", "2")]);
        assert_eq!(
            query(json!({ "ids": [], "field": "status" })).unwrap(),
            [pair("limit", "2")]
        );
        assert!(
            query(json!({ "ids": [["a"]] }))
                .unwrap_err()
                .contains("Shop: query.ids: a list in a list")
        );
        // A recording has a name sent more than once as the list of its values.
        let recorded = |ids: &str| {
            format!(
                "action: orders\ncredential: {{ key: k1 }}\ninput: {{ ids: [a, b] }}\nexchanges:\n  \
                 - sent: {{ query: {{ limit: \"2\", ids: {ids}, \"tags[]\": [a, b] }} }}\n    \
                 answer: {{ body: {{ data: [] }} }}\nresult: []\n"
            )
        };
        recorded::check(&app, &recorded("[a, b]"), "t.yaml").unwrap();
        let e = recorded::check(&app, &recorded("b"), "t.yaml").unwrap_err();
        assert!(e.contains("exchanges[0].sent.query"), "{e}");
    }

    #[test]
    fn a_request_s_own_header_takes_the_place_of_the_sign_in_s() {
        // A key traded for a short-lived token, which signs the request that follows.
        let traded = SHOP.replace(
            "  orders:\n    label: Orders\n",
            "  rows:\n    label: Rows\n    method: GET\n    path: /token\n    then:\n      \
             - method: GET\n        path: /rows\n        \
             headers: { Authorization: \"Token {{ input.previous.access_token }}\", X-Kind: rows }\n  \
             orders:\n    label: Orders\n",
        );
        let app = AppDef::parse(&traded, "shop.yaml").unwrap();
        let (_, rows) = app.action(Some("rows")).unwrap();
        let authorization = |r: &crate::run::HttpRequest| -> Vec<String> {
            r.headers
                .iter()
                .filter(|(k, _)| k == "authorization")
                .map(|(_, v)| v.clone())
                .collect()
        };
        let first = request(&app, rows, &key(), &Value::Null, &Value::Null).unwrap();
        assert_eq!(authorization(&first), ["Bearer k1"]);
        let given = follow_ups::with_previous(
            &Value::Null,
            &[Value::from_json(&json!({ "access_token": "base-1" }))],
        );
        let second = request(&app, &rows.then[0], &key(), &given, &Value::Null).unwrap();
        assert_eq!(
            authorization(&second),
            ["Token base-1"],
            "once, and the request's own"
        );
        assert!(second.headers.contains(&("x-kind".to_owned(), "rows".to_owned())));
        assert_eq!(second.url, "https://api.shop.example/v1/rows");
        // A token the request before did not give: the header is still the request's own, for the app to refuse -
        // the credential's key is not sent in its place.
        let none = follow_ups::with_previous(&Value::Null, &[Value::from_json(&json!({}))]);
        let unsigned = request(&app, &rows.then[0], &key(), &none, &Value::Null).unwrap();
        assert_eq!(authorization(&unsigned), ["Token "]);
        // It goes only where the app goes: a whole address off its hosts is refused before anything is sent.
        let away = traded.replace("path: /rows", "url: \"https://elsewhere.example/rows\"");
        let app = AppDef::parse(&away, "shop.yaml").unwrap();
        let (_, rows) = app.action(Some("rows")).unwrap();
        let e = request(&app, &rows.then[0], &key(), &given, &Value::Null).unwrap_err();
        assert!(e.contains("not one of the app's hosts"), "{e}");
        // A user name and password give way too, and a header for one sign-in comes before the action's.
        let basic = SHOP
            .replace(
                "headers: { Authorization: \"Bearer {{ credential.key }}\" }",
                "basic: { username: \"{{ credential.key }}\", password: x }",
            )
            .replace(
                "query: { limit: \"2\" }",
                "headers: { Authorization: \"Token a\" }\n    \
                 by: { shop_test_key: { headers: { authorization: \"Token b\" } } }",
            );
        let app = AppDef::parse(&basic, "shop.yaml").unwrap();
        let (_, orders) = app.action(Some("orders")).unwrap();
        let r = request(&app, orders, &key(), &Value::Null, &Value::Null).unwrap();
        assert_eq!(authorization(&r), ["Token b"]);
        let (_, add) = app.action(Some("add_customer")).unwrap();
        let inputs = Value::from_json(&json!({ "email": "a@b.example" }));
        let r = request(&app, add, &key(), &inputs, &Value::Null).unwrap();
        assert_eq!(
            authorization(&r),
            ["Basic azE6eA=="],
            "an action that sets none is signed as before"
        );
    }

    // more apps: an action may wait longer for a service that answers only when its work is done.
    #[test]
    fn an_action_s_request_waits_as_long_as_it_says_and_no_longer_than_five_minutes() {
        let app = AppDef::parse(SHOP, "shop.yaml").unwrap();
        let (_, orders) = app.action(Some("orders")).unwrap();
        let r = request(&app, orders, &key(), &Value::Null, &Value::Null).unwrap();
        assert_eq!(r.timeout, std::time::Duration::from_secs(30));
        let slow = AppDef::parse(
            &SHOP.replace("label: Orders\n", "label: Orders\n    timeout: 300\n"),
            "shop.yaml",
        )
        .unwrap();
        let (_, orders) = slow.action(Some("orders")).unwrap();
        let r = request(&slow, orders, &key(), &Value::Null, &Value::Null).unwrap();
        assert_eq!(r.timeout, std::time::Duration::from_secs(300));
        for wrong in ["0", "301", "-1", "soon"] {
            let e = AppDef::parse(
                &SHOP.replace(
                    "label: Orders\n",
                    &format!("label: Orders\n    timeout: {wrong}\n"),
                ),
                "shop.yaml",
            )
            .unwrap_err();
            assert!(e.contains("actions.orders"), "{wrong}: {e}");
        }
    }

    #[test]
    fn a_sign_in_of_a_kind_openducts_steps_use_has_its_fields_and_is_listed_once() {
        let app = |fields: &str| {
            format!(
                "format: 2\napp: vectors_test\nname: Vectors\ncategory: data\ndescription: A test.\n\
                 base_url_field: url\nsign_in:\n  - id: qdrant\n    label: Qdrant\n    fields:\n{fields}\n\
                 actions:\n  list:\n    label: List\n    method: GET\n    path: /collections\n"
            )
        };
        let wrong =
            app("      - { name: url, label: Url }\n      - { name: token, label: Token, secret: true }");
        let e = AppDef::parse(&wrong, "vectors.yaml")
            .and_then(|a| fits(&a, &[]))
            .unwrap_err();
        assert!(e.contains("url, api_key?"), "{e}");
        let right = app(
            "      - { name: url, label: Url }\n      - { name: api_key, label: Key, secret: true, optional: true }",
        );
        AppDef::parse(&right, "vectors.yaml")
            .and_then(|a| fits(&a, &[]))
            .unwrap();
        // The Qdrant app carried with OpenDuct signs in so; the kind is listed once, as OpenDuct's own.
        assert!(by_credential("qdrant").is_some_and(|(a, _)| a.id == "qdrant"));
        let kinds = crate::apps::credential_kinds();
        assert_eq!(kinds.iter().filter(|k| k.kind == "qdrant").count(), 1);
    }
}
