// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The `share_file` step: its settings checked, a link made through the installation's links, shown in a test run and
//! a preview, refused when links are off or the installation keeps nothing, and given by a store's presign (`via`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::share::{HIDDEN, Links, Made, NewLink, hide};
use crate::apps::Credential;
use crate::keep_values::{KeepValues, on_this_thread};
use crate::model::Workflow;
use crate::run::{DryRun, Effects, Event, HttpRequest, Outcome, RunRecord};

const TOKEN: &str = "odl_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_abcde";

fn block<T>(f: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f)
}

/// A workflow that makes a text file, then shares it with `share` as the step's settings.
fn workflow(share: &Json) -> Result<Workflow, String> {
    Workflow::from_json(
        &json!({
            "name": "Share",
            "trigger": "manual",
            "steps": [
                { "name": "photo", "convert": { "format": "text", "text": "hello", "name": "photo.txt" } },
                { "name": "link", "share_file": share },
            ],
        }),
        None,
    )
}

fn event() -> Event {
    Event {
        value: Value::from_json(&json!({})),
        details: Value::from_json(&json!({ "trigger": "manual" })),
    }
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn failed(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?}"),
    }
}

/// The installation's links, as the studio's: each asked link kept, and given an address with a token.
#[derive(Debug, Default)]
struct Asked(Mutex<Vec<NewLink>>);

impl Links for Asked {
    fn make<'a>(
        &'a self,
        link: NewLink,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<Made, String>> + Send + 'a>> {
        Box::pin(async move {
            let url = format!("https://files.example.com/links/{TOKEN}/{}", link.file.name);
            self.0.lock().unwrap().push(link);
            Ok(Made {
                id: "5f2c0a9e1b7d4c3a".to_owned(),
                url,
                expires_at: 1_800_000_000_000,
            })
        })
    }
}

fn live(links: Option<Arc<Asked>>) -> crate::Live {
    crate::Live::new("127.0.0.1:9", false)
        .unwrap()
        .with_links(links.map(|l| l as Arc<dyn Links>))
}

#[test]
fn its_settings_are_checked() {
    let ok = |s: Json| workflow(&s).unwrap_or_else(|e| panic!("{s}: {e}"));
    ok(json!({ "file": "{{ steps.photo }}" }));
    ok(
        json!({ "file": "{{ steps.photo }}", "expires": "7d", "downloads": 1000, "name": "a.jpg", "type": "image/jpeg" }),
    );
    ok(
        json!({ "file": "{{ steps.photo }}", "via": "media", "path": "posts/{{ value.id }}.jpg", "expires": "1m" }),
    );
    for (settings, said) in [
        (json!({}), "share_file.file"),
        (
            json!({ "file": "{{ steps.photo }}", "expires": "8d" }),
            "from 1m to 7d",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "expires": "30s" }),
            "from 1m to 7d",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "downloads": 0 }),
            "1 to 1000",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "downloads": 1001 }),
            "1 to 1000",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "via": "media", "downloads": 2 }),
            "cannot count its downloads",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "path": "a.jpg" }),
            "only with via",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "via": "{{ value.store }}" }),
            "storage credential",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "type": "not a type" }),
            "a media type",
        ),
        (
            json!({ "file": "{{ steps.photo }}", "public": true }),
            "not one of its settings",
        ),
    ] {
        let e = workflow(&settings).unwrap_err();
        assert!(e.contains(said), "{settings}: {e}");
    }
}

#[test]
fn a_link_is_made_for_the_file_renamed_and_its_token_is_kept_out_of_the_record() {
    on_this_thread(KeepValues::All);
    let asked = Arc::new(Asked::default());
    let effects = live(Some(Arc::clone(&asked)));
    let w = workflow(&json!({
        "file": "{{ steps.photo }}", "expires": "2h", "downloads": 3, "name": "card.txt", "type": "text/plain",
    }))
    .unwrap();
    let record = block(crate::run::run(&w, &event(), &effects));
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let link = result(&record, "link");
    assert_eq!(
        link["url"],
        format!("https://files.example.com/links/{TOKEN}/card.txt")
    );
    assert_eq!(link["id"], "5f2c0a9e1b7d4c3a");
    assert_eq!(link["expires_at"], "2027-01-15T08:00:00Z");
    assert_eq!(
        (link["name"].clone(), link["size"].clone()),
        (json!("card.txt"), json!(5))
    );
    assert_eq!(link["downloads"], 3);
    let made = asked.0.lock().unwrap();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].file.bytes.as_slice(), b"hello");
    assert_eq!(made[0].expires, std::time::Duration::from_secs(7200));
    assert_eq!(
        (made[0].workflow.as_str(), made[0].step.as_str()),
        ("share", "link")
    );

    // What the history keeps: the link, its id and when it expires - its token hidden.
    let mut kept = record.to_json();
    assert!(kept.to_string().contains(TOKEN));
    assert!(hide(&mut kept));
    assert!(!kept.to_string().contains(TOKEN));
    assert_eq!(
        kept["steps"][1]["result"]["url"],
        format!("https://files.example.com/links/{HIDDEN}/card.txt")
    );
    assert_eq!(kept["steps"][1]["result"]["expires_at"], "2027-01-15T08:00:00Z");
}

