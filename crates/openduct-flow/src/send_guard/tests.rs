// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::action::{Checked, check};
use super::identities::{Identities, Identity};
use super::recipients::{Allowed, Kind, Recipient, email, named, phone};
use super::{Guard, Source, accounts};
use crate::app_files::AppDef;
use crate::apps::Credential;
use crate::run::{Effects, EmailRequest, HttpRequest};

/// A messaging app of the tests' own: a text, an e-mail with copies, an event with attendees.
const APP: &str = r#"
format: 2
app: guard_test
name: Guard test
category: messaging
hosts: [api.guard.example]
base_url: https://api.guard.example
sign_in:
  - { id: guard_test, label: A key, fields: [{ name: key, label: Key, secret: true }], headers: { Authorization: "Bearer {{ credential.key }}" } }
actions:
  send_sms:
    label: Send a text
    write: true
    method: POST
    path: /sms
    inputs:
      - { name: to, label: To, required: true, recipient: phone }
      - { name: text, label: Text, required: true }
  send_mail:
    label: Send an e-mail
    write: true
    method: POST
    path: /mail
    inputs:
      - { name: to, label: To, required: true, recipient: email }
      - { name: cc, label: Copies, recipient: email }
      - { name: bcc, label: Hidden copies, kind: list, recipient: email }
      - { name: subject, label: Subject }
      - { name: text, label: Text }
  list_messages:
    label: List messages
    method: GET
    path: /sms
    inputs:
      - { name: to, label: To }
"#;

