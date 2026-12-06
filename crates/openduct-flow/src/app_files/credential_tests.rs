// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What an app's text reads of a credential: a field it holds, as it is (a test run's secrets as •••), and one it
//! does not - left out, or left blank - as null, secret or not. A test run shows ••• only where a real run would
//! send a secret: every secret of its stand-in, and the OAuth token a real run fetches before it asks.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use openduct_expr::Value;
use serde_json::{Value as Json, json};

use super::{AppDef, request};
use crate::apps::{Credential, MASK};

const APP: &str = r#"
format: 2
app: maybe_key_test
name: Maybe
hosts: [api.maybe.example]
base_url: https://api.maybe.example/v1
sign_in:
  - id: maybe_key_test
    label: No key, or a key
    fields:
      - { name: key, label: The key, secret: true, optional: true }
      - { name: region, label: The region, optional: true }
    headers:
      Authorization: '{{ If(IsBlank(credential.key), Blank(), "Bearer " & credential.key) }}'
      X-Region: '{{ Coalesce(credential.region, "none") }}'
  - id: maybe_oauth_test
    label: A client of your own
    fields:
      - { name: client_id, label: Its id }
      - { name: client_secret, label: Its secret, secret: true }
    oauth2: { grant: client_credentials, token: "https://api.maybe.example/token" }
    headers: { Authorization: 'Bearer {{ credential.access_token }}' }
actions:
  things:
    label: Things
    method: GET
    path: /things
    query: { has_key: '{{ If(IsBlank(credential.key), "no", "yes") }}' }
"#;

/// The same sign-in, its text in CEL (an app without `format: 2`): `has()` tells a field not given.
const CEL_APP: &str = r#"
app: maybe_key_cel_test
name: Maybe
hosts: [api.maybe.example]
base_url: https://api.maybe.example/v1
sign_in:
  - id: maybe_key_cel_test
    label: No key, or a key
    fields:
      - { name: key, label: The key, secret: true, optional: true }
    headers: { X-Api-Key: "{{ has(credential.key) ? credential.key : '' }}" }
actions:
  things: { label: Things, method: GET, path: /things }
"#;

fn credential(kind: &str, fields: &[(&str, &str)]) -> Credential {
    Credential {
        kind: kind.to_owned(),
        fields: fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect(),
    }
}

/// The request `things` makes with `c`: its headers by name, and its query.
fn asked(app: &AppDef, c: &Credential) -> (Json, Json) {
    let (_, things) = app.action(Some("things")).unwrap();
    let r = request(app, things, c, &Value::Null, &Value::Null).unwrap();
    let headers: serde_json::Map<String, Json> =
        r.headers.into_iter().map(|(k, v)| (k, Json::String(v))).collect();
    (Json::Object(headers), super::query::shown(&r.query).into())
}

#[test]
fn an_optional_key_set_left_out_or_left_blank_is_sent_only_when_set() {
    let app = AppDef::parse(APP, "maybe.yaml").unwrap();
    let (headers, query) = asked(
        &app,
        &credential("maybe_key_test", &[("key", "k1"), ("region", "eu")]),
    );
    assert_eq!(headers["authorization"], "Bearer k1");
    assert_eq!(headers["x-region"], "eu");
    assert_eq!(query, json!({ "has_key": "yes" }));
    for c in [
        credential("maybe_key_test", &[]),
        credential("maybe_key_test", &[("key", ""), ("region", "")]),
    ] {
        let (headers, query) = asked(&app, &c);
        assert!(headers.get("authorization").is_none(), "{c:?}: {headers}");
        assert_eq!(headers["x-region"], "none", "a field not given is null: {c:?}");
        assert_eq!(query, json!({ "has_key": "no" }), "{c:?}");
    }
    let cel = AppDef::parse(CEL_APP, "maybe_cel.yaml").unwrap();
    let (headers, _) = asked(&cel, &credential("maybe_key_cel_test", &[("key", "k1")]));
    assert_eq!(headers["x-api-key"], "k1");
    for c in [
        credential("maybe_key_cel_test", &[]),
        credential("maybe_key_cel_test", &[("key", "")]),
    ] {
        let (headers, _) = asked(&cel, &c);
        assert!(headers.get("x-api-key").is_none(), "{c:?}: {headers}");
    }
}

