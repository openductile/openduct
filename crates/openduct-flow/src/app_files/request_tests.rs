// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an action's request is made of beyond a path and a body: a record sent empty, an identifier of its own,
//! and where a list's next page is asked for.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::{AppDef, request};
use crate::apps::Credential;

const SHOP: &str = r#"
app: stock_test
name: Stock
hosts: [api.stock.example, files.stock.example]
base_url: https://api.stock.example/v1
sign_in:
  - id: stock_test
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  search:
    label: Search
    method: POST
    path: /search
    inputs:
      - { name: filter, label: A filter, kind: record }
      - { name: note, label: A note }
    send: { query: {}, filter: "{{ input.filter }}", options: { note: "{{ input.note }}" }, id: "{{ uuid() }}" }
  chat:
    label: Ask
    method: POST
    path: /chat
    inputs:
      - { name: inputs, label: The variables, kind: record }
      - { name: query, label: The question, required: true }
      - { name: vars, label: More variables, kind: record }
    send: { inputs: "{{ input.inputs }}", query: "{{ input.query }}", meta: { vars: "{{ input.vars }}" } }
    keep_empty: [inputs, meta.vars]
"#;

fn key() -> Credential {
    Credential {
        kind: "stock_test".to_owned(),
        fields: [("key".to_owned(), "k1".to_owned())].into(),
    }
}

fn body(r: &crate::run::HttpRequest) -> Json {
    serde_json::from_slice(&r.body.as_ref().unwrap().1).unwrap()
}

#[test]
fn a_record_written_empty_is_sent_and_one_left_empty_is_not() {
    let app = AppDef::parse(SHOP, "stock.yaml").unwrap();
    let (_, search) = app.action(Some("search")).unwrap();
    let sent = |inputs: Json| {
        let mut b = body(&request(&app, search, &key(), &Value::from_json(&inputs), &Value::Null).unwrap());
        let id = b.as_object_mut().unwrap().remove("id").unwrap();
        (b, id.as_str().unwrap().to_owned())
    };
    // `query: {}` is what the service asks for; `options`, whose one field was not given, is left out.
    let (b, first) = sent(json!({}));
    assert_eq!(b, json!({ "query": {} }));
    // An input that comes as an empty record is still a field left empty.
    let (b, second) = sent(json!({ "filter": {}, "note": "urgent" }));
    assert_eq!(b, json!({ "query": {}, "options": { "note": "urgent" } }));
    // An identifier of the request's own: a new one each time.
    assert_eq!((first.len(), second.len()), (36, 36));
    assert_ne!(first, second);
}

#[test]
fn a_field_the_action_keeps_is_sent_empty_when_it_comes_empty() {
    let app = AppDef::parse(SHOP, "stock.yaml").unwrap();
    let (_, chat) = app.action(Some("chat")).unwrap();
    let sent =
        |inputs: Json| body(&request(&app, chat, &key(), &Value::from_json(&inputs), &Value::Null).unwrap());
    // Not given, or given empty: an empty record all the same, where a field not kept is left out.
    let empty = json!({ "inputs": {}, "query": "Hi", "meta": { "vars": {} } });
    assert_eq!(sent(json!({ "query": "Hi" })), empty);
    assert_eq!(sent(json!({ "query": "Hi", "inputs": {}, "vars": {} })), empty);
    // Given: sent as it is.
    assert_eq!(
        sent(json!({ "query": "Hi", "inputs": { "city": "Oslo" } })),
        json!({ "inputs": { "city": "Oslo" }, "query": "Hi", "meta": { "vars": {} } })
    );
    // A field send does not write, or a body that is not JSON, is refused when the app is read.
    let wrong = |from: &str, to: &str| AppDef::parse(&SHOP.replace(from, to), "stock.yaml").unwrap_err();
    assert!(
        wrong(
            "keep_empty: [inputs, meta.vars]",
            "keep_empty: [inputs, meta.other]"
        )
        .contains("actions.chat.keep_empty: send writes no field meta.other")
    );
    assert!(
        wrong("    path: /chat\n", "    path: /chat\n    body: form\n")
            .contains("actions.chat.keep_empty: only a JSON body keeps a field empty")
    );
}