fn app() -> AppDef {
    AppDef::parse(APP, "guard_test.yaml").unwrap()
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// A test workspace's guard: one number, one address, one domain, one chat.
fn guard() -> Guard {
    Guard {
        environment: Some("test".to_owned()),
        allowed: Allowed::new(
            &list(&["+1 555 0111"]),
            &list(&["Owner@Shop.example"]),
            &list(&["team.example"]),
            &list(&["-100200300"]),
        )
        .unwrap(),
        mark: true,
        raw_hosts: Vec::new(),
        identities: Identities::default(),
    }
}

fn key() -> Credential {
    Credential {
        kind: "guard_test".to_owned(),
        fields: BTreeMap::from([("key".to_owned(), "k-very-secret".to_owned())]),
    }
}

fn inputs(j: Json) -> Value {
    Value::from_json(&j)
}

fn go(checked: Checked) -> Json {
    match checked {
        Checked::Go(v) => serde_json::from_str(&v.to_json()).unwrap(),
        Checked::Held(h) => panic!("held: {}", h.to_json()),
    }
}

fn held(checked: Checked) -> Json {
    match checked {
        Checked::Held(h) => serde_json::from_str(&h.to_json()).unwrap(),
        Checked::Go(v) => panic!("sent: {}", v.to_json()),
    }
}

#[test]
fn recipients_are_read_from_texts_lists_and_records() {
    let given = |kind, j: Json| -> Vec<String> {
        named(kind, &Value::from_json(&j))
            .into_iter()
            .map(|r| r.given)
            .collect()
    };
    assert_eq!(
        given(Kind::Email, json!("a@x.example, b@x.example; c@x.example")),
        ["a@x.example", "b@x.example", "c@x.example"]
    );
    assert_eq!(
        given(Kind::Email, json!(["a@x.example", { "email": "b@x.example" }])),
        ["a@x.example", "b@x.example"]
    );
    assert_eq!(
        given(Kind::Attendees, json!("[\"a@x.example\"]")),
        ["a@x.example"]
    );
    assert_eq!(given(Kind::Phone, json!(15_550_111)), ["15550111"]);
    assert_eq!(
        given(Kind::Phone, json!({ "phone": "+1 555 0111" })),
        ["+1 555 0111"]
    );
    // A chat's id is one, commas and all.
    assert_eq!(given(Kind::Chat, json!("@shop_news")), ["@shop_news"]);
    assert!(given(Kind::Email, Json::Null).is_empty());
    // A record the guard cannot read names someone it cannot vouch for: never on the list.
    let unread = given(Kind::Phone, json!([{ "who": "+1 555 0111" }]));
    assert_eq!(unread.len(), 1);
    assert!(!guard().allows(&Recipient {
        kind: Kind::Phone,
        given: unread[0].clone(),
    }));
}

#[test]
fn the_list_compares_numbers_by_their_digits_and_addresses_by_their_case_and_domain() {
    assert_eq!(phone("+1 (555) 010-0111").as_deref(), Some("15550100111"));
    assert_eq!(phone("0044 20 7946 0123").as_deref(), Some("442079460123"));
    assert_eq!(phone("15550111").as_deref(), Some("15550111"));
    assert_eq!(phone("1+555"), None);
    assert_eq!(phone("ada"), None);
    assert_eq!(
        email("Ada <ADA@Shop.Example>").as_deref(),
        Some("ada@shop.example")
    );
    assert_eq!(email("not an address"), None);
    let g = guard();
    let r = |kind, given: &str| Recipient {
        kind,
        given: given.to_owned(),
    };
    for allowed in [
        "+15550111",
        "+1 555 0111",
        "001 555 0111",
        "15550111",
        "tel:+1-555-0111",
    ] {
        assert!(g.allows(&r(Kind::Phone, allowed)), "{allowed}");
    }
    // Without its country code a number is not the one on the list: the list cannot vouch for it.
    for not in ["555-0111", "5550111", "+1 555 0100", "555-0100"] {
        assert!(!g.allows(&r(Kind::Phone, not)), "{not}");
    }
    assert!(g.allows(&r(Kind::Email, "owner@shop.example")));
    assert!(g.allows(&r(Kind::Email, "The Owner <OWNER@SHOP.EXAMPLE>")));
    assert!(g.allows(&r(Kind::Email, "anyone@team.example")));
    assert!(!g.allows(&r(Kind::Email, "anyone@sub.team.example")));
    assert!(!g.allows(&r(Kind::Email, "customer@shop.example")));
    assert!(g.allows(&r(Kind::Chat, "-100200300")));
    assert!(!g.allows(&r(Kind::Chat, "-100200301")));
    // A number on the list is written with its country code.
    let wrong = Allowed::new(&list(&["555-0111"]), &[], &[], &[]).unwrap_err();
    assert!(wrong.contains("country code"), "{wrong}");
    assert!(Allowed::new(&[], &list(&["nobody"]), &[], &[]).is_err());
}

#[test]
fn a_send_to_the_list_goes_marked_and_one_to_anyone_else_is_held_whole() {
    let app = app();
    let (_, sms) = app.action(Some("send_sms")).unwrap();
    let g = guard();
    let sent = go(check(
        Some(&g),
        &app,
        sms,
        &key(),
        inputs(json!({ "to": "+1 555 0111", "text": "Your appointment is confirmed" })),
    ));
    assert_eq!(sent["text"], "[TEST] Your appointment is confirmed");
    // Marked once, however often it passes.
    let again = go(check(Some(&g), &app, sms, &key(), Value::from_json(&sent)));
    assert_eq!(again["text"], "[TEST] Your appointment is confirmed");
    // Not on the list: held, with what it would have sent - its key masked - and whom it was held for.
    let held = held(check(
        Some(&g),
        &app,
        sms,
        &key(),
        inputs(json!({ "to": "555-0100", "text": "Your appointment is confirmed: TEST 3" })),
    ));
    assert_eq!(held["held"], true);
    assert_eq!(held["recipients_blocked"], json!(["555-0100"]));
    assert_eq!(
        held["would_send"]["url"], "https://api.guard.example/sms",
        "{held}"
    );
    assert_eq!(held["would_send"]["headers"]["authorization"], "•••");
    assert!(!held.to_string().contains("k-very-secret"), "{held}");
    assert_eq!(held["would_send"]["body"]["content"]["to"], "555-0100");
    // The mark is the workspace's choice.
    let unmarked = Guard {
        mark: false,
        ..guard()
    };
    let plain = go(check(
        Some(&unmarked),
        &app,
        sms,
        &key(),
        inputs(json!({ "to": "+15550111", "text": "Hello" })),
    ));
    assert_eq!(plain["text"], "Hello");
}

#[test]
fn mixed_recipients_are_held_whole_never_half_sent() {
    let app = app();
    let (_, mail) = app.action(Some("send_mail")).unwrap();
    let g = guard();
    // Every one allowed, in to, cc and bcc: sent, its subject marked.
    let sent = go(check(
        Some(&g),
        &app,
        mail,
        &key(),
        inputs(
            json!({ "to": "owner@shop.example", "cc": "a@team.example, b@team.example", "bcc": ["c@team.example"], "subject": "Booked" }),
        ),
    ));
    assert_eq!(sent["subject"], "[TEST] Booked");
    // One in a copy is a customer: nothing goes to anyone.
    let held = held(check(
        Some(&g),
        &app,
        mail,
        &key(),
        inputs(
            json!({ "to": "owner@shop.example", "cc": "a@team.example; customer@gmail.example", "bcc": ["c@team.example", "other@gmail.example"], "subject": "Booked" }),
        ),
    ));
    assert_eq!(
        held["recipients_blocked"],
        json!(["customer@gmail.example", "other@gmail.example"])
    );
    assert_eq!(held["why"], super::NOT_ON_THE_LIST);
}

#[test]
fn only_sends_in_a_workspace_that_holds_them_are_checked() {
    let app = app();
    let (_, sms) = app.action(Some("send_sms")).unwrap();
    let (_, read) = app.action(Some("list_messages")).unwrap();
    let customer = inputs(json!({ "to": "+1 555 0100", "text": "Hi" }));
    // Production, or no environment: sent as given.
    for environment in [Some("production"), None] {
        let g = Guard {
            environment: environment.map(str::to_owned),
            ..guard()
        };
        assert_eq!(
            go(check(Some(&g), &app, sms, &key(), customer.clone()))["text"],
            "Hi"
        );
    }
    assert_eq!(go(check(None, &app, sms, &key(), customer.clone()))["text"], "Hi");
    // Development holds as test does; reading reaches no one.
    let dev = Guard {
        environment: Some("development".to_owned()),
        ..guard()
    };
    assert!(matches!(
        check(Some(&dev), &app, sms, &key(), customer.clone()),
        Checked::Held(_)
    ));
    assert!(matches!(
        check(Some(&dev), &app, read, &key(), customer),
        Checked::Go(_)
    ));
}

#[test]
fn an_action_of_a_messaging_service_that_marks_no_one_is_held_unless_its_host_is_allowed() {
    let text = APP.replace(
        "      - { name: to, label: To, required: true, recipient: phone }\n",
        "",
    );
    let app = AppDef::parse(&text, "guard_test.yaml").unwrap();
    let (_, sms) = app.action(Some("send_sms")).unwrap();
    let asked = inputs(json!({ "text": "Hi everyone" }));
    let held = held(check(Some(&guard()), &app, sms, &key(), asked.clone()));
    assert_eq!(held["recipients_blocked"], json!([]));
    assert!(
        held["why"].as_str().unwrap().contains("allow api.guard.example"),
        "{held}"
    );
    let allowed = Guard {
        raw_hosts: vec!["api.guard.example".to_owned()],
        ..guard()
    };
    assert_eq!(
        go(check(Some(&allowed), &app, sms, &key(), asked))["text"],
        "Hi everyone"
    );
    // Another kind of app's (a CRM's, a shop's) is its credential's business, sent as before.
    let shop = AppDef::parse(
        &text.replace("category: messaging", "category: commerce"),
        "guard_test.yaml",
    )
    .unwrap();
    let (_, sms) = shop.action(Some("send_sms")).unwrap();
    assert!(matches!(
        check(
            Some(&guard()),
            &shop,
            sms,
            &key(),
            inputs(json!({ "text": "Hi" }))
        ),
        Checked::Go(_)
    ));
}

#[test]
fn attendees_not_on_the_list_are_taken_off_and_no_invitation_goes() {
    let calendar = crate::app_files::find("google_calendar").unwrap();
    let (_, add) = calendar.action(Some("add_event")).unwrap();
    let credential = Credential {
        kind: "google_calendar".to_owned(),
        fields: BTreeMap::from([("access_token".to_owned(), "ya29.secret".to_owned())]),
    };
    let asked = inputs(json!({
        "calendar_id": "primary", "title": "Fitting", "start": "2026-11-20T10:00:00-05:00",
        "end": "2026-11-20T11:00:00-05:00", "attendees": ["owner@shop.example", "customer@gmail.example"],
        "tell_guests": true,
    }));
    let (sent, said) = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(super::noting(async {
            go(check(Some(&guard()), calendar, add, &credential, asked))
        }));
    assert_eq!(sent["attendees"], json!(["owner@shop.example"]));
    assert_eq!(sent["tell_guests"], false);
    assert_eq!(sent["title"], "[TEST] Fitting");
    assert_eq!(said.unwrap().to_json(), r#"{"attendees_removed":1}"#);
    let request =
        crate::app_files::request(calendar, add, &credential, &Value::from_json(&sent), &Value::Null)
            .unwrap();
    assert!(
        request
            .query
            .contains(&("sendUpdates".to_owned(), "none".to_owned())),
        "{:?}",
        request.query
    );
    let body: Json = serde_json::from_slice(&request.body.unwrap().1).unwrap();
    assert_eq!(body["attendees"], json!([{ "email": "owner@shop.example" }]));
    assert_eq!(body["summary"], "[TEST] Fitting");
    // In production the guests are told when asked, as before.
    let prod = Guard {
        environment: Some("production".to_owned()),
        ..guard()
    };
    let asked = inputs(
        json!({ "calendar_id": "primary", "title": "Fitting", "start": "s", "end": "e", "tell_guests": true }),
    );
    let sent = go(check(Some(&prod), calendar, add, &credential, asked));
    let request =
        crate::app_files::request(calendar, add, &credential, &Value::from_json(&sent), &Value::Null)
            .unwrap();
    assert!(
        request
            .query
            .contains(&("sendUpdates".to_owned(), "all".to_owned()))
    );
}

fn post(url: &str) -> HttpRequest {
    HttpRequest {
        read: false,
        method: "POST".to_owned(),
        url: url.to_owned(),
        headers: vec![("Authorization".to_owned(), "Basic QUM6c2VjcmV0".to_owned())],
        query: Vec::new(),
        body: Some((
            "application/x-www-form-urlencoded".to_owned(),
            b"To=%2B15550100&Body=Hi".to_vec(),
        )),
        timeout: Duration::from_secs(5),
    }
}

#[test]
fn a_raw_request_to_a_messaging_service_is_held_unless_its_host_is_allowed() {
    let g = guard();
    let url = "https://api.twilio.com/2010-04-01/Accounts/AC1/Messages.json";
    let held: Json =
        serde_json::from_str(&super::raw::held_request(&g, &post(url)).unwrap().to_json()).unwrap();
    assert_eq!(held["held"], true);
    assert!(
        held["why"]
            .as_str()
            .unwrap()
            .contains("api.twilio.com is not covered by the send guard"),
        "{held}"
    );
    assert_eq!(held["would_send"]["headers"]["Authorization"], "•••");
    // A read, another service, production, an allowed host: sent.
    let read = HttpRequest {
        read: true,
        method: "GET".to_owned(),
        ..post(url)
    };
    assert!(super::raw::held_request(&g, &read).is_none());
    assert!(super::raw::held_request(&g, &post("https://api.shop.example/orders")).is_none());
    let prod = Guard {
        environment: Some("production".to_owned()),
        ..guard()
    };
    assert!(super::raw::held_request(&prod, &post(url)).is_none());
    let allowed = Guard {
        raw_hosts: vec!["api.twilio.com".to_owned()],
        ..guard()
    };
    assert!(super::raw::held_request(&allowed, &post(url)).is_none());
    // An app's own action, checked by its recipients, sends as checked.
    let checked = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(super::raw::checked(async {
            super::raw::held_request(&g, &post(url))
        }));
    assert!(checked.is_none());
}

#[test]
fn live_and_test_keys_are_told_apart_and_a_production_account_is_refused_in_a_test_workspace() {
    let with = |kind: &str, field: &str, value: &str| Credential {
        kind: kind.to_owned(),
        fields: BTreeMap::from([(field.to_owned(), value.to_owned())]),
    };
    let live = with("stripe", "secret_key", "sk_live_51abc");
    let test = with("stripe", "secret_key", "sk_test_51abc");
    assert_eq!(
        accounts::known(&live),
        Some(accounts::Known::Live("a live Stripe key"))
    );
    assert_eq!(
        accounts::known(&with("bearer", "token", "rk_live_9")).map(accounts::Known::live),
        Some(true)
    );
    assert_eq!(
        accounts::known(&test),
        Some(accounts::Known::Test("a Stripe test key"))
    );
    assert_eq!(
        accounts::known(&with("mollie", "api_key", "live_abc")).map(accounts::Known::live),
        Some(true)
    );
    assert_eq!(
        accounts::known(&with("paypal", "client_id", "x")).map(accounts::Known::live),
        Some(true)
    );
    assert_eq!(
        accounts::known(&with("paypal_sandbox", "client_id", "x")).map(accounts::Known::live),
        Some(false)
    );
    assert_eq!(
        accounts::known(&with("square_sandbox", "access_token", "x")).map(accounts::Known::live),
        Some(false)
    );
    assert_eq!(accounts::known(&with("twilio", "auth_token", "x")), None);
    let refused = accounts::refused("test", "billing", &live, false).unwrap_err();
    assert!(
        refused
            .starts_with("this is a test workspace and billing is a production account (a live Stripe key)"),
        "{refused}"
    );
    assert!(accounts::refused("test", "billing", &test, false).is_ok());
    // Marked by hand: refused whatever it holds.
    let marked =
        accounts::refused("development", "texts", &with("twilio", "auth_token", "x"), true).unwrap_err();
    assert!(
        marked.starts_with("this is a development workspace and texts is a production account:"),
        "{marked}"
    );
}

#[test]
fn an_event_that_names_a_test_customer_is_marked_and_a_send_to_one_is_theirs() {
    let people = Identities::new(&[Identity {
        name: "ZZ Test".to_owned(),
        phones: list(&["+1 555 0142"]),
        emails: list(&["zz.test@shop.example"]),
        ids: list(&["crm-0042"]),
    }])
    .unwrap();
    for named in [
        json!({ "customer": { "phone": "+15550142" } }),
        json!({ "email": "ZZ.TEST@shop.example" }),
        json!({ "contact": "crm-0042" }),
        json!({ "name": "zz test" }),
        json!({ "items": [{ "who": "15550142" }] }),
    ] {
        assert!(people.in_value(&Value::from_json(&named)), "{named}");
    }
    for not in [
        json!({ "phone": "+15550143" }),
        json!({ "name": "Ada" }),
        json!({ "qty": 142 }),
    ] {
        assert!(!people.in_value(&Value::from_json(&not)), "{not}");
    }
    // In a test workspace a test customer may be reached though the list does not name them.
    let g = Guard {
        identities: people,
        ..guard()
    };
    assert!(g.allows(&Recipient {
        kind: Kind::Phone,
        given: "+1 555 0142".to_owned(),
    }));
    let fx = Guarded(Arc::new(g));
    let event = crate::run::Event {
        value: Value::from_json(&json!({ "phone": "+15550142" })),
        details: Value::Null,
    };
    let tagged = super::identities::tagged(&event, &fx).unwrap();
    assert_eq!(
        tagged.value.to_json(),
        r#"{"phone":"+15550142","test_identity":true}"#
    );
    assert!(super::identities::tagged(&tagged, &fx).is_none(), "marked once");
    let other = crate::run::Event {
        value: Value::from_json(&json!({ "phone": "+15550100" })),
        details: Value::Null,
    };
    assert!(super::identities::tagged(&other, &fx).is_none());
    // A name and a way to tell them apart.
    assert!(
        Identities::new(&[Identity {
            name: "Nobody".to_owned(),
            ..Identity::default()
        }])
        .is_err()
    );
}

/// Test-run effects with a guard.
struct Guarded(Arc<Guard>);

impl Effects for Guarded {
    fn http<'a>(&'a self, _: HttpRequest) -> crate::effects::Pending<'a> {
        Box::pin(async { Ok(Value::Null) })
    }
    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> crate::effects::Pending<'a> {
        Box::pin(async { Ok(Value::Null) })
    }
    fn credential(&self, _: &str) -> Result<Credential, String> {
        Ok(Credential::default())
    }
    fn file<'a>(&'a self, _: &'a str) -> crate::effects::Pending<'a> {
        Box::pin(async { Ok(Value::Null) })
    }
    fn send_guard(&self) -> Option<Arc<Guard>> {
        Some(Arc::clone(&self.0))
    }
}