#[test]
fn a_test_run_shows_a_set_key_as_dots_and_one_not_set_as_not_set() {
    let app = AppDef::parse(APP, "maybe.yaml").unwrap();
    // A test run's credential is the studio's, masked (Credential::masked): a key set is •••, one left out or left
    // blank is as it was.
    let (headers, query) = asked(
        &app,
        &credential("maybe_key_test", &[("key", MASK), ("region", "eu")]),
    );
    assert_eq!(headers["authorization"], format!("Bearer {MASK}"));
    assert_eq!(query, json!({ "has_key": "yes" }));
    for c in [
        credential("maybe_key_test", &[("region", "eu")]),
        credential("maybe_key_test", &[("key", ""), ("region", "eu")]),
    ] {
        let (headers, query) = asked(&app, &c);
        assert!(headers.get("authorization").is_none(), "{c:?}: {headers}");
        assert_eq!(query, json!({ "has_key": "no" }), "{c:?}");
    }
    // No credential at all: the stand-in shows where every secret would go, and leaves the rest out.
    let stand_in = credential("test", &[]);
    let (headers, query) = asked(&app, &stand_in);
    assert_eq!(headers["authorization"], format!("Bearer {MASK}"));
    assert_eq!(headers["x-region"], "none");
    assert_eq!(query, json!({ "has_key": "yes" }));
}

#[test]
fn the_token_a_real_run_fetches_first_shows_as_dots_in_a_test_run_and_is_never_made_up_in_a_real_one() {
    let app = AppDef::parse(APP, "maybe.yaml").unwrap();
    let sign_in = app.sign_in("maybe_oauth_test").unwrap();
    // A test run, its client's secret masked and no token fetched: a real run would have one before it asks.
    let test = credential(
        "maybe_oauth_test",
        &[("client_id", "c1"), ("client_secret", MASK)],
    );
    let seen = super::engine::credential_value(sign_in, &test);
    assert_eq!(
        seen.to_json(),
        json!({ "client_id": "c1", "client_secret": MASK, "access_token": MASK }).to_string()
    );
    // A real one that has none reads none - never •••, which would be sent as if it were a token.
    let real = credential(
        "maybe_oauth_test",
        &[("client_id", "c1"), ("client_secret", "s1")],
    );
    let seen: Json =
        serde_json::from_str(&super::engine::credential_value(sign_in, &real).to_json()).unwrap();
    assert_eq!(seen, json!({ "client_id": "c1", "client_secret": "s1" }));
}

#[test]
fn a_field_a_credential_does_not_hold_is_empty_but_in_a_test_run_s_stand_in() {
    let real = credential("bearer", &[("token", "t1")]);
    assert_eq!(real.field("token"), "t1");
    assert_eq!(real.field("not_there"), "");
    assert_eq!(credential("test", &[]).field("token"), MASK);
    // Masked: a secret as •••, one left blank blank, the rest as they are.
    let masked = credential("basic", &[("username", "ann"), ("password", "")]).masked();
    assert_eq!(masked.fields["username"], "ann");
    assert_eq!(masked.fields["password"], "");
    let masked = credential("basic", &[("username", "ann"), ("password", "pw-1")]).masked();
    assert_eq!(masked.fields["password"], MASK);
}

#[test]
fn a_recording_says_a_header_must_not_be_sent_with_null() {
    let app = AppDef::parse(APP, "maybe.yaml").unwrap();
    let recording = |credential: &str, header: &str| {
        format!(
            "action: things\ncredential: {credential}\nexchanges:\n  - sent:\n      url: https://api.maybe.example/v1/things\n      headers: {{ authorization: {header} }}\n    answer: {{ body: {{}} }}\n"
        )
    };
    // No key: the recording that says none is sent holds; one that says a token is sent does not.
    super::recorded::check(&app, &recording("{}", "null"), "none.yaml").unwrap();
    let e = super::recorded::check(&app, &recording("{}", "Bearer k1"), "none.yaml").unwrap_err();
    assert!(e.contains("it sent nothing, the recording has Bearer k1"), "{e}");
    // A key: a recording that says no header is sent does not hold, and says what was.
    let e = super::recorded::check(&app, &recording("{ key: k1 }", "null"), "key.yaml").unwrap_err();
    assert!(
        e.contains("headers.authorization: it sent Bearer k1, the recording has nothing"),
        "{e}"
    );
    super::recorded::check(&app, &recording("{ key: k1 }", "Bearer k1"), "key.yaml").unwrap();
}
