// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Templates that promise something of two runs at once, run as they are written on tables kept in memory, with
//! stand-ins for the services they call: an invoice asked for twice with one key is numbered, stored and sent once;
//! a send that fails leaves the invoice with its number, and a repeat call is told so without a new number; two
//! comments by one person on one post get one direct message.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use openduct_flow::tables::{Access, Column, ColumnType, MemoryTables, Tables};
use openduct_flow::{Credential, Effects, Event, HttpRequest, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

/// The services the two templates call, answering as their recorded exchanges do, counting what was sent.
#[derive(Debug, Default)]
struct Services {
    tables: Arc<MemoryTables>,
    /// Resend refuses the key while this is set.
    refuse_email: AtomicBool,
    emails: AtomicU32,
    uploads: AtomicU32,
    dms: AtomicU32,
    /// The idempotency keys Resend was sent.
    email_keys: Mutex<Vec<String>>,
}

fn answer(status: u16, body: Json) -> Result<Value, String> {
    Ok(Value::from_json(
        &json!({ "status": status, "headers": {}, "body": body }),
    ))
}

impl Effects for Services {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            // A moment's wait, so two runs started together are in the service at the same time.
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            let url = r.url.as_str();
            match (r.method.as_str(), url) {
                ("GET", u) if u.starts_with("https://www.googleapis.com/drive/v3/files") => {
                    answer(200, json!({ "files": [] }))
                }
                ("POST", "https://www.googleapis.com/upload/drive/v3/files") => {
                    self.uploads.fetch_add(1, Ordering::SeqCst);
                    answer(200, json!({ "id": "1PdfFile", "parents": ["0AMyDriveRoot"] }))
                }
                ("PATCH", "https://www.googleapis.com/drive/v3/files/1PdfFile") => answer(
                    200,
                    json!({ "id": "1PdfFile", "name": "INV-000001.pdf", "mimeType": "application/pdf",
                        "webViewLink": "https://drive.google.com/file/d/1PdfFile/view", "parents": ["1Inv0ic3F0ld3rId"] }),
                ),
                ("POST", "https://api.resend.com/emails") => {
                    let key = r
                        .headers
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                        .map(|(_, v)| v.clone())
                        .unwrap_or_default();
                    self.email_keys.lock().unwrap().push(key);
                    if self.refuse_email.load(Ordering::SeqCst) {
                        return answer(
                            401,
                            json!({ "statusCode": 401, "name": "validation_error", "message": "API key is invalid" }),
                        );
                    }
                    self.emails.fetch_add(1, Ordering::SeqCst);
                    answer(200, json!({ "id": "4ef9a417-02e9-4d39-ad75-9611e0fcc33c" }))
                }
                ("GET", u) if u.starts_with("https://sheets.googleapis.com/v4/spreadsheets/") => answer(
                    200,
                    json!({ "range": "Posts!A2:D500", "majorDimension": "ROWS", "values": [
                        ["17950000000000021", "guide", "Here is the plant care guide:", "https://pots.example/guide"]
                    ] }),
                ),
                ("POST", u) if u.starts_with("https://graph.facebook.com/") && u.ends_with("/messages") => {
                    self.dms.fetch_add(1, Ordering::SeqCst);
                    answer(
                        200,
                        json!({ "recipient_id": "6243000000000007", "message_id": "aWdfZAG1faXRlbToxOklHTWVzc2FnZA" }),
                    )
                }
                (method, other) => Err(format!("no stand-in for {method} {other}")),
            }
        })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        let fields: BTreeMap<String, String> = [
            ("token", "re_test"),
            ("access_token", "ya29.test"),
            ("instagram_account_id", "17841400000000001"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        // Each app's own sign-in, by the name the templates give its credential.
        Ok(Credential {
            kind: name.replace('-', "_"),
            fields,
        })
    }
    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }
    fn tables(&self) -> Access<'_> {
        Access::Write(self.tables.as_ref())
    }
}

fn table(tables: &MemoryTables, name: &str, columns: &[(&str, ColumnType)]) {
    let columns = columns
        .iter()
        .map(|(name, kind)| Column {
            name: (*name).to_owned(),
            kind: *kind,
        })
        .collect();
    tables.create(name, columns).unwrap();
}