/// The workspace's guard, as the studio gives it.
#[derive(Debug)]
struct Fixed(Arc<Guard>);

impl Source for Fixed {
    fn guard(&self) -> Option<Arc<Guard>> {
        Some(Arc::clone(&self.0))
    }
}

/// Credentials of the tests', one of them marked as a production account.
#[derive(Debug)]
struct Kept;

impl crate::Secrets for Kept {
    fn get(&self, name: &str) -> Option<Credential> {
        Some(Credential {
            kind: "bearer".to_owned(),
            fields: BTreeMap::from([("token".to_owned(), format!("t-{name}"))]),
        })
    }
    fn production(&self, name: &str) -> bool {
        name == "billing"
    }
}

/// A stand-in for an outside system: it answers every request with 200, and counts them.
fn stub() -> (String, Arc<AtomicUsize>) {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            counted.fetch_add(1, Ordering::SeqCst);
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}");
        }
    });
    (format!("http://{addr}"), seen)
}

#[tokio::test]
async fn live_holds_what_its_workspace_does_not_let_go() {
    let (url, seen) = stub();
    let live = crate::Live::new("127.0.0.1:9", true)
        .unwrap()
        .with_secrets(Arc::new(Kept))
        .with_send_guard(Arc::new(Fixed(Arc::new(guard()))));
    // A production account's credential: refused before anything is sent; another is not.
    let refused = live.credential("billing").unwrap_err();
    assert!(refused.contains("billing is a production account"), "{refused}");
    assert!(live.credential("crm").is_ok());
    // An e-mail to a customer: held, nothing sent; its result says what it would have sent.
    let mail = |to: &str| EmailRequest {
        credential: Credential {
            kind: "smtp".to_owned(),
            fields: BTreeMap::from([
                ("host".to_owned(), "127.0.0.1".to_owned()),
                ("password".to_owned(), "pw-secret".to_owned()),
            ]),
        },
        to: vec![to.to_owned()],
        cc: Vec::new(),
        bcc: Vec::new(),
        reply_to: None,
        subject: "Booked".to_owned(),
        text: Some("See you".to_owned()),
        html: None,
        attachments: Vec::new(),
        message_id: None,
        in_reply_to: None,
    };
    let held: Json = serde_json::from_str(
        &live
            .email(mail("customer@gmail.example"))
            .await
            .unwrap()
            .to_json(),
    )
    .unwrap();
    assert_eq!(held["recipients_blocked"], json!(["customer@gmail.example"]));
    assert_eq!(held["would_send"]["subject"], "Booked");
    assert!(!held.to_string().contains("pw-secret"), "{held}");
    // A raw request to a messaging service is held; one to any other service goes.
    let twilio = live
        .http(post(
            "https://api.twilio.com/2010-04-01/Accounts/AC1/Messages.json",
        ))
        .await
        .unwrap();
    assert!(super::is_held(&twilio), "{}", twilio.to_json());
    live.http(post(&format!("{url}/orders"))).await.unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 1);
    // In production nothing is held and no account refused.
    let prod = crate::Live::new("127.0.0.1:9", true)
        .unwrap()
        .with_secrets(Arc::new(Kept))
        .with_send_guard(Arc::new(Fixed(Arc::new(Guard {
            environment: Some("production".to_owned()),
            ..guard()
        }))));
    assert!(prod.credential("billing").is_ok());
}