const PAGES: &str = r#"
app: pages_test
name: Pages
hosts: [api.pages.example]
base_url: https://api.pages.example/v2
base_url_field: url
sign_in:
  - id: pages_test
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
      - { name: url, label: A server of your own, optional: true }
    query: { key: "{{ credential.key }}" }
actions:
  orders:
    label: Orders
    method: GET
    path: /orders
    query: { limit: "2" }
    items: value.data
    next: value.next
  find:
    label: Find
    method: POST
    path: /find
    inputs:
      - { name: status, label: A status }
    send: { filter: { status: "{{ input.status }}" }, paging: { size: 2 } }
    page_in: body
    items: value.data
    next: "has(value.cursor) ? {'paging': {'size': 2, 'cursor': value.cursor}} : null"
  export:
    label: Export
    method: POST
    path: /export
    body: form
    send: { size: "2" }
    page_in: body
    items: value.data
    next: "has(value.cursor) ? {'cursor': value.cursor} : null"
"#;

fn pages_key(url: Option<&str>) -> Credential {
    let mut fields: std::collections::BTreeMap<String, String> = [("key".to_owned(), "k1".to_owned())].into();
    fields.extend(url.map(|u| ("url".to_owned(), u.to_owned())));
    Credential {
        kind: "pages_test".to_owned(),
        fields,
    }
}

#[test]
fn a_next_page_given_as_a_path_is_asked_of_the_same_server() {
    let app = AppDef::parse(PAGES, "pages.yaml").unwrap();
    let (_, orders) = app.action(Some("orders")).unwrap();
    let next = Value::text("/v2/orders?cursor=b&limit=2");
    let r = request(&app, orders, &pages_key(None), &Value::Null, &next).unwrap();
    assert_eq!(r.url, "https://api.pages.example/v2/orders?cursor=b&limit=2");
    // It says what it asks already: the action's query is not added again, the sign-in's key still is.
    assert_eq!(r.query, [("key".to_owned(), "k1".to_owned())]);
    // A server of the credential's own: the path is asked of it, port and all.
    let own = pages_key(Some("http://127.0.0.1:8099/api"));
    let r = request(&app, orders, &own, &Value::Null, &next).unwrap();
    assert_eq!(r.url, "http://127.0.0.1:8099/v2/orders?cursor=b&limit=2");
    // An address of another server is still only one of the app's hosts, however it is written.
    for away in ["https://evil.example/v2/orders", "//evil.example/v2/orders"] {
        for credential in [pages_key(None), own.clone()] {
            let e = request(&app, orders, &credential, &Value::Null, &Value::text(away)).unwrap_err();
            assert!(
                e.contains("not one of the app's hosts") || e.contains("is not an address"),
                "{away}: {e}"
            );
        }
    }
}

#[test]
fn a_cursor_goes_where_a_json_or_a_form_body_keeps_it() {
    let app = AppDef::parse(PAGES, "pages.yaml").unwrap();
    let (_, find) = app.action(Some("find")).unwrap();
    let inputs = Value::from_json(&json!({ "status": "open" }));
    let first = request(&app, find, &pages_key(None), &inputs, &Value::Null).unwrap();
    assert_eq!(
        body(&first),
        json!({ "filter": { "status": "open" }, "paging": { "size": 2 } })
    );
    // What `next` gives takes the place of the body's own of that name, whole.
    let page = Value::from_json(&json!({ "paging": { "size": 2, "cursor": "b" } }));
    let second = request(&app, find, &pages_key(None), &inputs, &page).unwrap();
    assert_eq!(
        body(&second),
        json!({ "filter": { "status": "open" }, "paging": { "size": 2, "cursor": "b" } })
    );
    assert_eq!(
        second.query,
        [("key".to_owned(), "k1".to_owned())],
        "not in the query"
    );
    // A form's fields.
    let (_, export) = app.action(Some("export")).unwrap();
    let page = Value::from_json(&json!({ "cursor": "c d" }));
    let r = request(&app, export, &pages_key(None), &Value::Null, &page).unwrap();
    assert_eq!(String::from_utf8(r.body.unwrap().1).unwrap(), "size=2&cursor=c+d");
}