fn template(file: &str) -> Workflow {
    let path = format!("{}/../../templates/{file}", env!("CARGO_MANIFEST_DIR"));
    Workflow::parse(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

async fn ran(workflow: &Workflow, effects: &Services, value: Json) -> Json {
    let event = Event {
        value: Value::from_json(&value),
        details: Value::from_json(&json!({ "trigger": "test" })),
    };
    run(workflow, &event, effects).await.to_json()
}

/// What the run answered its caller: the last respond step that ran.
fn answered(record: &Json) -> Json {
    fn find(steps: &[Json], found: &mut Option<Json>) {
        for s in steps {
            if s["kind"] == "respond" {
                *found = Some(s["result"].clone());
            }
            if let Some(inner) = s["steps"].as_array() {
                find(inner, found);
            }
        }
    }
    let mut found = None;
    find(record["steps"].as_array().unwrap(), &mut found);
    found.unwrap_or(Json::Null)
}

async fn rows(tables: &MemoryTables, name: &str) -> Vec<Json> {
    let read = tables.read(name).await.unwrap();
    read.rows
        .values()
        .map(|r| Value::record(r.values.as_ref().clone()).to_json())
        .map(|text| serde_json::from_str(&text).unwrap())
        .collect()
}

const INVOICE: &str = "finance-invoice-numbered-stored-and-sent-once-from-a-webhook.yaml";

fn invoice_services() -> Arc<Services> {
    let tables = MemoryTables::new();
    use ColumnType::{DateTime, Number, Text};
    table(
        &tables,
        "invoices",
        &[
            ("idempotency_key", Text),
            ("number", Text),
            ("status", Text),
            ("fingerprint", Text),
            ("customer", Text),
            ("email", Text),
            ("currency", Text),
            ("total", Number),
            ("received_at", DateTime),
            ("drive_link", Text),
            ("email_id", Text),
            ("sent_at", DateTime),
        ],
    );
    table(&tables, "invoice_counter", &[("name", Text), ("last", Number)]);
    Arc::new(Services {
        tables: Arc::new(tables),
        ..Services::default()
    })
}

async fn counter_at_zero(services: &Services) {
    let seed = Workflow::parse(
        "name: Seed\nsteps:\n  - table: { name: invoice_counter, action: insert, row: { name: invoices, last: 0 } }\n",
    )
    .unwrap();
    assert_eq!(ran(&seed, services, json!({})).await["status"], "done");
}

fn invoice_request() -> Json {
    json!({
        "idempotency_key": "order-A-1042",
        "customer": { "name": "Greenleaf Cafe", "email": "accounts@greenleaf-cafe.example", "address": "12 Mill Lane, Bristol BS1 4DJ" },
        "currency": "EUR",
        "due_days": 14,
        "lines": [
            { "description": "Terracotta pot, 20 cm", "quantity": 12, "unit_price": 6.5 },
            { "description": "Saucer, 20 cm", "quantity": 12, "unit_price": 1.9 }
        ]
    })
}

#[tokio::test]
async fn an_invoice_asked_for_twice_at_once_is_numbered_stored_and_sent_once() {
    let services = invoice_services();
    counter_at_zero(&services).await;
    let workflow = Arc::new(template(INVOICE));
    let mut runs = Vec::new();
    for _ in 0..2 {
        let (services, workflow) = (Arc::clone(&services), Arc::clone(&workflow));
        runs.push(tokio::spawn(async move {
            ran(&workflow, &services, invoice_request()).await
        }));
    }
    let mut statuses = Vec::new();
    for r in runs {
        let record = r.await.unwrap();
        assert_eq!(record["status"], "done", "{record:#}");
        statuses.push(answered(&record)["status"].as_u64().unwrap());
    }
    statuses.sort_unstable();
    // One made it; the other was told to ask again, or - had the first finished - given its answer.
    assert!(statuses == [201, 409] || statuses == [200, 201], "{statuses:?}");
    assert_eq!(services.emails.load(Ordering::SeqCst), 1);
    assert_eq!(services.uploads.load(Ordering::SeqCst), 1);
    let counter = rows(&services.tables, "invoice_counter").await;
    assert_eq!(counter[0]["last"], 1, "one number taken");
    let invoices = rows(&services.tables, "invoices").await;
    assert_eq!(invoices.len(), 1);
    assert_eq!(invoices[0]["number"], "INV-000001");
    assert_eq!(invoices[0]["status"], "sent");

    // The same call later is given the first answer, and nothing more is made or sent.
    let again = ran(&workflow, &services, invoice_request()).await;
    assert_eq!(
        answered(&again),
        json!({ "status": 200, "headers": {}, "body": { "number": "INV-000001", "status": "sent",
            "pdf": "https://drive.google.com/file/d/1PdfFile/view" } })
    );
    assert_eq!(services.emails.load(Ordering::SeqCst), 1);
    assert_eq!(rows(&services.tables, "invoice_counter").await[0]["last"], 1);

    // The same key with other data is refused.
    let mut other = invoice_request();
    other["lines"][0]["quantity"] = json!(13);
    assert_eq!(answered(&ran(&workflow, &services, other).await)["status"], 422);
}

#[tokio::test]
async fn a_send_that_fails_keeps_the_invoice_and_its_number() {
    let services = invoice_services();
    counter_at_zero(&services).await;
    let workflow = template(INVOICE);
    services.refuse_email.store(true, Ordering::SeqCst);
    let failed = ran(&workflow, &services, invoice_request()).await;
    assert_eq!(failed["status"], "failed", "{failed:#}");
    let invoices = rows(&services.tables, "invoices").await;
    assert_eq!(invoices[0]["number"], "INV-000001");
    assert_eq!(
        invoices[0]["status"], "pdf_stored",
        "the stage it reached is kept"
    );

    // The caller asks again: told the invoice is still being made, with its number - none is taken again.
    services.refuse_email.store(false, Ordering::SeqCst);
    let repeat = answered(&ran(&workflow, &services, invoice_request()).await);
    assert_eq!(repeat["status"], 409);
    assert_eq!(repeat["headers"]["retry-after"], "30");
    assert_eq!(repeat["body"]["number"], "INV-000001");
    assert_eq!(repeat["body"]["status"], "pdf_stored");
    assert_eq!(rows(&services.tables, "invoice_counter").await[0]["last"], 1);
    assert_eq!(services.emails.load(Ordering::SeqCst), 0);
    assert_eq!(services.uploads.load(Ordering::SeqCst), 1);
    // Every try of the send carried the key made from the number, so Resend sends one e-mail whatever is tried again.
    assert!(
        services
            .email_keys
            .lock()
            .unwrap()
            .iter()
            .all(|k| k == "invoice-INV-000001")
    );
}

#[tokio::test]
async fn two_comments_by_one_person_on_one_post_get_one_direct_message() {
    let tables = MemoryTables::new();
    use ColumnType::{DateTime, Text};
    table(
        &tables,
        "instagram_keyword_comments",
        &[
            ("comment_id", Text),
            ("at", DateTime),
            ("media_id", Text),
            ("from_id", Text),
            ("username", Text),
            ("text", Text),
            ("keyword", Text),
            ("outcome", Text),
            ("message_id", Text),
            ("error", Text),
        ],
    );
    table(
        &tables,
        "instagram_keyword_dms",
        &[("media_id", Text), ("from_id", Text)],
    );
    let services = Arc::new(Services {
        tables: Arc::new(tables),
        ..Services::default()
    });
    let workflow = Arc::new(template(
        "marketing-instagram-keyword-comment-gets-the-link-by-dm.yaml",
    ));
    let comment = |id: &str, text: &str| {
        json!({ "comment_id": id, "text": text, "from_id": "6243000000000007", "username": "mara.plants.example",
            "media_id": "17950000000000021", "media_product_type": "REELS", "parent_id": null,
            "account_id": "17841400000000001" })
    };
    let mut runs = Vec::new();
    for (id, text) in [
        ("17900000000000042", "Guide please!"),
        ("17900000000000043", "GUIDE"),
    ] {
        let (services, workflow, value) = (Arc::clone(&services), Arc::clone(&workflow), comment(id, text));
        runs.push(tokio::spawn(
            async move { ran(&workflow, &services, value).await },
        ));
    }
    for r in runs {
        let record = r.await.unwrap();
        assert_eq!(record["status"], "done", "{record:#}");
    }
    assert_eq!(services.dms.load(Ordering::SeqCst), 1);
    let mut outcomes: Vec<String> = rows(&services.tables, "instagram_keyword_comments")
        .await
        .iter()
        .map(|r| r["outcome"].as_str().unwrap().to_owned())
        .collect();
    outcomes.sort();
    assert_eq!(outcomes, ["already sent", "sent"]);

    // The same comment delivered again stops at its filter: not answered or logged again.
    let again = ran(
        &workflow,
        &services,
        comment("17900000000000042", "Guide please!"),
    )
    .await;
    assert_eq!(again["status"], "skipped");
    assert_eq!(services.dms.load(Ordering::SeqCst), 1);
    assert_eq!(
        rows(&services.tables, "instagram_keyword_comments").await.len(),
        2
    );
}