#[test]
fn workflow_check_warns_of_an_http_step_to_a_messaging_service_and_finds_the_sends() {
    let definition = json!({ "name": "Texts", "format": 2, "trigger": "manual", "steps": [
        { "name": "raw_text", "http": { "method": "POST", "url": "https://api.twilio.com/2010-04-01/Accounts/AC1/Messages.json" } },
        { "name": "shop", "http": { "url": "https://api.shop.example/orders" } },
        { "name": "mail", "email": { "credential": "smtp", "to": "a@b.example", "subject": "Hi", "text": "Hi" } },
        { "name": "calendar", "google_calendar": { "action": "list_events", "credential": "g", "calendar_id": "primary" } },
    ] });
    let workflow = crate::Workflow::from_json(&definition, None).unwrap();
    let warned = crate::preflight::warnings(&workflow, &definition);
    let guard: Vec<&crate::preflight::Warning> = warned.iter().filter(|w| w.code == "send-guard").collect();
    assert_eq!(guard.len(), 1, "{warned:?}");
    assert!(
        guard[0].text.contains(
            "an HTTP step to api.twilio.com is not covered by the send guard; use the Twilio app's action"
        ),
        "{}",
        guard[0].text
    );
    assert_eq!(super::sends(&workflow), ["raw_text", "mail"]);
}