#[test]
fn an_action_names_a_host_of_its_own_from_the_app_s() {
    let text = SHOP.replace(
        "    method: POST\n    path: /search\n",
        "    method: POST\n    path: /search\n    base_url: https://files.stock.example/upload/v3\n",
    );
    let app = AppDef::parse(&text, "stock.yaml").unwrap();
    let (_, search) = app.action(Some("search")).unwrap();
    let r = request(&app, search, &key(), &Value::Null, &Value::Null).unwrap();
    assert_eq!(r.url, "https://files.stock.example/upload/v3/search");
    assert!(
        r.headers
            .contains(&("authorization".to_owned(), "Bearer k1".to_owned())),
        "signed in as on the app's own host"
    );
    // Only a host the app lists, over https; and it reads what a request's text reads.
    let wrong = |base: &str| {
        AppDef::parse(
            &text.replace("https://files.stock.example/upload/v3", base),
            "stock.yaml",
        )
        .unwrap_err()
    };
    assert!(
        wrong("https://files.elsewhere.example/v3")
            .contains("actions.search.base_url: files.elsewhere.example is not among its hosts")
    );
    assert!(
        wrong("http://files.stock.example/v3").contains("actions.search.base_url: is an https:// address")
    );
    assert!(wrong("\"https://{{ value.host }}/v3\"").contains("actions.search.base_url: reads value"));
    // One an input fills in is checked as each request is made.
    let named = text.replace(
        "base_url: https://files.stock.example/upload/v3",
        "base_url: \"https://{{ input.note }}.stock.example/v3\"",
    );
    let app = AppDef::parse(&named, "stock.yaml").unwrap();
    let (_, search) = app.action(Some("search")).unwrap();
    let at = |note: &str| {
        request(
            &app,
            search,
            &key(),
            &Value::from_json(&json!({ "note": note })),
            &Value::Null,
        )
        .map(|r| r.url)
    };
    assert_eq!(at("files").unwrap(), "https://files.stock.example/v3/search");
    assert!(
        at("evil.example/x?")
            .unwrap_err()
            .contains("not one of the app's hosts")
    );
}

const DAV: &str = r#"
app: dav_test
name: Files
hosts: [cloud.dav.example]
base_url: https://cloud.dav.example/remote.php/dav/files/ann
sign_in:
  - id: dav_test
    label: A password
    fields:
      - { name: password, label: The app password, secret: true }
    basic: { username: ann, password: "{{ credential.password }}" }
actions:
  list:
    label: A folder's files
    method: PROPFIND
    path: "/{{ input.folder }}"
    inputs:
      - { name: folder, label: The folder, required: true }
    headers: { Depth: "1" }
  make:
    label: Make a folder
    write: true
    method: MKCOL
    path: "/{{ input.folder }}"
    inputs:
      - { name: folder, label: The folder, required: true }
  rename:
    label: Move a file
    write: true
    method: move
    path: "/{{ input.from }}"
    inputs:
      - { name: from, label: From, required: true }
      - { name: to, label: To, required: true }
    headers: { Destination: "https://cloud.dav.example/remote.php/dav/files/ann/{{ input.to }}", Overwrite: F }
"#;

