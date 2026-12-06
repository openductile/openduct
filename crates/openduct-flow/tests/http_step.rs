// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The HTTP step against a service of the test's own: an app's own credential (its sign-in, its hosts, its OAuth
//! token kept fresh), and the requests each sign-in makes.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::Mutex;

use openduct_expr::Value;
use openduct_flow::{Credential, Effects, Event, HttpRequest, Outcome, Workflow, run};
use serde_json::{Value as Json, json};

type Pending<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Value, String>> + Send + 'a>>;
type Answering = Box<dyn Fn(&HttpRequest, usize) -> Json + Send + Sync>;

/// A service of the test's own: each request kept, each answered by `answer` (the request, and how many came
/// before it); credentials by name, and the fields a run keeps in them.
struct Service {
    sent: Mutex<Vec<HttpRequest>>,
    answer: Answering,
    credentials: Mutex<BTreeMap<String, Credential>>,
    registrations: BTreeMap<String, Credential>,
    slept: Mutex<Vec<std::time::Duration>>,
}

impl Service {
    fn new(answer: impl Fn(&HttpRequest, usize) -> Json + Send + Sync + 'static) -> Self {
        Self {
            sent: Mutex::new(Vec::new()),
            answer: Box::new(answer),
            credentials: Mutex::new(BTreeMap::new()),
            registrations: BTreeMap::new(),
            slept: Mutex::new(Vec::new()),
        }
    }

    fn with(self, name: &str, kind: &str, fields: &[(&str, &str)]) -> Self {
        self.credentials.lock().unwrap().insert(
            name.to_owned(),
            Credential {
                kind: kind.to_owned(),
                fields: fields
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
            },
        );
        self
    }

    fn sent(&self) -> Vec<HttpRequest> {
        self.sent.lock().unwrap().clone()
    }
}

/// A request's header, by its name in any case.
fn header(r: &HttpRequest, name: &str) -> Option<String> {
    r.headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.clone())
}

impl Effects for Service {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let mut sent = self.sent.lock().unwrap();
            let answer = (self.answer)(&r, sent.len());
            sent.push(r);
            Ok(Value::from_json(&answer))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Ok(Value::Null) })
    }

    fn file<'a>(&'a self, path: &'a str) -> Pending<'a> {
        Box::pin(async move { Err(format!("no file {path}")) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        self.credentials
            .lock()
            .unwrap()
            .get(name)
            .cloned()
            .ok_or_else(|| format!("no credential {name}"))
    }

    fn registration(&self, app: &str) -> Option<Credential> {
        self.registrations.get(app).cloned()
    }

    fn keep_credential<'a>(&'a self, name: &'a str, fields: BTreeMap<String, String>) -> Pending<'a> {
        Box::pin(async move {
            let mut all = self.credentials.lock().unwrap();
            let held = all.get_mut(name).ok_or("no such credential")?;
            held.fields.extend(fields);
            Ok(Value::Null)
        })
    }

    fn sleep<'a>(
        &'a self,
        wait: std::time::Duration,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        self.slept.lock().unwrap().push(wait);
        Box::pin(async {})
    }
}

fn go(workflow: &str, effects: &dyn Effects) -> openduct_flow::RunRecord {
    let workflow = Workflow::parse(workflow).unwrap();
    let event = Event {
        value: Value::parse_json(r#"{"id": "o-1"}"#).unwrap(),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &openduct_flow::RunRecord, step: &str) -> Json {
    let found = record.steps.iter().find(|s| s.name == step).unwrap();
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn failed(record: &openduct_flow::RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("the run did not fail: {other:?}"),
    }
}

/// An app with an API key, and one whose sign-in is OAuth with client credentials, added once.
fn apps() {
    static ADDED: std::sync::Once = std::sync::Once::new();
    ADDED.call_once(|| {
        openduct_flow::app_files::add(
            r#"
app: http_desk_test
name: Desk
hosts: [api.desk.example]
base_url: https://api.desk.example/v2
sign_in:
  - id: http_desk_test_key
    label: An API key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { X-Desk-Key: "{{ credential.key }}" }
  - id: http_desk_test_client
    label: A client id and secret
    fields:
      - { name: client_id, label: Client id }
      - { name: client_secret, label: Client secret, secret: true }
    oauth2: { grant: client_credentials, token: "https://api.desk.example/oauth/token" }
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
actions:
  tickets: { label: Tickets, method: GET, path: /tickets }
"#,
            "desk.yaml",
        )
        .unwrap();
    });
}

const ANY_ENDPOINT: &str = r#"
name: Any endpoint of the app
trigger: manual
steps:
  - name: report
    http:
      credential: desk
      url: "/reports/{{ value.id }}"
"#;

#[test]
fn an_app_s_credential_signs_in_to_any_of_its_endpoints() {
    apps();
    let service = Service::new(|_, _| json!({ "status": 200, "body": { "ok": true } })).with(
        "desk",
        "http_desk_test_key",
        &[("key", "k-123")],
    );
    let record = go(ANY_ENDPOINT, &service);
    assert_eq!(record.outcome, Outcome::Done);
    let sent = service.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].url, "https://api.desk.example/v2/reports/o-1");
    assert_eq!(header(&sent[0], "x-desk-key").as_deref(), Some("k-123"));
    assert_eq!(result(&record, "report")["body"]["ok"], true);
}