#[test]
fn app_check_asks_for_the_marking_on_a_messaging_action() {
    let unmarked = APP.replace(", recipient: phone }", " }");
    let app = AppDef::parse(&unmarked, "guard_test.yaml").unwrap();
    assert_eq!(super::recipients::unmarked(&app), ["send_sms (to)"]);
    let report = crate::app_files::quality::report(&app, &[], false);
    assert!(
        report
            .missing
            .iter()
            .any(|m| m.contains("no recipient marked on send_sms (to)")),
        "{:?}",
        report.missing
    );
    assert!(super::recipients::unmarked(&self::app()).is_empty());
    // A marking that names no kind is refused when the app is read.
    let wrong = APP.replace("recipient: phone", "recipient: fax");
    assert!(
        AppDef::parse(&wrong, "guard_test.yaml")
            .unwrap_err()
            .contains("recipient is phone, email, chat or attendees")
    );
}

#[test]
fn recipients_left_empty_are_held_since_the_service_sends_to_whom_it_knows() {
    // An invoice sent to "the customer's own address when empty": the guard cannot tell whose, in any kind of app.
    let books = APP
        .replace("category: messaging", "category: accounting")
        .replace(
            "      - { name: to, label: To, required: true, recipient: email }",
            "      - { name: to, label: To (the customer's own when empty), kind: list, recipient: email }",
        );
    let app = AppDef::parse(&books, "guard_test.yaml").unwrap();
    let (_, mail) = app.action(Some("send_mail")).unwrap();
    for empty in [
        json!({ "text": "Your invoice" }),
        json!({ "to": [], "text": "Your invoice" }),
    ] {
        let held = held(check(Some(&guard()), &app, mail, &key(), inputs(empty)));
        assert!(
            held["why"]
                .as_str()
                .unwrap()
                .contains("names no one the send guard can check"),
            "{held}"
        );
    }
    let to_us = inputs(json!({ "to": ["owner@team.example"], "text": "Your invoice" }));
    assert!(matches!(
        check(Some(&guard()), &app, mail, &key(), to_us),
        Checked::Go(_)
    ));
    let allowed = Guard {
        raw_hosts: vec!["guard_test".to_owned()],
        ..guard()
    };
    let empty = inputs(json!({ "text": "Your invoice" }));
    assert!(matches!(
        check(Some(&allowed), &app, mail, &key(), empty),
        Checked::Go(_)
    ));
}