#[test]
fn an_action_names_any_method_the_service_takes() {
    let app = AppDef::parse(DAV, "dav.yaml").unwrap();
    let key = Credential {
        kind: "dav_test".to_owned(),
        fields: [("password".to_owned(), "app-pass-1".to_owned())].into(),
    };
    let made = |name: &str, inputs: Json| {
        let (_, action) = app.action(Some(name)).unwrap();
        request(&app, action, &key, &Value::from_json(&inputs), &Value::Null).unwrap()
    };
    // A listing (WebDAV's PROPFIND, its depth in a header) and a new folder: the method as written, and no body -
    // the inputs are a body only for POST, PUT and PATCH (a MKCOL with one is refused).
    let list = made("list", json!({ "folder": "Invoices" }));
    assert_eq!(
        (list.method.as_str(), list.read, list.body.is_none()),
        ("PROPFIND", true, true)
    );
    assert!(list.headers.contains(&("depth".to_owned(), "1".to_owned())));
    let make = made("make", json!({ "folder": "Invoices/2026" }));
    assert_eq!(
        (
            make.method.as_str(),
            make.url.as_str(),
            make.read,
            make.body.is_none()
        ),
        (
            "MKCOL",
            "https://cloud.dav.example/remote.php/dav/files/ann/Invoices/2026",
            false,
            true
        )
    );
    // A method is read in capitals, as GET is.
    let moved = made("rename", json!({ "from": "a.pdf", "to": "Invoices/a.pdf" }));
    assert_eq!(moved.method, "MOVE");
    assert!(moved.headers.contains(&(
        "destination".to_owned(),
        "https://cloud.dav.example/remote.php/dav/files/ann/Invoices/a.pdf".to_owned()
    )));
    // A method that is no method, a tunnel and an echo are refused when the app is read.
    for wrong in ["MOVE TO", "CONNECT", "TRACE", "M0VE"] {
        let e = AppDef::parse(
            &DAV.replace("method: move", &format!("method: {wrong}")),
            "dav.yaml",
        )
        .unwrap_err();
        assert!(e.contains("actions.rename.method: GET, POST"), "{wrong}: {e}");
    }
}

#[test]
fn an_app_with_no_sign_in_is_used_with_no_credential() {
    let open = "app: open_test\nname: Open\nhosts: [api.open.example]\nbase_url: https://api.open.example\n\
                actions:\n  item: { label: An item, method: GET, path: \"/item/{{ input.id }}\", \
                inputs: [{ name: id, label: Its id, required: true }] }\n";
    let app = super::add(open, "open.yaml").unwrap();
    assert!(app.open);
    // Its one credential kind is of its own name, and holds nothing.
    assert_eq!(app.sign_ins.len(), 1);
    assert!(app.sign_ins[0].id == "open_test" && app.sign_ins[0].fields.is_empty());
    let nobody = Credential {
        kind: "open_test".to_owned(),
        ..Default::default()
    };
    let (_, item) = app.action(Some("item")).unwrap();
    let r = request(
        app,
        item,
        &nobody,
        &Value::from_json(&json!({ "id": 7 })),
        &Value::Null,
    )
    .unwrap();
    assert_eq!(r.url, "https://api.open.example/item/7");
    assert!(
        r.headers.is_empty() && r.query.is_empty(),
        "nothing of a credential"
    );

    // A step of it names no credential, and runs; a step of an app that signs in must still name one.
    let workflow =
        crate::Workflow::parse("name: open\nsteps:\n- name: one\n  open_test: { action: item, id: 7 }\n")
            .unwrap();
    let event = crate::Event {
        value: Value::Null,
        details: Value::Null,
    };
    let record = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(crate::run(&workflow, &event, &crate::DryRun::default()));
    assert_eq!(record.outcome, crate::Outcome::Done, "{}", record.to_json());
    let closed = AppDef::parse(SHOP, "stock.yaml").unwrap();
    assert!(!closed.open);
    let e = super::credential_named(&closed, None, "steps[0].stock_test").unwrap_err();
    assert_eq!(
        e,
        "steps[0].stock_test.credential: the credential to use (a stock_test one)"
    );
    assert_eq!(super::credential_named(&closed, Some("k"), "s").unwrap(), "k");
    assert_eq!(super::credential_named(app, None, "s").unwrap(), "");
}

const SIGNED: &str = r#"
app: signed_test
name: Signed
hosts: [api.signed.example]
base_url: https://api.signed.example
sign_in:
  - id: signed_test
    label: An id and a key
    fields:
      - { name: api_id, label: The id }
      - { name: api_key, label: The key, secret: true }
    headers: { api-auth-id: "{{ credential.api_id }}" }
    sign: { over: query, key: "{{ credential.api_key }}", header: api-auth-signature }
    body: { auth_token: "{{ credential.api_key }}" }
actions:
  customers:
    label: Customers
    method: GET
    path: /Customers
    inputs:
      - { name: name, label: A name }
    query: { customerName: "{{ input.name }}", pageSize: "10" }
    items: value.Items
    next: value.next
  track:
    label: Track
    method: POST
    path: /track
    inputs:
      - { name: event, label: The event }
    send: { event_name: "{{ input.event }}" }
  track_form: { label: Track as a form, method: POST, path: /track, body: form, send: { event_name: signup } }