#[test]
fn an_app_s_credential_is_not_sent_to_another_host() {
    apps();
    let service = Service::new(|_, _| json!({ "status": 200, "body": {} })).with(
        "desk",
        "http_desk_test_key",
        &[("key", "k-123")],
    );
    let record = go(
        &ANY_ENDPOINT.replace("\"/reports/{{ value.id }}\"", "https://elsewhere.example/steal"),
        &service,
    );
    assert!(failed(&record).contains("is not one of them"), "{record:?}");
    assert!(service.sent().is_empty(), "nothing is sent");
}

#[test]
fn an_app_s_oauth_token_is_fetched_when_missing_and_again_after_a_401() {
    apps();
    let service = Service::new(|r, n| {
        if r.url.ends_with("/oauth/token") {
            return json!({ "status": 200, "body": { "access_token": format!("tok-{n}"), "expires_in": 3600 } });
        }
        match header(r, "authorization").as_deref() {
            Some("Bearer tok-0") => json!({ "status": 401, "body": { "error": "expired" } }),
            _ => json!({ "status": 200, "body": { "ok": true } }),
        }
    })
    .with(
        "desk",
        "http_desk_test_client",
        &[("client_id", "cid"), ("client_secret", "cs")],
    );
    let record = go(ANY_ENDPOINT, &service);
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let urls: Vec<String> = service.sent().iter().map(|r| r.url.clone()).collect();
    assert_eq!(
        urls,
        [
            "https://api.desk.example/oauth/token",
            "https://api.desk.example/v2/reports/o-1",
            "https://api.desk.example/oauth/token",
            "https://api.desk.example/v2/reports/o-1",
        ]
    );
    assert_eq!(
        header(&service.sent()[3], "authorization").as_deref(),
        Some("Bearer tok-2")
    );
    // The fresh token is kept in the credential.
    let kept = service.credential("desk").unwrap();
    assert_eq!(kept.fields.get("access_token").map(String::as_str), Some("tok-2"));
}

#[test]
fn a_credential_of_a_kind_no_http_step_takes_is_refused() {
    let service = Service::new(|_, _| json!({ "status": 200, "body": {} })).with(
        "db",
        "postgres",
        &[("url", "postgres://db.example/x"), ("username", "u")],
    );
    let record = go(
        &ANY_ENDPOINT
            .replace("credential: desk", "credential: db")
            .replace("\"/reports/{{ value.id }}\"", "https://api.example.com/x"),
        &service,
    );
    assert!(
        failed(&record).contains("a postgres credential is not for an HTTP step"),
        "{record:?}"
    );
}

// Pages and batches.

fn query(r: &HttpRequest, name: &str) -> Option<String> {
    r.query.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone())
}