#[test]
fn a_test_run_and_a_preview_show_the_link_without_making_it() {
    on_this_thread(KeepValues::All);
    let w = workflow(&json!({ "file": "{{ steps.photo }}" })).unwrap();
    let tested = block(crate::run::run(&w, &event(), &DryRun::default()));
    let link = result(&tested, "link");
    assert_eq!(
        (link["url"].clone(), link["test"].clone()),
        (Json::Null, json!("not shared"))
    );
    assert_eq!(link["name"], "photo.txt");

    let asked = Arc::new(Asked::default());
    let preview = crate::Preview::new(Arc::new(live(Some(Arc::clone(&asked)))));
    let previewed = block(crate::run::run(&w, &event(), &preview));
    assert_eq!(result(&previewed, "link")["test"], "not shared");
    assert!(asked.0.lock().unwrap().is_empty(), "a preview makes no link");
}

#[test]
fn links_off_and_keeping_nothing_fail_saying_what_to_do() {
    let w = workflow(&json!({ "file": "{{ steps.photo }}" })).unwrap();
    on_this_thread(KeepValues::All);
    let off = failed(&block(crate::run::run(&w, &event(), &live(None))));
    assert!(
        off.contains("file links are off") && off.contains("--file-links") && off.contains("via:"),
        "{off}"
    );
    on_this_thread(KeepValues::None);
    let asked = Arc::new(Asked::default());
    let refused = failed(&block(crate::run::run(
        &w,
        &event(),
        &live(Some(Arc::clone(&asked))),
    )));
    assert!(
        refused.contains("keeps nothing") && refused.contains("via:"),
        "{refused}"
    );
    assert!(asked.0.lock().unwrap().is_empty());
    on_this_thread(KeepValues::All);
}

/// Effects with one S3 credential, its store reached as a real run's are: each request kept, and answered as S3
/// would - nothing there yet, then stored.
#[derive(Default)]
struct Store {
    sent: Mutex<Vec<HttpRequest>>,
    places: crate::storage::Places,
}

impl Effects for Store {
    fn http<'a>(&'a self, _: HttpRequest) -> crate::agent::Pending<'a> {
        Box::pin(async { Err("not this way".to_owned()) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> crate::agent::Pending<'a> {
        Box::pin(async { Err("no topics".to_owned()) })
    }
    fn file<'a>(&'a self, _: &'a str) -> crate::agent::Pending<'a> {
        Box::pin(async { Err("no files".to_owned()) })
    }
    fn credential(&self, name: &str) -> Result<Credential, String> {
        assert_eq!(name, "media");
        let fields: BTreeMap<String, String> = [
            ("access_key", "AKIDEXAMPLE"),
            ("secret_key", "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY"),
            ("region", "eu-west-1"),
            ("bucket", "posts"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
        Ok(Credential {
            kind: "s3".to_owned(),
            fields,
        })
    }
    fn storage(&self) -> crate::storage::Reach<'_> {
        crate::storage::Reach::Live(&self.places)
    }
    fn http_bytes<'a>(
        &'a self,
        request: HttpRequest,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<crate::files::RawAnswer, String>> + Send + 'a>> {
        Box::pin(async move {
            let status = if request.method == "HEAD" { 404 } else { 200 };
            self.sent.lock().unwrap().push(request);
            Ok(crate::files::RawAnswer {
                answer: Value::from_json(&json!({ "status": status, "headers": {} })),
                body: Some(Vec::new()),
            })
        })
    }
}

impl std::fmt::Debug for Store {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Store")
    }
}

#[test]
fn via_a_store_the_file_is_written_there_and_its_address_presigned() {
    on_this_thread(KeepValues::None); // a store of the customer's own: fine where nothing is kept
    let w = workflow(
        &json!({ "file": "{{ steps.photo }}", "via": "media", "expires": "1d", "type": "image/png" }),
    )
    .unwrap();
    let store = Store::default();
    let record = block(crate::run::run(&w, &event(), &store));
    on_this_thread(KeepValues::All);
    assert_eq!(record.outcome, Outcome::Done, "{:?}", record.outcome);
    let link = result(&record, "link");
    let url = link["url"].as_str().unwrap();
    let path = link["path"].as_str().unwrap();
    assert!(
        path.starts_with("openduct-links/") && path.ends_with("/photo.txt"),
        "{path}"
    );
    assert!(
        url.starts_with("https://posts.s3.eu-west-1.amazonaws.com/openduct-links/")
            && url.contains("X-Amz-Signature=")
            && url.contains("X-Amz-Expires=86400"),
        "{url}"
    );
    assert_eq!(
        (link["via"].clone(), link["type"].clone()),
        (json!("media"), json!("image/png"))
    );
    let sent = store.sent.lock().unwrap();
    let put = sent
        .iter()
        .find(|r| r.method == "PUT")
        .expect("the file written to the store");
    assert_eq!(put.body.as_ref().unwrap().1, b"hello");
    assert_eq!(put.body.as_ref().unwrap().0, "image/png");

    // A test run reaches no store: it says where it would write.
    let tested = block(crate::run::run(&w, &event(), &DryRun::default()));
    let shown = result(&tested, "link");
    assert_eq!(
        (shown["url"].clone(), shown["test"].clone()),
        (Json::Null, json!("not sent"))
    );
    assert_eq!(shown["via"], "media");
}