"#;

#[test]
fn a_sign_in_signs_the_query_as_it_is_sent_and_puts_its_key_in_a_body() {
    use base64::Engine as _;
    let app = AppDef::parse(SIGNED, "signed.yaml").unwrap();
    let c = Credential {
        kind: "signed_test".to_owned(),
        fields: [("api_id", "id-1"), ("api_key", "hush-hush")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect(),
    };
    let hmac = |text: &str| {
        let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, b"hush-hush");
        base64::engine::general_purpose::STANDARD.encode(ring::hmac::sign(&key, text.as_bytes()).as_ref())
    };
    let signature = |r: &crate::run::HttpRequest| {
        r.headers
            .iter()
            .find(|(k, _)| k == "api-auth-signature")
            .map(|(_, v)| v.clone())
            .unwrap()
    };
    let (_, customers) = app.action(Some("customers")).unwrap();
    let named = Value::from_json(&json!({ "name": "Acme & Sons" }));
    let r = request(&app, customers, &c, &named, &Value::Null).unwrap();
    // What is signed is what goes on the wire: each name and value, encoded as they are sent.
    assert_eq!(signature(&r), hmac("customerName=Acme+%26+Sons&pageSize=10"));
    assert!(r.headers.contains(&("api-auth-id".to_owned(), "id-1".to_owned())));
    assert!(
        !format!("{r:?}").contains("hush-hush"),
        "the key itself is not sent"
    );
    // No query at all is signed as nothing; a next page's whole address by the query it has.
    let (_, track) = app.action(Some("track")).unwrap();
    let posted = request(
        &app,
        track,
        &c,
        &Value::from_json(&json!({ "event": "signup" })),
        &Value::Null,
    )
    .unwrap();
    assert_eq!(signature(&posted), hmac(""));
    let next = Value::text("https://api.signed.example/Customers/2?pageSize=10");
    assert_eq!(
        signature(&request(&app, customers, &c, &named, &next).unwrap()),
        hmac("pageSize=10")
    );
    // The key a service takes in the body: beside what the action sends, JSON or a form; not where there is no body.
    assert_eq!(
        body(&posted),
        json!({ "event_name": "signup", "auth_token": "hush-hush" })
    );
    let (_, form) = app.action(Some("track_form")).unwrap();
    let r = request(&app, form, &c, &Value::Null, &Value::Null).unwrap();
    assert_eq!(
        String::from_utf8(r.body.unwrap().1).unwrap(),
        "event_name=signup&auth_token=hush-hush"
    );
    assert!(
        request(&app, customers, &c, &named, &Value::Null)
            .unwrap()
            .body
            .is_none()
    );
    // A test run, which reads no secret, signs nothing.
    let masked = Credential {
        kind: "signed_test".to_owned(),
        fields: [
            ("api_id".to_owned(), "id-1".to_owned()),
            ("api_key".to_owned(), crate::apps::MASK.to_owned()),
        ]
        .into(),
    };
    assert_eq!(
        signature(&request(&app, customers, &masked, &named, &Value::Null).unwrap()),
        crate::apps::MASK
    );
    let wrong = |from: &str, to: &str| AppDef::parse(&SIGNED.replace(from, to), "signed.yaml").unwrap_err();
    assert!(wrong("over: query", "over: body").contains("sign.over: query"));
    assert!(wrong("header: api-auth-signature", "header: \"bad name\"").contains("is not a header's name"));
    assert!(
        wrong(
            "key: \"{{ credential.api_key }}\", header",
            "key: \"{{ input.key }}\", header"
        )
        .contains("sign.key: reads input")
    );
    assert!(
        wrong(
            "auth_token: \"{{ credential.api_key }}\"",
            "auth_token: \"{{ page.key }}\""
        )
        .contains("body.auth_token: reads page")
    );
}