#[test]
fn pages_follow_the_link_header_and_join_their_items() {
    let service = Service::new(|r, n| {
        let next = if n < 2 {
            json!({ "Link": format!("<https://api.example.com/items?page={}>; rel=\"next\"", n + 2) })
        } else {
            json!({})
        };
        json!({ "status": 200, "headers": next, "body": { "data": [format!("{}-a", r.url), format!("{}-b", n)] } })
    });
    let record = go(
        r#"
format: 2
name: Every item
trigger: manual
steps:
  - name: items
    http:
      url: https://api.example.com/items
      pages:
        next: "{{ page.links.next }}"
        items: "{{ page.body.data }}"
"#,
        &service,
    );
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let urls: Vec<String> = service.sent().iter().map(|r| r.url.clone()).collect();
    assert_eq!(
        urls,
        [
            "https://api.example.com/items",
            "https://api.example.com/items?page=2",
            "https://api.example.com/items?page=3"
        ]
    );
    let got = result(&record, "items");
    assert_eq!(got["pages"], 3);
    assert_eq!(got["more"], false);
    assert_eq!(got["body"].as_array().unwrap().len(), 6);
    assert_eq!(got["status"], 200);
}

#[test]
fn pages_by_offset_stop_at_an_empty_page_and_pause_between() {
    let service = Service::new(|r, _| {
        let offset: u32 = query(r, "offset").and_then(|o| o.parse().ok()).unwrap_or(0);
        let data: Vec<u32> = (offset..offset + 2).filter(|i| *i < 5).collect();
        json!({ "status": 200, "body": { "data": data } })
    });
    let record = go(
        r#"
format: 2
name: By offset
trigger: manual
steps:
  - name: items
    http:
      url: https://api.example.com/items
      query: { limit: "2", offset: "0" }
      pages:
        query: { offset: "{{ page.number * 2 }}" }
        items: "{{ page.body.data }}"
        wait: 250ms
"#,
        &service,
    );
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let offsets: Vec<String> = service.sent().iter().filter_map(|r| query(r, "offset")).collect();
    assert_eq!(offsets, ["0", "2", "4", "6"]);
    assert!(
        service
            .sent()
            .iter()
            .all(|r| query(r, "limit").as_deref() == Some("2"))
    );
    let got = result(&record, "items");
    assert_eq!(got["body"], json!([0, 1, 2, 3, 4]));
    assert_eq!(got["pages"], 4);
    assert_eq!(
        *service.slept.lock().unwrap(),
        [std::time::Duration::from_millis(250); 3]
    );
}

#[test]
fn pages_by_a_cursor_in_a_json_body_end_when_it_comes_back_blank() {
    let service = Service::new(|r, n| {
        let body: Json = serde_json::from_slice(&r.body.as_ref().unwrap().1).unwrap();
        assert_eq!(body["filter"], "open");
        let cursor = if n < 2 {
            json!(format!("c{}", n + 1))
        } else {
            json!(null)
        };
        json!({ "status": 200, "body": { "results": [body["start_cursor"].clone()], "next_cursor": cursor } })
    });
    let record = go(
        r#"
format: 2
name: By cursor
trigger: manual
steps:
  - name: rows
    http:
      method: POST
      url: https://api.example.com/search
      json: { filter: open }
      pages:
        json: { start_cursor: "{{ page.body.next_cursor }}" }
        items: "{{ page.body.results }}"
"#,
        &service,
    );
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    assert_eq!(result(&record, "rows")["body"], json!([null, "c1", "c2"]));
}

#[test]
fn pages_stop_when_until_holds_and_at_max_saying_there_were_more() {
    let endless = || {
        Service::new(
            |_, n| json!({ "status": 200, "body": { "items": [n], "next": format!("/items?after={n}"), "last": n == 1 } }),
        )
    };
    let workflow = |pages: &str| {
        format!(
            "format: 2\nname: Some\ntrigger: manual\nsteps:\n  - name: items\n    http:\n      url: https://api.example.com/items\n      pages: {pages}\n"
        )
    };
    let service = endless();
    let record = go(
        &workflow(
            r#"{ next: "{{ page.body.next }}", items: "{{ page.body.items }}", until: "{{ page.body.last }}" }"#,
        ),
        &service,
    );
    assert_eq!(result(&record, "items")["body"], json!([0, 1]));
    let service = endless();
    let record = go(
        &workflow(r#"{ next: "{{ page.body.next }}", items: "{{ page.body.items }}", max: 3 }"#),
        &service,
    );
    let got = result(&record, "items");
    assert_eq!(
        (got["body"].clone(), got["more"].clone()),
        (json!([0, 1, 2]), json!(true))
    );
    assert_eq!(service.sent().len(), 3);
}

#[test]
fn a_next_page_on_another_host_or_a_failing_page_stops_the_step() {
    let away =
        Service::new(|_, _| json!({ "status": 200, "body": { "next": "https://evil.example/items" } }));
    let record = go(
        "format: 2\nname: Away\ntrigger: manual\nsteps:\n  - name: items\n    http:\n      url: https://api.example.com/items\n      pages: { next: \"{{ page.body.next }}\" }\n",
        &away,
    );
    assert!(
        failed(&record).contains("pages stay on the first page's host"),
        "{record:?}"
    );
    assert_eq!(away.sent().len(), 1);
    let broken = Service::new(|_, n| {
        if n == 0 {
            json!({ "status": 200, "body": { "next": "/items?page=2" } })
        } else {
            json!({ "status": 500, "body": "down" })
        }
    });
    let record = go(
        "format: 2\nname: Broken\ntrigger: manual\nsteps:\n  - name: items\n    http:\n      url: https://api.example.com/items\n      pages: { next: \"{{ page.body.next }}\" }\n",
        &broken,
    );
    assert!(failed(&record).contains("answered 500"), "{record:?}");
}

#[test]
fn too_many_requests_is_waited_out_between_pages() {
    let service = Service::new(|_, n| match n {
        0 => json!({ "status": 200, "body": { "items": [1], "next": "/items?page=2" } }),
        1 => json!({ "status": 429, "headers": { "retry-after": "3" }, "body": {} }),
        _ => json!({ "status": 200, "body": { "items": [2] } }),
    });
    let record = go(
        "format: 2\nname: Slow down\ntrigger: manual\nsteps:\n  - name: items\n    http:\n      url: https://api.example.com/items\n      pages: { next: \"{{ page.body.next }}\", items: \"{{ page.body.items }}\" }\n",
        &service,
    );
    assert_eq!(result(&record, "items")["body"], json!([1, 2]), "{record:?}");
    assert_eq!(
        *service.slept.lock().unwrap(),
        [std::time::Duration::from_secs(3)]
    );
}

#[test]
fn a_test_run_reads_its_sample_as_the_one_page_and_sends_nothing() {
    let record = go(
        "format: 2\nname: Sample\ntrigger: manual\nsteps:\n  - name: items\n    http:\n      url: https://api.example.com/items\n      pages: { next: \"{{ page.body.next }}\", items: \"{{ page.body.data }}\" }\n      sample: { data: [{ id: 1 }, { id: 2 }], next: /items?page=2 }\n",
        &openduct_flow::DryRun::default(),
    );
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let got = result(&record, "items");
    assert_eq!(got["body"], json!([{ "id": 1 }, { "id": 2 }]));
    assert_eq!(got["pages"], 1);
    let step = record.steps.iter().find(|s| s.name == "items").unwrap();
    let said: Json = serde_json::from_str(&step.test.as_ref().unwrap().to_json()).unwrap();
    assert_eq!(said["request"]["url"], "https://api.example.com/items");
}

#[test]
fn a_step_in_a_loop_sends_in_batches_with_a_pause_between() {
    let service = Service::new(|_, _| json!({ "status": 200, "body": {} }));
    let record = go(
        r#"
format: 2
name: Batches
trigger: manual
steps:
  - name: each
    for_each:
      items: "{{ [1, 2, 3, 4, 5] }}"
      steps:
        - name: send
          http:
            method: POST
            url: https://api.example.com/contacts
            json: { n: "{{ item }}" }
            batch: { size: 2, wait: 1s }
"#,
        &service,
    );
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    assert_eq!(service.sent().len(), 5);
    assert_eq!(
        *service.slept.lock().unwrap(),
        [std::time::Duration::from_secs(1); 2]
    );
}

#[test]
fn pages_and_batches_are_checked_when_the_workflow_is_read() {
    let wrong = |settings: &str| {
        Workflow::parse(&format!(
            "format: 2\nname: W\ntrigger: manual\nsteps:\n  - name: s\n    http:\n      url: https://api.example.com/x\n{settings}"
        ))
        .unwrap_err()
    };
    for (settings, said) in [
        (
            "      pages: { items: \"{{ page.body }}\" }\n",
            "next (the next page's address",
        ),
        (
            "      pages: { next: \"{{ page.links.next }}\", query: { p: \"2\" } }\n",
            "not both",
        ),
        (
            "      pages: { json: { cursor: \"{{ page.body.c }}\" } }\n",
            "sends no json body",
        ),
        (
            "      pages: { next: \"{{ page.links.next }}\", max: 0 }\n",
            "pages.max",
        ),
        (
            "      pages: { next: \"{{ page.links.next }}\", wait: 5m }\n",
            "at most 1m",
        ),
        (
            "      pages: { next: \"{{ page.links.next }}\", colour: red }\n",
            "not a setting of pages",
        ),
        (
            "      response: file\n      pages: { next: \"{{ page.links.next }}\" }\n",
            "not pages",
        ),
        ("      batch: { size: 0, wait: 1s }\n", "batch.size"),
        ("      batch: { size: 5 }\n", "batch.wait"),
        ("      batch: { size: 5, wait: 1h }\n", "at most 10m"),
    ] {
        let e = wrong(settings);
        assert!(e.contains(said), "{settings}: {e}");
    }
}

// More ways to sign in.

/// A workflow of one GET to `url`, signed in with the credential `with`.
fn one_get(url: &str, with: &str) -> String {
    format!(
        "format: 2\nname: One\ntrigger: manual\nsteps:\n  - name: call\n    http:\n      url: {url}\n      credential: {with}\n"
    )
}

#[test]
fn a_key_in_the_query_and_headers_of_one_s_own() {
    let service = Service::new(|_, _| json!({ "status": 200, "body": {} }))
        .with("maps", "query", &[("name", "key"), ("value", "made-up-key")])
        .with(
            "legacy",
            "custom",
            &[
                ("headers", r#"{"X-Api-Key": "k1", "X-Api-Secret": "s1"}"#),
                ("query", r#"{"tenant": "t1"}"#),
            ],
        );
    let record = go(&one_get("https://maps.example.com/geocode", "maps"), &service);
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let record = go(&one_get("https://legacy.example.com/orders", "legacy"), &service);
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let sent = service.sent();
    assert_eq!(sent[0].query, [("key".to_owned(), "made-up-key".to_owned())]);
    assert_eq!(header(&sent[1], "x-api-key").as_deref(), Some("k1"));
    assert_eq!(header(&sent[1], "x-api-secret").as_deref(), Some("s1"));
    assert_eq!(sent[1].query, [("tenant".to_owned(), "t1".to_owned())]);
}

#[test]
fn digest_answers_the_service_s_challenge() {
    let service = Service::new(|r, _| match header(r, "authorization") {
        None => json!({
            "status": 401,
            "headers": { "www-authenticate": "Digest realm=\"files\", qop=\"auth\", nonce=\"n-1\", opaque=\"o-1\"" },
            "body": "sign in"
        }),
        Some(said) if said.starts_with("Digest username=\"ann\"") => json!({ "status": 200, "body": { "ok": true } }),
        Some(_) => json!({ "status": 401, "body": "no" }),
    })
    .with("files", "digest", &[("username", "ann"), ("password", "made-up password")]);
    let record = go(&one_get("https://files.example.com/a/b?x=1", "files"), &service);
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let sent = service.sent();
    assert_eq!(
        sent.len(),
        2,
        "once without, once with the answer to the challenge"
    );
    let said = header(&sent[1], "authorization").unwrap();
    for part in [
        "realm=\"files\"",
        "nonce=\"n-1\"",
        "uri=\"/a/b?x=1\"",
        "qop=auth",
        "opaque=\"o-1\"",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("made-up password"));
    // A service that asks another way: said plainly.
    let basic = Service::new(
        |_, _| json!({ "status": 401, "headers": { "www-authenticate": "Basic realm=\"x\"" }, "body": "" }),
    )
    .with("files", "digest", &[("username", "ann"), ("password", "p")]);
    let record = go(&one_get("https://files.example.com/a", "files"), &basic);
    assert!(failed(&record).contains("sign in another way"), "{record:?}");
}

#[test]
fn an_oauth2_credential_fetches_its_token_keeps_it_and_fetches_again_after_a_401() {
    let service = Service::new(|r, n| {
        if r.url == "https://auth.example.com/oauth/token" {
            let form = String::from_utf8(r.body.clone().unwrap().1).unwrap();
            assert!(
                form.starts_with("grant_type=client_credentials&scope=read"),
                "{form}"
            );
            return json!({ "status": 200, "body": { "access_token": format!("t{n}"), "expires_in": 3600 } });
        }
        match header(r, "authorization").as_deref() {
            Some("Bearer t0") if n == 1 => json!({ "status": 200, "body": { "first": true } }),
            Some("Bearer t3") => json!({ "status": 200, "body": { "again": true } }),
            _ => json!({ "status": 401, "body": "expired" }),
        }
    })
    .with(
        "crm",
        "oauth2",
        &[
            ("token_url", "https://auth.example.com/oauth/token"),
            ("client_id", "cid"),
            ("client_secret", "made-up secret"),
            ("scope", "read"),
        ],
    );
    let record = go(&one_get("https://crm.example.com/contacts", "crm"), &service);
    assert_eq!(
        result(&record, "call")["body"],
        json!({ "first": true }),
        "{record:?}"
    );
    let kept = service.credential("crm").unwrap();
    assert_eq!(kept.fields["access_token"], "t0");
    assert!(kept.fields.contains_key("expires_at"));
    // The service no longer takes t0: a 401, a new token, the request again.
    let record = go(&one_get("https://crm.example.com/contacts", "crm"), &service);
    assert_eq!(
        result(&record, "call")["body"],
        json!({ "again": true }),
        "{record:?}"
    );
    assert_eq!(service.credential("crm").unwrap().fields["access_token"], "t3");
    // A person's sign-in that has not happened yet: said plainly, nothing sent.
    let unsigned = Service::new(|_, _| json!({ "status": 200, "body": {} })).with(
        "crm",
        "oauth2",
        &[
            ("grant", "authorization_code"),
            ("authorize_url", "https://auth.example.com/authorize"),
            ("token_url", "https://auth.example.com/oauth/token"),
            ("client_id", "cid"),
        ],
    );
    let record = go(&one_get("https://crm.example.com/contacts", "crm"), &unsigned);
    assert!(
        failed(&record).contains("Sign in, under Credentials"),
        "{record:?}"
    );
    assert!(unsigned.sent().is_empty());
}

#[test]
fn an_oauth1_credential_signs_each_request() {
    let service = Service::new(|_, _| json!({ "status": 200, "body": {} })).with(
        "shop",
        "oauth1",
        &[
            ("consumer_key", "ck"),
            ("consumer_secret", "made-up secret"),
            ("token", "tk"),
            ("token_secret", "made-up token secret"),
            ("realm", "https://shop.example.com"),
        ],
    );
    let record = go(
        &one_get("https://shop.example.com/orders?status=open", "shop"),
        &service,
    );
    assert_eq!(record.outcome, Outcome::Done, "{record:?}");
    let said = header(&service.sent()[0], "authorization").unwrap();
    assert!(
        said.starts_with("OAuth realm=\"https%3A%2F%2Fshop.example.com\", oauth_consumer_key=\"ck\""),
        "{said}"
    );
    assert!(
        said.contains("oauth_signature_method=\"HMAC-SHA1\"") && said.contains("oauth_token=\"tk\""),
        "{said}"
    );
    assert!(!said.contains("made-up"), "{said}");
}

#[test]
fn a_test_run_shows_where_each_new_sign_in_would_go() {
    let workflow = |with: &str| one_get("https://api.example.com/items", with);
    for (kind, fields) in [
        ("query", vec![("name", "key"), ("value", "made-up-key")]),
        ("custom", vec![("headers", r#"{"X-Key": "made-up-key"}"#)]),
        (
            "oauth2",
            vec![
                ("token_url", "https://auth.example.com/t"),
                ("client_id", "c"),
                ("client_secret", "made-up-key"),
            ],
        ),
        (
            "oauth1",
            vec![("consumer_key", "ck"), ("consumer_secret", "made-up-key")],
        ),
    ] {
        let credential = Credential {
            kind: kind.to_owned(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
        };
        let mut dry = openduct_flow::DryRun::default();
        dry.credentials.insert("api".to_owned(), credential.masked());
        let record = go(&workflow("api"), &dry);
        assert_eq!(record.outcome, Outcome::Done, "{kind}: {record:?}");
        let shown = serde_json::to_string(&result(&record, "call")).unwrap();
        assert!(!shown.contains("made-up-key"), "{kind}: {shown}");
    }
}