const JOBS: &str = r#"
app: jobs_test
name: Jobs
hosts: [api.jobs.example]
base_url: https://api.jobs.example
sign_in:
  - id: jobs_test
    label: A key
    fields:
      - { name: key, label: The key, secret: true }
    headers: { Authorization: "Bearer {{ credential.key }}" }
actions:
  render:
    label: Render a video
    write: true
    method: POST
    path: /renders
    inputs:
      - { name: template, label: The template, required: true }
    then:
      - method: GET
        path: "/renders/{{ input.previous.id }}"
        until: "value.status in ['done', 'failed']"
        every: 2
        tries: 10
        error: "value.status == 'failed' ? value.reason : null"
"#;

#[test]
fn an_action_that_waits_on_a_job_asks_until_it_is_done() {
    let app = AppDef::parse(JOBS, "jobs.yaml").unwrap();
    let (_, render) = app.action(Some("render")).unwrap();
    let wait = render.then[0].wait.as_ref().unwrap();
    assert_eq!((wait.every.as_secs(), wait.tries), (2, 10));
    let done = |status: &str| {
        super::follow_ups::done(&render.then[0], &Value::from_json(&json!({ "status": status }))).unwrap()
    };
    assert!(!done("rendering") && done("done") && done("failed"));
    // A recording has an exchange for each ask: the job started, not done yet, done.
    let recorded = |asks: &str, result: &str| {
        format!(
            "action: render\ncredential: {{ key: k1 }}\ninput: {{ template: t-1 }}\nexchanges:\n  \
             - sent: {{ method: POST, url: \"https://api.jobs.example/renders\" }}\n    \
             answer: {{ body: {{ id: r-9, status: queued }} }}\n{asks}{result}"
        )
    };
    let ask = |status: &str| {
        format!(
            "  - sent: {{ method: GET, url: \"https://api.jobs.example/renders/r-9\" }}\n    \
             answer: {{ body: {{ id: r-9, status: {status} }} }}\n"
        )
    };
    let key = "t.yaml";
    super::recorded::check(
        &app,
        &recorded(
            &format!("{}{}{}", ask("rendering"), ask("rendering"), ask("done")),
            "result: { id: r-9, status: done }\n",
        ),
        key,
    )
    .unwrap();
    // One that stops before the work is done is said; a job that failed fails the step in the service's words.
    let e = super::recorded::check(&app, &recorded(&ask("rendering"), "result: {}\n"), key).unwrap_err();
    assert!(e.contains("work not yet done"), "{e}");
    let failed = "  - sent: { method: GET }\n    answer: { body: { id: r-9, status: failed, reason: no such template } }\n";
    super::recorded::check(&app, &recorded(failed, "error: no such template\n"), key).unwrap();

    // Bounded: how often, how many times, and ten minutes in all; and only a request that follows waits.
    let wrong = |from: &str, to: &str| AppDef::parse(&JOBS.replace(from, to), "jobs.yaml").unwrap_err();
    assert!(wrong("every: 2", "every: 0").contains("then[0].every: 1 to 60 seconds"));
    assert!(wrong("tries: 10", "tries: 400").contains("600 seconds in all"));
    assert!(wrong("        until: \"value.status in ['done', 'failed']\"\n", "").contains("then[0].until"));
    assert!(
        wrong(
            "    path: /renders\n",
            "    path: /renders\n    until: \"value.ok\"\n"
        )
        .contains("for a request that follows")
    );
}

#[test]
fn a_check_names_an_action_that_reads_and_needs_nothing_given() {
    let with = |check: &str| {
        AppDef::parse(
            &SHOP.replace("\nactions:\n", &format!("\ncheck: {check}\nactions:\n")),
            "stock.yaml",
        )
    };
    // None named: the first that reads and needs nothing given (chat needs its query).
    let app = AppDef::parse(SHOP, "stock.yaml").unwrap();
    assert_eq!(app.check_action().map(|(n, _)| n), Some("search"));
    assert_eq!(
        with("search").unwrap().check_action().map(|(n, _)| n),
        Some("search")
    );
    for (named, why) in [
        ("chat", "check: chat is not an action"),
        ("nothing", "check: nothing is not an action"),
    ] {
        let wrong = with(named).unwrap_err();
        assert!(wrong.contains(why), "{wrong}");
    }
}
